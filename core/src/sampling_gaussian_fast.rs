//! The radius-independent Gaussian of the legacy Gaussian Blur family:
//! 8-bit `dr_image_filter_op` `blur` / `dr_image_sharpen` through
//! `sampling::blur`, and the 16-bit `blur` / `sharpen` selected edits through
//! `selected_filter`: `blur` from σ [`LEGACY_FAST_SIGMA`] to below
//! `gaussian_blur_filter::FITTED_MIN_RADIUS` (the fitted kernel above it),
//! Sharpen at every σ ≥ [`LEGACY_FAST_SIGMA`]. Below it both keep
//! the image crate's kernel, byte for byte. The shared kernel family is a
//! caller too: the photographic filters' Gaussian
//! (the destructive Unsharp Mask and High Pass, export sharpening and the
//! 16-bit selected Photo filters; written for the live filters removed on
//! 2026-10-10) runs it from `LIVE_FAST_SIGMA` (`blood/sampling_gaussian.blood`) up, as one
//! band over the whole plane, held to a clause against an untruncated
//! Gaussian. [`band`] computes any `BAND_ROWS`-aligned row range over a ring
//! of input rows.
//!
//! The line filter is Deriche's 4th-order recursive Gaussian (INRIA RR-1893,
//! 1993): a causal and an anticausal recursion run in parallel over the same
//! input and summed. Its cost per sample is fixed whatever σ is. It was
//! chosen by measurement (`designs/phase-9f-selected-tone-status.md`, "a
//! radius-independent legacy Gaussian"), out of two extended-box filters
//! (K = 3 and K = 5), Young–van Vliet 3rd order and this one. Measured on
//! premultiplied unit-scale samples, over four fixtures at both depths:
//!
//! - Against the image crate's kernel (today's legacy output), its max error
//!   is ≤ 0.49/255 and its mean ≤ 0.07/255 at every σ ≥ 4.
//! - It is within 0.04/255 of an untruncated sampled Gaussian at σ64.
//! - Against Photoshop 26.10.0's Gaussian Blur it is as close as the exact
//!   kernel at every radius.
//!
//! Each extended box missed the legacy bound by ≥ 1.8/255 at every σ, and
//! Young–van Vliet by ≥ 1.9/255.
//!
//! Every edge is exact clamp-to-edge. A recursion's state at an end is its
//! steady state for that end sample repeated forever, which is what an
//! infinitely clamped line feeds it. The parallel form needs no
//! Triggs–Sdika correction, because both halves read the input, never each
//! other's output.
//!
//! [`band`] computes each `BAND_ROWS` tile from its own window of ±`halo`
//! rows: the image edge is exactly clamped and the window's inner edge is
//! replicated. Each tile depends only on its own window, so any aligned
//! range is bit-identical to the same rows of the whole plane. The
//! horizontal pass covers every window row. The vertical
//! pass walks rows with per-column state, never gathering a strided column.
//! Line math is binary64 and storage f32.
//!
//! From `LEGACY_FAST_SIGMA` (4) up they, and the byte `sampling::blur` behind
//! `dr_image_filter_op` `blur`/`dr_image_sharpen`, run `sampling_gaussian_fast.rs`. That is the
//! ONE radius-independent Gaussian: Deriche 4th order, chosen by measurement, parallel causal +
//! anticausal, exact clamp-to-edge. It runs each `BAND_ROWS` tile from its own ±(ceil(4σ)+4)-row
//! window, so a band is bit-identical to the whole plane, with f64 line math and f32 storage. Its
//! `plan` charges `FAST_WORK_PER_PIXEL` (56, calibrated by `tests/gaussian_radius_independent.rs`'s
//! ignored probe) per window pixel. Its measurements are in
//! `designs/phase-9f-selected-tone-status.md`.
//!
//! The filter is Blood's (`blood/sampling_gaussian_fast.blood`); the plan is here.
use crate::blood;
use crate::blood_host::{Hosted, Pixels, Read};
use crate::job_control::JobContext;
use crate::precision_image::{reserved_vec, BOOKKEEPING_BYTES};
use crate::selected_filter::BAND_ROWS;
use std::ops::Range;

/// The switch: the legacy family runs this filter at σ ≥ 4 and the image
/// crate's kernel below. Measured against that kernel, the max error was
/// 1.09/255 at σ3, but ≤ 0.49/255 (mean ≤ 0.07/255) at every σ ≥ 4 up to
/// 64. The rule asked for ≤ 1/255 max and ≤ 0.1/255 mean at every σ ≥ the
/// switch. The image crate cuts its kernel at about 2.5σ below σ4, so an
/// untruncated filter cannot match it there.
pub(crate) const LEGACY_FAST_SIGMA: f32 = 4.0;

/// Work units charged per window pixel (one sample of one window row through
/// both passes), in the units of `sampling_gaussian::plan_bounded`. Its
/// calibration record follows. The `#[ignore]`d probe in
/// `tests/gaussian_radius_independent.rs` produces it.
///
/// The probe's reference is the Surface Blur probe's: byte `high_pass` r16
/// on 3000×2000 noise, charged n·(8·97+12). Against that rate it times byte
/// `dr_image_filter_op` `blur` and the 16-bit `blur` selected edit at σ ∈ {4, 12, 25,
/// 64}. It takes the largest implied units per window pixel and multiplies
/// it by 1.15, the Surface Blur probe's safety factor.
///
/// Record (2026-10-03, Apple M2 Max, release): the reference took 4.029 s,
/// 1.1734e9 units/s. Implied units per window pixel, byte / 16-bit edit:
///
/// | σ | byte | 16-bit edit |
/// |---|---|---|
/// | 4 | 27.5 | 48.4 |
/// | 12 | 25.6 | 41.8 |
/// | 25 | 23.5 | 36.0 |
/// | 64 | 22.1 | 30.6 |
///
/// The 16-bit figure includes the edit's own pass, so it overstates the
/// filter. The largest is 48.4, and 48.4 × 1.15 = 55.7, which rounds up to 56.
///
/// The shared kernel family's arm was checked against it: byte High
/// Pass at σ ∈ {4, 12, 25, 64}, converted with R16 = 1.1903e9 units/s timed
/// on the 10c8007 build in the same session (1.4% from the record above),
/// implied 34.6 / 30.1 / 26.4 / 22.8 units per window pixel (the largest of
/// three probe runs); 34.6 × 1.15 = 39.8 ≤ 56. Since then byte
/// High Pass r16 runs this filter, so the probe times byte High Pass σ3.9
/// (still the FIR) and converts with `tests/common/gaussian_reference.rs`'s
/// recorded factor.
///
/// At 6000×4000 the window rows are W = 7,204 / 10,376 / 19,656 at σ12 / 25
/// / 64. The most a coefficient can be and still fit the 24e9 one-shot limit
/// is floor(24e9 / (W·6000)) = 555 / 385 / 203, so every slider σ up to 64
/// is admitted at 24 MP.
pub(crate) const FAST_WORK_PER_PIXEL: u64 = 56;

/// The largest σ this filter accepts. `dr_image_filter_op` `blur` refuses
/// above it, and `plan` and `band` answer Err, so no σ is ever run as a
/// smaller one. The 16-bit edits stop at 64. At σ1000 the poles lie within
/// 2e-3 of 1; `tests/gaussian_radius_independent.rs` holds σ1000 to the same
/// 2-code bound against an exact Gaussian as every slider σ (an 8001-pixel
/// step and its clamped edges). Further up the 4th-order recursion's rounding
/// grows as the poles' distance from 1 to the fourth power, and at σ =
/// f32::MAX they would be exactly 1, with no DC gain left to normalize.
pub(crate) const MAX_SIGMA: f32 = 1000.0;

/// Err unless `sigma` is in (0, `MAX_SIGMA`].
fn checked(sigma: f64) -> Result<(), String> {
    if !sigma.is_finite() || sigma <= 0.0 || sigma > f64::from(MAX_SIGMA) {
        return Err("Gaussian sigma must be finite, positive and at most 1000".into());
    }
    Ok(())
}

/// Rows each window reaches beyond its tile; the window's inner edge is
/// replicated. The step-1 measurement ran this same windowed structure
/// (128-row tiles, ±(ceil(4σ)+4) rows, on 512-row fixtures), so its figures
/// in the module doc include the replication error.
fn halo(sigma: f64) -> u32 {
    ((4.0 * sigma).ceil() + 4.0) as u32
}

/// Rows of all windows a whole `h`-row plane runs, at halo `halo`.
pub(crate) fn window_rows(h: u32, halo: u32) -> u64 {
    (0..h)
        .step_by(BAND_ROWS as usize)
        .map(|t0| {
            let t1 = (t0 + BAND_ROWS).min(h);
            u64::from(t1.saturating_add(halo).min(h) - t0.saturating_sub(halo))
        })
        .sum()
}

/// (scratch bytes for `rows` output rows of any band, work units for the
/// WHOLE w×h plane). Err for a sigma outside (0, `MAX_SIGMA`]. No cap:
/// each caller applies its own.
///
/// Scratch is the f32 output rows and one f32 window, plus the binary64
/// row pair and the four-row column state, plus fourteen bookkeeping
/// allowances. Work is [`FAST_WORK_PER_PIXEL`] per window pixel over every
/// window of the plane.
///
/// Why five, not four: footprint was measured on the byte
/// arm (then `dr_image_blur`, now `dr_image_filter_op` `blur`, 6000×4000; E =
/// `/usr/bin/time -l` peak − pre-edit `ri_phys_footprint`), which no plan
/// charged then. At σ4, σ25, σ64 and σ1000 E
/// exceeded the n×4 output plus these buffers by a fixed 4.55–4.75 MB
/// (0.36–0.55 MB above four allowances), whatever the window. Five
/// allowances cover it; the 16-bit plans pay 1 MiB more for it, and the
/// byte arm is charged too (`sampling::blur_scratch_bytes`).
///
/// Why fourteen (2026-10-13): the 16-bit `blur` selected edit at σ6
/// on an opaque 6000×4000 layer (`gaussian_blur_photoshop.rs`'s
/// `measure_sixteen_bit_blur`, Release, one case per process,
/// `MallocLargeCache=0`, 3 runs and a base twin at E 0) measured E
/// 387,055,904 / 387,072,288 / 387,023,136 against a plan of 474,638,336
/// with five allowances: 1.226× the largest, under the 1.25× rule. Nine more
/// allowances (484,075,520) cover ⌈1.25 × 387,072,288⌉ = 483,840,360.
pub(crate) fn plan(dimensions: (u32, u32), sigma: f64, rows: u32) -> Result<(u64, u64), String> {
    checked(sigma)?;
    let (w, h) = dimensions;
    let w = u64::from(w);
    let halo = halo(sigma);
    let window = u64::from(h.min(BAND_ROWS.saturating_add(halo.saturating_mul(2))));
    let work = window_rows(h, halo)
        .saturating_mul(w)
        .saturating_mul(FAST_WORK_PER_PIXEL);
    let scratch =
        u64::from(rows) * w * 16 + window * w * 16 + w * (2 * 32 + 4 * 32) + 14 * BOOKKEEPING_BYTES;
    Ok((scratch, work))
}

/// Premultiplied, unit-scale rows `rows` (`rows.start % BAND_ROWS == 0`) of
/// the fast Gaussian over the plane `read` gives (premultiplied unit-scale
/// f32, row-major index). Each `BAND_ROWS` tile is computed from its own
/// window of ±halo rows, so any aligned range is bit-identical to the same
/// rows of `0..h`. Every sample is clamped to a valid premultiplied one: alpha
/// in [0, 1], colour in [0, alpha]. Progress is reported 0..1 over its own
/// rows. With `JobContext::NONE` the only `Err` is an allocation refused.
pub(crate) fn band(
    dimensions: (u32, u32),
    sigma: f64,
    rows: Range<u32>,
    read: impl Fn(usize) -> [f32; 4],
    job: JobContext<'_>,
) -> Result<Vec<[f32; 4]>, String> {
    band_of(dimensions, sigma, rows, &Read(read), job)
}

/// [`band`] over any source.
pub(crate) fn band_of(
    dimensions: (u32, u32),
    sigma: f64,
    rows: Range<u32>,
    read: &dyn Pixels,
    job: JobContext<'_>,
) -> Result<Vec<[f32; 4]>, String> {
    checked(sigma)?;
    let (w, h) = dimensions;
    if w == 0 || !rows.start.is_multiple_of(BAND_ROWS) || rows.start >= rows.end || rows.end > h {
        return Err("fast Gaussian band rows lie outside the plane".into());
    }
    let width = w as usize;
    let window = h.min(BAND_ROWS.saturating_add(halo(sigma).saturating_mul(2))) as usize;
    let len = (rows.end - rows.start) as usize;
    let mut out = reserved_vec(len * width)?;
    out.resize(len * width, [0.0_f32; 4]);
    let mut win: Vec<[f32; 4]> = reserved_vec(window * width)?;
    win.resize(window * width, [0.0; 4]);
    let host = Hosted::new(read);
    let answer = blood::fast_gaussian_band(
        &[width, h as usize, rows.start as usize, rows.end as usize],
        sigma,
        &mut win,
        &mut out,
        host.context(),
        blood::host(&job),
    );
    host.settle(answer)?;
    Ok(out)
}
