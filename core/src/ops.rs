//! Pure image operations on RGBA8 buffers. Every function returns a new
//! buffer and never mutates its input. No unsafe code here.
//!
//! byte Invert is `ops::invert` behind `dr_image_invert` (RGB → 255 − c on encoded bytes, straight
//! alpha and latent RGB kept, no ICC).
//!
//! The byte loops are Blood's (`blood/ops.blood`); the turns, the flips and the crop are
//! [`pixels`](crate::pixels)'.

use crate::blood;
use crate::doc::MAX_PIXELS;
use crate::pixels::{self, FilterType, RgbaImage};

pub(crate) fn rotate90(img: &RgbaImage) -> RgbaImage {
    pixels::rotate90(img)
}

pub(crate) fn rotate180(img: &RgbaImage) -> RgbaImage {
    pixels::rotate180(img)
}

pub(crate) fn rotate270(img: &RgbaImage) -> RgbaImage {
    pixels::rotate270(img)
}

pub(crate) fn flip_horizontal(img: &RgbaImage) -> RgbaImage {
    pixels::flip_horizontal(img)
}

pub(crate) fn flip_vertical(img: &RgbaImage) -> RgbaImage {
    pixels::flip_vertical(img)
}

/// Returns `None` if the rect is empty or not fully inside the image
/// (including on u32 overflow of `x + w` / `y + h`).
pub(crate) fn crop(img: &RgbaImage, x: u32, y: u32, w: u32, h: u32) -> Option<RgbaImage> {
    if w == 0 || h == 0 {
        return None;
    }
    let (iw, ih) = img.dimensions();
    let x_end = x.checked_add(w)?;
    let y_end = y.checked_add(h)?;
    if x_end > iw || y_end > ih {
        return None;
    }
    Some(pixels::crop(img, x, y, w, h))
}

/// Returns `None` if either dimension is zero or the target exceeds
/// [`MAX_PIXELS`].
pub(crate) fn resize(img: &RgbaImage, w: u32, h: u32, filter: FilterType) -> Option<RgbaImage> {
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > MAX_PIXELS {
        return None;
    }
    Some(crate::sampling::resize(img, w, h, filter))
}

/// Applies brightness, then contrast, then saturation, per pixel in
/// normalized [0, 1] space. Each control is clamped to [-1, 1]; 0 is the
/// identity. Alpha is untouched.
pub(crate) fn adjust(
    img: &RgbaImage,
    brightness: f32,
    contrast: f32,
    saturation: f32,
) -> RgbaImage {
    let mut out = img.clone();
    blood::ops_adjust(out.samples_mut(), brightness, contrast, saturation);
    out
}

pub(crate) fn grayscale(img: &RgbaImage) -> RgbaImage {
    let mut out = img.clone();
    blood::ops_grayscale(out.samples_mut());
    out
}

/// The byte inversion (RGB → 255 − c, alpha untouched); `adjust.rs`'s float Invert is its twin.
pub(crate) fn invert(img: &RgbaImage) -> RgbaImage {
    let mut out = img.clone();
    blood::ops_invert(out.samples_mut());
    out
}

pub(crate) fn sepia(img: &RgbaImage) -> RgbaImage {
    let mut out = img.clone();
    blood::ops_sepia(out.samples_mut());
    out
}

/// Composite mode, mirroring `DrCompositeMode` in the C header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CompositeMode {
    Over,
    Erase,
}

impl CompositeMode {
    /// Maps a raw `DrCompositeMode` value coming across the FFI.
    pub(crate) fn from_c(value: i32) -> Option<Self> {
        match value {
            0 => Some(CompositeMode::Over),
            1 => Some(CompositeMode::Erase),
            _ => None,
        }
    }
}

/// Multiplies each pixel's alpha by a full-frame u8 coverage mask (`mask`,
/// row-major, one byte per pixel — the selection convention: 0 hides, 255
/// keeps, intermediate values scale proportionally, so an anti-aliased or
/// feathered edge fades out across the fringe). The keep-side twin of
/// `DrDocument::clear_selection`, and the same integer rounding: only ALPHA
/// scales (pixels are straight alpha, so scaling color would darken the
/// surviving fringe); where the scaled alpha lands on 0 the color drops too.
/// Full-coverage (255) pixels pass through byte-for-byte — an all-255 mask
/// returns an identical copy, like a full-image `crop` — so an already
/// transparent pixel keeps its latent color there, and only there.
///
/// Returns `None` if `mask` is not exactly `width * height` bytes.
pub(crate) fn apply_mask(img: &RgbaImage, mask: &[u8]) -> Option<RgbaImage> {
    let (w, h) = img.dimensions();
    let expected = (w as usize).checked_mul(h as usize)?;
    if mask.len() != expected {
        return None;
    }
    let mut out = img.clone();
    blood::ops_apply_mask(out.samples_mut(), mask);
    Some(out)
}

/// Gaussian blur for [`sharpen`], uncontrolled. Returns `None` if `sigma` is
/// not finite, not positive or above `sampling_gaussian_fast::MAX_SIGMA`
/// (1000), the largest σ the radius-independent filter runs as asked, or if
/// `sampling::blur` cannot allocate.
pub(crate) fn blur(img: &RgbaImage, sigma: f32) -> Option<RgbaImage> {
    if !sigma.is_finite() || sigma <= 0.0 || sigma > crate::sampling_gaussian_fast::MAX_SIGMA {
        return None;
    }
    crate::sampling::blur(img, sigma, crate::job_control::JobContext::NONE).ok()
}

/// Unsharp-mask sharpen with `amount` clamped to (0, 5] and threshold 0.
/// Returns `None` if `amount` is not finite or not positive.
pub(crate) fn sharpen(img: &RgbaImage, amount: f32) -> Option<RgbaImage> {
    if !amount.is_finite() || amount <= 0.0 {
        return None;
    }
    let blurred = blur(img, amount.min(5.0))?;
    let mut out = img.clone();
    // Preserve the existing threshold-zero formula (including alpha), but
    // route its Gaussian neighborhood through the shared alpha-correct blur.
    blood::ops_sharpen(out.samples_mut(), blurred.as_raw());
    Some(out)
}
