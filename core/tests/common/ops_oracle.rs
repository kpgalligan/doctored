//! The Rust loops `blood/ops.blood` replaced, kept as its oracle: the core's own code as it stood.

use doctored_core::pixels::RgbaImage;

use crate::blend_oracle::{LUMA_B, LUMA_G, LUMA_R};
use crate::job_oracle::{Job, JobContext};

pub fn adjust(img: &RgbaImage, brightness: f32, contrast: f32, saturation: f32) -> RgbaImage {
    let brightness = brightness.clamp(-1.0, 1.0);
    let contrast_slope = (1.0 + contrast.clamp(-1.0, 1.0)).max(0.0);
    let saturation_scale = (1.0 + saturation.clamp(-1.0, 1.0)).max(0.0);
    let mut out = img.clone();
    for px in out.pixels_mut() {
        let mut ch = [
            f32::from(px[0]) / 255.0,
            f32::from(px[1]) / 255.0,
            f32::from(px[2]) / 255.0,
        ];
        for v in &mut ch {
            *v += brightness;
            *v = (*v - 0.5) * contrast_slope + 0.5;
        }
        let luma = LUMA_R * ch[0] + LUMA_G * ch[1] + LUMA_B * ch[2];
        for v in &mut ch {
            *v = luma + (*v - luma) * saturation_scale;
        }
        for (dst, v) in px.0.iter_mut().zip(ch) {
            *dst = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }
    out
}

pub fn grayscale(img: &RgbaImage) -> RgbaImage {
    let mut out = img.clone();
    for px in out.pixels_mut() {
        let luma =
            (LUMA_R * f32::from(px[0]) + LUMA_G * f32::from(px[1]) + LUMA_B * f32::from(px[2]))
                .clamp(0.0, 255.0)
                .round() as u8;
        px[0] = luma;
        px[1] = luma;
        px[2] = luma;
    }
    out
}

pub fn invert(img: &RgbaImage) -> RgbaImage {
    let mut out = img.clone();
    for px in out.pixels_mut() {
        invert_pixel(&mut px.0);
    }
    out
}

pub fn invert_pixel(pixel: &mut [u8; 4]) {
    for c in pixel.iter_mut().take(3) {
        *c = 255 - *c;
    }
}

pub fn sepia(img: &RgbaImage) -> RgbaImage {
    let mut out = img.clone();
    for px in out.pixels_mut() {
        let r = f32::from(px[0]);
        let g = f32::from(px[1]);
        let b = f32::from(px[2]);
        px[0] = (0.393 * r + 0.769 * g + 0.189 * b).min(255.0).round() as u8;
        px[1] = (0.349 * r + 0.686 * g + 0.168 * b).min(255.0).round() as u8;
        px[2] = (0.272 * r + 0.534 * g + 0.131 * b).min(255.0).round() as u8;
    }
    out
}

pub fn apply_mask(img: &RgbaImage, mask: &[u8]) -> Option<RgbaImage> {
    let (w, h) = img.dimensions();
    let expected = (w as usize).checked_mul(h as usize)?;
    if mask.len() != expected {
        return None;
    }
    let mut out = img.clone();
    for (px, cov) in out.pixels_mut().zip(mask.iter()) {
        if *cov == 255 {
            continue;
        }
        // round(alpha * coverage / 255) in integers; the +127 is the half
        // step, and no product of two u8s can land exactly on a .5 tie
        // (255 is odd).
        let kept = u32::from(px.0[3]) * u32::from(*cov);
        let alpha = ((kept + 127) / 255) as u8;
        if alpha == 0 {
            // Fully hidden: remove all color too.
            px.0 = [0, 0, 0, 0];
        } else {
            px.0[3] = alpha;
        }
    }
    Some(out)
}

pub fn sharpen(img: &RgbaImage, amount: f32) -> Option<RgbaImage> {
    if !amount.is_finite() || amount <= 0.0 {
        return None;
    }
    let job = Job::default();
    let blurred = crate::sampling_oracle::blur(img, amount.min(5.0), JobContext::new(&job)).ok()?;
    let mut out = img.clone();
    // Preserve the existing threshold-zero formula (including alpha), but
    // route its Gaussian neighborhood through the shared alpha-correct blur.
    for (dst, low) in out.pixels_mut().zip(blurred.pixels()) {
        for c in 0..4 {
            dst[c] = (2 * i16::from(dst[c]) - i16::from(low[c])).clamp(0, 255) as u8;
        }
        if dst[3] == 0 {
            dst.0 = [0; 4];
        }
    }
    Some(out)
}
