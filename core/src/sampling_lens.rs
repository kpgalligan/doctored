//! Filters ▸ Lens Correction: radial distortion, transverse chromatic
//! aberration, vignette and a perspective / angle / scale transform on one
//! plane of straight samples, a `SpatialKernel` arm on the one spatial route
//! (`SelectedFilter::Spatial` at 16 bits, `filter_op` at 8; no new export).
//!
//! The geometry is an inverse map. For the output pixel centre `p` on a W×H
//! plane, `c = (W/2, H/2)` and `R = max(W, H)/2` (RAW development's
//! normalisation): `n = (p − c)/R`, divided by `scale/100`, turned by the angle
//! (`(n.x cos θ − n.y sin θ, n.x sin θ + n.y cos θ)`, so a positive angle turns
//! the picture counterclockwise as seen on the y-down plane), divided by
//! `d = 1 + h·n.x + v·n.y` (the perspective; the point is outside the picture
//! when `d ≤ 0`), and finally mapped through `lens_model::radial_map` with `k1` from
//! Distortion and the channel's lateral scale from the two chromatic sliders.
//! The radial map and its fold test are `lens_model`'s, the copy RAW
//! development's `Lens` source map uses, so the two corrections are one
//! arithmetic. A point past the first fold radius (`lens_model::radial_monotone`
//! on the pre-radial `n`, which covers every enlargement Scale and Perspective
//! make) is outside the picture: with it, a barrel correction would paint a
//! mirrored band.
//!
//! Sampling is `sampling::map_into` with Catmull-Rom taps, premultiplied
//! accumulation in binary64 as `raw_source_geometry` does, one pass when the
//! chromatic sliders are 0 and three (one per colour channel, alpha from green)
//! otherwise; a point outside the picture drops every tap, so the edge is
//! transparent. The vignette is last: `lens_model::vignette_stops` at the green
//! source point's fraction of `lens_model::vignette_radius`, applied as the
//! sRGB light-linear gain of `adjust_tone::Exposure::gain_only` (RAW's manual
//! vignette uses the same gain in its own basis). The plane holds the corrected
//! straight samples; `ops_spatial`'s combine returns them unchanged.
//!
//! Auto Scale (`auto_scale`) replaces Scale, at the plane the filter runs on,
//! with [`LensCorrection::fill_scale`]: the smallest whole percent in
//! 50…150 at which every border pixel centre's source, for every channel the
//! plane samples, is inside the picture's pixel-centre rectangle under the
//! other values and the profile, so the edge stays opaque; 100 when Scale
//! alone would move nothing, 150 when nothing fills. `plane_with_gain`
//! resolves it first, so a proxy resolves at its own size and a recorded
//! step at each picture's.
//!
//! A Lensfun profile (v1-lensfun, the `profile` parameter, a
//! `lens_model::LensProfile`) is composed after the manual stages: per
//! channel the source is `T_c(D(manual_c(p)))`, the manual map on the output
//! side, then the profile's distortion and the channel's TCA (Lensfun's
//! correction order, inverted). A profile with TCA makes three passes. Its
//! vignetting is evaluated at the full green source point and its stops are
//! added to the slider's, applied as one gain. The gain's basis: a float
//! layer multiplies by `2^stops`; a 16-bit plane whose profile has
//! vignetting gets the image profile's own linear basis from
//! `selected_filter` (`plane_with_gain`: decode through the profile's
//! matrix/TRC model, scale, encode with `PrecisionToneEncoder`); otherwise,
//! and always on the 8-bit byte path, the sRGB-linear gain above, the byte
//! filter family's convention. A neutral profile (every model the identity)
//! is treated as absent, and without `profile` the output is bit-identical to
//! the filter before it.
//!
//! A 32-bit float layer runs the same map and taps in
//! `SampleRange::Extended`: Catmull-Rom has negative lobes, so each resampled
//! colour component is clamped to the layer's visible range in place of 0…1
//! (D3 in `float_document`'s module doc), the transparent floor is 2^-24,
//! and the vignette multiplies the stored linear values by `2^stops` (see
//! `vignetted` in the Blood file).
//!
//! The map, its sampling, the fill scale and the vignette are Blood's (`blood/sampling_lens.blood`). The
//! plan is here, and a caller's own gain, which Blood asks for a row at a time.
use crate::blood;
use crate::blood_host::{Gains, Hosted, Pixels, Read};
use crate::filter_kernels::{zeros, SampleRange};
use crate::job_control::JobContext;
use crate::lens_model::{LensProfile, ProfileRecord};
use crate::precision_image::{pixel_count, BOOKKEEPING_BYTES};

/// Scale's range in percent, the parameter's bounds and Auto Scale's search
/// interval (`selected_filter` parses `scale` against these two).
pub(crate) const SCALE_MIN: f64 = 50.0;
pub(crate) const SCALE_MAX: f64 = 150.0;
/// The plan's per-pixel work: 16 Catmull-Rom taps per sampling pass, plus a
/// few units for the map, the vignette and the clamp.
const WORK_PER_TAP_PASS: u64 = 16;
const WORK_PER_PIXEL: u64 = 8;
/// [`LensCorrection::plan`]'s per-pixel term: the n×16 plane every pass writes
/// into is the only buffer that grows with the picture (the source is the
/// caller's own; the passes accumulate per pixel).
///
/// Record (all three sampling passes, a perspective and a vignette:
/// distortion 40, chromatic_red_cyan 60, chromatic_blue_yellow −40,
/// vignette_amount −30, vertical_perspective −30, horizontal_perspective 20,
/// angle 3, scale 105; `MallocLargeCache=0`, E = `ri_interval_max_phys_footprint`
/// − pre around the one call, a fresh process per case, 3 runs + a baseline
/// twin at E 0, 6000×4000). This plan is 16n + 2 MiB = 386,097,152 and binds
/// nowhere: every stage above it is a combine or a commit.
/// - Core, uncontrolled `dr_image_filter_op` on opaque splitmix noise (the
///   method of `tests/byte_filter_op_plan.rs`' `MEASURED_24MP`): E
///   480,264,528 ×3, the plane and the n×4 output, against
///   `filter_op_scratch_bytes` 605,242,880 (its 20n combine stage; 1.260×).
/// - The Release app at `DR_WORKING_LIMIT_BYTES` 8 GiB, `apply_filter` on a
///   one-layer document of two-colour Clouds:
///   - 16-bit: E 363,151,600 / 585,384,344 / 363,086,064, and in a second set
///     585,367,960 / 363,151,600 / 359,170,288, against `selected_edit_plan`
///     822,291,456 (1.405×), which its 24n combine stage sets.
///   - 8-bit: E 842,646,080 / 867,451,456 / 867,516,992, and 867,353,152 /
///     867,385,920 / 867,451,480: the peak is the commit's, which the host
///     charges. `ByteFilterAdmission.commitStageBytes` is 8n + 24n + ⌈7 × 24n /
///     16⌉ = 1,020,000,000 (each instance's `resource_usage` reported the core
///     projection estimate 480,000,000, 20n), plus what the edit leaves
///     retained (the smallest of a set: 192,003,778, then 96,003,738): 1.397×
///     and 1.287×, `ProjectionMargin`'s rule (1.176× before the retained term,
///     as in Motion Blur's record).
const PLANE_BYTES_PER_PIXEL: u64 = 16;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LensCorrection {
    pub distortion: f64,
    pub chromatic_red_cyan: f64,
    pub chromatic_blue_yellow: f64,
    pub vignette_amount: f64,
    pub vignette_midpoint: f64,
    pub vertical_perspective: f64,
    pub horizontal_perspective: f64,
    pub angle: f64,
    pub scale: f64,
    /// Auto Scale: `scale` is replaced, at the plane the filter runs on, by
    /// [`LensCorrection::fill_scale`] (`plane_with_gain` resolves it).
    pub auto_scale: bool,
    /// A resolved Lensfun profile (`lens_model::LensProfile`), composed after
    /// the manual stages; `None` (and a neutral profile) is today's filter.
    pub profile: Option<LensProfile>,
}

/// A vignette gain in a caller's basis: `(encoded rgb, stops) → encoded rgb`.
/// `None` is the filter's own basis (module doc).
pub(crate) type Gain<'a> = Option<&'a dyn Fn([f32; 3], f32) -> [f32; 3]>;

/// A [`LensCorrection`] as Blood reads it: `profiled` is 1 with a profile that is not neutral (a neutral
/// profile is the exact bypass, as if it were absent).
#[repr(C)]
pub(crate) struct LensRecord {
    /// The nine sliders, in [`LensCorrection`]'s order.
    sliders: [f64; 9],
    auto_scale: u32,
    profiled: u32,
    profile: ProfileRecord,
}

/// What a setting runs: whether it is the exact bypass, its sampling passes, whether the vignette stage
/// runs, and whether a profile's vignetting does.
#[repr(C)]
#[derive(Default)]
pub(crate) struct Facts {
    identity: u32,
    passes: u32,
    vignettes: u32,
    profiled: u32,
}

impl LensCorrection {
    pub(crate) fn record(&self) -> LensRecord {
        let profile = self.profile.as_ref().filter(|p| !p.neutral());
        LensRecord {
            sliders: [
                self.distortion,
                self.chromatic_red_cyan,
                self.chromatic_blue_yellow,
                self.vignette_amount,
                self.vignette_midpoint,
                self.vertical_perspective,
                self.horizontal_perspective,
                self.angle,
                self.scale,
            ],
            auto_scale: self.auto_scale.into(),
            profiled: profile.is_some().into(),
            profile: profile.map(LensProfile::record).unwrap_or_default(),
        }
    }

    fn facts(&self) -> Facts {
        let mut out = Facts::default();
        blood::lens_facts(&[self.record()], &mut out);
        out
    }

    /// A non-neutral profile with vignetting: the vignette stage runs, and a
    /// 16-bit caller passes its own gain basis (`selected_filter`).
    pub(crate) fn profile_vignetting(&self) -> bool {
        self.facts().profiled != 0
    }

    /// Every default: nothing moves and no vignette, the exact bypass.
    pub(crate) fn identity(&self) -> bool {
        self.facts().identity != 0
    }

    /// Auto Scale's answer for a `dimensions` plane: the smallest whole
    /// percent in `SCALE_MIN..=SCALE_MAX` at which every border
    /// pixel's source, for every channel the plane samples, is inside
    /// the pixel-centre rectangle `[0.5, W − 0.5] × [0.5, H − 0.5]`;
    /// `SCALE_MAX` when none does; exactly 100 when the lens at 100 moves
    /// no point. Reads neither `self.scale` nor `self.auto_scale`. An empty
    /// plane has no border and answers 100. `blood/sampling_lens.blood` says why the
    /// border decides it.
    pub(crate) fn fill_scale(&self, dimensions: (u32, u32)) -> u32 {
        let mut out = 0;
        blood::lens_fill_scale(
            &[self.record()],
            dimensions.0,
            dimensions.1,
            SCALE_MIN as u32,
            SCALE_MAX as u32,
            &mut out,
        );
        out
    }

    /// `self` with Scale set to [`Self::fill_scale`] for `dimensions` and
    /// Auto Scale off when Auto Scale is on; otherwise `*self`.
    pub(crate) fn resolved(&self, dimensions: (u32, u32)) -> LensCorrection {
        if !self.auto_scale {
            return *self;
        }
        LensCorrection {
            scale: f64::from(self.fill_scale(dimensions)),
            auto_scale: false,
            ..*self
        }
    }

    /// `(scratch, work)`, refused before any allocation when the work is above
    /// `cap`. The scratch is the one n×16 plane every pass writes into (the
    /// passes accumulate per pixel, holding nothing else that grows with the
    /// picture) plus two bookkeeping allowances.
    pub(crate) fn plan(&self, dimensions: (u32, u32), cap: u64) -> Result<(u64, u64), String> {
        let n = pixel_count(dimensions.0, dimensions.1)? as u64;
        let work =
            n.saturating_mul(WORK_PER_TAP_PASS * u64::from(self.facts().passes) + WORK_PER_PIXEL);
        if work > cap {
            return Err("lens correction exceeds the bounded pixel-work limit".into());
        }
        Ok((n * PLANE_BYTES_PER_PIXEL + 2 * BOOKKEEPING_BYTES, work))
    }

    /// The corrected plane of straight samples: alpha in 0…1, and RGB in
    /// 0…1 at `SampleRange::Unit` or within the layer's visible range before
    /// the vignette at `Extended` (`SampleRange::resampled`).
    ///
    /// Below `range.alpha_floor()` the accumulated alpha is transparent black:
    /// half a 16-bit code quantizes to transparent at either integer depth,
    /// and dividing a colour by it would invent one nobody can see
    /// (`ops_spatial::box_plane`'s floor); a float layer's floor is 2^-24.
    pub(crate) fn plane(
        &self,
        read: impl Fn(usize) -> [f32; 4],
        dimensions: (u32, u32),
        cap: u64,
        range: &SampleRange,
        job: JobContext<'_>,
    ) -> Result<Vec<[f32; 4]>, String> {
        self.plane_with_gain(read, dimensions, cap, range, job, None)
    }

    /// [`Self::plane`] with the vignette's gain applied by `gain` (a
    /// 16-bit caller's linear basis, `selected_filter`) instead of the
    /// filter's own basis; `None` is [`Self::plane`].
    pub(crate) fn plane_with_gain(
        &self,
        read: impl Fn(usize) -> [f32; 4],
        dimensions: (u32, u32),
        cap: u64,
        range: &SampleRange,
        job: JobContext<'_>,
        gain: Gain<'_>,
    ) -> Result<Vec<[f32; 4]>, String> {
        // Auto Scale resolves at the plane it runs on (a proxy at the
        // proxy's size), so the vignette and every depth run that lens.
        let lens = self.resolved(dimensions);
        lens.plan(dimensions, cap)?;
        let mut out = zeros(pixel_count(dimensions.0, dimensions.1)?, [0.0; 4])?;
        let regain = |rgb: &mut [[f32; 4]], stops: &[f32]| {
            for (p, &stops) in rgb.iter_mut().zip(stops) {
                apply_vignette_stops(p, stops, false, gain);
            }
        };
        let read = Read(read);
        let host = Hosted::<dyn Pixels>::new(&read);
        let gains = Hosted::<Gains>::new(&regain);
        let answer = blood::lens_plane(
            &[lens.record()],
            dimensions.0,
            dimensions.1,
            &range.record(),
            &mut out,
            gain.map_or(0, |_| gains.context()),
            host.context(),
            blood::host(&job),
        );
        if let Some(why) = gains.failed() {
            return Err(why);
        }
        host.settle(answer)?;
        Ok(out)
    }
}

/// One straight sample's vignette gain of `stops` (0 leaves it alone): with
/// `gain`, the caller's basis, clamped to 0…1; at `extended` (a float
/// layer's linear light) RGB × 2^stops, unclamped; otherwise the sRGB
/// light-linear `Exposure::gain_only`, clamped to 0…1. Alpha is untouched.
/// The ONE per-pixel gain of [`LensCorrection`]'s vignette, which Auto-Align's
/// Vignette Removal (`doc_align_vignette`, `precision_align_vignette`) also
/// applies.
pub(crate) fn apply_vignette_stops(p: &mut [f32; 4], stops: f32, extended: bool, gain: Gain<'_>) {
    let Some(gain) = gain else {
        blood::lens_vignetted(p, stops, extended);
        return;
    };
    if stops == 0.0 {
        return;
    }
    let rgb = gain([p[0], p[1], p[2]], stops);
    for (channel, value) in p.iter_mut().zip(rgb) {
        *channel = value.clamp(0.0, 1.0);
    }
}
