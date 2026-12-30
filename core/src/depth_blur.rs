//! Filters ▸ Neural Filters ▸ Depth Blur: a disc blur whose radius
//! follows a depth map, plus Haze, Warmth, Brightness,
//! Saturation and Grain, as the twenty-first op of the filter routes
//! (`ops_spatial::filter_op` at 8 bits, `SelectedFilter::DepthBlur` at 16,
//! `float_filter_route::Route::DepthBlur` at 32; no new export). Free functions
//! and two value types over plain samples; it adds no pixel math of its own
//! beyond the depth composite: the blur is Lens Blur's disc
//! (`sampling_disc::disc_plane`), the edge-aware upsample Select and Mask's
//! guided filter (`edge_refine::refine`), the reduction the master box mean
//! (`thumbnail_reduce::box_reduced`), the grade the Develop Filter
//! (`sampling_develop_filter::DevelopFilter`) and the grain Add Grain's plane and
//! combine (`ops_spatial::SpatialKernel::AddGrain`).
//!
//! THE DEPTH INPUT. The host runs the depth model (Depth Anything V2 Small)
//! and sends its map in the params as `depth`: `samples`, the base64 of
//! `width × height` little-endian binary32 values, larger = nearer as the model
//! emits them, over `frame` (`[x, y, w, h]` in the target plane's pixels: the
//! selection's float, else the layer on the canvas), with an optional
//! `subject` mask, the base64 of `width × height` bytes (255 = subject). The
//! host encodes both once per capture, so a preview request re-sends the same
//! strings. The samples are normalized by their min and max to the nearness
//! `n` in 0…1; the depth is `D = 1 − n` (0 nearest).
//!
//! THE FIELD. `n` is resampled bilinearly (`sampling_radial::sample_exact`,
//! the master bilinear read) to a field over the frame at the frame's size
//! divided by the whole number `k = ⌈√(frame pixels / FIELD_MAX_PIXELS)⌉`, then
//! guided by the picture with `edge_refine::refine` (every pixel INCLUDE,
//! Smart Radius off, radius `clamp(⌈field long side / depth long side⌉, 4,
//! 64)`: one depth sample's footprint, so the filter's window always spans at
//! least the blockiness the model's resolution leaves). The guide is the frame
//! itself at `k = 1`, else the frame reduced by `k` once per RGB channel
//! through the master box mean; its byte output is guide precision only. At 32
//! bits the guide is the display-encoded value clamped to 0…1, the value the
//! picture shows. Each pixel then reads the field bilinearly. The subject mask
//! takes the same path.
//!
//! THE RADIUS. With the focus `f` (the subject-weighted median of `D` for
//! Focus Subject, `D` at the focal point, else Focal Distance / 100) and `h =`
//! Focal Range / 100, a pixel's radius is `ρ = R · (strength / 100) ·
//! clamp((t − h) / (1 − h), 0, 1) · (1 − subject)`, `R` =
//! [`DepthBlur::max_radius`], where `t = min(1, |D − f| / max(side,
//! MIN_SIDE_SPAN))` is the distance from the focus as a share of the depth on
//! its side (`side = 1 − f` behind the focus, `D ≥ f`, else `f`). So the band
//! keeps a share of each side sharp, and the nearest and farthest depth blur at
//! full strength wherever the focus sits: a subject at mid-depth still throws
//! the far background fully out of focus. Outside the frame `ρ = 0` and there
//! is no haze.
//!
//! THE ORDER. Blur (the disc mean, Box Blur's straight combine; a pixel at
//! `ρ = 0` keeps its source sample exactly). With a subject mask the disc
//! weighs each source pixel `1 − subject` (`DiscWeight::Held`), so the held
//! subject does not darken or tint the blur around it, and after the combine a
//! pixel with `ρ > 0` and subject `s > 0` is mixed back toward its own sample
//! by `s` (`style_composite::mix_premultiplied_in`, premultiplied, unclamped at
//! 32 bits): the held mean of a soft-edge pixel is mostly background, which
//! alone would wash the subject's outline out. Then Haze (RGB lerped toward 1.0
//! by `haze / 100 · HAZE_MAX · D`), then the grade (`DevelopFilter { temperature:
//! warmth, exposure: brightness / 50, saturation: 2 · saturation }`), then the
//! grain (Add Grain at `amount: grain`, its parse-default size 1 and roughness
//! 50, seed [`DEPTH_GRAIN_SEED`]). At 8 and 16 bits every stage runs on the
//! stored samples, the grade through `DevelopFilter::plane_in` at `Unit`. At 32
//! bits blur, haze, warmth and brightness (`DevelopFilter::linear_front`) run on
//! the stored linear values; saturation (`DevelopFilter::finish_op` through the
//! Scaled display form) and the grain delta run on the display-encoded value,
//! decoded back. Output Depth Map Only writes the grey `n` with the source
//! alpha inside the frame (at 32 bits the linear value whose display encoding
//! is `n`) and leaves the rest alone.
//!
//! The normalization, the focus, the field, the radius and each stage's pixels are Blood's
//! (`blood/depth_blur.blood`). The request, the plan and the order of the stages are here; so is the document's
//! display encoding, which a stage asks for a row at a time.
use crate::adjust_lut::base64_decode;
use crate::blood;
use crate::blood_host::{Hosted, Pixels, Read, Recolour};
use crate::display_encoding::DisplayEncoding;
use crate::filter_kernels::{zeros, SampleRange};
use crate::job_control::JobContext;
use crate::ops_spatial::SpatialKernel;
use crate::precision_image::{pixel_count, reserved_vec, BOOKKEEPING_BYTES};
use crate::sampling_develop_filter::DevelopFilter;
use crate::sampling_disc::{self, disc_plan};
use serde_json::{Map, Value};

/// The byte cap of a `depth_blur` request's JSON text (the `params_json` of
/// `dr_image_filter_op`). The model's map is at most [`MAX_DEPTH_PIXELS`]
/// samples; Depth Anything V2 Small's own is 518 × 392 (203,056), which as
/// base64 float32 is about 1.1 MB and about 1.4 MB with its subject mask. The
/// largest map, 2^20 samples, is about 5.6 MB and 7 MB with its mask, so
/// 8 MiB holds any map the request admits.
pub(crate) const MAX_REQUEST_BYTES: usize = 8 << 20;
/// The most depth samples a request may carry (a 1024 × 1024 map).
pub(crate) const MAX_DEPTH_PIXELS: u64 = 1 << 20;
/// The grain's fixed seed, so a replayed step draws the same grain.
const DEPTH_GRAIN_SEED: u64 = 0x5EED_DE97;
/// The depth stage's term per field pixel, beside `edge_refine::BYTES_PER_PIXEL`:
/// the guided nearness and subject (f32 each), the unguided plane each is
/// refined from beside its result and the all-INCLUDE area plane are 17 bytes;
/// the rest is the margin the measured record below set, since the plan must
/// cover the whole call and this is the term a miss raises.
///
/// Record (`scripts/depth-blur-admission/measure.py`: the Release app
/// at `DR_WORKING_LIMIT_BYTES` 8 GiB, `depth_blur` blur_strength 100 on a
/// one-layer 6000×4000 document of two-colour Clouds, a 2000×1333 field;
/// `MallocLargeCache=0`, E = `ri_interval_max_phys_footprint` − pre around
/// the one call, a fresh process per case, runs beside a baseline twin at E ≤
/// 49,152). At 17 the 8-bit plan (`filter_op_scratch_bytes`, 852,661,244) was
/// below ⌈1.25 × E⌉ for E 833,749,664 / 833,847,944 / 833,536,648 (the call's
/// peak is the kernel with the commit and first projection after it, about
/// 450 MB of kernel by its own arithmetic), so the term was raised to the
/// smallest value that covers it: 74 gives `filter_op_scratch_bytes`
/// 1,042,792,315 ≥ 1,042,309,930. 16-bit E 606,077,384 / 606,224,840 against
/// `selected_edit_plan` 1,076,331,004 at 74; 32-bit E 798,130,776 /
/// 798,147,160 against `float_filter_plan` 1,103,840,891 at 74.
const FIELD_BYTES_PER_PIXEL: u64 = 74;

/// The request's keys, in the sheet's order.
const KEYS: [&str; 12] = [
    "focus_subject",
    "focal_point",
    "focal_distance",
    "focal_range",
    "blur_strength",
    "haze",
    "warmth",
    "brightness",
    "saturation",
    "grain",
    "depth_map_only",
    "depth",
];

/// The model's depth over the frame, normalized at parse.
pub(crate) struct DepthPlane {
    width: u32,
    height: u32,
    /// `n` in 0…1, larger = nearer.
    nearness: Vec<f32>,
    /// The subject mask (255 = subject), when the host sent one.
    subject: Option<Vec<u8>>,
    /// `[x, y, w, h]` in the target plane's pixels.
    frame: [u32; 4],
}

/// One parsed Depth Blur request (module doc).
pub(crate) struct DepthBlur {
    focal_distance: f64,
    focal_range: f64,
    blur_strength: f64,
    haze: f64,
    warmth: f64,
    brightness: f64,
    saturation: f64,
    grain: f64,
    focus_subject: bool,
    focal_point: Option<[f64; 2]>,
    depth_only: bool,
    depth: DepthPlane,
}

/// The guided depth field over the frame (module doc, THE FIELD).
struct Field {
    width: usize,
    height: usize,
    nearness: Vec<f32>,
    /// Empty for none.
    subject: Vec<f32>,
}

/// How a request meets a plane, as Blood reads it: the plane's size, the frame in it, the field's size,
/// and what the radius is made of (the focus, two percentages, and `R`).
#[repr(C)]
pub(crate) struct Scene {
    pub plane: [usize; 2],
    pub frame: [usize; 4],
    pub field: [usize; 2],
    pub focus: f64,
    pub focal_range: f64,
    pub blur_strength: f64,
    pub reach: u32,
}

/// The area plane's category for a pixel that is always refined (`edge_refine`).
const AREA_INCLUDE: u8 = 255;

/// The two hosts a stage reads through: the plane's pixels, and its display encoding, 0 for none.
type Hosts = [u64; 2];

fn whole(value: &Value, name: &str) -> Result<u32, String> {
    value
        .as_u64()
        .and_then(|v| u32::try_from(v).ok())
        .ok_or_else(|| format!("{name} must be a non-negative integer"))
}

impl DepthPlane {
    fn parse(value: &Value) -> Result<Self, String> {
        let object = value
            .as_object()
            .ok_or("depth must be an object with width, height, samples and frame")?;
        if let Some(key) = object
            .keys()
            .find(|k| !["width", "height", "samples", "frame", "subject"].contains(&k.as_str()))
        {
            return Err(format!("unexpected depth parameter {key}"));
        }
        let field = |name: &str| {
            object
                .get(name)
                .ok_or_else(|| format!("depth needs {name}"))
        };
        let width = whole(field("width")?, "depth width")?;
        let height = whole(field("height")?, "depth height")?;
        let count = u64::from(width) * u64::from(height);
        if count == 0 {
            return Err("depth width and height must be positive".into());
        }
        if count > MAX_DEPTH_PIXELS {
            return Err(format!(
                "depth map exceeds {MAX_DEPTH_PIXELS} samples ({width}×{height})"
            ));
        }
        let count = count as usize;
        let bytes = field("samples")?
            .as_str()
            .and_then(base64_decode)
            .filter(|b| b.len() == count * 4)
            .ok_or_else(|| {
                format!("depth samples must be base64 of {count} little-endian float32 values")
            })?;
        let mut raw: Vec<f32> = reserved_vec(count)?;
        for b in bytes.as_chunks::<4>().0 {
            raw.push(f32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        }
        drop(bytes);
        match blood::depth_normalize(&mut raw) {
            3 => return Err("depth map samples must be finite".into()),
            4 => return Err("depth map has no range".into()),
            _ => {}
        }
        let frame = field("frame")?
            .as_array()
            .filter(|a| a.len() == 4)
            .ok_or("depth frame must be [x, y, width, height]")?;
        let frame = [
            whole(&frame[0], "depth frame x")?,
            whole(&frame[1], "depth frame y")?,
            whole(&frame[2], "depth frame width")?,
            whole(&frame[3], "depth frame height")?,
        ];
        if frame[2] == 0 || frame[3] == 0 {
            return Err("depth frame width and height must be positive".into());
        }
        let subject = match object.get("subject") {
            None => None,
            Some(v) => Some(
                v.as_str()
                    .and_then(base64_decode)
                    .filter(|b| b.len() == count)
                    .ok_or_else(|| format!("depth subject must be base64 of {count} bytes"))?,
            ),
        };
        Ok(Self {
            width,
            height,
            nearness: raw,
            subject,
            frame,
        })
    }

    /// The bilinear `(nearness, subject)` at depth-pixel position `(u, v)`
    /// (centres at half-integers).
    fn at(&self, (u, v): (f64, f64)) -> (f64, f64) {
        let mut out = [0.0; 2];
        blood::depth_at(
            &self.nearness,
            self.subject.as_deref().unwrap_or_default(),
            self.width as usize,
            self.height as usize,
            u,
            v,
            &mut out,
        );
        (out[0], out[1])
    }
}

impl DepthBlur {
    /// The request (module doc). Strict keys and ranges; `Err` names what it
    /// refuses: a missing or malformed `depth`, a flat or non-finite map, a
    /// Focus Subject with no subject mask, a focal point outside the depth
    /// frame. Whether the frame lies inside the plane is checked where the
    /// plane is known, by [`Self::plan`] and [`Self::plane_in`], which every
    /// route calls before allocating.
    pub(crate) fn parse(p: &Map<String, Value>) -> Result<Self, String> {
        if let Some(key) = p.keys().find(|k| !KEYS.contains(&k.as_str())) {
            return Err(format!("unexpected depth_blur parameter {key}"));
        }
        let number = |name: &str, default: f64, lo: f64, hi: f64| -> Result<f64, String> {
            let n = p.get(name).map_or(Ok(default), |v| {
                v.as_f64().ok_or_else(|| format!("{name} must be numeric"))
            })?;
            if !n.is_finite() || !(lo..=hi).contains(&n) {
                return Err(format!("{name} must be finite in [{lo},{hi}]"));
            }
            Ok(n)
        };
        let flag = |name: &str| -> Result<bool, String> {
            p.get(name).map_or(Ok(false), |v| {
                v.as_bool()
                    .ok_or_else(|| format!("{name} must be true or false"))
            })
        };
        let focal_point = match p.get("focal_point") {
            None => None,
            Some(v) => {
                let pair = v
                    .as_array()
                    .filter(|a| a.len() == 2)
                    .ok_or("focal_point must be [x, y]")?;
                let x = pair[0].as_f64().filter(|v| v.is_finite());
                let y = pair[1].as_f64().filter(|v| v.is_finite());
                match (x, y) {
                    (Some(x), Some(y)) => Some([x, y]),
                    _ => return Err("focal_point must be two finite numbers".into()),
                }
            }
        };
        let depth = DepthPlane::parse(p.get("depth").ok_or("depth blur needs a depth map")?)?;
        let request = Self {
            focal_distance: number("focal_distance", 0., 0., 100.)?,
            focal_range: number("focal_range", 20., 0., 100.)?,
            blur_strength: number("blur_strength", 50., 0., 100.)?,
            haze: number("haze", 0., 0., 100.)?,
            warmth: number("warmth", 0., -50., 50.)?,
            brightness: number("brightness", 0., -50., 50.)?,
            saturation: number("saturation", 0., -50., 50.)?,
            grain: number("grain", 0., 0., 100.)?,
            focus_subject: flag("focus_subject")?,
            focal_point,
            depth_only: flag("depth_map_only")?,
            depth,
        };
        if request.focus_subject && request.depth.subject.is_none() {
            return Err("focus subject needs the depth input's subject mask".into());
        }
        if let Some([x, y]) = request.focal_point {
            let [fx, fy, fw, fh] = request.depth.frame.map(f64::from);
            if !(fx..=fx + fw).contains(&x) || !(fy..=fy + fh).contains(&y) {
                return Err("depth blur focal point lies outside the depth frame".into());
            }
        }
        Ok(request)
    }

    /// Whether the blur stage runs.
    fn blurs(&self) -> bool {
        !self.depth_only && self.blur_strength > 0.0 && self.focal_range < 100.0
    }

    /// The grade (module doc, THE ORDER), all zero when off.
    fn grade(&self) -> DevelopFilter {
        DevelopFilter {
            temperature: self.warmth,
            tint: 0.0,
            exposure: self.brightness / 50.0,
            contrast: 0.0,
            highlights: 0.0,
            shadows: 0.0,
            whites: 0.0,
            blacks: 0.0,
            texture: 0.0,
            clarity: 0.0,
            dehaze: 0.0,
            vibrance: 0.0,
            saturation: 2.0 * self.saturation,
        }
    }

    /// Add Grain at the request's amount, its parse defaults otherwise.
    fn grain_kernel(&self) -> SpatialKernel {
        SpatialKernel::AddGrain {
            amount: self.grain,
            size: 1.0,
            roughness: 50.0,
            seed: DEPTH_GRAIN_SEED,
        }
    }

    /// Changes nothing: no blur (strength 0 or range 100), no haze, grade or
    /// grain, and not the depth map. Every route answers it with `None`.
    pub(crate) fn identity(&self) -> bool {
        (self.blur_strength == 0.0 || self.focal_range == 100.0)
            && self.haze == 0.0
            && self.warmth == 0.0
            && self.brightness == 0.0
            && self.saturation == 0.0
            && self.grain == 0.0
            && !self.depth_only
    }

    /// `R`: the plane's longer side over 40, within the disc
    /// kernel's 1…100.
    pub(crate) fn max_radius(dimensions: (u32, u32)) -> u32 {
        let mut out = 0;
        blood::depth_max_radius(dimensions.0, dimensions.1, &mut out);
        out
    }

    /// The focus `f` (module doc, THE RADIUS), at depth resolution.
    pub(crate) fn focus(&self) -> Result<f64, String> {
        let depth = &self.depth;
        if self.focus_subject {
            let subject = depth
                .subject
                .as_ref()
                .ok_or("focus subject needs the depth input's subject mask")?;
            let mut weighted = zeros(subject.len(), [0.0; 2])?;
            let (mut median, mut found) = (0.0, false);
            blood::depth_subject_median(
                &depth.nearness,
                subject,
                &mut weighted,
                &mut median,
                &mut found,
            );
            return found
                .then_some(median)
                .ok_or_else(|| "focus subject found no subject in the depth input".into());
        }
        if let Some([x, y]) = self.focal_point {
            let [fx, fy, fw, fh] = depth.frame.map(f64::from);
            let u = (x - fx) / fw * f64::from(depth.width);
            let v = (y - fy) / fh * f64::from(depth.height);
            return Ok(1.0 - depth.at((u, v)).0);
        }
        Ok(self.focal_distance / 100.0)
    }

    /// The frame, refused when it does not lie inside the plane.
    fn frame_in(&self, dimensions: (u32, u32)) -> Result<[usize; 4], String> {
        let [x, y, w, h] = self.depth.frame;
        if u64::from(x) + u64::from(w) > u64::from(dimensions.0)
            || u64::from(y) + u64::from(h) > u64::from(dimensions.1)
        {
            return Err("depth blur frame lies outside the image".into());
        }
        Ok([x as usize, y as usize, w as usize, h as usize])
    }

    /// The field's reduction `k` and size for a frame of `fw × fh`.
    pub(crate) fn field_size(fw: usize, fh: usize) -> (usize, usize, usize) {
        let (mut k, mut w, mut h) = (0, 0, 0);
        blood::depth_field_size(fw, fh, &mut k, &mut w, &mut h);
        (k, w, h)
    }

    /// `(scratch, work)` of a run on a plane of `dimensions`, refused before
    /// anything is allocated (the frame outside the plane, a plane past the
    /// pixel limit). There is no work ceiling: like Liquify the request bounds
    /// its own work (the disc's radius is at most 100), and the host runs it
    /// under a job control. The scratch is the output plane (the disc plan,
    /// which holds it, or n×16 without a blur), the held fields and the guided
    /// filter's stage at field size, the frame-sized guide channel of a
    /// reduced field, the grade's and the grain's own plans, and two
    /// bookkeeping allowances, summed: the stages follow one another, so the
    /// sum bounds every one of them.
    pub(crate) fn plan(&self, dimensions: (u32, u32)) -> Result<(u64, u64), String> {
        let n = pixel_count(dimensions.0, dimensions.1)? as u64;
        let [_, _, fw, fh] = self.frame_in(dimensions)?;
        let overflow = || "depth blur plan overflow".to_string();
        let (mut scratch, mut work) = if self.blurs() {
            disc_plan(dimensions, Self::max_radius(dimensions), u64::MAX)?
        } else {
            (n.checked_mul(16).ok_or_else(overflow)?, n)
        };
        let (k, w, h) = Self::field_size(fw, fh);
        let field = (w as u64) * (h as u64);
        let per_field = FIELD_BYTES_PER_PIXEL + crate::edge_refine::BYTES_PER_PIXEL;
        scratch = field
            .checked_mul(per_field)
            .and_then(|f| scratch.checked_add(f))
            .ok_or_else(overflow)?;
        if k > 1 {
            scratch = scratch
                .checked_add((fw as u64) * (fh as u64))
                .ok_or_else(overflow)?;
        }
        work = work.saturating_add(field.saturating_mul(64));
        if !self.depth_only {
            let grade = self.grade();
            if !grade.identity() {
                let (s, w) = grade.plan(dimensions, u64::MAX)?;
                scratch = scratch.checked_add(s).ok_or_else(overflow)?;
                work = work.saturating_add(w);
            }
            if self.grain > 0.0 {
                let (s, w) = self.grain_kernel().plan(dimensions, u64::MAX)?;
                scratch = scratch.checked_add(s).ok_or_else(overflow)?;
                work = work.saturating_add(w);
            }
        }
        let scratch = scratch
            .checked_add(2 * BOOKKEEPING_BYTES)
            .ok_or_else(overflow)?;
        Ok((scratch, work))
    }

    /// The guided field over `frame` (module doc, THE FIELD); `hosts` give the plane's pixels and their
    /// display codes.
    fn field(
        &self,
        hosts: &Hosts,
        plane_width: usize,
        frame: [usize; 4],
        job: JobContext<'_>,
    ) -> Result<Field, String> {
        let [_, _, fw, fh] = frame;
        let (k, w, h) = Self::field_size(fw, fh);
        let m = w * h;
        // The guide over the field: the frame itself, or each channel reduced
        // by `k` through the master box mean.
        let mut reduced: Vec<u8> = Vec::new();
        if k > 1 {
            reduced = zeros(3 * m, 0)?;
            let mut channel: Vec<u8> = zeros(fw * fh, 0)?;
            for (c, small) in reduced.chunks_exact_mut(m).enumerate() {
                blood::finished(blood::depth_reduced_guide(
                    plane_width,
                    &frame,
                    c,
                    k as u32,
                    &mut channel,
                    small,
                    hosts,
                    blood::host(&job),
                ))?;
            }
        }
        let area = zeros(m, AREA_INCLUDE)?;
        let subject = self.depth.subject.as_deref().unwrap_or_default();
        let sizes = [self.depth.width as usize, self.depth.height as usize, w, h];
        let guided = |of_subject: bool, job: JobContext<'_>| -> Result<Vec<f32>, String> {
            let mut coarse = zeros(m, 0.0)?;
            blood::finished(blood::depth_resampled(
                &self.depth.nearness,
                subject,
                &sizes,
                of_subject,
                &mut coarse,
                blood::host(&job),
            ))?;
            let mut out = coarse.clone();
            blood::finished(blood::depth_refined(
                plane_width,
                &frame,
                &sizes,
                &reduced,
                &area,
                &coarse,
                &mut out,
                hosts,
                blood::host(&job),
            ))?;
            Ok(out)
        };
        let nearness = guided(false, job.range(0.0, 0.5))?;
        let subject = match self.depth.subject {
            Some(_) => guided(true, job.range(0.5, 1.0))?,
            None => Vec::new(),
        };
        Ok(Field {
            width: w,
            height: h,
            nearness,
            subject,
        })
    }

    /// The final straight samples of a plane of `dimensions` read through
    /// `read` (stored samples: 0…1 at `Unit`, linear light at `Extended`),
    /// in the module doc's order. `encoding` is the 32-bit document's display
    /// encoding, which every `Extended` run needs (the guide, and Saturation,
    /// Grain and Output Depth Map Only); `Unit` ignores it. The caller has
    /// answered an identity request.
    pub(crate) fn plane_in(
        &self,
        read: impl Fn(usize) -> [f32; 4],
        dimensions: (u32, u32),
        range: &SampleRange,
        encoding: Option<&DisplayEncoding<'_>>,
        job: JobContext<'_>,
    ) -> Result<Vec<[f32; 4]>, String> {
        self.plan(dimensions)?;
        let frame = self.frame_in(dimensions)?;
        let extended = matches!(range, SampleRange::Extended { .. });
        let encoding = match (extended, encoding) {
            (true, None) => return Err("depth blur at 32 bits needs the display encoding".into()),
            (true, Some(e)) => Some(e),
            (false, _) => None,
        };
        let focus = self.focus()?;
        let read = Read(read);
        let pixels = Hosted::<dyn Pixels>::new(&read);
        let encode = |rgba: &mut [[f32; 4]]| {
            if let Some(e) = encoding {
                for p in rgba {
                    *p = e.encode(*p);
                }
            }
        };
        let decode = |rgba: &mut [[f32; 4]]| {
            if let Some(e) = encoding {
                for p in rgba {
                    *p = e.decode(*p);
                }
            }
        };
        let encode = Hosted::<Recolour>::new(&encode);
        let decode = Hosted::<Recolour>::new(&decode);
        let host = |coder: &Hosted<'_, Recolour<'_>>| {
            if extended {
                coder.context()
            } else {
                0
            }
        };
        let hosts = [pixels.context(), host(&encode), host(&decode)];
        let made = self.spread(&hosts, dimensions, frame, focus, range, job);
        // One of the three may hold what stopped a stage; the others answer a plain cancel.
        if let Some(why) = encode.failed().or(decode.failed()).or(pixels.failed()) {
            return Err(why);
        }
        let (scene, field, mut out) = made?;
        if self.depth_only {
            return Ok(out);
        }
        let grade = self.grade();
        let front = if extended {
            Some(grade.linear_front()?)
        } else {
            None
        };
        let back = if extended { grade.finish_op()? } else { None };
        let finish = |rgba: &mut [[f32; 4]]| {
            if let (Some(op), Some(e)) = (&back, encoding) {
                for p in rgba {
                    let [r, g, b] = e.scaled([p[0], p[1], p[2]], |c| op.apply(c));
                    *p = [r, g, b, p[3]];
                }
            }
        };
        let finish = Hosted::<Recolour>::new(&finish);
        let answer = blood::depth_toned(
            &[scene],
            &field.nearness,
            self.haze,
            front.as_ref().map_or(&[], |front| front.stages()),
            &mut out,
            if back.is_some() { finish.context() } else { 0 },
            blood::host(&job),
        );
        finish.settle(answer)?;
        drop(field);
        if !extended && !grade.identity() {
            let toned =
                grade.plane_in(|i| out[i], dimensions, u64::MAX, range, job.range(0.8, 0.9))?;
            out = toned;
        }
        if self.grain > 0.0 {
            let kernel = self.grain_kernel();
            let grain =
                kernel.plane_in(|i| out[i], dimensions, u64::MAX, range, job.range(0.9, 1.0))?;
            match encoding {
                // The document's encoding is applied a row at a time.
                Some(e) => {
                    let w = dimensions.0 as usize;
                    let mut codes = zeros(w, [0.0; 4])?;
                    for (row, grain) in out.chunks_exact_mut(w).zip(grain.chunks_exact(w)) {
                        for (code, p) in codes.iter_mut().zip(&*row) {
                            *code = e.encode(*p);
                        }
                        let mut grained = codes.clone();
                        kernel.combine_run(&mut grained, grain, range);
                        for ((p, code), result) in row.iter_mut().zip(&codes).zip(grained) {
                            *p = e.decode_changed(*p, *code, result);
                        }
                    }
                }
                None => kernel.combine_run(&mut out, &grain, range),
            }
        }
        Ok(out)
    }

    /// The plane through the blur, or Output Depth Map Only's, with what the later stages read: `hosts` are
    /// the plane's pixels, its display encoding and its decoding.
    fn spread(
        &self,
        &[pixels, encode, decode]: &[u64; 3],
        dimensions: (u32, u32),
        frame: [usize; 4],
        focus: f64,
        range: &SampleRange,
        job: JobContext<'_>,
    ) -> Result<(Scene, Field, Vec<[f32; 4]>), String> {
        let (w, h) = (dimensions.0 as usize, dimensions.1 as usize);
        let field = self.field(&[pixels, encode], w, frame, job.range(0.0, 0.3))?;
        let scene = [Scene {
            plane: [w, h],
            frame,
            field: [field.width, field.height],
            focus,
            focal_range: self.focal_range,
            blur_strength: self.blur_strength,
            reach: Self::max_radius(dimensions),
        }];
        let (nearness, subject) = (&field.nearness, &field.subject);
        let part = job.range(0.3, 0.8);
        let job = blood::host(&part);
        let mut out = if self.blurs() {
            // Freed before the combine, as the disc's own caller frees them.
            let (spans, ring) = sampling_disc::working(w, scene[0].reach);
            let mut spans = zeros(spans, 0)?;
            let mut ring = zeros(ring, [0.0; 5])?;
            let mut out = zeros(w * h, [0.0; 4])?;
            blood::finished(blood::depth_disc(
                &scene,
                nearness,
                subject,
                range.alpha_floor(),
                &mut spans,
                &mut ring,
                &mut out,
                pixels,
                job,
            ))?;
            out
        } else {
            zeros(w * h, [0.0; 4])?
        };
        blood::finished(if self.depth_only {
            blood::depth_map(&scene, nearness, &mut out, &[pixels, decode], job)
        } else if self.blurs() {
            let range = range.record();
            blood::depth_blurred(&scene, nearness, subject, &range, &mut out, pixels, job)
        } else {
            blood::depth_own(w, &mut out, pixels, job)
        })?;
        let [scene] = scene;
        Ok((scene, field, out))
    }
}
