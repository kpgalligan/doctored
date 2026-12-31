//! The Rust kernel `blood/style_texture.blood` replaced, kept as its oracle: the core's own code as it stood, over a level and its origin.

use crate::blend_oracle::lum;
use crate::job_oracle::JobContext;
use crate::pattern_tile_oracle::sample;
use doctored_core::blood::probe::brush::LevelOf;

pub const TEXTURE_GAIN: f32 = -16.1;

pub const TEXTURE_STENCIL: i64 = 1;

pub const TEXTURE_SHADE_DOUBLE: bool = false;

pub const TEXTURE_BY_DEPTH: bool = true;

pub const TEXTURE_BY_SIZE: bool = true;

pub const TEXTURE_MASK_HEIGHT: bool = true;

pub fn texture_heights_with_job(
    level: &LevelOf<4>,
    at: (f64, f64),
    w: u32,
    h: u32,
    origin: (i64, i64),
    job: JobContext<'_>,
) -> Result<Vec<f32>, String> {
    let mut out = Vec::with_capacity(w as usize * h as usize);
    for y in 0..i64::from(h) {
        job.check()?;
        for x in 0..i64::from(w) {
            let p = sample(
                level,
                at,
                (x + origin.0) as f64,
                (y + origin.1) as f64,
                false,
            );
            out.push(lum([p[0], p[1], p[2]]) * p[3]);
        }
    }
    Ok(out)
}

pub fn mask_heights(t: &mut [f32], mask: &[u8]) {
    for (v, &m) in t.iter_mut().zip(mask) {
        *v *= f32::from(m) / 255.0;
    }
}

pub fn texture_gain(depth: f32, invert: bool, bevel_depth: f32, size: f32) -> f32 {
    let mut gain = TEXTURE_GAIN * depth;
    if invert {
        gain = -gain;
    }
    if TEXTURE_BY_DEPTH {
        gain *= bevel_depth;
    }
    if TEXTURE_BY_SIZE {
        gain *= size / 16.0;
    }
    gain
}

pub fn texture_slope(t: &[f32], w: u32, h: u32, x: i64, y: i64, k: i64, gain: f32) -> (f32, f32) {
    let (wi, hi) = (i64::from(w), i64::from(h));
    if wi == 0 || hi == 0 || t.len() != w as usize * h as usize {
        return (0.0, 0.0);
    }
    let k = k.max(1);
    let at = |x: i64, y: i64| -> f32 {
        let (x, y) = (x.clamp(0, wi - 1), y.clamp(0, hi - 1));
        t[(y * wi + x) as usize]
    };
    let scale = gain / (2 * k) as f32;
    (
        (at(x + k, y) - at(x - k, y)) * scale,
        (at(x, y + k) - at(x, y - k)) * scale,
    )
}

pub fn shade(hx: f32, hy: f32, light: (f32, f32, f32)) -> f32 {
    let (lx, ly, lz) = light;
    let inv_len = 1.0 / (1.0 + hx * hx + hy * hy).sqrt();
    let nl = (-hx * lx - hy * ly + lz) * inv_len;
    if TEXTURE_SHADE_DOUBLE {
        2.0 * (nl - lz)
    } else if nl >= lz {
        if lz < 1.0 {
            (nl - lz) / (1.0 - lz)
        } else {
            0.0
        }
    } else if lz > 0.0 {
        (nl - lz) / lz
    } else {
        0.0
    }
}
