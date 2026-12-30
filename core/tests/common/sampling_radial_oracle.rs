//! The Rust kernel `blood/sampling_radial.blood` replaced, kept as its oracle: the core's own code as it stood, with `ops_spatial`'s frame.

use crate::filter_kernels_oracle::SampleRange;
use crate::job_oracle::{reserved_vec, JobContext};
use crate::rng_oracle::SplitMix64;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RadialMethod {
    Spin,
    Zoom,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RadialQuality {
    Draft,
    Good,
    Best,
}

pub const SPIN_RADIANS_PER_AMOUNT: f64 = std::f64::consts::PI / 180.0;
pub const ZOOM_SPAN_PER_AMOUNT: f64 = 0.005;
pub const RADIAL_DRAFT_SEED: u64 = 0x5241_4449_414C_4446;
pub const RADIAL_NEAREST_WORK_PER_SAMPLE: u64 = 33;
pub const RADIAL_BILINEAR_WORK_PER_SAMPLE: u64 = 37;

const PLAN_TILE: u32 = 64;

fn quality_terms(quality: RadialQuality) -> (bool, f64, u64) {
    match quality {
        RadialQuality::Draft => (false, 0.25, 16),
        RadialQuality::Good => (true, 1.0, 64),
        RadialQuality::Best => (true, 2.0, 128),
    }
}

fn length_per_radius(amount: u32, method: RadialMethod) -> f64 {
    match method {
        RadialMethod::Spin => f64::from(amount) * SPIN_RADIANS_PER_AMOUNT,
        RadialMethod::Zoom => f64::from(amount) * ZOOM_SPAN_PER_AMOUNT,
    }
}

fn sample_count(length: f64, density: f64, cap: u64) -> u64 {
    1 + ((length * density).ceil().max(0.0) as u64).min(cap)
}

pub fn radial_plan(
    dimensions: (u32, u32),
    amount: u32,
    method: RadialMethod,
    quality: RadialQuality,
    frame: Option<Frame>,
    cap: u64,
) -> Result<u64, String> {
    if !(1..=100).contains(&amount) {
        return Err("radial blur amount must be an integer in [1,100]".into());
    }
    let f = frame_or_plane(frame, dimensions)?;
    let (_, density, sample_cap) = quality_terms(quality);
    let per_sample = match quality {
        RadialQuality::Draft => RADIAL_NEAREST_WORK_PER_SAMPLE,
        _ => RADIAL_BILINEAR_WORK_PER_SAMPLE,
    };
    let per_radius = length_per_radius(amount, method);
    let corners = [
        (f64::from(f.x), f64::from(f.y)),
        (f64::from(f.x + f.width), f64::from(f.y)),
        (f64::from(f.x), f64::from(f.y + f.height)),
        (f64::from(f.x + f.width), f64::from(f.y + f.height)),
    ];
    let mut work = 0_u64;
    for ty in (f.y..f.y + f.height).step_by(PLAN_TILE as usize) {
        let th = PLAN_TILE.min(f.y + f.height - ty);
        for tx in (f.x..f.x + f.width).step_by(PLAN_TILE as usize) {
            let tw = PLAN_TILE.min(f.x + f.width - tx);
            let mut far = 0.0_f64;
            for (px, py) in [(tx, ty), (tx + tw, ty), (tx, ty + th), (tx + tw, ty + th)] {
                for (cx, cy) in corners {
                    far = far.max((f64::from(px) - cx).hypot(f64::from(py) - cy));
                }
            }
            let samples = sample_count(far * per_radius, density, sample_cap);
            work = work.saturating_add(
                (u64::from(tw) * u64::from(th))
                    .saturating_mul(samples)
                    .saturating_mul(per_sample),
            );
        }
        if work > cap {
            return Err("radial blur exceeds the bounded pixel-work limit".into());
        }
    }
    Ok(work)
}

#[inline(always)]
pub fn premultiplied(p: [f32; 4]) -> [f32; 4] {
    [p[0] * p[3], p[1] * p[3], p[2] * p[3], p[3]]
}

#[inline(always)]
pub fn sample(
    read: &impl Fn(usize) -> [f32; 4],
    (w, h): (usize, usize),
    (qx, qy): (f32, f32),
    interpolate: bool,
) -> [f32; 4] {
    let (wmax, hmax) = (w as i32 - 1, h as i32 - 1);
    if !interpolate {
        // The pixel whose square holds the point.
        let (x, y) = (
            (qx.floor() as i32).clamp(0, wmax),
            (qy.floor() as i32).clamp(0, hmax),
        );
        return premultiplied(read(y as usize * w + x as usize));
    }
    let (sx, sy) = (qx - 0.5, qy - 0.5);
    let (x0, y0) = (sx.floor(), sy.floor());
    let (fx, fy) = (sx - x0, sy - y0);
    let (x0, y0) = (x0 as i32, y0 as i32);
    let (xa, xb) = (x0.clamp(0, wmax) as usize, (x0 + 1).clamp(0, wmax) as usize);
    let (ya, yb) = (
        y0.clamp(0, hmax) as usize * w,
        (y0 + 1).clamp(0, hmax) as usize * w,
    );
    let (p00, p01) = (premultiplied(read(ya + xa)), premultiplied(read(ya + xb)));
    let (p10, p11) = (premultiplied(read(yb + xa)), premultiplied(read(yb + xb)));
    let (w00, w01) = ((1.0 - fx) * (1.0 - fy), fx * (1.0 - fy));
    let (w10, w11) = ((1.0 - fx) * fy, fx * fy);
    std::array::from_fn(|c| p00[c] * w00 + p01[c] * w01 + p10[c] * w10 + p11[c] * w11)
}

#[inline(always)]
pub fn sample_exact(
    read: &impl Fn(usize) -> [f32; 4],
    (w, h): (usize, usize),
    (qx, qy): (f64, f64),
    interpolate: bool,
) -> [f64; 4] {
    let (wmax, hmax) = (w as i64 - 1, h as i64 - 1);
    let at = |i: usize| premultiplied(read(i)).map(f64::from);
    if !interpolate {
        let (x, y) = (
            (qx.floor() as i64).clamp(0, wmax),
            (qy.floor() as i64).clamp(0, hmax),
        );
        return at(y as usize * w + x as usize);
    }
    let (sx, sy) = (qx - 0.5, qy - 0.5);
    let (x0, y0) = (sx.floor(), sy.floor());
    let (fx, fy) = (sx - x0, sy - y0);
    let (x0, y0) = (x0 as i64, y0 as i64);
    let (xa, xb) = (x0.clamp(0, wmax) as usize, (x0 + 1).clamp(0, wmax) as usize);
    let (ya, yb) = (
        y0.clamp(0, hmax) as usize * w,
        (y0 + 1).clamp(0, hmax) as usize * w,
    );
    let (p00, p01, p10, p11) = (at(ya + xa), at(ya + xb), at(yb + xa), at(yb + xb));
    let (w00, w01) = ((1.0 - fx) * (1.0 - fy), fx * (1.0 - fy));
    let (w10, w11) = ((1.0 - fx) * fy, fx * fy);
    std::array::from_fn(|c| p00[c] * w00 + p01[c] * w01 + p10[c] * w10 + p11[c] * w11)
}

fn path_step(method: RadialMethod, per_radius: f64, t: f64) -> (f64, f64) {
    match method {
        RadialMethod::Spin => {
            let (sin, cos) = (per_radius * (t - 0.5)).sin_cos();
            (cos, sin)
        }
        RadialMethod::Zoom => (1.0 + per_radius * (t - 0.5), 0.0),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn radial_plane(
    read: impl Fn(usize) -> [f32; 4],
    dimensions: (u32, u32),
    amount: u32,
    method: RadialMethod,
    quality: RadialQuality,
    center: (f64, f64),
    frame: Option<Frame>,
    range: &SampleRange,
    job: JobContext<'_>,
) -> Result<Vec<[f32; 4]>, String> {
    let f = frame_or_plane(frame, dimensions)?;
    let alpha_floor = range.alpha_floor();
    let exact = matches!(range, SampleRange::Extended { .. });
    let (w, h) = (dimensions.0 as usize, dimensions.1 as usize);
    let (interpolate, density, cap) = quality_terms(quality);
    let per_radius = length_per_radius(amount, method);
    let cx = f64::from(f.x) + center.0 * f64::from(f.width);
    let cy = f64::from(f.y) + center.1 * f64::from(f.height);
    let unit = (1_u64 << 53) as f64;
    // Good and Best place sample k of N at t = k/(N−1) for every pixel, so
    // each N's steps are computed once: row N holds N steps from N(N−1)/2.
    let steps: Vec<(f64, f64)> = if interpolate {
        (1..=cap + 1)
            .flat_map(|n| {
                (0..n).map(move |k| {
                    let t = if n == 1 {
                        0.5
                    } else {
                        k as f64 / (n - 1) as f64
                    };
                    path_step(method, per_radius, t)
                })
            })
            .collect()
    } else {
        Vec::new()
    };
    let mut out = reserved_vec(w * h)?;
    for y in 0..h {
        job.check()?;
        let inside_row = y >= f.y as usize && y < (f.y + f.height) as usize;
        for x in 0..w {
            let i = y * w + x;
            job.every(i)?;
            if !inside_row || x < f.x as usize || x >= (f.x + f.width) as usize {
                out.push(premultiplied(read(i)));
                continue;
            }
            let (dx, dy) = (x as f64 + 0.5 - cx, y as f64 + 0.5 - cy);
            let count = sample_count(dx.hypot(dy) * per_radius, density, cap);
            let mut acc = [0.0_f64; 4];
            for k in 0..count {
                let (a, b) = if interpolate {
                    steps[(count * (count - 1) / 2 + k) as usize]
                } else {
                    let mut jitter = SplitMix64::at(RADIAL_DRAFT_SEED, x as u64, y as u64, k);
                    let t = (k as f64 + (jitter.next_u64() >> 11) as f64 / unit) / count as f64;
                    path_step(method, per_radius, t)
                };
                let q = (cx + a * dx - b * dy, cy + b * dx + a * dy);
                let p = if exact {
                    sample_exact(&read, (w, h), q, interpolate)
                } else {
                    sample(&read, (w, h), (q.0 as f32, q.1 as f32), interpolate).map(f64::from)
                };
                for c in 0..4 {
                    acc[c] += p[c];
                }
            }
            let mean = acc.map(|v| v / count as f64);
            out.push(if mean[3] < alpha_floor {
                [0.0; 4]
            } else {
                mean.map(|v| v as f32)
            });
        }
        job.report((y + 1) as f64 / h as f64, 6)?;
    }
    Ok(out)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

pub fn frame_or_plane(frame: Option<Frame>, dimensions: (u32, u32)) -> Result<Frame, String> {
    let Some(f) = frame else {
        return Ok(Frame {
            x: 0,
            y: 0,
            width: dimensions.0,
            height: dimensions.1,
        });
    };
    if f.width == 0
        || f.height == 0
        || u64::from(f.x) + u64::from(f.width) > u64::from(dimensions.0)
        || u64::from(f.y) + u64::from(f.height) > u64::from(dimensions.1)
    {
        return Err("region must be a non-empty rectangle inside the image".into());
    }
    Ok(f)
}
