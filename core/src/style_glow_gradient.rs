//! KERNEL: the Outer and Inner Glow's Gradient fill and its Jitter:
//! where on the gradient each pixel of a glow sits, how the stops' opacity
//! becomes the glow's coverage, and how Jitter scatters the sampling.
//!
//! # The ramp
//!
//! The glow's plane `v` (0..255, after its blur and the contour/Range map and
//! noise pass) places each pixel on the gradient at `t = 1 − v / 255`
//! (`GLOW_RAMP_EDGE_FIRST`): the stop at location 0 sits where the glow is
//! strongest, the end stop where it fades out. The glow's coverage is then
//! the STOPS' opacity, not the plane's falloff (`GLOW_RAMP_ALPHA_GLOW`
//! false): `round(min(255 a(t), cap(v₀)))` (`GLOW_RAMP_ALPHA_MIN`), `a`
//! linear between the stops at the unsmoothed `t`
//! (`GLOW_RAMP_SMOOTH_OPACITY` false), with `cap(v₀) = min(255, round(k
//! v₀))` on the Outer Glow — `style_contour`'s Below cap `k`
//! ([`crate::style_contour::BELOW_CAP_OUTER_GLOW`]), the same bound its colour
//! plane and its noise are held to, read on the plane BEFORE the contour/Range
//! map ([`GLOW_CAP_BEFORE_CONTOUR`]) as the noise's is — and 255 wherever
//! `v > 0` on the Inner Glow. So the default Foreground to Transparent
//! glow draws the colour glow's falloff. The COLOUR is read at the smoothed
//! `t'`: between the bracketing stops `p_i < p_j` the fraction `f` becomes
//! `S(f) = (f + 3f² − 2f³) / 2` (`GLOW_RAMP_SMOOTH`), the curve Smoothness
//! 100 % (`Intr` 4096, which every glow gradient Photoshop reads or writes
//! carries) draws. `t'` is what the per-pixel field
//! (`style_gradient::BurstField`, shared with the Stroke's Shape Burst)
//! stores, so every renderer samples the colour through the ONE
//! `GradientSampler` and interpolates linearly from there.
//!
//! Why: `scripts/photoshop-probe/glow_gradient_take.py` fitted the law on
//! the RECORD rows noise take 2 and texture take 3 hold (Photoshop 26.10.0),
//! each against its black colour twin's plane. Every declared candidate
//! missed (EDGE-FIRST with the stops' opacity was the best, worst-row mean
//! 14.8 codes); the REFIT declared before take 4 (`a(t') cap(v)`, both read
//! at the smoothed `t'`, the cap on the mapped plane) met every fit row, and
//! take 4 (run rz-557-glowgrad-20261016T181746Z-c1baddc1) confirmed it at
//! size 20, on a red ramp and on an Inner Glow Center, and Jitter's SPREAD-1,
//! but MISSED its opacity row (100 → 50 %: max 7 codes) and both Range rows
//! (Range 25: max 25, mean 4.7). The law above was read off take 4's own
//! tables AFTER the take — the opacity is not smoothed, it MEETS the cap
//! rather than multiplying it, and the cap reads the unmapped plane — and
//! meets every row of all three takes (worst max 6, mean 1.0; Range 25 3 /
//! 0.26). It ships as a HYPOTHESIS a fresh take would confirm (noise take 2's
//! FIT precedent); the take's own winner is one constant flip away. The
//! Stroke's and the Gradient Overlay's Linear, Angle, Reflected and Radial fills, and
//! the Stroke's Shape Burst, read the Classic ramp
//! (`gradient_field::classic_color`), whose two-stop form is this `S`;
//! a glow keeps its own per-segment `S`, already in its field, so its
//! sampler (a field attached, style Linear) stays linear.
//!
//! # Jitter
//!
//! `t` is scattered BEFORE the smoothing: `t + j (2u − 1)`, clamped to
//! 0..1, `j` the Jitter in 0..1 and `u` uniform in [0, 1)
//! (`GLOW_JITTER_LAW`: SPREAD-1, the fit's and take 4's, against half that
//! spread and against resampling `t` outright with probability `j`). `u` is
//! drawn POSITIONALLY from the crate's one generator, `SplitMix64::at(
//! GLOW_JITTER_SEED, lx, ly, stream)`, at the pixel's LAYER coordinate and
//! the effect kind as the stream — `style_noise`'s field, with its own seed
//! — so the scatter moves with the layer, a sub-plane draws exactly the full
//! plane's values, and an Action replays it exactly (Photoshop's REPEAT
//! rows were identical across two takes). Take 4's MOVE row found
//! Photoshop's Jitter fixed to the CANVAS, as its Noise is; keeping it
//! layer-local is the recorded residual (a canvas field would make every
//! Move re-render the style).
//!
//! # The site
//!
//! The ramp reads `t` from the plane after the contour/Range map
//! ([`GLOW_RAMP_SITE_AFTER_CONTOUR`], take 4's SITE best fit) and runs
//! before the outer glow's knock-out or the inner glow's coverage multiply,
//! so neither reaches past the shape's own clip.
//!
//! The ramp and its scatter are Blood's (`blood/style_glow_gradient.blood`).

use std::sync::Arc;

use crate::blood;
use crate::job_control::JobContext;
use crate::style_gradient::{BurstField, GradientSampler, Stop};
use crate::style_model::{GlowFill, GradientFill};
use crate::style_render::PlaneColor;

/// The SITE: true reads `t` from the plane after the contour/Range map
/// (module doc), false from the blurred plane before it.
pub(crate) const GLOW_RAMP_SITE_AFTER_CONTOUR: bool = true;

/// Whether the Outer Glow's cap reads the plane before the contour/Range
/// map (the post-take hypothesis) rather than after it (module doc).
pub(crate) const GLOW_CAP_BEFORE_CONTOUR: bool = true;

/// The Outer Glow's Below cap (module doc): its `k`, and the plane it reads
/// (`None`: the ramped plane itself).
#[derive(Clone, Copy)]
pub(crate) struct GlowCap<'a> {
    pub k: f64,
    pub plane: Option<&'a [u8]>,
}

/// The glow's per-pixel `t` field and its coverage, in one pass over a plane
/// `w` pixels wide whose pixel `(x, y)` is layer pixel `(x + origin.0, y +
/// origin.1)` (module doc). Returns `round(65535 t')` per pixel, `t'` the
/// jittered and smoothed parameter the colour is read at (0 where the plane
/// is 0), and rewrites `plane` to the coverage (module doc, the ramp): the
/// stop opacity `a` against `cap`'s `min(255, round(k v₀))`, `v₀` the cap's
/// own plane (`None`: the plane itself), or 255 without a cap. `source` is
/// the plane `t` is read from when the site is BEFORE the contour (`None`:
/// the plane itself). `stream` is the effect kind (module doc, Jitter).
/// Polls `job` once per row.
#[allow(clippy::too_many_arguments)]
pub(crate) fn ramp_field_with_job(
    plane: &mut [u8],
    source: Option<&[u8]>,
    w: u32,
    origin: (i64, i64),
    fill: &GradientFill,
    jitter: f32,
    stream: u64,
    cap: Option<GlowCap<'_>>,
    job: JobContext<'_>,
) -> Result<Vec<u16>, String> {
    let mut field = vec![0; plane.len()];
    let ((x, y), host) = (origin, blood::host(&job));
    let k = cap.map_or(0.0, |cap| cap.k);
    let cap_plane = cap.and_then(|cap| cap.plane).unwrap_or(&[]);
    blood::finished(blood::glow_ramp_field(
        plane,
        source.unwrap_or(&[]),
        w,
        x,
        y,
        &Stop::authored(fill),
        jitter,
        stream,
        cap.is_some(),
        k,
        cap_plane,
        &mut field,
        host,
    ))?;
    Ok(field)
}

/// Whether a glow's `gradient` is part of what it stores: its Fill is
/// Gradient, or the stops are not the default (a Color glow that was once a
/// Gradient one keeps its stops for the sheet). The JSON writer, the colour
/// slot walk and `.rz` word 99 key on it.
pub(crate) fn glow_carries_stops(fill_type: GlowFill, gradient: &GradientFill) -> bool {
    fill_type == GlowFill::Gradient || gradient.stops != GradientFill::default().stops
}

/// A gradient glow's colour (module doc): the ONE `GradientSampler` over
/// `fill` reading `t` (from [`ramp_field_with_job`]) on a `w × h` plane whose
/// pixel (0, 0) is layer pixel `origin`. The box is unused: an attached
/// field wins whatever the style (`style_gradient`).
pub(crate) fn ramp_color(
    fill: &GradientFill,
    origin: (i64, i64),
    w: u32,
    h: u32,
    t: Vec<u16>,
) -> PlaneColor {
    let field = Arc::new(BurstField {
        origin,
        w,
        h,
        t: Arc::from(t),
    });
    PlaneColor::Gradient(GradientSampler::new(fill, 0.0, 0.0, 1.0, 1.0).with_burst(field))
}
