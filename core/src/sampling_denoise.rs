//! Versioned, cancellable source-filter DENOISE sampling: an alpha-weighted
//! guided filter (the He/Sun/Tang local linear model) over a Rec. 709 opponent
//! decomposition, returned as the CORRECTION that model asks for.
//!
//! The PER-PIXEL cost of this neighborhood is independent of its radius, because
//! every window statistic is a box sum computed as two 1-D sliding passes. That
//! is the whole reason a 25-pixel chroma window is admissible at full
//! photographic resolution: a convolution-family or bilateral kernel at the same
//! window would cost two orders of magnitude more and refuse on an ordinary
//! photograph. The accumulators still have to be SEEDED once per row and once
//! per column, which is `2r+1` reads each and is not radius-independent; on an
//! ordinary photograph that term is noise, on a plane narrower than the window
//! it dominates, and `plan_bounded` charges it either way. Nothing here is approximated — no subsampling, no bilateral
//! grid, no silent radius collapse — so the plane stays checkable against a
//! direct binary64 oracle.
//!
//! The statistics are STREAMED: every box sum is a
//! `sampling_box::BoxRows` ring of `min(2r+2, h)` rows, the regression is one
//! row at a time between two ring stages, and the halves run one after the
//! other, so beyond the n×16 correction plane a half holds O(r·w) binary64
//! rows rather than 6–8 whole n×8 planes. The arithmetic is the whole-plane
//! form's, bit for bit (`tests/banded_reduce_noise.rs` pins it), and that is
//! what admits a 6000×4000 layer at both depths.
//!
//! Every sum is ALPHA-WEIGHTED and every mean divides by the summed alpha, so a
//! fully transparent neighbour contributes nothing and cannot pull the average
//! toward its stored colour. That is the premultiplied Gaussian's law written
//! for a box window.
//!
//! The plane holds `[dY, dU, dV, alpha]` — a DELTA, not a smoothed sample. An
//! inactive half therefore stores an exact `0.0`, which is what makes a half
//! that is turned off a bitwise identity rather than a correction that cancels
//! to within a rounding, and what makes a chroma-only correction leave
//! luminance exactly unchanged.
//!
//! The luminance half decides what counts as noise (`luminance` is the level to
//! remove and enters `eps`); the chroma half smooths chroma along the LUMINANCE
//! guide, so a colour boundary carrying no luminance step is invisible to it
//! and will bleed. That limitation is inherent to every luma-guided chroma
//! denoiser and is what the `color` control exists to trade against.
//!
//! `reduce_noise` (luminance/detail/color) reads `sampling_denoise.rs` — an alpha-weighted guided
//! filter over a Rec.709 opponent decomposition whose cost is INDEPENDENT of radius, because every
//! window statistic is a sliding box sum; its statistics are binary64 because `S2/S0 - m*m` cancels
//! far below f32 at a small noise level, and they are STREAMED, never whole
//! planes: every box sum is a `sampling_box::BoxRows` ring of min(2r+2, h) rows (the ONE
//! clamped-edge sliding box sum; Box Blur's `box_sum` is its whole-plane wrapper), the regression
//! runs a row at a time between two ring stages and the halves run one after the other, so
//! `plan_bounded` charges n×16 plus the larger half's rings (`half_bytes`), bit-identical to the
//! whole-plane sums (`tests/banded_reduce_noise.rs`); the plane it caches is a DELTA so an inactive
//! half is a bitwise identity.
//!
//! The filter and the way its correction is applied are Blood's (`blood/sampling_denoise.blood`);
//! `filter_kernels::neighborhood_plane_in` runs it, and `sampling_presence` its luminance half.
use crate::blood;
use crate::precision_image::{pixel_count, BOOKKEEPING_BYTES};
use crate::sampling_box::BoxRows;

/// `(luminance radius, chroma radius)` in whole source pixels.
fn radii(sigma: f64) -> (usize, usize) {
    let (mut luma, mut chroma) = (0, 0);
    blood::denoise_radii(sigma, &mut luma, &mut chroma);
    (luma, chroma)
}

/// Which halves a set of parameters actually runs. A half that is off computes
/// nothing at all — it is not a zero-weighted pass — which is why the presence
/// bits belong in the cache kernel key.
pub(crate) fn halves(luminance: f64, detail: f64, color: f64) -> (bool, bool) {
    (luminance > 0.0 && detail < 1.0, color > 0.0)
}

/// Per-pixel charge for the luminance half. A complete 2-D box pass over one
/// scalar field is a few units — two sub-passes of one add and one subtract —
/// independent of the radius; the rest is the pointwise decomposition, the
/// local regression and the reconstruction.
///
/// Both half charges are MEASURED (the ignored probe in
/// `tests/banded_reduce_noise.rs`): each half alone at r1 and r16 on
/// 3000×2000 noise, byte `dr_image_filter_op` and the 16-bit selected edit,
/// timed in the radius-16 unit. The byte runs measured 38–40 (luminance) and
/// 69–74 (chroma) units per pixel against the former 44 / 92; the 16-bit
/// edit (the whole selected edit, kernel included) measured 117–121 and
/// 265–286, so each figure is the smallest integer for which n·charge +
/// seeding covers 1.15× every measured run.
const DENOISE_LUMA_WORK: u64 = 139;
/// Per-pixel charge for the chroma half, in the same units.
const DENOISE_CHROMA_WORK: u64 = 326;

fn half_ops(luma: bool, chroma: bool) -> u64 {
    u64::from(luma) * DENOISE_LUMA_WORK + u64::from(chroma) * DENOISE_CHROMA_WORK
}

/// One streamed half's transient bytes: `boxes` `BoxRows` rings, the
/// `min(r+1, h)`-row summed-alpha delay ring and `rows` regression rows.
fn half_bytes(w: u64, h: u64, r: u64, boxes: u64, rows: u64) -> u64 {
    boxes
        .saturating_mul(BoxRows::bytes(w, h, r))
        .saturating_add(
            r.saturating_add(1)
                .min(h)
                .saturating_add(rows)
                .saturating_mul(w)
                .saturating_mul(8),
        )
}

/// Box passes per half, for the seeding charge below.
fn half_passes(luma: bool, chroma: bool) -> (u64, u64) {
    (u64::from(luma) * 5, u64::from(chroma) * 11)
}

pub(crate) fn plan_bounded(
    width: u32,
    height: u32,
    sigma: f64,
    luma: bool,
    chroma: bool,
    cap: u64,
) -> Result<(u64, u64), String> {
    if !sigma.is_finite() || !(0.0..=64.0).contains(&sigma) {
        return Err("denoise radius must be finite and in [0,64] source pixels".into());
    }
    let n = pixel_count(width, height)? as u64;
    if !luma && !chroma {
        return Ok((n * 16 + BOOKKEEPING_BYTES, n));
    }
    // The SLIDING cost is independent of radius; the SEEDING cost is not. Each
    // box pass re-seeds its horizontal accumulator once per row and its
    // vertical accumulator once per column, each with `2r+1` reads, so a plane
    // narrower or shorter than the window pays a term the per-pixel charge
    // cannot see. On an ordinary photograph it is noise; on a tall thin strip
    // at the chroma radius it dominates, and a forecast that omitted it would
    // admit work it had not charged for.
    let (luma_passes, chroma_passes) = half_passes(luma, chroma);
    let (luma_radius, chroma_radius) = radii(sigma);
    let edges = u64::from(width) + u64::from(height);
    let seeding = luma_passes
        .saturating_mul(2 * luma_radius as u64 + 1)
        .saturating_mul(edges)
        .saturating_add(
            chroma_passes
                .saturating_mul(2 * chroma_radius as u64 + 1)
                .saturating_mul(edges),
        );
    let work = n
        .saturating_mul(half_ops(luma, chroma))
        .saturating_add(seeding);
    if work > cap {
        return Err("denoise source filter exceeds the bounded pixel-work limit".into());
    }
    // The correction plane, plus the larger half's streamed statistics: the
    // halves run one after the other, so their transients never coexist. The
    // luminance half holds 5 box rings (3 statistics, 2 regression sums) and 2
    // regression rows; the chroma half 11 rings (alpha, Y, Y² and, per
    // channel, C and Y·C, then 2 regression sums per channel) and 6 rows
    // (mean, variance, slope and offset per channel). Binary64 is not optional
    // here: the local variance is `S2/S0 - m*m`, and at a small noise level
    // that difference cancels far below f32's resolution, which would move the
    // result by tens of codes.
    let (w, h) = (u64::from(width), u64::from(height));
    let luma_bytes = if luma {
        half_bytes(w, h, luma_radius as u64, 5, 2)
    } else {
        0
    };
    let chroma_bytes = if chroma {
        half_bytes(w, h, chroma_radius as u64, 11, 6)
    } else {
        0
    };
    Ok((
        (n * 16)
            .saturating_add(luma_bytes.max(chroma_bytes))
            .saturating_add(4 * BOOKKEEPING_BYTES),
        work,
    ))
}
