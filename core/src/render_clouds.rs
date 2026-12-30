//! Clouds and Difference Clouds: the Render filters, as a
//! positional fractal value noise mixed between the foreground and background
//! colours. A value depends only on the seed and the plane position, so the
//! same seed always renders the same clouds, at either depth and in any order.
//!
//! Octave `o` (0…`CLOUD_OCTAVES`−1) is value noise on a lattice of period
//! `CLOUD_BASE_PERIOD / 2^o` pixels: lattice values are uniform in [0, 1) from
//! `SplitMix64::at(seed, ix, iy, o)`, interpolated with smoothstep weights at the
//! pixel centre. The octaves are summed at weights `0.5^o` and normalized, then
//! stretched about ½ by a gain and clamped: a sum of independent octaves
//! crowds towards the middle, and the gain restores the full light-to-dark
//! sweep. High contrast is the larger gain, which clips more of both ends.
//!
//! The mix is `fg + (bg − fg)·t` on unit bytes with no gamma conversion.
//! Clouds writes `[mix, 1]`, replacing alpha as a render does. Difference
//! Clouds writes `|source − mix|` on the colour and keeps the source alpha;
//! an alpha-0 pixel is left untouched.
//!
//! Clouds and Difference Clouds at 32 bits: the float route runs this combine
//! on the layer's DISPLAY-ENCODED copy (`display_encoding`), so the
//! foreground and background hex colours are mixed in document-encoded units
//! exactly as at 16 bits, and Difference Clouds' `|source − mix|` reads the
//! encoded source; the result is decoded back to linear light. The cloud
//! field is generated, not measured, so it has no parameter to restate.
//!
//! Clouds: positional 8-octave smoothstep value noise (`cloud_value`), gain 2 (4 high contrast),
//! mixed fg→bg on unit bytes; Clouds writes `[mix, 1]`, Difference Clouds `|src − mix|` with alpha
//! kept and alpha-0 untouched.
//!
//! The clouds and their mix are Blood's (`blood/render_clouds.blood`, the mix a step of
//! `blood/ops_spatial.blood`'s combine); the plan is here.
use crate::blood;
use crate::filter_kernels::zeros;
use crate::job_control::JobContext;
use crate::precision_image::{pixel_count, BOOKKEEPING_BYTES};

/// Work units per pixel: eight octaves of four positional hashes and a
/// smoothstep bilinear blend, plus the combine. Frozen from the `#[ignore]`d
/// `radial_clouds_offset_calibration_probe` (`tests/radial_clouds_offset.rs`):
/// at 6000×4000, min of 3, at the reference's r16-unit rate, the larger of the
/// 8-bit run and the whole 16-bit edit, the largest over two runs: Clouds
/// 1.178 s / 1.499 s and 1.173 s / 1.506 s (up to 72.33 units), Difference
/// Clouds high contrast 1.197 s / 1.530 s and 1.207 s / 1.543 s (73.35 and
/// 74.12); 74.12 × 1.15 = 86. 24 MP charges 2.06e9 of 2.4e10, so every image
/// up to the 100 MP pixel cap is admitted. The record is in
/// `designs/phase-9f-selected-tone-status.md`.
pub(crate) const CLOUDS_WORK_PER_PIXEL: u64 = 86;

/// `(scratch, work)` refused before any allocation. No frame: clouds fill the
/// whole plane and the selection's coverage scopes the write.
pub(crate) fn clouds_plan(dimensions: (u32, u32), cap: u64) -> Result<(u64, u64), String> {
    let n = pixel_count(dimensions.0, dimensions.1)? as u64;
    let work = n.saturating_mul(CLOUDS_WORK_PER_PIXEL);
    if work > cap {
        return Err("clouds exceeds the bounded pixel-work limit".into());
    }
    Ok((n * 16 + 2 * BOOKKEEPING_BYTES, work))
}

/// The plane: `[t, 0, 0, 0]` per pixel, `t` the cloud value.
pub(crate) fn clouds_plane(
    dimensions: (u32, u32),
    seed: u64,
    high_contrast: bool,
    job: JobContext<'_>,
) -> Result<Vec<[f32; 4]>, String> {
    let (w, h) = dimensions;
    let mut out = zeros(w as usize * h as usize, [0.0; 4])?;
    let host = blood::host(&job);
    blood::finished(blood::clouds_plane(
        w,
        h,
        seed,
        high_contrast,
        &mut out,
        host,
    ))?;
    Ok(out)
}
