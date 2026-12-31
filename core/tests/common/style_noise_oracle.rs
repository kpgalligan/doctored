//! The Rust kernel `blood/style_noise.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::job_oracle::JobContext;
use crate::rng_oracle::SplitMix64;

pub const NOISE_SEED: u64 = 0x525A_204E_4F49_5345;

pub const NOISE_BIAS: f32 = 0.0;

pub const NOISE_SPREAD: f32 = 0.0;

pub const NOISE_ADDITIVE: f32 = 255.0;

pub const NOISE_AFTER_CONTOUR: bool = true;

pub fn noise_unit(stream: u64, lx: i64, ly: i64) -> f32 {
    SplitMix64::at(NOISE_SEED, lx as u64, ly as u64, stream).next_unit_f32()
}

pub fn noise_value(v: u8, amount: f32, u: f32) -> u8 {
    if v == 0 || amount.is_nan() || amount <= 0.0 {
        return v;
    }
    let n = amount.min(1.0);
    let t = 2.0 * u - 1.0;
    let value =
        f32::from(v) * (1.0 - NOISE_BIAS * n + NOISE_SPREAD * n * t) + NOISE_ADDITIVE * n * t;
    value.clamp(0.0, 255.0).round() as u8
}

pub fn apply_noise_with_job(
    plane: &mut [u8],
    w: u32,
    origin: (i64, i64),
    amount: f32,
    stream: u64,
    job: JobContext<'_>,
) -> Result<(), String> {
    if amount.is_nan() || amount <= 0.0 || w == 0 {
        return Ok(());
    }
    for (y, row) in plane.chunks_mut(w as usize).enumerate() {
        job.check()?;
        let ly = y as i64 + origin.1;
        for (x, v) in row.iter_mut().enumerate() {
            if *v != 0 {
                *v = noise_value(*v, amount, noise_unit(stream, x as i64 + origin.0, ly));
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn apply_noise_below_with_job(
    plane: &mut [u8],
    w: u32,
    origin: (i64, i64),
    amount: f32,
    stream: u64,
    map: Option<&[u8; 256]>,
    cap: &[u8; 256],
    job: JobContext<'_>,
) -> Result<(), String> {
    if amount.is_nan() || amount <= 0.0 || w == 0 {
        return Ok(());
    }
    let mapped = |v: u8| map.map_or(v, |lut| lut[usize::from(v)]);
    for (y, row) in plane.chunks_mut(w as usize).enumerate() {
        job.check()?;
        let ly = y as i64 + origin.1;
        for (x, v) in row.iter_mut().enumerate() {
            let s = *v;
            if s == 0 {
                continue;
            }
            let u = noise_unit(stream, x as i64 + origin.0, ly);
            let noised = if NOISE_AFTER_CONTOUR {
                noise_value(mapped(s), amount, u)
            } else {
                mapped(noise_value(s, amount, u))
            };
            *v = noised.min(cap[usize::from(s)]);
        }
    }
    Ok(())
}
