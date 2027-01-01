//! The Rust kernels `blood/ops_filters.blood` replaced, kept as its oracle: the core's own code as it stood.

use doctored_core::pixels::{Rgba, RgbaImage};

use crate::adjust_levels_oracle::LevelsStage;
use crate::adjust_math_oracle as adjust_math;
use crate::blend_oracle::{LUMA_B, LUMA_G, LUMA_R};
use crate::filter_kernels_oracle::SampleRange;
use crate::job_oracle::{reserved_vec, JobContext};
use crate::rng_oracle::SplitMix64;
use crate::sampling_oracle::EXTENDED_ALPHA_FLOOR;

pub fn hue_rotate_matrix(degrees: f32) -> [[f32; 3]; 3] {
    let (s, c) = degrees.to_radians().sin_cos();
    [
        [
            0.213 + c * 0.787 - s * 0.213,
            0.715 - c * 0.715 - s * 0.715,
            0.072 - c * 0.072 + s * 0.928,
        ],
        [
            0.213 - c * 0.213 + s * 0.143,
            0.715 + c * 0.285 + s * 0.140,
            0.072 - c * 0.072 - s * 0.283,
        ],
        [
            0.213 - c * 0.213 - s * 0.787,
            0.715 - c * 0.715 + s * 0.715,
            0.072 + c * 0.928 + s * 0.072,
        ],
    ]
}

pub fn hue_rotate(img: &RgbaImage, degrees: f32) -> Option<RgbaImage> {
    if !degrees.is_finite() {
        return None;
    }
    let m = hue_rotate_matrix(degrees);
    let mut out = img.clone();
    for px in out.pixels_mut() {
        let r = f32::from(px[0]) / 255.0;
        let g = f32::from(px[1]) / 255.0;
        let b = f32::from(px[2]) / 255.0;
        for (dst, row) in px.0.iter_mut().zip(&m) {
            let v = row[0] * r + row[1] * g + row[2] * b;
            *dst = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }
    Some(out)
}

pub fn levels_channels(
    img: &RgbaImage,
    black: [f32; 3],
    white: [f32; 3],
    gamma: [f32; 3],
) -> Option<RgbaImage> {
    let stages = [
        LevelsStage::input(black[0], white[0], gamma[0])?,
        LevelsStage::input(black[1], white[1], gamma[1])?,
        LevelsStage::input(black[2], white[2], gamma[2])?,
    ];
    let mut out = img.clone();
    for px in out.pixels_mut() {
        for (ch, stage) in px.0.iter_mut().zip(&stages) {
            *ch = (stage.apply8(f32::from(*ch) / 255.0) * 255.0).round() as u8;
        }
    }
    Some(out)
}

pub fn threshold(img: &RgbaImage, level: f32) -> Option<RgbaImage> {
    if !(0.0..=1.0).contains(&level) {
        return None;
    }
    let mut out = img.clone();
    for px in out.pixels_mut() {
        let rgb = [px[0], px[1], px[2]].map(|c| f32::from(c) / 255.0);
        let v = if adjust_math::threshold(rgb, level, 255) > 0.5 {
            255
        } else {
            0
        };
        px[0] = v;
        px[1] = v;
        px[2] = v;
    }
    Some(out)
}

pub fn posterize(img: &RgbaImage, levels: u32) -> Option<RgbaImage> {
    if !(2..=64).contains(&levels) {
        return None;
    }
    let mut out = img.clone();
    for px in out.pixels_mut() {
        for ch in px.0.iter_mut().take(3) {
            let t = adjust_math::posterize(f32::from(*ch) / 255.0, levels, 255);
            *ch = (t * 255.0).round() as u8;
        }
    }
    Some(out)
}

pub fn pixelate(img: &RgbaImage, block: u32) -> Option<RgbaImage> {
    if !(1..=1024).contains(&block) {
        return None;
    }
    let mut out = img.clone();
    if block == 1 {
        return Some(out);
    }
    let (w, h) = img.dimensions();
    for cy in (0..h).step_by(block as usize) {
        let cell_h = block.min(h - cy);
        for cx in (0..w).step_by(block as usize) {
            let cell_w = block.min(w - cx);
            // Integer accumulation is exact: c*a <= 65025 summed over at most
            // 1024*1024 pixels fits comfortably in u64.
            let mut sum_ca = [0u64; 3];
            let mut sum_a = 0u64;
            for y in cy..cy + cell_h {
                for x in cx..cx + cell_w {
                    let p = img.get_pixel(x, y);
                    let a = u64::from(p[3]);
                    sum_a += a;
                    for (s, ch) in sum_ca.iter_mut().zip(p.0) {
                        *s += u64::from(ch) * a;
                    }
                }
            }
            let count = u64::from(cell_w) * u64::from(cell_h);
            let mean = Rgba(pixelate_mean(sum_ca, sum_a, count).map(|v| v.round() as u8));
            for y in cy..cy + cell_h {
                for x in cx..cx + cell_w {
                    out.put_pixel(x, y, mean);
                }
            }
        }
    }
    Some(out)
}

pub fn noise(img: &RgbaImage, amount: f32, seed: u64) -> Option<RgbaImage> {
    if !(amount > 0.0 && amount <= 1.0) {
        return None;
    }
    let mut rng = SplitMix64::new(seed);
    let mut out = img.clone();
    for px in out.pixels_mut() {
        for ch in px.0.iter_mut().take(3) {
            let delta = noise_delta(&mut rng, amount);
            let v = f32::from(*ch) / 255.0 + delta;
            *ch = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }
    Some(out)
}

struct LumaPlane {
    w: usize,
    h: usize,
    data: Vec<f32>,
}

impl LumaPlane {
    fn new(img: &RgbaImage) -> Self {
        let (w, h) = img.dimensions();
        let data = img
            .pixels()
            .map(|p| {
                (LUMA_R * f32::from(p[0]) + LUMA_G * f32::from(p[1]) + LUMA_B * f32::from(p[2]))
                    / 255.0
            })
            .collect();
        LumaPlane {
            w: w as usize,
            h: h as usize,
            data,
        }
    }

    fn at(&self, x: i64, y: i64) -> f32 {
        let x = x.clamp(0, self.w as i64 - 1) as usize;
        let y = y.clamp(0, self.h as i64 - 1) as usize;
        self.data[y * self.w + x]
    }
}

const SOBEL_X: [[f32; 3]; 3] = [[-1.0, 0.0, 1.0], [-2.0, 0.0, 2.0], [-1.0, 0.0, 1.0]];

const SOBEL_Y: [[f32; 3]; 3] = [[-1.0, -2.0, -1.0], [0.0, 0.0, 0.0], [1.0, 2.0, 1.0]];

const EMBOSS: [[f32; 3]; 3] = [[-2.0, -1.0, 0.0], [-1.0, 1.0, 1.0], [0.0, 1.0, 2.0]];

pub fn edge_detect(img: &RgbaImage) -> RgbaImage {
    let (w, h) = img.dimensions();
    let luma = LumaPlane::new(img);
    let mut out = RgbaImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let mag = relief_value(false, |dx, dy| {
                luma.at(i64::from(x) + dx, i64::from(y) + dy)
            });
            let v = (mag * 255.0).round() as u8;
            out.put_pixel(x, y, Rgba([v, v, v, 255]));
        }
    }
    out
}

pub fn emboss(img: &RgbaImage) -> RgbaImage {
    let (w, h) = img.dimensions();
    let luma = LumaPlane::new(img);
    let mut out = RgbaImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let v = (relief_value(true, |dx, dy| luma.at(i64::from(x) + dx, i64::from(y) + dy))
                * 255.0)
                .round() as u8;
            out.put_pixel(x, y, Rgba([v, v, v, 255]));
        }
    }
    out
}

pub fn noise_delta(rng: &mut SplitMix64, amount: f32) -> f32 {
    (2.0 * rng.next_unit_f32() - 1.0) * amount
}

fn convolve3(kernel: &[[f32; 3]; 3], at: &impl Fn(i64, i64) -> f32) -> f32 {
    let mut sum = 0.0;
    for (y, row) in kernel.iter().enumerate() {
        for (x, k) in row.iter().enumerate() {
            sum += k * at(x as i64 - 1, y as i64 - 1);
        }
    }
    sum
}

pub fn sobel_gradient(at: impl Fn(i64, i64) -> f32) -> [f32; 2] {
    [convolve3(&SOBEL_X, &at), convolve3(&SOBEL_Y, &at)]
}

pub fn relief_value(emboss: bool, at: impl Fn(i64, i64) -> f32) -> f32 {
    relief_value_in(emboss, at, &SampleRange::Unit)
}

pub fn relief_value_in(emboss: bool, at: impl Fn(i64, i64) -> f32, range: &SampleRange) -> f32 {
    let value = if emboss {
        convolve3(&EMBOSS, &at) + 0.5
    } else {
        let [gx, gy] = sobel_gradient(at);
        (gx * gx + gy * gy).sqrt()
    };
    match range {
        SampleRange::Unit => value.clamp(0.0, 1.0),
        SampleRange::Extended { .. } => value,
    }
}

pub fn relief_plane(
    read: impl Fn(usize) -> [f32; 4],
    dimensions: (u32, u32),
    emboss: bool,
    range: &SampleRange,
    job: JobContext<'_>,
) -> Result<Vec<[f32; 4]>, String> {
    let (w, h) = dimensions;
    let n = w as usize * h as usize;
    let mut out = reserved_vec(n)?;
    for i in 0..n {
        job.every(i)?;
        let x = (i % w as usize) as i64;
        let y = (i / w as usize) as i64;
        let at = |dx: i64, dy: i64| {
            let px = (x + dx).clamp(0, i64::from(w) - 1);
            let py = (y + dy).clamp(0, i64::from(h) - 1);
            let p = read(py as usize * w as usize + px as usize);
            LUMA_R * p[0] + LUMA_G * p[1] + LUMA_B * p[2]
        };
        let value = f64::from(relief_value_in(emboss, at, range));
        let channel = |c: usize| range.display_bounded(c, value) as f32;
        out.push([channel(0), channel(1), channel(2), 1.]);
    }
    Ok(out)
}

pub fn pixelate_mean(sum_ca: [u64; 3], sum_a: u64, count: u64) -> [f64; 4] {
    pixelate_mean_f64(sum_ca.map(|v| v as f64), sum_a as f64, count as f64)
}

pub fn pixelate_mean_f64(sum_ca: [f64; 3], sum_a: f64, count: f64) -> [f64; 4] {
    if sum_a == 0.0 {
        return [0.0; 4];
    }
    [
        sum_ca[0] / sum_a,
        sum_ca[1] / sum_a,
        sum_ca[2] / sum_a,
        sum_a / count,
    ]
}

pub fn pixelate_plane_f32(
    read: impl Fn(usize) -> [f32; 4],
    dimensions: (u32, u32),
    block: u32,
    job: JobContext<'_>,
) -> Result<Vec<[f32; 4]>, String> {
    let (w, h) = dimensions;
    let n = w as usize * h as usize;
    let mut out = reserved_vec(n)?;
    out.resize(n, [0.0_f32; 4]);
    for cy in (0..h).step_by(block as usize) {
        for cx in (0..w).step_by(block as usize) {
            job.check()?;
            let ch = block.min(h - cy);
            let cw = block.min(w - cx);
            let mut sum_ca = [0.0_f64; 3];
            let mut sum_a = 0.0_f64;
            for y in cy..cy + ch {
                for x in cx..cx + cw {
                    let p = read(y as usize * w as usize + x as usize);
                    let a = f64::from(p[3]);
                    sum_a += a;
                    for c in 0..3 {
                        sum_ca[c] += f64::from(p[c]) * a;
                    }
                }
            }
            let mean = pixelate_mean_f64(sum_ca, sum_a, f64::from(cw) * f64::from(ch));
            let sample = if mean[3] < f64::from(EXTENDED_ALPHA_FLOOR) {
                [0.0; 4]
            } else {
                mean.map(|v| v as f32)
            };
            for y in cy..cy + ch {
                for x in cx..cx + cw {
                    out[y as usize * w as usize + x as usize] = sample;
                }
            }
        }
    }
    Ok(out)
}

pub fn noise_relative(value: f32, delta: f32) -> f32 {
    (f64::from(value) * (1.0 + f64::from(delta))) as f32
}
