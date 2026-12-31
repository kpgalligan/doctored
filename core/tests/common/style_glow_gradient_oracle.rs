//! The Rust kernel `blood/style_glow_gradient.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::job_oracle::JobContext;
use crate::rng_oracle::SplitMix64;
use crate::style_gradient_oracle::gradient_color;
use doctored_core::style::GradientFill;

pub const GLOW_JITTER_SEED: u64 = 0x525A_4A49_5454_4552;

pub const GLOW_RAMP_SITE_AFTER_CONTOUR: bool = true;

pub const GLOW_RAMP_EDGE_FIRST: bool = true;

pub const GLOW_RAMP_ALPHA_GLOW: bool = false;

pub const GLOW_RAMP_ALPHA_MIN: bool = true;

pub const GLOW_RAMP_SMOOTH: bool = true;

pub const GLOW_RAMP_SMOOTH_OPACITY: bool = false;

pub const GLOW_CAP_BEFORE_CONTOUR: bool = true;

#[derive(Clone, Copy)]
pub enum JitterLaw {
    Spread(f32),
    #[allow(dead_code)]
    Resample,
}

pub const GLOW_JITTER_LAW: JitterLaw = JitterLaw::Spread(1.0);

#[derive(Clone, Copy)]
pub struct GlowCap<'a> {
    pub k: f64,
    pub plane: Option<&'a [u8]>,
}

pub fn glow_t(v: u8, jitter: f32, draw: &mut SplitMix64) -> f32 {
    let v = f32::from(v) / 255.0;
    let t = if GLOW_RAMP_EDGE_FIRST { 1.0 - v } else { v };
    if jitter.is_nan() || jitter <= 0.0 {
        return t;
    }
    let j = jitter.min(1.0);
    match GLOW_JITTER_LAW {
        JitterLaw::Spread(k) => {
            let u = draw.next_unit_f32();
            (t + j * k * (2.0 * u - 1.0)).clamp(0.0, 1.0)
        }
        JitterLaw::Resample => {
            let u = draw.next_unit_f32();
            let u2 = draw.next_unit_f32();
            if u < j {
                u2
            } else {
                t
            }
        }
    }
}

pub fn smooth_t(fill: &GradientFill, t: f32) -> f32 {
    let stops = &fill.stops;
    match crate::gradient_field_oracle::segment(stops.len(), t, |i| stops[i].position) {
        Some((i, j, f)) if i != j => {
            let (a, b) = (stops[i].position, stops[j].position);
            a + (b - a) * (f + 3.0 * f * f - 2.0 * f * f * f) / 2.0
        }
        _ => t,
    }
}

pub fn opacity_at(fill: &GradientFill, t: f32) -> f64 {
    let (_, a) = gradient_color(fill, t);
    if a.is_finite() {
        f64::from(a.clamp(0.0, 1.0))
    } else {
        0.0
    }
}

#[allow(clippy::too_many_arguments)]
pub fn ramp_field_with_job(
    plane: &mut [u8],
    source: Option<&[u8]>,
    w: u32,
    origin: (i64, i64),
    fill: &GradientFill,
    jitter: f32,
    stream: u64,
    cap: Option<GlowCap<'_>>,
    job: JobContext<'_>,
) -> Result<Vec<u16>, String> {
    let mut field = vec![0u16; plane.len()];
    if w == 0 {
        return Ok(field);
    }
    let wu = w as usize;
    for (y, row) in plane.chunks_mut(wu).enumerate() {
        job.check()?;
        let ly = y as i64 + origin.1;
        for (x, v) in row.iter_mut().enumerate() {
            if *v == 0 {
                continue;
            }
            let i = y * wu + x;
            let s = source.and_then(|src| src.get(i).copied()).unwrap_or(*v);
            let mut draw = SplitMix64::at(
                GLOW_JITTER_SEED,
                (x as i64 + origin.0) as u64,
                ly as u64,
                stream,
            );
            let t = glow_t(s, jitter, &mut draw);
            let smoothed = if GLOW_RAMP_SMOOTH {
                smooth_t(fill, t)
            } else {
                t
            };
            let code = (smoothed.clamp(0.0, 1.0) * 65535.0).round() as u16;
            field[i] = code;
            let a = if GLOW_RAMP_SMOOTH_OPACITY {
                // The stored parameter, as the colour reads it.
                opacity_at(fill, f32::from(code) / 65535.0)
            } else {
                opacity_at(fill, t)
            };
            *v = if GLOW_RAMP_ALPHA_GLOW {
                (f64::from(*v) * a).round()
            } else {
                let limit = cap.map_or(255.0, |cap| {
                    let v0 = cap.plane.and_then(|p| p.get(i).copied()).unwrap_or(*v);
                    (cap.k * f64::from(v0)).round().min(255.0)
                });
                if GLOW_RAMP_ALPHA_MIN {
                    (255.0 * a).min(limit).round()
                } else {
                    (limit * a).round()
                }
            }
            .clamp(0.0, 255.0) as u8;
        }
    }
    Ok(field)
}
