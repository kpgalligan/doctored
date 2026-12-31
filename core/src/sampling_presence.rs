//! Filters ▸ Presence: Texture, Clarity and Dehaze on one plane of
//! straight samples, a `SpatialKernel` arm on the one spatial route
//! (`SelectedFilter::Spatial` at 16 bits, `filter_op` at 8; no new export).
//! The three are free functions over explicit radii, so the Develop RAW
//! stage can call them with its own.
//!
//! Texture and Clarity are both local contrast in a band of spatial
//! frequencies, and a band is the difference of two low-passes. The low-pass
//! is EDGE-AWARE: [`base_delta_in`] is `sampling_denoise.guided`'s
//! luminance half (the alpha-weighted He/Sun/Tang guided filter over streamed
//! box sums), which averages low-contrast detail and follows a strong edge, so
//! the difference of two bases is near 0 beside an edge and boosting it draws
//! no halo. It is the crate's one edge-aware filter whose cost per pixel does
//! not depend on its radius; Surface Blur's tent costs 256 bins a pixel and is
//! refused on a 24 MP plate at a wide threshold, so it is not the base.
//!
//! With `d_r = B_r(Y) − Y` the base at radius `r` less the luminance:
//! - Texture adds `(amount/100)·TEXTURE_GAIN·(d_fine − d_mid)`, the detail
//!   between the fine and the mid radius. The finest detail (under the fine
//!   radius, where pixel noise lives) is in neither base's difference, so it is
//!   not amplified.
//! - Clarity adds `(amount/100)·CLARITY_GAIN·4Y(1 − Y)·(d_mid − d_coarse)`, the
//!   detail between the mid and the coarse radius, weighted by `4Y(1 − Y)`: 1 at
//!   mid-grey and 0 at black and white, so highlights and shadows are not
//!   pushed into clipping.
//!
//! A negative amount subtracts the same band. The sum is a LUMINANCE delta
//! added to R, G and B alike (`sampling_denoise::applied_in`, which clamps to
//! 0…1 at `Unit`, unclamped at `Extended`, and keeps alpha), so hue and
//! saturation hold. Dehaze
//! (`blood/sampling_dehaze.blood`, whose head has its model) runs first and the bases are taken of the dehazed
//! picture, through a closure over the source, the airlight and the veil, not
//! a second plane. A pixel with alpha 0 is returned as read.
//!
//! The bands, the bases, the haze and the final sum are Blood's (`blood/sampling_presence.blood`,
//! `blood/sampling_dehaze.blood`). The plan is here, and so is the order of the passes, each of which
//! borrows its working memory for itself.
use crate::blood;
use crate::blood_host::{Hosted, Pixels, Read};
use crate::filter_kernels::{zeros, SampleRange};
use crate::job_control::JobContext;
use crate::precision_image::{pixel_count, BOOKKEEPING_BYTES};
use crate::sampling_denoise::plan_bounded;

/// Every radius stops here: `sampling_denoise::plan_bounded` admits a sigma of
/// at most 64, which a base's `(radius − 0.5)/3` reaches just above 192.
pub(crate) const RADIUS_LIMIT: u32 = 192;
/// The guided filter's epsilon for the three bases, as the level
/// `sampling_denoise` squares. A window whose luminance deviates by much less
/// than this (texture, at a few percent of the range) is averaged; one holding
/// a step much taller (an edge, tens of percent) is followed. 0.05, about 13
/// 8-bit levels, puts the boundary between the two.
const BASE_EPSILON_LEVEL: f64 = 0.05;
/// One kept plane, the veil or one base delta: a binary32 a pixel.
const KEPT_BYTES_PER_PIXEL: u64 = 4;
/// The plan's work for the passes that are not a guided base: the airlight's
/// two reads and the final sum and clamp, a few units a pixel.
const WORK_PER_PIXEL: u64 = 16;
/// [`Presence::plan`]'s per-pixel term for the result, the n×16 plane of
/// straight samples the arm returns. It is live with every kept plane but
/// never with a guided pass's transient, which is the same size and is charged
/// through [`base_plan`].
///
/// Record (`scripts/presence-admission/measure.py`: texture 50, clarity
/// 50, dehaze 50, so all four guided passes run; the Release app at
/// `DR_WORKING_LIMIT_BYTES` 8 GiB, `apply_filter` on a one-layer 6000×4000
/// document of two-colour Clouds; `MallocLargeCache=0`, E =
/// `ri_interval_max_phys_footprint` − pre around the one call, a fresh process
/// per case, 3 runs + a baseline twin each). This plan is 836,931,456 there:
/// the coarse pass's n×16 correction plane, its 62,640,000 of rings, 4 MiB and
/// its n×4 delta, the three planes kept before it, and 2 MiB.
/// - 16-bit: E 771,719,720 / 771,670,568 / 771,654,160 (baseline 0 / 0 /
///   16,384) against `selected_edit_plan` 1,083,222,912 (1.404×), which this
///   plan sets. The peak was 32n, the four kept planes beside one n×16 plane:
///   a pass's rings were freed before its delta was built, as [`kept`] does.
/// - 8-bit: E 866,779,736 / 865,960,536 / 866,845,296 (baseline 0 ×3): the
///   peak is the commit's, the figure Lens Correction's record has for the
///   same document, and the host charges it. `filter_op_scratch_bytes` is
///   1,051,407,200, above `ByteFilterAdmission.commitStageBytes`
///   1,020,000,000, so the host admits the plan, plus what the edit leaves
///   retained (192,003,794 in every run): 1,243,410,994, 1.434×,
///   `ProjectionMargin`'s rule (1.213× before the retained term).
const PLANE_BYTES_PER_PIXEL: u64 = 16;

/// Filters ▸ Presence: each amount is −100…100 and 0 is off.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub(crate) struct Presence {
    pub texture: f64,
    pub clarity: f64,
    pub dehaze: f64,
}

/// The sigma whose guided window is exactly `radius`.
fn sigma(radius: u32) -> f64 {
    let mut out = 0.0;
    blood::presence_sigma(radius, &mut out);
    out
}

/// `(scratch, work)` of ONE base pass: `sampling_denoise::plan_bounded`'s
/// luminance-only figures (the n×16 correction plane and the streamed
/// statistics) plus the n×4 plane [`base_delta_in`] returns, which is built while
/// the correction plane is still held.
pub(crate) fn base_plan(
    dimensions: (u32, u32),
    radius: u32,
    cap: u64,
) -> Result<(u64, u64), String> {
    let (scratch, work) =
        plan_bounded(dimensions.0, dimensions.1, sigma(radius), true, false, cap)?;
    let n = pixel_count(dimensions.0, dimensions.1)? as u64;
    Ok((
        scratch.saturating_add(n.saturating_mul(KEPT_BYTES_PER_PIXEL)),
        work,
    ))
}

/// `B_r(Y) − Y` per pixel in `range`: the edge-aware luminance base at `radius`, less the
/// luminance; 0 for a pixel with no visible neighbour. The guided filter with the chroma half off, of
/// whose n×16 plane only the luminance slot is kept; unclamped at `Extended`.
pub(crate) fn base_delta_in(
    read: impl Fn(usize) -> [f32; 4],
    dimensions: (u32, u32),
    radius: u32,
    epsilon_level: f64,
    cap: u64,
    range: &SampleRange,
    job: JobContext<'_>,
) -> Result<Vec<f32>, String> {
    let read = Read(read);
    base_of(
        &read,
        dimensions,
        radius,
        epsilon_level,
        cap,
        range,
        &Haze::NONE,
        job,
    )
}

/// The haze over a picture and how much of it goes: the airlight, or empty where nothing is dehazed,
/// and the veil, empty where the amount reads none.
struct Haze<'a> {
    light: &'a [f64],
    veiled: &'a [f32],
    amount: f64,
}

impl Haze<'_> {
    const NONE: Haze<'static> = Haze {
        light: &[],
        veiled: &[],
        amount: 0.0,
    };
}

/// What a guided pass works in at `radius`: its box sums' rings and its correction plane.
#[allow(clippy::type_complexity)]
fn working(
    dimensions: (u32, u32),
    radius: u32,
    cap: u64,
) -> Result<(Vec<f64>, Vec<[f32; 4]>), String> {
    let (width, height) = dimensions;
    plan_bounded(width, height, sigma(radius), true, false, cap)?;
    let (w, h) = (width as usize, height as usize);
    let mut rings = 0;
    blood::presence_rings_len(w, h, radius, &mut rings);
    Ok((zeros(rings, 0.0)?, zeros(w * h, [0.0; 4])?))
}

/// The plane kept of a guided pass's `correction`, which is freed here.
fn kept(correction: Vec<[f32; 4]>, job: &JobContext<'_>) -> Result<Vec<f32>, String> {
    let mut out = zeros(correction.len(), 0.0)?;
    blood::finished(blood::presence_base_delta(
        &correction,
        &mut out,
        blood::host(job),
    ))?;
    Ok(out)
}

/// [`base_delta_in`] of `read`'s picture with `haze` taken off it.
#[allow(clippy::too_many_arguments)]
fn base_of(
    read: &dyn Pixels,
    dimensions: (u32, u32),
    radius: u32,
    epsilon_level: f64,
    cap: u64,
    range: &SampleRange,
    haze: &Haze<'_>,
    job: JobContext<'_>,
) -> Result<Vec<f32>, String> {
    let (mut rings, mut correction) = working(dimensions, radius, cap)?;
    let host = Hosted::new(read);
    let answer = blood::presence_base(
        dimensions.0 as usize,
        dimensions.1 as usize,
        radius,
        epsilon_level,
        &range.record(),
        haze.light,
        haze.veiled,
        haze.amount,
        &mut rings,
        &mut correction,
        host.context(),
        blood::host(&job),
    );
    host.settle(answer)?;
    drop(rings);
    kept(correction, &job)
}

/// The airlight of the picture, or `None` where no pixel has alpha above 0.
pub(crate) fn airlight(
    read: &dyn Pixels,
    n: usize,
    job: JobContext<'_>,
) -> Result<Option<[f64; 3]>, String> {
    let (mut light, mut found) = ([0.0; 3], false);
    let host = Hosted::new(read);
    let answer =
        blood::dehaze_airlight(n, &mut light, &mut found, host.context(), blood::host(&job));
    host.settle(answer)?;
    Ok(found.then_some(light))
}

/// The veil at `radius` under `light`, the estimate of one less the transmission, one value per pixel.
pub(crate) fn veil(
    read: &dyn Pixels,
    dimensions: (u32, u32),
    light: [f64; 3],
    radius: u32,
    cap: u64,
    job: JobContext<'_>,
) -> Result<Vec<f32>, String> {
    let (mut rings, mut correction) = working(dimensions, radius, cap)?;
    let host = Hosted::new(read);
    let answer = blood::dehaze_veil_base(
        dimensions.0 as usize,
        dimensions.1 as usize,
        &light,
        radius,
        &mut rings,
        &mut correction,
        host.context(),
        blood::host(&job),
    );
    host.settle(answer)?;
    drop(rings);
    let mut out = kept(correction, &job)?;
    let host = Hosted::new(read);
    let answer = blood::dehaze_veil(
        dimensions.0 as usize,
        dimensions.1 as usize,
        &light,
        &mut out,
        host.context(),
        blood::host(&job),
    );
    host.settle(answer)?;
    Ok(out)
}

impl Presence {
    /// All three off: the exact bypass.
    pub(crate) fn identity(&self) -> bool {
        self.texture == 0.0 && self.clarity == 0.0 && self.dehaze == 0.0
    }

    /// The radius of each guided pass this setting runs over a plane of `dimensions`, in run order: the
    /// veil (a positive Dehaze only; a negative one is pointwise), then the
    /// fine, mid and coarse bases. The mid base serves both bands and is run
    /// once. The reference radii are scaled by the plane's longer side over
    /// 2048, rounded, kept apart (so each band is a real difference on a small plane) and each at most
    /// `RADIUS_LIMIT`.
    fn passes(&self, dimensions: (u32, u32)) -> [Option<u32>; 4] {
        let mut out = [0; 4];
        blood::presence_passes(&[*self], dimensions.0, dimensions.1, &mut out);
        out.map(|radius| (radius > 0).then_some(radius))
    }

    /// `(scratch, work)`, refused before any allocation when the work is above
    /// `cap`. The work is every guided pass's plus `WORK_PER_PIXEL`. The
    /// scratch is the larger of two stages, plus two bookkeeping allowances
    /// (the airlight's histogram is inside one): the widest guided pass, with
    /// the planes kept from the passes before it, and the result, with every
    /// kept plane. A pass's transient and the result are never held together.
    pub(crate) fn plan(&self, dimensions: (u32, u32), cap: u64) -> Result<(u64, u64), String> {
        let n = pixel_count(dimensions.0, dimensions.1)? as u64;
        let mut work = n.saturating_mul(WORK_PER_PIXEL);
        let (mut widest, mut kept) = (0_u64, 0_u64);
        for radius in self.passes(dimensions).into_iter().flatten() {
            let (scratch, pass) = base_plan(dimensions, radius, u64::MAX)?;
            work = work.saturating_add(pass);
            widest = widest.max(scratch);
            kept += 1;
        }
        if work > cap {
            return Err("presence exceeds the bounded pixel-work limit".into());
        }
        let plane = n.saturating_mul(KEPT_BYTES_PER_PIXEL);
        let guided = widest.saturating_add(kept.saturating_sub(1).saturating_mul(plane));
        let result = n
            .saturating_mul(PLANE_BYTES_PER_PIXEL)
            .saturating_add(kept.saturating_mul(plane));
        Ok((
            guided.max(result).saturating_add(2 * BOOKKEEPING_BYTES),
            work,
        ))
    }

    /// The final straight samples (RGB and alpha in 0…1 at `Unit`): Dehaze, then Texture
    /// and Clarity of the dehazed picture. Each guided pass has an equal share
    /// of the progress and the final sum the last one. The 8- and 16-bit
    /// form: [`Self::plane_in`] at `SampleRange::Unit`.
    pub(crate) fn plane(
        &self,
        read: impl Fn(usize) -> [f32; 4],
        dimensions: (u32, u32),
        cap: u64,
        job: JobContext<'_>,
    ) -> Result<Vec<[f32; 4]>, String> {
        self.plane_in(read, dimensions, cap, &SampleRange::Unit, job)
    }

    /// [`Self::plane`] in `range`. At `Extended` the bases are unclamped and so is the sum of the
    /// luminance delta, and Dehaze is `blood/sampling_dehaze.blood`'s rule D.
    /// `Presence.finish` in `blood/sampling_presence.blood` states what each control
    /// reads of a float layer's display-encoded copy.
    pub(crate) fn plane_in(
        &self,
        read: impl Fn(usize) -> [f32; 4],
        dimensions: (u32, u32),
        cap: u64,
        range: &SampleRange,
        job: JobContext<'_>,
    ) -> Result<Vec<[f32; 4]>, String> {
        self.plan(dimensions, cap)?;
        let read: &dyn Pixels = &Read(read);
        let n = pixel_count(dimensions.0, dimensions.1)?;
        let [haze, fine, mid, coarse] = self.passes(dimensions);
        let stages = [haze, fine, mid, coarse].iter().flatten().count() + 1;
        let mut stage = 0_usize;
        let mut share = || {
            let range = job.range(
                stage as f64 / stages as f64,
                (stage + 1) as f64 / stages as f64,
            );
            stage += 1;
            range
        };
        let amount = self.dehaze;
        // No visible pixel has no airlight, and nothing to dehaze either.
        let light = if amount != 0.0 {
            airlight(read, n, job.checkpoints_only())?
        } else {
            None
        };
        let veiled = match (light, haze) {
            (Some(light), Some(radius)) => veil(read, dimensions, light, radius, cap, share())?,
            (None, Some(_)) => {
                share();
                Vec::new()
            }
            _ => Vec::new(),
        };
        let haze = Haze {
            light: light.as_ref().map_or(&[], |light| light),
            veiled: &veiled,
            amount,
        };
        let mut base = |radius: Option<u32>| match radius {
            Some(radius) => {
                let part = share();
                let level = BASE_EPSILON_LEVEL;
                base_of(read, dimensions, radius, level, cap, range, &haze, part)
            }
            None => Ok(Vec::new()),
        };
        let fine = base(fine)?;
        let mid = base(mid)?;
        let coarse = base(coarse)?;
        let job = share();
        let mut out = zeros(n, [0.0; 4])?;
        let host = Hosted::new(read);
        let answer = blood::presence_finish(
            &[*self],
            dimensions.0 as usize,
            dimensions.1 as usize,
            &range.record(),
            haze.light,
            haze.veiled,
            &fine,
            &mid,
            &coarse,
            &mut out,
            host.context(),
            blood::host(&job),
        );
        host.settle(answer)?;
        Ok(out)
    }
}
