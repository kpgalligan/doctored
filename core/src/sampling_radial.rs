//! Radial Blur: Spin and Zoom, as the equal-weight
//! premultiplied mean of samples along each pixel's arc (Spin) or ray (Zoom)
//! about a centre placed in the FRAME — the selection's bounding box in plane
//! pixels, or the whole plane (`ops_spatial::Frame`). Pixels outside the frame
//! are not computed: the plane holds their premultiplied source, so with the
//! selection's zero coverage around them they are never written.
//!
//! With `c` the centre and `p` the pixel centre `(x + ½, y + ½)`, `r = |p − c|`:
//! - Spin samples at `c + R(θ_k)(p − c)`, `θ_k = Θ(t_k − ½)`, `Θ = amount ·
//!   SPIN_RADIANS_PER_AMOUNT`, over an arc of length `rΘ`.
//! - Zoom samples at `c + s_k(p − c)`, `s_k = 1 + Z(t_k − ½)`, `Z = amount ·
//!   ZOOM_SPAN_PER_AMOUNT`, over a ray of length `Zr`.
//!
//! The path is symmetric about the pixel, so the blur does not drift. The
//! sample count is `N = 1 + min(cap, ⌈length · density⌉)`: Good is bilinear at
//! one sample per pixel of path (cap 64), Best bilinear at two (cap 128), and
//! Draft nearest at a quarter (cap 16) with stratified jitter `t_k = (k +
//! u_k)/N`, `u_k` drawn positionally from `SplitMix64::at(RADIAL_DRAFT_SEED,
//! x, y, k)`. The jitter is Draft's visible grain, made deterministic, so a
//! replay is identical. Alpha is filtered, as in Box Blur, whose combine and
//! transparent floor this shares.
//!
//! Radial Blur, Clouds / Difference Clouds and Offset, three more `SpatialKernel`
//! arms on the same route (`SelectedFilter::Spatial` at 16 bits, `filter_op` at 8; no new export).
//! Radial Blur and Offset act within an `ops_spatial::Frame` — the selection's bounding box in
//! plane pixels, or the whole plane — derived at run time
//! and never recorded: `coverage_frame` over the u16 coverage at 16 bits (`selected_edit_unlocked`,
//! scalar `applying_unlocked` → `precision_scalar_filter::evaluate`'s `frame`, applied by
//! `SelectedFilter::with_frame`, which always replaces a parsed region; the 16-bit plans pass
//! `None`, a bound for any frame), the host's `region_x/y/width/height` at 8 bits (all four or
//! none; `plan` refuses one empty or outside the plane). Radial: the equal-weight premultiplied
//! mean along an arc (Spin, `SPIN_RADIANS_PER_AMOUNT`) or ray (Zoom, `ZOOM_SPAN_PER_AMOUNT`) about
//! a centre given as frame fractions; Good/Best bilinear at 1/2 samples per path pixel (caps
//! 64/128, steps tabled per N), Draft nearest at ¼ with `SplitMix64::at(RADIAL_DRAFT_SEED, x, y,
//! k)` stratified jitter; Box Blur's combine and alpha floor; pixels outside the frame hold their
//! premultiplied source; the plan bounds work per 64×64 tile at the farthest
//! tile-corner-to-frame-corner distance. Work constants (`RADIAL_*_WORK_PER_SAMPLE`,
//! `CLOUDS_WORK_PER_PIXEL`, `OFFSET_WORK_PER_PIXEL`) come from `tests/radial_clouds_offset.rs`'s
//! ignored probe ×1.15; the record is in `designs/phase-9f-selected-tone-status.md`.
//!
//! The blur, its work bound and the bilinear read are Blood's (`blood/sampling_radial.blood`).
use crate::blood;
use crate::blood_host::{Hosted, Pixels, Read};
use crate::filter_kernels::SampleRange;
use crate::job_control::JobContext;
use crate::ops_spatial::{frame_or_plane, Frame};
use crate::precision_image::{pixel_count, reserved_vec, BOOKKEEPING_BYTES};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum RadialMethod {
    Spin,
    Zoom,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum RadialQuality {
    Draft,
    Good,
    Best,
}

/// Work units per Draft sample (nearest read, one positional hash), and per
/// Good/Best sample (2×2 bilinear read). Frozen from the `#[ignore]`d
/// `radial_clouds_offset_calibration_probe` (`tests/radial_clouds_offset.rs`):
/// units per PLANNED sample on opaque noise at the Gaussian σ3.9 reference's
/// r16-unit rate, min of 3, the larger of the 8-bit `dr_image_filter_op` and
/// the whole 16-bit `selected_edit`, the largest over two runs, times 1.15.
/// Bilinear (run 1, 6000×4000, 1.1507e9 units/s): Spin Good a10 21.178 s /
/// 42.737 s (15.62 / 31.52), Zoom Good a10 18.789 s / 33.007 s (13.86 /
/// 24.35), Spin Best a10 40.063 s / 75.838 s (14.89 / 28.19); run 2 (refused
/// at 24 MP, so 2400×1600): Good 3.137 s / 5.620 s (14.49 / 25.96), Best
/// 6.006 s / 10.727 s (13.98 / 24.97) → 31.52 × 1.15 = 37. Nearest (6000×4000):
/// Spin Draft a10 run 1 6.076 s / 9.441 s (17.14 / 26.63), run 2 6.083 s /
/// 10.122 s (17.19 / 28.60); Zoom Draft a100 3.555 s / 8.202 s, 3.631 s /
/// 8.602 s (up to 24.31) → 28.60 × 1.15 = 33. The 16-bit tiled read sets both.
/// At 24 MP Good and Best at Amount 10 are refused (5.77e10 and 1.15e11 of
/// 2.4e10; Good fits about 10 MP, Best about 5 MP) and Draft is admitted even
/// at Amount 100 (1.35e10). The record is in
/// `designs/phase-9f-selected-tone-status.md`.
pub(crate) const RADIAL_NEAREST_WORK_PER_SAMPLE: u64 = 33;
pub(crate) const RADIAL_BILINEAR_WORK_PER_SAMPLE: u64 = 37;

/// A blur's numbers as Blood takes them: the amount, the method and the quality by their places, and
/// the frame.
fn ask(amount: u32, method: RadialMethod, quality: RadialQuality, f: Frame) -> [u32; 7] {
    let (method, quality) = (method as u32, quality as u32);
    [amount, method, quality, f.x, f.y, f.width, f.height]
}

/// `(scratch, work)` refused before any allocation. The work is a bound for
/// ANY centre inside the frame: per 64×64 tile, its pixels times the sample
/// count at the largest tile-corner-to-frame-corner distance (no pixel of the
/// tile is farther than that from any point of the frame), so the 16-bit plans
/// that pass no frame still bound the run.
pub(crate) fn radial_plan(
    dimensions: (u32, u32),
    amount: u32,
    method: RadialMethod,
    quality: RadialQuality,
    frame: Option<Frame>,
    cap: u64,
) -> Result<(u64, u64), String> {
    let n = pixel_count(dimensions.0, dimensions.1)? as u64;
    if !(1..=100).contains(&amount) {
        return Err("radial blur amount must be an integer in [1,100]".into());
    }
    let f = frame_or_plane(frame, dimensions)?;
    let per_sample = match quality {
        RadialQuality::Draft => RADIAL_NEAREST_WORK_PER_SAMPLE,
        _ => RADIAL_BILINEAR_WORK_PER_SAMPLE,
    };
    let mut work = 0;
    let ask = ask(amount, method, quality, f);
    blood::radial_work(&ask, per_sample, cap, &mut work);
    if work > cap {
        return Err("radial blur exceeds the bounded pixel-work limit".into());
    }
    Ok((n * 16 + 2 * BOOKKEEPING_BYTES, work))
}

/// The premultiplied sample at continuous position `(qx, qy)` (pixel centres
/// at half-integers), nearest or 2×2 bilinear with clamped plane edges, positions and weights in
/// binary64: what a 32-bit float layer samples with, and every other kernel that reads one sample
/// at a time (`blood/sampling_radial.blood` says why a float layer needs the width).
pub(crate) fn sample_exact(
    read: &impl Fn(usize) -> [f32; 4],
    (w, h): (usize, usize),
    (qx, qy): (f64, f64),
    interpolate: bool,
) -> [f64; 4] {
    let (mut at, mut weight) = ([0; 4], [0.0; 4]);
    blood::sample_corners(w, h, qx, qy, interpolate, &mut at, &mut weight);
    let mut out = [0.0; 4];
    if interpolate {
        blood::sample_mixed(&at.map(read), &weight, &mut out);
    } else {
        blood::sample_mixed(&[read(at[0])], &weight, &mut out);
    }
    out
}

/// The plane: inside the frame, the premultiplied mean along the path (below
/// `range.alpha_floor()` of alpha it is transparent black, `box_plane`'s
/// floor: half a 16-bit code at 8 and 16 bits, 2^-24 in a float layer);
/// outside it, the premultiplied source. `ops_spatial`'s Box Blur combine
/// turns either back to straight samples. A float layer (`Extended`) places
/// and weighs each sample in binary64; 8 and 16 bits keep f32.
#[allow(clippy::too_many_arguments)]
pub(crate) fn radial_plane(
    read: impl Fn(usize) -> [f32; 4],
    dimensions: (u32, u32),
    amount: u32,
    method: RadialMethod,
    quality: RadialQuality,
    center: (f64, f64),
    frame: Option<Frame>,
    range: &SampleRange,
    job: JobContext<'_>,
) -> Result<Vec<[f32; 4]>, String> {
    let f = frame_or_plane(frame, dimensions)?;
    let (w, h) = (dimensions.0 as usize, dimensions.1 as usize);
    let mut out = reserved_vec(w * h)?;
    out.resize(w * h, [0.0; 4]);
    let read = Read(read);
    let host = Hosted::<dyn Pixels>::new(&read);
    let answer = blood::radial_plane(
        w,
        h,
        &ask(amount, method, quality, f),
        &[center.0, center.1],
        &range.record(),
        &mut out,
        host.context(),
        blood::host(&job),
    );
    host.settle(answer)?;
    Ok(out)
}
