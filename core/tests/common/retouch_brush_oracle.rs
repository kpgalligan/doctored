//! The Rust kernel `blood/retouch_brush.blood` replaced, kept as its oracle: the core's own code as it
//! stood, without the two Vibrance forms bound to a document.

use crate::adjust_color_oracle::Vibrance;
use crate::blend_oracle::{LUMA_B, LUMA_G, LUMA_R};
use crate::job_oracle::{reserved_vec, JobContext};
use crate::sampling_gaussian_oracle::gaussian_taps_in;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RetouchBrushKind {
    Blur,
    Sharpen,
    Saturate,
    Desaturate,
}

/// The targets that need no document profile.
#[derive(Clone, Copy, Debug)]
pub enum Vibrancy {
    Off,
    Encoded,
    Gray(f32),
    Lab(f32),
}

const SPONGE_VIBRANCE: f32 = 1.0;
const BLUR_BRUSH_SIGMA: f64 = 2.0;
const SHARPEN_BRUSH_SIGMA: f64 = 1.0;
const SHARPEN_BRUSH_AMOUNT: f32 = 1.0;

/// The Sponge's Vibrance slider for `kind` (module doc): `+SPONGE_VIBRANCE`
/// for Saturate, `−SPONGE_VIBRANCE` for Desaturate — the one place the sign is
/// chosen.
pub fn sponge_slider(kind: RetouchBrushKind) -> Vibrance {
    Vibrance::new(
        if kind == RetouchBrushKind::Desaturate {
            -SPONGE_VIBRANCE
        } else {
            SPONGE_VIBRANCE
        },
        0.0,
    )
}

fn luma(p: [f32; 4]) -> f32 {
    LUMA_R * p[0] + LUMA_G * p[1] + LUMA_B * p[2]
}

/// The alpha-weighted Gaussian of the straight colour over a `w × h` rect in
/// `range` (its taps): rows first into a `(h + 2·half)`-row strip, then
/// columns.
fn blurred(
    sigma: f64,
    (w, h): (usize, usize),
    extended: bool,
    read: &impl Fn(i64, i64) -> [f32; 4],
    job: JobContext<'_>,
) -> Result<Vec<[f32; 3]>, String> {
    let taps = gaussian_taps_in(sigma, extended)?;
    let half = taps.len() / 2;
    let rows = h + 2 * half;
    let mut strip: Vec<[f64; 4]> = reserved_vec(w * rows)?;
    for row in 0..rows {
        job.check()?;
        let y = row as i64 - half as i64;
        for x in 0..w {
            let mut acc = [0.0_f64; 4];
            for (j, k) in taps.iter().enumerate() {
                let p = read(x as i64 + j as i64 - half as i64, y);
                let weight = k * f64::from(p[3]);
                for c in 0..3 {
                    acc[c] += weight * f64::from(p[c]);
                }
                acc[3] += weight;
            }
            strip.push(acc);
        }
    }
    let mut out = reserved_vec(w * h)?;
    for y in 0..h {
        job.check()?;
        for x in 0..w {
            let mut acc = [0.0_f64; 4];
            for (j, k) in taps.iter().enumerate() {
                let p = strip[(y + j) * w + x];
                for c in 0..4 {
                    acc[c] += k * p[c];
                }
            }
            out.push(if acc[3] > 0.0 {
                [
                    (acc[0] / acc[3]) as f32,
                    (acc[1] / acc[3]) as f32,
                    (acc[2] / acc[3]) as f32,
                ]
            } else {
                let p = read(x as i64, y as i64);
                [p[0], p[1], p[2]]
            });
        }
    }
    Ok(out)
}

/// The kind's target colour for every pixel of a `dimensions` rect in
/// `range`, row-major. `read(x, y)` answers the straight sample at
/// rect-relative `(x, y)`, for `x` in `−halo..width + halo` and `y` in
/// `−halo..height + halo` with `halo` [`halo_in`]'s for the same range; the
/// caller clamps positions outside its layer to the layer's edge. Sharpen and
/// Saturate finish with `range.color`: clamped to 0…1 at `Unit`, kept as
/// computed at `Extended`. Only Saturate and Desaturate read `vibrancy`
/// (module doc, Vibrance).
pub fn targets_in(
    kind: RetouchBrushKind,
    vibrancy: Vibrancy,
    dimensions: (u32, u32),
    extended: bool,
    read: impl Fn(i64, i64) -> [f32; 4],
    job: JobContext<'_>,
) -> Result<Vec<[f32; 3]>, String> {
    let (w, h) = (dimensions.0 as usize, dimensions.1 as usize);
    // `range.color` over a value computed in f32: the widening and the
    // narrowing are exact, so `Unit` is the f32 clamp it replaced, bit for bit.
    let finish = |v: f32| {
        let wide = f64::from(v);
        (if extended { wide } else { wide.clamp(0.0, 1.0) }) as f32
    };
    match kind {
        RetouchBrushKind::Blur => blurred(BLUR_BRUSH_SIGMA, (w, h), extended, &read, job),
        RetouchBrushKind::Sharpen => {
            let mut out = blurred(SHARPEN_BRUSH_SIGMA, (w, h), extended, &read, job)?;
            for (i, target) in out.iter_mut().enumerate() {
                job.every(i)?;
                let p = read((i % w) as i64, (i / w) as i64);
                for c in 0..3 {
                    target[c] = finish(p[c] + SHARPEN_BRUSH_AMOUNT * (p[c] - target[c]));
                }
            }
            Ok(out)
        }
        RetouchBrushKind::Saturate | RetouchBrushKind::Desaturate => {
            let slider = sponge_slider(kind);
            let mut out = reserved_vec(w * h)?;
            for i in 0..w * h {
                job.every(i)?;
                let p = read((i % w) as i64, (i / w) as i64);
                let rgb = [p[0], p[1], p[2]];
                out.push(match vibrancy {
                    Vibrancy::Off => {
                        let y = luma(p);
                        if kind == RetouchBrushKind::Desaturate {
                            [y; 3]
                        } else {
                            std::array::from_fn(|c| finish(y + 2.0 * (p[c] - y)))
                        }
                    }
                    Vibrancy::Encoded => slider.vibrance_srgb(rgb),
                    Vibrancy::Gray(m) if kind == RetouchBrushKind::Desaturate => [m; 3],
                    Vibrancy::Gray(m) => std::array::from_fn(|c| finish(m + 2.0 * (p[c] - m))),
                    Vibrancy::Lab(n) if kind == RetouchBrushKind::Desaturate => [p[0], n, n],
                    Vibrancy::Lab(n) => [
                        p[0],
                        finish(n + 2.0 * (p[1] - n)),
                        finish(n + 2.0 * (p[2] - n)),
                    ],
                });
            }
            Ok(out)
        }
    }
}

/// `source` moved toward `target` by `amount` (stroke coverage × strength, in
/// [0, 1]): `rgb + amount·(target − rgb)`. Alpha is `source`'s.
pub fn mix(source: [f32; 4], target: [f32; 3], amount: f32) -> [f32; 4] {
    [
        source[0] + amount * (target[0] - source[0]),
        source[1] + amount * (target[1] - source[1]),
        source[2] + amount * (target[2] - source[2]),
        source[3],
    ]
}

/// `layer` moved toward `target` by `amount` in [0, 1] as one premultiplied
/// mix of all four channels (Sample All Layers' write, module doc), in f32:
/// `α = (1 − t)·α_l + t·α_t` and each colour `((1 − t)·c_l·α_l + t·c_t·α_t) /
/// α`, so a transparent side contributes no colour. `doc_retouch_brush::
/// history_brush_layer` holds the master copy of this mix. Where `α` is 0
/// the layer's colour is kept with alpha 0. `frozen` (a transparency lock)
/// keeps `layer`'s alpha, and an alpha-0 `layer` pixel is returned as it is.
pub fn mix_over(layer: [f32; 4], target: [f32; 4], amount: f32, frozen: bool) -> [f32; 4] {
    if frozen && layer[3] == 0.0 {
        return layer;
    }
    let t = amount;
    let alpha = (1.0 - t) * layer[3] + t * target[3];
    let mut out = layer;
    if alpha > 0.0 {
        for c in 0..3 {
            out[c] = ((1.0 - t) * layer[c] * layer[3] + t * target[c] * target[3]) / alpha;
        }
    }
    out[3] = if frozen { layer[3] } else { alpha };
    out
}
