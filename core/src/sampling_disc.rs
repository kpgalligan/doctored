//! Lens Blur and Tilt-Shift: a weighted premultiplied mean over a
//! pixel-centred disc whose radius may vary per pixel, two `SpatialKernel` arms
//! on the one spatial route (`SelectedFilter::Spatial` at 16 bits, `filter_op`
//! at 8; no new export).
//!
//! The disc of integer radius `r` is `D_r = {(dx, dy) : dx² + dy² ≤ (r + ½)²}`
//! (so `D_0` is the pixel itself), read with clamped plane edges. It is summed
//! as ROW SPANS: row `dy` of the disc is the columns `−hw..=hw` with
//! `hw = ⌊√((r + ½)² − dy²)⌋`, and a span's sum is one subtraction of two
//! entries of that source row's prefix sums. The prefix sums live in a ring of
//! `2R + 1` rows (`R` the largest radius), each extended `R` columns past both
//! plane edges with the edge pixel, so a span never needs a clamp of its own.
//!
//! Each pixel `q` carries a weight `w(q)` ([`DiscWeight`]), and the mean is
//! `Σ w·P / Σ w` with `P` the premultiplied sample. `Even` is `w = 1`: a plain
//! disc mean, which is all Tilt-Shift uses. Lens Blur's specular highlights
//! (`Highlight`) are `w = 1 + (brightness/100) · LENS_HIGHLIGHT_GAIN ·
//! clamp((Y − t) / max(1 − t, 1/255), 0, 1)`, `t = threshold/255`, `Y` the luma
//! (`blend::LUMA_*`) of the PREMULTIPLIED colour: for an opaque pixel that is its
//! own luma, and a transparent pixel, whose stored colour is latent, weighs
//! exactly 1. Depth Blur's held subject (`Held`) is the caller's per-pixel
//! weight in 0…1, so a held pixel adds nothing to its neighbours' discs. A disc
//! (`r ≥ 1`) whose weights sum below `HELD_WEIGHT_FLOOR` (only `Held` can
//! weigh that little) gives the centre's own premultiplied sample, as `r = 0`
//! does, rather than dividing by nothing.
//!
//! A fractional radius `ρ` is `lerp(mean(D_⌊ρ⌋), mean(D_⌈ρ⌉), frac ρ)`, so a
//! radius field that varies smoothly (Tilt-Shift's transition) gives a result
//! that does. Alpha is filtered, as in Box Blur, whose combine and transparent
//! floor this shares. Neither filter takes a frame.
//!
//! The disc is Blood's (`blood/sampling_disc.blood`); the plan is here.
use crate::blood;
use crate::blood_host::{Hosted, Pixels, Read, Values};
use crate::filter_kernels::zeros;
use crate::job_control::JobContext;
use crate::precision_image::{pixel_count, BOOKKEEPING_BYTES};
use crate::sampling_radial::RADIAL_BILINEAR_WORK_PER_SAMPLE;

/// The disc kernel's per-pixel plan term: it holds the n×16 output plane; the
/// ring and the span table are charged separately (`ring_bytes`).
///
/// Record (`sampling_motion`'s `MOTION_BLUR_BYTES_PER_PIXEL` harness and
/// document, radius 100, where the kernel's plan is 436,034,396, below the
/// combine stage's 24n at 16 bits and 20n at 8, so the term does not bind):
/// - Lens Blur (brightness 50, threshold 200), 16-bit: E 583,778,712 /
///   583,451,032 / 583,664,024 against `selected_edit_plan` 822,291,456
///   (1.409×). 8-bit: E 871,563,888 / 871,187,008 / 871,432,816 against the
///   host's commit stage 1,020,000,000 + 96,003,794 retained (1.280×).
/// - Tilt-Shift, 16-bit: E 579,862,936 / 579,666,328 / 579,781,016 (1.418×).
///   8-bit: E 852,771,440 / 843,301,464 / 843,203,160 against 1,020,000,000 +
///   71,427,794 retained (1.280×; the focus band's tiles stay shared).
const DISC_BYTES_PER_PIXEL: u64 = 16;

/// How each source pixel weighs in the disc mean (module doc).
pub(crate) enum DiscWeight<'a> {
    /// Every pixel 1: the plain disc mean.
    Even,
    /// Lens Blur's specular highlights: `brightness` 0..=100, `threshold` in
    /// 8-bit levels 0..=255.
    Highlight { brightness: f64, threshold: f64 },
    /// Plane pixel `i`'s weight, clamped to 0…1 (NaN weighs 0).
    Held(&'a dyn Fn(usize) -> f64),
}

/// One prefix-sum entry: the four weighted premultiplied channels, then the
/// weight.
type Sums = [f64; 5];

/// What a disc of up to `max_radius` works in on a plane `w` across: its span table's numbers and its
/// ring's prefix sums, `2R + 1` extended rows.
pub(crate) fn working(w: usize, max_radius: u32) -> (usize, usize) {
    let reach = max_radius as usize;
    let rows = 2 * reach + 1;
    ((reach + 1) * rows, rows * (w + 2 * reach + 1))
}

/// The ring of `2R + 1` extended prefix rows plus the span table.
fn ring_bytes(width: u64, radius: u64) -> u64 {
    let rows = 2 * radius + 1;
    rows * (width + 2 * radius + 1) * std::mem::size_of::<Sums>() as u64 + (radius + 1) * rows * 4
}

/// `(scratch, work)`, refused before any allocation: `max_radius` outside
/// `1..=100`, or `n·(2R + 1)` spans of two prefix reads above `cap`.
pub(crate) fn disc_plan(
    dimensions: (u32, u32),
    max_radius: u32,
    cap: u64,
) -> Result<(u64, u64), String> {
    let n = pixel_count(dimensions.0, dimensions.1)? as u64;
    if !(1..=100).contains(&max_radius) {
        return Err("disc blur radius must be an integer in [1,100]".into());
    }
    let radius = u64::from(max_radius);
    let work = n
        .saturating_mul(2 * radius + 1)
        .saturating_mul(2 * RADIAL_BILINEAR_WORK_PER_SAMPLE);
    if work > cap {
        return Err("disc blur exceeds the bounded pixel-work limit".into());
    }
    Ok((
        n * DISC_BYTES_PER_PIXEL
            + ring_bytes(u64::from(dimensions.0), radius)
            + 2 * BOOKKEEPING_BYTES,
        work,
    ))
}

/// The plane: at each pixel the weighted premultiplied mean over the disc of
/// radius `radius_at(x, y)` (clamped to `0..=max_radius`; a non-finite radius
/// is 0), below `alpha_floor` of alpha transparent black (`box_plane`'s
/// floor: half a 16-bit code at 8 and 16 bits, 2^-24 in a float layer;
/// `filter_kernels::SampleRange::alpha_floor`). `weight` is each source
/// pixel's [`DiscWeight`]. `ops_spatial`'s Box Blur combine turns the result
/// back to straight samples.
///
/// In a float layer the highlight weight keeps its formula on the stored
/// LINEAR luma with `t = threshold / 255`: the ramp is clamped to 0…1, so a
/// pixel above white takes the full weight at any threshold, which is the
/// point of the control (the brightest lights bloom into discs), and a
/// threshold of 255 still means "white and above".
pub(crate) fn disc_plane(
    read: impl Fn(usize) -> [f32; 4],
    dimensions: (u32, u32),
    radius_at: impl Fn(usize, usize) -> f64,
    max_radius: u32,
    weight: DiscWeight<'_>,
    alpha_floor: f64,
    job: JobContext<'_>,
) -> Result<Vec<[f32; 4]>, String> {
    let (w, h) = (dimensions.0 as usize, dimensions.1 as usize);
    let reach = max_radius as usize;
    let (spans, ring) = working(w, max_radius);
    let mut spans = zeros(spans, 0)?;
    let mut ring: Vec<Sums> = zeros(ring, [0.0; 5])?;
    let mut out = zeros(w * h, [0.0; 4])?;
    let (code, brightness, threshold, held): (_, _, _, &dyn Fn(usize) -> f64) = match weight {
        DiscWeight::Even => (0, 0.0, 0.0, &|_| 1.0),
        DiscWeight::Highlight {
            brightness,
            threshold,
        } => (1, brightness, threshold, &|_| 1.0),
        DiscWeight::Held(held) => (2, 0.0, 0.0, held),
    };
    let radii = |start: usize, out: &mut [f64]| {
        for (i, radius) in (start..).zip(out) {
            *radius = radius_at(i % w, i / w);
        }
    };
    let held = |start: usize, out: &mut [f64]| {
        for (i, weight) in (start..).zip(out) {
            *weight = held(i);
        }
    };
    let read = Read(read);
    let pixels = Hosted::<dyn Pixels>::new(&read);
    let radii = Hosted::<Values>::new(&radii);
    let held = Hosted::<Values>::new(&held);
    let answer = blood::disc_plane(
        w,
        h,
        reach,
        code,
        brightness,
        threshold,
        alpha_floor,
        &mut spans,
        &mut ring,
        &mut out,
        &[pixels.context(), radii.context(), held.context()],
        blood::host(&job),
    );
    // One of the three may hold what stopped the disc; the others answer a plain cancel.
    if let Some(why) = radii.failed().or(held.failed()) {
        return Err(why);
    }
    pixels.settle(answer)?;
    Ok(out)
}
