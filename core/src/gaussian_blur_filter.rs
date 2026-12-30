//! The fitted Gaussian Blur: the kernel of Filters ▸ Blur ▸ Gaussian
//! Blur at 8, 16 and 32 bits (`dr_image_filter_op` `blur` through
//! `sampling::fitted_blur`, the 16-bit `blur` selected edit through
//! `selected_filter`, the float route's `Route::GaussianBlur`). Every other
//! Gaussian in the core keeps its own kernel (`sampling_gaussian`,
//! `sampling_gaussian_fast`, `gaussian_plane`).
//!
//! THE MASTER of the Gaussian Blur filter's box filter: an extended box
//! (Gwosdek, Grewenig, Bruhn and Weickert, "Theoretical foundations of
//! Gaussian convolution by extended box filtering", SSVM 2011) run `K` times
//! per axis. One pass of radius `l` and end weight `α` is
//! `y[i] = (Σ_{|j|≤l} x[i+j] + α(x[i−l−1] + x[i+l+1])) / (2l + 1 + 2α)`, with
//! `v = σ²/K`, `l = ⌊√(12v + 1)/2 − 1/2⌋` and
//! `α = (2l + 1)(l(l + 1) − 3v) / (6(v − (l + 1)²))`, so `K` passes have
//! variance exactly σ². Edges are exact clamp-to-edge of the K-fold kernel:
//! a line is extended once by `K(l + 1)` copies of its end samples and every
//! pass keeps only the samples its window covers ("pad-once"; per-pass
//! clamping was measured and lost). Horizontal pass, then vertical; line math
//! binary64, storage f32 between the passes. It is not Box Blur's integer
//! box (`sampling_box`, the ONE clamped-edge sliding box sum): its fractional
//! end taps and pad-once edges are what make K passes a Gaussian of any σ.
//!
//! THE LAW was fitted on one Photoshop 26.10.0 take and confirmed on a second
//! (batch v1x-blur-wand, `scripts/photoshop-probe/blur_wand_take.py`; receipts
//! `doctored-fixtures/photoshop/blur-wand-v1x/take1c` and `take2`). From
//! [`FITTED_MIN_RADIUS`] (7) up, Radius `r` (the request's `sigma`) runs
//! K = 4 extended boxes at σ = 0.99·r: take1c's one member over every fitted
//! radius from 3 to 100, and within 1 code at 8 bits of every take2 render
//! from r = 9 to 250. Photoshop's Radius is NOT a σ: four boxes of σ 0.99·r
//! are what its blur is, which an exact Gaussian matches only at a σ about
//! 2% LARGER (batch 146's best fit, σ 12.29 at r = 12). Below 7 the filter
//! keeps today's kernel: take2 at r = 6.5 and 1.3 was neither within the
//! bound nor measurably closer (`FITTED_MIN_RADIUS` says how). The fit
//! table and both takes' verdicts are in
//! `designs/phase-9f-selected-tone-status.md`.
//!
//! [`band`] computes each `BAND_ROWS` tile from its own window of ± the line
//! kernel's full support (`K(l + 1)` rows), so a tile's kept rows never read a
//! replicated window edge and any aligned range equals the whole plane bit
//! for bit.
//!
//! The law and the filter are Blood's (`blood/gaussian_blur_filter.blood`); the plan is here.
use crate::blood;
use crate::blood_host::{Hosted, Pixels, Read};
use crate::filter_kernels::SampleRange;
use crate::job_control::JobContext;
use crate::precision_image::{reserved_vec, BOOKKEEPING_BYTES};
use crate::sampling_gaussian_fast::{window_rows, FAST_WORK_PER_PIXEL, MAX_SIGMA};
use crate::selected_filter::BAND_ROWS;
use std::ops::Range;

/// The smallest radius the shipped law covers; below it the filter keeps
/// today's kernel (`sampling::blur`, `selected_filter`'s legacy tiles, the
/// float FIR). take2 refused r = 6.5 and 1.3 by the declared ship rule (8-bit
/// max 3 and 7 codes, neither within the bound nor measurably closer than
/// today), so the law starts at the smallest fitted radius above both, 7.
pub(crate) const FITTED_MIN_RADIUS: f64 = 7.0;

/// Whether `radius` runs this filter.
pub(crate) fn runs(radius: f64) -> bool {
    radius >= FITTED_MIN_RADIUS
}

/// The samples the line kernel at `radius` extends a line by at each end: its full support.
fn pad(radius: f64) -> usize {
    let (mut l, mut alpha, mut pad) = (0, 0.0, 0);
    blood::fitted_line(radius, &mut l, &mut alpha, &mut pad);
    pad
}

/// Err unless `radius` is in (0, `MAX_SIGMA`].
fn checked(radius: f64) -> Result<(), String> {
    if !radius.is_finite() || radius <= 0.0 || radius > f64::from(MAX_SIGMA) {
        return Err("Gaussian sigma must be finite, positive and at most 1000".into());
    }
    Ok(())
}

/// Columns the vertical pass gathers at once (`blood/gaussian_blur_filter.blood` has the same number).
const BLOCK: usize = 32;

/// (scratch bytes for `rows` output rows of any band, work units for the
/// WHOLE w×h plane). Err for a radius outside (0, `MAX_SIGMA`]. No cap: each
/// caller applies its own.
///
/// Scratch is the f32 output rows and one f32 window, the two binary64
/// extended rows of the horizontal pass, the two binary64 extended column
/// blocks of the vertical pass, plus five bookkeeping allowances. Work is
/// `sampling_gaussian_fast::FAST_WORK_PER_PIXEL` per window pixel over every
/// window of the plane (no work constant of its own).
///
/// Record (2026-10-13; Release, one case per process, `MallocLargeCache=0`,
/// E = `ri_interval_max_phys_footprint` − pre, 3 runs and a base twin at E 0,
/// opaque 6000×4000; `tests/gaussian_blur_photoshop.rs`' `measure_*` probes
/// and `float_adjust_apply_24mp.rs`' `measure`):
/// - 8-bit `dr_image_filter_op` `blur`: r25 E 136,773,704 ×3 against
///   184,357,760 (1.348×); r64 E 162,906,208 ×3 against 218,412,160 (1.341×).
/// - 16-bit `blur` edit: r25 E ≤ 386,793,760 against 485,583,360 (1.255×);
///   r64 E ≤ 385,696,056 against 512,826,880 (1.330×).
/// - float `blur` edit: r8 / r25 / r64 E ≤ 769,737,256 / 769,016,360 /
///   768,426,536 against 1,026,291,456 (its second stage binds; ≥ 1.333×).
///
/// The Release app drive (`scripts/gaussian-blur-admission/measure.py`) holds
/// the whole MCP call against what the host admits for it: 8 bits within the
/// commit stage (1.40×), 32 bits (1.336×), and 16 bits within max(this plan,
/// the 16-bit display preparation `PreparedDocumentEdit` admits) plus the
/// retained growth. Its 16-bit E, 576.7 MB, is the same at r6 on the old
/// kernel: the call's peak is the edit's output plus that display
/// preparation, not this plan (M16 was re-declared so after its first run,
/// which held the call against this plan alone).
pub(crate) fn plan(dimensions: (u32, u32), radius: f64, rows: u32) -> Result<(u64, u64), String> {
    checked(radius)?;
    let (w, h) = dimensions;
    let w = u64::from(w);
    let halo = pad(radius) as u32;
    let pad = u64::from(halo);
    let window = u64::from(h.min(BAND_ROWS.saturating_add(halo.saturating_mul(2))));
    let work = window_rows(h, halo)
        .saturating_mul(w)
        .saturating_mul(FAST_WORK_PER_PIXEL);
    let block = (BLOCK as u64).min(w.max(1));
    let scratch = u64::from(rows) * w * 16
        + window * w * 16
        + 2 * (w + 2 * pad) * 32
        + 2 * (window + 2 * pad) * block * 32
        + 5 * BOOKKEEPING_BYTES;
    Ok((scratch, work))
}

/// Premultiplied rows `rows` (`rows.start % BAND_ROWS == 0`) of the filter
/// over the plane `read` yields (premultiplied samples, row-major index).
/// Each `BAND_ROWS` tile is computed from its own window of ± the kernel's support,
/// so any aligned range is bit-identical to the same rows of `0..h`. `Unit`
/// clamps each output to a valid premultiplied sample (alpha in [0, 1],
/// colour in [0, alpha]); `Extended` clamps nothing (the weights are
/// non-negative, so no ringing is made). Progress is reported 0..1 over its
/// own rows. With `JobContext::NONE` the only `Err` is an allocation refused.
pub(crate) fn band(
    dimensions: (u32, u32),
    radius: f64,
    rows: Range<u32>,
    range: &SampleRange,
    read: impl Fn(usize) -> [f32; 4],
    job: JobContext<'_>,
) -> Result<Vec<[f32; 4]>, String> {
    band_of(dimensions, radius, rows, range, &Read(read), job)
}

/// [`band`] over any source.
pub(crate) fn band_of(
    dimensions: (u32, u32),
    radius: f64,
    rows: Range<u32>,
    range: &SampleRange,
    read: &dyn Pixels,
    job: JobContext<'_>,
) -> Result<Vec<[f32; 4]>, String> {
    checked(radius)?;
    let (w, h) = dimensions;
    if w == 0 || !rows.start.is_multiple_of(BAND_ROWS) || rows.start >= rows.end || rows.end > h {
        return Err("Gaussian Blur band rows lie outside the plane".into());
    }
    let pad = pad(radius);
    let width = w as usize;
    let len = (rows.end - rows.start) as usize;
    let window = h.min(BAND_ROWS.saturating_add((pad as u32).saturating_mul(2))) as usize;
    let block = (window + 2 * pad) * BLOCK.min(width);
    let mut out = reserved_vec(len * width)?;
    out.resize(len * width, [0.0_f32; 4]);
    let mut win: Vec<[f32; 4]> = reserved_vec(window * width)?;
    win.resize(window * width, [0.0; 4]);
    let mut col: Vec<[f64; 4]> = reserved_vec(block)?;
    col.resize(block, [0.0; 4]);
    let mut col_scratch: Vec<[f64; 4]> = reserved_vec(block)?;
    col_scratch.resize(block, [0.0; 4]);
    let host = Hosted::new(read);
    let answer = blood::fitted_blur_band(
        &[width, h as usize, rows.start as usize, rows.end as usize],
        radius,
        matches!(range, SampleRange::Unit),
        &mut win,
        &mut col,
        &mut col_scratch,
        &mut out,
        host.context(),
        blood::host(&job),
    );
    host.settle(answer)?;
    Ok(out)
}
