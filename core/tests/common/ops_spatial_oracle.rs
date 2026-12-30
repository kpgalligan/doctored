//! The Rust kernels `blood/ops_spatial.blood` replaced, kept as its oracle: the core's own code as it stood: the frame, the combine steps, Tilt-Shift's radius, Box Blur and Add Grain. The other planes are their own modules' oracles.

use crate::blend_oracle::{LUMA_B, LUMA_G, LUMA_R};
use crate::filter_kernels_oracle::{straight, SampleRange};
use crate::job_oracle::{reserved_vec, JobContext};
use crate::render_clouds_oracle::clouds_combine;
use crate::rng_oracle::SplitMix64;
use crate::sampling_box_oracle::box_sum;
use crate::sampling_gaussian_oracle::gaussian_taps_in;
use crate::sampling_oracle::Unorm;
use crate::sampling_radial_oracle::Frame;

/// The combine steps by what they read: the five means, Surface Blur, Add Grain, the two Clouds, and the
/// planes that are the final sample.
#[derive(Clone, Copy, Debug)]
pub enum SpatialKernel {
    Mean,
    SurfaceBlur,
    AddGrain {
        amount: f64,
    },
    Clouds {
        foreground: [u8; 3],
        background: [u8; 3],
        difference: bool,
    },
    Sample,
}

pub const GRAIN_RMS_PER_AMOUNT: f64 = 0.001;

pub fn coverage_frame(dimensions: (u32, u32), weight: impl Fn(usize) -> u16) -> Option<Frame> {
    let (w, h) = dimensions;
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0_u32, 0_u32);
    let mut i = 0_usize;
    for y in 0..h {
        for x in 0..w {
            if weight(i) > 0 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
            i += 1;
        }
    }
    (x0 <= x1 && y0 <= y1).then(|| Frame {
        x: x0,
        y: y0,
        width: x1 - x0 + 1,
        height: y1 - y0 + 1,
    })
}

pub fn tilt_shift_radius(
    dimensions: (u32, u32),
    kernel: (u32, (f64, f64), f64, f64, f64),
) -> impl Fn(usize, usize) -> f64 {
    let (radius, center, angle, focus, transition) = kernel;
    let (w, h) = (f64::from(dimensions.0), f64::from(dimensions.1));
    let (cx, cy) = (center.0 * w, center.1 * h);
    let (sin, cos) = angle.to_radians().sin_cos();
    let (clear, ramp) = (focus * h, transition * h);
    move |x, y| {
        let d = ((x as f64 + 0.5 - cx) * sin + (y as f64 + 0.5 - cy) * cos).abs() - clear;
        let t = if ramp > 0.0 {
            (d / ramp).clamp(0.0, 1.0)
        } else if d > 0.0 {
            1.0
        } else {
            0.0
        };
        f64::from(radius) * t
    }
}

impl SpatialKernel {
    pub fn combine_in(&self, source: [f32; 4], sample: [f32; 4], range: &SampleRange) -> [f32; 4] {
        match *self {
            Self::Mean => {
                let mut out = straight(sample);
                if out[3] > 0.0 {
                    for (c, v) in out.iter_mut().take(3).enumerate() {
                        *v = range.resampled(c, f64::from(*v)) as f32;
                    }
                }
                if matches!(range, SampleRange::Extended { .. }) {
                    out[3] = out[3].min(1.0);
                }
                out
            }
            Self::SurfaceBlur => {
                if source[3] <= 0.0 {
                    return source;
                }
                [sample[0], sample[1], sample[2], source[3]]
            }
            Self::AddGrain { amount } => {
                if source[3] <= 0.0 {
                    return source;
                }
                let y = f64::from(LUMA_R) * f64::from(source[0])
                    + f64::from(LUMA_G) * f64::from(source[1])
                    + f64::from(LUMA_B) * f64::from(source[2]);
                // 4Y(1−Y) is 1 at mid-grey, where the RMS constant is stated,
                // and 0 at black and white: grain lives in the midtones, as on
                // film, and never lifts a black or dents a white.
                let delta = amount
                    * GRAIN_RMS_PER_AMOUNT
                    * f64::from(sample[0])
                    * 4.0
                    * y.clamp(0.0, 1.0)
                    * (1.0 - y.clamp(0.0, 1.0));
                let mut out = source;
                for c in out.iter_mut().take(3) {
                    *c = range.color(f64::from(*c) + delta) as f32;
                }
                out
            }
            Self::Clouds {
                foreground,
                background,
                difference,
            } => clouds_combine(source, sample[0], foreground, background, difference),
            Self::Sample => sample,
        }
    }
}

pub fn box_plane(
    read: impl Fn(usize) -> [f32; 4],
    dimensions: (u32, u32),
    radius: u32,
    floor: f64,
    job: JobContext<'_>,
) -> Result<Vec<[f32; 4]>, String> {
    let (w, h) = (dimensions.0 as usize, dimensions.1 as usize);
    let r = radius as usize;
    let premultiplied = |i: usize, c: usize| {
        let p = read(i);
        if c == 3 {
            f64::from(p[3])
        } else {
            f64::from(p[c]) * f64::from(p[3])
        }
    };
    let count = ((2 * r + 1) * (2 * r + 1)) as f64;
    // Below half a 16-bit code the mean alpha quantizes to transparent at
    // either depth, and that is also where the sliding sums' rounding drift
    // can be the size of the signal: dividing drift by drift would invent a
    // colour for a pixel nobody can see, so it is stored as transparent black.
    // `floor` is that half code (`SampleRange::alpha_floor`); a float layer
    // passes its own 2^-24, which is still far above the drift.
    // One binary64 sum lives at a time: alpha first, straight into the
    // output, then each colour channel written where the stored alpha is not
    // 0.0. That test is the floor test, because a mean at or above the floor
    // rounds to a positive f32, so the output is bit-identical to holding all
    // four sums at once.
    let alpha = box_sum(|i| premultiplied(i, 3), w, h, r, job)?;
    job.report(1.0 / 5.0, 6)?;
    let mut out = reserved_vec(w * h)?;
    for (i, a) in alpha.iter().enumerate() {
        job.every(i)?;
        let mean = a / count;
        out.push(if mean < floor {
            [0.0; 4]
        } else {
            [0.0, 0.0, 0.0, mean as f32]
        });
    }
    drop(alpha);
    for c in 0..3 {
        let sum = box_sum(|i| premultiplied(i, c), w, h, r, job)?;
        for (i, (pixel, s)) in out.iter_mut().zip(&sum).enumerate() {
            job.every(i)?;
            if pixel[3] != 0.0 {
                pixel[c] = (s / count) as f32;
            }
        }
        job.report((c + 2) as f64 / 5.0, 6)?;
    }
    Ok(out)
}

pub fn normal_at(seed: u64, x: usize, y: usize) -> f64 {
    let mut rng = SplitMix64::at(seed, x as u64, y as u64, 0);
    let scale = (1_u64 << 53) as f64;
    let u1 = ((rng.next_u64() >> 11) + 1) as f64 / scale;
    let u2 = (rng.next_u64() >> 11) as f64 / scale;
    (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos()
}

pub fn grain_plane(
    dimensions: (u32, u32),
    size: f64,
    roughness: f64,
    seed: u64,
    job: JobContext<'_>,
) -> Result<Vec<[f32; 4]>, String> {
    let (w, h) = (dimensions.0 as usize, dimensions.1 as usize);
    let n = w * h;
    let taps = gaussian_taps_in(size, false)?;
    let half = (taps.len() / 2) as i64;
    let mut noise: Vec<f32> = reserved_vec(n)?;
    for i in 0..n {
        job.every(i)?;
        noise.push(normal_at(seed, i % w, i / w) as f32);
    }
    job.report(0.3, 6)?;
    let mut horizontal: Vec<f32> = reserved_vec(n)?;
    for y in 0..h {
        job.check()?;
        for x in 0..w {
            let mut acc = 0.0_f64;
            for (j, weight) in taps.iter().enumerate() {
                let sx = (x as i64 + j as i64 - half).clamp(0, w as i64 - 1) as usize;
                acc += weight * f64::from(noise[y * w + sx]);
            }
            horizontal.push(acc as f32);
        }
    }
    job.report(0.6, 6)?;
    // A separable blur of unit white noise has variance (Σk²)², so dividing by
    // Σk² restores unit variance. The rough field is the white noise itself,
    // whose covariance with the blurred field is k[mid]²/Σk²; the mix is
    // renormalized by that, so every roughness has the same RMS and Amount
    // means one thing.
    let energy: f64 = taps.iter().map(|k| k * k).sum();
    let rough = roughness / 100.0;
    let smooth = 1.0 - rough;
    let mid = taps[half as usize];
    let norm = (smooth * smooth + rough * rough + 2.0 * rough * smooth * mid * mid / energy).sqrt();
    let mut out = reserved_vec(n)?;
    for y in 0..h {
        job.check()?;
        for x in 0..w {
            let mut acc = 0.0_f64;
            for (j, weight) in taps.iter().enumerate() {
                let sy = (y as i64 + j as i64 - half).clamp(0, h as i64 - 1) as usize;
                acc += weight * f64::from(horizontal[sy * w + x]);
            }
            let s = acc / energy;
            let z = f64::from(noise[y * w + x]);
            out.push([((smooth * s + rough * z) / norm) as f32, 0.0, 0.0, 0.0]);
        }
    }
    Ok(out)
}

pub fn spatial_bytes(
    raw: &[[u8; 4]],
    kernel: SpatialKernel,
    plane: &[[f32; 4]],
) -> Result<Vec<u8>, String> {
    let unit = |p: &[u8; 4]| p.map(|v| f32::from(v) / 255.0);
    let mut out: Vec<u8> = reserved_vec(raw.len() * 4)?;
    for (pixel, sample) in raw.iter().zip(plane) {
        let value = kernel.combine_in(unit(pixel), *sample, &SampleRange::Unit);
        if value.iter().any(|v| !v.is_finite()) {
            return Err("filter produced an invalid component".into());
        }
        out.extend_from_slice(&value.map(|v| u8::quantize(v * 255.0)));
    }
    Ok(out)
}

/// `grain_plane`'s last step on its own: the size and the roughness, and what the field blurred to, over one
/// draw of noise.
pub fn grain_mixed([size, roughness, acc]: [f64; 3], noise: f32) -> f64 {
    let taps = gaussian_taps_in(size, false).expect("taps");
    let energy: f64 = taps.iter().map(|k| k * k).sum();
    let rough = roughness / 100.0;
    let smooth = 1.0 - rough;
    let mid = taps[taps.len() / 2];
    let norm = (smooth * smooth + rough * rough + 2.0 * rough * smooth * mid * mid / energy).sqrt();
    let s = acc / energy;
    let z = f64::from(noise);
    (smooth * s + rough * z) / norm
}
