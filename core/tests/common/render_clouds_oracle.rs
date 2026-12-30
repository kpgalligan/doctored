//! The Rust kernel `blood/render_clouds.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::job_oracle::{reserved_vec, JobContext};
use crate::rng_oracle::SplitMix64;

pub const CLOUD_OCTAVES: u32 = 8;

pub const CLOUD_BASE_PERIOD: f64 = 256.0;

pub const CLOUD_GAIN: f64 = 2.0;

pub const CLOUD_HIGH_CONTRAST_GAIN: f64 = 4.0;

fn lattice(seed: u64, ix: u64, iy: u64, octave: u32) -> f64 {
    (SplitMix64::at(seed, ix, iy, u64::from(octave)).next_u64() >> 11) as f64 / (1_u64 << 53) as f64
}

fn smooth(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}

pub fn cloud_value(seed: u64, x: u32, y: u32, high_contrast: bool) -> f64 {
    let (mut sum, mut weights) = (0.0, 0.0);
    let mut weight = 1.0;
    for octave in 0..CLOUD_OCTAVES {
        let period = CLOUD_BASE_PERIOD / f64::from(1_u32 << octave);
        let (u, v) = ((f64::from(x) + 0.5) / period, (f64::from(y) + 0.5) / period);
        let (fu, fv) = (u.floor(), v.floor());
        let (ix, iy) = (fu as u64, fv as u64);
        let (sx, sy) = (smooth(u - fu), smooth(v - fv));
        let top = lattice(seed, ix, iy, octave)
            + sx * (lattice(seed, ix + 1, iy, octave) - lattice(seed, ix, iy, octave));
        let bottom = lattice(seed, ix, iy + 1, octave)
            + sx * (lattice(seed, ix + 1, iy + 1, octave) - lattice(seed, ix, iy + 1, octave));
        sum += weight * (top + sy * (bottom - top));
        weights += weight;
        weight *= 0.5;
    }
    let gain = if high_contrast {
        CLOUD_HIGH_CONTRAST_GAIN
    } else {
        CLOUD_GAIN
    };
    (0.5 + gain * (sum / weights - 0.5)).clamp(0.0, 1.0)
}

pub fn clouds_plane(
    dimensions: (u32, u32),
    seed: u64,
    high_contrast: bool,
    job: JobContext<'_>,
) -> Result<Vec<[f32; 4]>, String> {
    let (w, h) = dimensions;
    let mut out = reserved_vec(w as usize * h as usize)?;
    for y in 0..h {
        job.check()?;
        for x in 0..w {
            out.push([cloud_value(seed, x, y, high_contrast) as f32, 0.0, 0.0, 0.0]);
        }
        if y % 64 == 63 {
            job.report(f64::from(y + 1) / f64::from(h), 6)?;
        }
    }
    Ok(out)
}

pub fn clouds_combine(
    source: [f32; 4],
    t: f32,
    foreground: [u8; 3],
    background: [u8; 3],
    difference: bool,
) -> [f32; 4] {
    if difference && source[3] <= 0.0 {
        return source;
    }
    let mix = |c: usize| {
        let (fg, bg) = (f32::from(foreground[c]), f32::from(background[c]));
        (fg + (bg - fg) * t) / 255.0
    };
    let mut out = [mix(0), mix(1), mix(2), 1.0];
    if difference {
        for (c, value) in out.iter_mut().take(3).enumerate() {
            *value = (source[c] - *value).abs();
        }
        out[3] = source[3];
    }
    out
}
