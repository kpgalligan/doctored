//! The Rust kernel `blood/sky_group.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::job_oracle::JobContext;
use crate::sky_harmonize_oracle::{Harmony, Prepared, SkyParams, COLOR_TRANSFER};

/// The colour step's largest curve offset in codes: a curve needs two
/// distinct inputs, so `s` stops one code short of 255.
const MAX_COLOR_SHIFT: f64 = 254.0;

/// The sky layer's mask at a pixel: `m + (1 − m)·edge_lighting/100·band`,
/// in 0…1 (module doc).
pub fn sky_mask(m: f32, band: f32, p: &SkyParams) -> f32 {
    (m + (1.0 - m) * p.edge_lighting / 100.0 * band).clamp(0.0, 1.0)
}

/// The sky layer's planes over the `dimensions` canvas: each pixel's placed
/// sky `K` and its [`sky_mask`], handed to `write` once, in order.
pub fn sky_planes(
    prepared: &Prepared,
    dimensions: (u32, u32),
    p: &SkyParams,
    job: JobContext<'_>,
    mut write: impl FnMut(usize, [f32; 3], f32),
) -> Result<(), String> {
    let w = dimensions.0 as usize;
    let rows = dimensions.1 as usize;
    for y in 0..rows {
        for x in 0..w {
            let i = y * w + x;
            job.every(i)?;
            let (m, band) = prepared.mask_at(i);
            let k = prepared.placement.sample(x as u32, y as u32);
            write(i, k, sky_mask(m, band, p));
        }
        job.report((y + 1) as f64 / rows as f64, 6)?;
    }
    Ok(())
}

/// The edge layer's planes over the `dimensions` canvas (module doc, child
/// 0): each pixel's `Prepared::foreground` of the source sample `read(i)`
/// with model coverage `m0[i]`, and whether it is in the band
/// (`Prepared::in_edge`), handed to `write` once, in order.
pub fn edge_planes(
    read: impl Fn(usize) -> [f32; 4],
    m0: &[u16],
    prepared: &Prepared,
    dimensions: (u32, u32),
    job: JobContext<'_>,
    mut write: impl FnMut(usize, [f32; 4], bool),
) -> Result<(), String> {
    let w = dimensions.0 as usize;
    let rows = dimensions.1 as usize;
    for y in 0..rows {
        for x in 0..w {
            let i = y * w + x;
            job.every(i)?;
            let fg = read(i);
            write(
                i,
                prepared.foreground(i, fg, m0[i]),
                prepared.in_edge(i, fg, m0[i]),
            );
        }
        job.report((y + 1) as f64 / rows as f64, 6)?;
    }
    Ok(())
}

/// The two adjustment layers' per-channel (R, G, B) curves, each two
/// `[in, out]` points on 0…255.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ForegroundCurves {
    pub color: [[[f64; 2]; 2]; 3],
    pub lighting: [[[f64; 2]; 2]; 3],
}

/// The colour and lighting curves for `h` (module doc): the colour step
/// `s = 255·COLOR_TRANSFER·d` per channel as `[[0, s], [255 − s, 255]]` (or
/// `[[−s, 0], [255, 255 + s]]` for a negative `s`), and the lighting curve
/// flat at `255·K̄`.
pub fn foreground_curves(h: &Harmony) -> ForegroundCurves {
    let color = std::array::from_fn(|c| {
        let s = (255.0 * f64::from(COLOR_TRANSFER) * f64::from(h.cast_shift[c]))
            .clamp(-MAX_COLOR_SHIFT, MAX_COLOR_SHIFT);
        if s >= 0.0 {
            [[0.0, s], [255.0 - s, 255.0]]
        } else {
            [[-s, 0.0], [255.0, 255.0 + s]]
        }
    });
    let lighting = std::array::from_fn(|c| {
        let k = 255.0 * f64::from(h.sky_mean[c]).clamp(0.0, 1.0);
        [[0.0, k], [255.0, k]]
    });
    ForegroundCurves { color, lighting }
}
