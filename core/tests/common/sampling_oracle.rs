//! The Rust kernel `blood/sampling.blood` replaced, kept as its oracle: the core's own code as it stood.

use doctored_core::pixels::{FilterType, Rgba, RgbaImage};
use image::imageops;
use image::GenericImageView;

use crate::job_oracle::{reserved_vec, Job, JobContext};
use crate::sampling_gaussian_fast_oracle::BAND_ROWS;
use crate::sampling_walk_oracle::resize_into;

pub trait Unorm: Copy + Default + PartialEq {
    const MAX: f32;
    fn raw(self) -> f32;
    fn quantize(value: f32) -> Self;
}
impl Unorm for u8 {
    const MAX: f32 = 255.0;
    fn raw(self) -> f32 {
        f32::from(self)
    }
    fn quantize(value: f32) -> Self {
        quantize_coverage(value)
    }
}
impl Unorm for u16 {
    const MAX: f32 = 65535.0;
    fn raw(self) -> f32 {
        f32::from(self)
    }
    fn quantize(value: f32) -> Self {
        value.clamp(0.0, 65535.0).round() as u16
    }
}

pub const MAX_TAPS: usize = 6;

pub fn quantize_coverage(acc: f32) -> u8 {
    acc.clamp(0.0, 255.0).round() as u8
}

pub fn accumulate(acc: &mut [f32; 4], src: &[u8], weight: f32) {
    accumulate_unorm(acc, src, weight);
}

pub fn accumulate_unorm<T: Unorm>(acc: &mut [f32; 4], src: &[T], weight: f32) {
    accumulate_planes::<T, 4>(acc, src, weight);
}

pub fn accumulate_planes<T: Unorm, const C: usize>(acc: &mut [f32; C], src: &[T], weight: f32) {
    let a = src[C - 1].raw();
    let pm = weight * a * (1.0 / T::MAX);
    for c in 0..C - 1 {
        acc[c] += pm * src[c].raw();
    }
    acc[C - 1] += weight * a;
}

pub fn straight(acc: [f32; 4]) -> [u8; 4] {
    straight_unorm(acc)
}

pub fn straight_unorm<T: Unorm>(acc: [f32; 4]) -> [T; 4] {
    straight_planes::<T, 4>(acc)
}

pub fn straight_planes<T: Unorm, const C: usize>(acc: [f32; C]) -> [T; C] {
    let alpha = T::quantize(acc[C - 1]);
    if alpha == T::default() {
        return [T::default(); C];
    }
    let scale = T::MAX / acc[C - 1];
    let mut out = [alpha; C];
    for c in 0..C - 1 {
        out[c] = T::quantize(acc[c] * scale);
    }
    out
}

#[derive(Clone, Copy, Debug)]
pub struct ColorRange {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

pub fn accumulate_extended(acc: &mut [f32; 4], src: &[f32; 4], weight: f32) {
    let pm = weight * src[3];
    for c in 0..3 {
        acc[c] += pm * src[c];
    }
    acc[3] += weight * src[3];
}

pub const EXTENDED_ALPHA_FLOOR: f32 = 1.0 / 16_777_216.0;

pub fn straight_extended(acc: [f32; 4], range: &ColorRange) -> [f32; 4] {
    if acc[3].is_nan() || acc[3] < EXTENDED_ALPHA_FLOOR {
        return [0.0; 4];
    }
    [
        (acc[0] / acc[3]).clamp(range.min[0], range.max[0]),
        (acc[1] / acc[3]).clamp(range.min[1], range.max[1]),
        (acc[2] / acc[3]).clamp(range.min[2], range.max[2]),
        acc[3].min(1.0),
    ]
}

#[derive(Clone, Copy)]
pub enum Kernel {
    Bilinear,
    Bicubic,
    Lanczos3,
    Gaussian,
}

// Both arithmetic specializations expand the same polynomial/window formula.
macro_rules! kernel_weight {
    ($kind:expr, $t:expr, $pi:expr) => {{
        let x = ($t).abs();
        match $kind {
            Kernel::Bilinear => (1.0 - x).max(0.0),
            Kernel::Bicubic => {
                // Catmull-Rom (Mitchell with B = 0, C = 0.5): interpolating,
                // so an exact hit reproduces the source sample.
                if x < 1.0 {
                    ((1.5 * x - 2.5) * x) * x + 1.0
                } else if x < 2.0 {
                    ((-0.5 * x + 2.5) * x - 4.0) * x + 2.0
                } else {
                    0.0
                }
            }
            Kernel::Gaussian => (-2.0 * x * x).exp(),
            Kernel::Lanczos3 => {
                // sinc(x) * sinc(x/3), written to avoid 0/0 at the centre.
                if x < 1e-6 {
                    1.0
                } else if x < 3.0 {
                    let px = $pi * x;
                    3.0 * px.sin() * (px / 3.0).sin() / (px * px)
                } else {
                    0.0
                }
            }
        }
    }};
}

impl Kernel {
    pub fn radius(self) -> i64 {
        match self {
            Kernel::Bilinear => 1,
            Kernel::Bicubic => 2,
            Kernel::Lanczos3 | Kernel::Gaussian => 3,
        }
    }

    pub fn taps(self) -> usize {
        2 * self.radius() as usize
    }

    pub fn weight(self, t: f32) -> f32 {
        kernel_weight!(self, t, std::f32::consts::PI)
    }
    pub fn weight_precise(self, t: f64) -> f64 {
        kernel_weight!(self, t, std::f64::consts::PI)
    }

    pub fn weights(self, s: f64, out: &mut [f32; MAX_TAPS]) -> i64 {
        self.normalized_weights(s, out, |distance| self.weight(distance as f32))
    }
    pub fn weights_precise(self, s: f64, out: &mut [f32; MAX_TAPS]) -> i64 {
        let mut precise = [0.0_f64; MAX_TAPS];
        let first =
            self.normalized_weights(s, &mut precise, |distance| self.weight_precise(distance));
        for (output, value) in out.iter_mut().zip(precise) {
            *output = value as f32;
        }
        first
    }
    pub fn weights_f64(self, s: f64, out: &mut [f64; MAX_TAPS]) -> i64 {
        self.normalized_weights(s, out, |distance| self.weight_precise(distance))
    }
    fn normalized_weights<N>(
        self,
        s: f64,
        out: &mut [N; MAX_TAPS],
        evaluate: impl Fn(f64) -> N,
    ) -> i64
    where
        N: Copy + Default + PartialEq + From<u8> + std::ops::AddAssign + std::ops::DivAssign,
    {
        // Index space: integers are pixel CENTRES.
        let p = s - 0.5;
        let base = p.floor();
        let lead = self.radius() - 1;
        let mut sum = N::default();
        for (t, w) in out.iter_mut().enumerate().take(self.taps()) {
            *w = evaluate(p - (base + t as f64 - lead as f64));
            sum += *w;
        }
        if sum != N::default() && sum != N::from(1) {
            for w in out.iter_mut().take(self.taps()) {
                *w /= sum;
            }
        }
        // `as` saturates, so an absurd coordinate simply lands out of bounds.
        (base as i64).saturating_sub(lead)
    }
}

pub fn resize_weights(
    kernel: Kernel,
    source: u32,
    target: u32,
    index: u32,
    weights: &mut Vec<f32>,
    job: JobContext<'_>,
) -> Result<u32, String> {
    let ratio = source as f32 / target as f32;
    let scale = ratio.max(1.0);
    let center = (index as f32 + 0.5) * ratio;
    let support = kernel.radius() as f32 * scale;
    let first = ((center - support).floor() as i64).clamp(0, i64::from(source) - 1) as u32;
    let end =
        ((center + support).ceil() as i64).clamp(i64::from(first) + 1, i64::from(source)) as u32;
    weights.clear();
    let mut sum = 0.0;
    for i in first..end {
        job.every(i as usize)?;
        let weight = kernel.weight((i as f32 - (center - 0.5)) / scale);
        weights.push(weight);
        sum += weight;
    }
    for weight in weights {
        *weight /= sum;
    }
    Ok(first)
}

pub fn resize_fields<const C: usize>(
    source: &[[f32; C]],
    source_size: (u32, u32),
    target_size: (u32, u32),
    job: JobContext<'_>,
) -> Result<Vec<[f32; C]>, String> {
    let mut out = vec![[0.0; C]; target_size.0 as usize * target_size.1 as usize];
    resize_into(
        source_size,
        target_size,
        Kernel::Bilinear,
        |i| source[i],
        |acc, sample, weight| {
            for c in 0..C {
                acc[c] += sample[c] * weight;
            }
        },
        |sample| sample,
        |i, sample| out[i] = sample,
        false,
        job,
    )?;
    Ok(out)
}

/// `src` as the `image` crate reads it.
fn lent(src: &RgbaImage) -> image::ImageBuffer<image::Rgba<u8>, &[u8]> {
    image::ImageBuffer::from_raw(src.width(), src.height(), src.as_raw().as_slice()).unwrap()
}

fn library_filter(filter: FilterType) -> imageops::FilterType {
    match filter {
        FilterType::Nearest => imageops::FilterType::Nearest,
        FilterType::Triangle => imageops::FilterType::Triangle,
        FilterType::CatmullRom => imageops::FilterType::CatmullRom,
        FilterType::Gaussian => imageops::FilterType::Gaussian,
        FilterType::Lanczos3 => imageops::FilterType::Lanczos3,
    }
}

pub fn resize(src: &RgbaImage, w: u32, h: u32, filter: FilterType) -> RgbaImage {
    if matches!(filter, FilterType::Nearest)
        || src.dimensions() == (w, h)
        || src.pixels().all(|p| p[3] == 255)
    {
        let made = imageops::resize(&lent(src), w, h, library_filter(filter));
        return RgbaImage::from_raw(w, h, made.into_raw()).unwrap();
    }
    let kernel = match filter {
        FilterType::Nearest => unreachable!(),
        FilterType::Triangle => Kernel::Bilinear,
        FilterType::CatmullRom => Kernel::Bicubic,
        FilterType::Gaussian => Kernel::Gaussian,
        FilterType::Lanczos3 => Kernel::Lanczos3,
    };
    let mut out = RgbaImage::new(w, h);
    resize_into(
        src.dimensions(),
        (w, h),
        kernel,
        |i| {
            src.get_pixel(i as u32 % src.width(), i as u32 / src.width())
                .0
        },
        |acc, sample, weight| accumulate(acc, &sample, weight),
        straight,
        |i, sample| out.put_pixel(i as u32 % w, i as u32 / w, Rgba(sample)),
        false,
        JobContext::new(&Job::default()),
    )
    .expect("uncancellable resize");
    out
}

struct PremultipliedView<'a> {
    image: &'a RgbaImage,
    top: u32,
    rows: u32,
}

impl GenericImageView for PremultipliedView<'_> {
    type Pixel = image::Rgba<f32>;

    fn dimensions(&self) -> (u32, u32) {
        (self.image.width(), self.rows)
    }

    fn get_pixel(&self, x: u32, y: u32) -> Self::Pixel {
        let mut acc = [0.0; 4];
        accumulate(&mut acc, &self.image.get_pixel(x, self.top + y).0, 1.0);
        image::Rgba(acc)
    }
}

pub fn blur(src: &RgbaImage, sigma: f32, job: JobContext<'_>) -> Result<RgbaImage, String> {
    let (w, h) = src.dimensions();
    let width = w as usize;
    let mut out: Vec<u8> = reserved_vec(src.as_raw().len())?;
    out.resize(src.as_raw().len(), 0);
    let total = f64::from(h.max(1));
    if w == 0 || h == 0 {
        // Nothing to filter; the image crate answers the same empty image.
    } else if sigma >= crate::sampling_gaussian_fast_oracle::LEGACY_FAST_SIGMA {
        let raw = src.as_raw();
        let read = |i: usize| {
            let mut acc = [0.0; 4];
            accumulate(&mut acc, &raw[i * 4..i * 4 + 4], 1.0);
            acc.map(|v| v / 255.0)
        };
        for start in (0..h).step_by(BAND_ROWS as usize) {
            let end = (start + BAND_ROWS).min(h);
            let low = crate::sampling_gaussian_fast_oracle::band(
                (w, h),
                f64::from(sigma),
                start..end,
                read,
                job.range(f64::from(start) / total, f64::from(end) / total),
            )?;
            let base = start as usize * width * 4;
            for (i, p) in low.iter().enumerate() {
                out[base + i * 4..base + i * 4 + 4]
                    .copy_from_slice(&straight(p.map(|v| v * 255.0)));
            }
        }
    } else {
        let opaque = src.pixels().all(|p| p[3] == 255);
        let halo = legacy_halo(sigma);
        for start in (0..h).step_by(BAND_ROWS as usize) {
            job.check()?;
            let end = (start + BAND_ROWS).min(h);
            let top = start.saturating_sub(halo);
            let bottom = end.saturating_add(halo).min(h);
            let skip = (start - top) as usize * width * 4;
            let kept = &mut out[start as usize * width * 4..end as usize * width * 4];
            if opaque {
                let low = imageops::blur(
                    &*imageops::crop_imm(&lent(src), 0, top, w, bottom - top),
                    sigma,
                );
                kept.copy_from_slice(&low.as_raw()[skip..skip + kept.len()]);
            } else {
                let view = PremultipliedView {
                    image: src,
                    top,
                    rows: bottom - top,
                };
                let low = imageops::blur(&view, sigma);
                let rows = &low.as_raw()[skip..skip + kept.len()];
                for (o, p) in kept
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(rows.as_chunks::<4>().0)
                {
                    o.copy_from_slice(&straight([p[0], p[1], p[2], p[3]]));
                }
            }
            job.report(f64::from(end) / total, 6)?;
        }
    }
    RgbaImage::from_raw(w, h, out).ok_or_else(|| "invalid blurred image dimensions".into())
}

pub fn fitted_blur(src: &RgbaImage, radius: f32, job: JobContext<'_>) -> Result<RgbaImage, String> {
    use crate::gaussian_blur_filter_oracle as filter;
    if !filter::runs(f64::from(radius)) {
        return blur(src, radius, job);
    }
    let (w, h) = src.dimensions();
    let width = w as usize;
    let mut out: Vec<u8> = reserved_vec(src.as_raw().len())?;
    out.resize(src.as_raw().len(), 0);
    let total = f64::from(h.max(1));
    let raw = src.as_raw();
    let read = |i: usize| {
        let mut acc = [0.0; 4];
        accumulate(&mut acc, &raw[i * 4..i * 4 + 4], 1.0);
        acc.map(|v| v / 255.0)
    };
    if w > 0 && h > 0 {
        for start in (0..h).step_by(BAND_ROWS as usize) {
            let end = (start + BAND_ROWS).min(h);
            let low = filter::band(
                (w, h),
                f64::from(radius),
                start..end,
                &crate::filter_kernels_oracle::SampleRange::Unit,
                read,
                job.range(f64::from(start) / total, f64::from(end) / total),
            )?;
            let base = start as usize * width * 4;
            for (i, p) in low.iter().enumerate() {
                out[base + i * 4..base + i * 4 + 4]
                    .copy_from_slice(&straight(p.map(|v| v * 255.0)));
            }
        }
    }
    RgbaImage::from_raw(w, h, out).ok_or_else(|| "invalid blurred image dimensions".into())
}

fn legacy_halo(sigma: f32) -> u32 {
    (4. * sigma + 4.).ceil() as u32
}
