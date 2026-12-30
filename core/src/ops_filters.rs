//! Additional pure filters: hue rotate, per-channel levels (the Auto
//! commands'), threshold, posterize, pixelate, noise, edge detect, emboss.
//! See include/doctored_core.h. The Levels dialog, `apply_filter` "levels"
//! and the levels adjustment layer run `adjust_levels` instead.
//!
//! Every function returns a new image and never mutates its input; invalid
//! arguments yield `None` (surfaced as NULL through the FFI). Color math is
//! f32 per channel, rounded and clamped back to u8; alpha passes through
//! untouched unless a filter's contract says otherwise.
//!
//! The selected-edit planes of Emboss / Edge Detect ([`relief_plane`]) and
//! Pixelate ([`pixelate_plane_f32`]), and Add Noise's float sample
//! ([`noise_relative`]), live here too; each states its 32-bit rule.
//!
//! The filters are Blood's (`blood/ops_filters.blood`); the refusals of their arguments are here.

use image::RgbaImage;

use crate::adjust_levels::LevelsStage;
use crate::blood;
use crate::blood_host::{Hosted, Pixels, Read};
use crate::filter_kernels::{zeros, SampleRange};
use crate::job_control::JobContext;
use crate::rng::SplitMix64;

/// The hueRotate matrix from the SVG filter effects specification, built
/// from cos/sin of `degrees` (no HSL round-trip). Shared with the
/// `hue_rotate` adjustment layer (`adjust`) so both produce the same colors.
pub(crate) fn hue_rotate_matrix(degrees: f32) -> [[f32; 3]; 3] {
    let mut out = [[0.0; 3]; 3];
    blood::hue_rotate_matrix(degrees, &mut out);
    out
}

/// Rotates hue by `degrees` using [`hue_rotate_matrix`]. Any finite angle
/// is accepted; returns `None` for NaN or infinite values. Alpha untouched.
pub(crate) fn hue_rotate(img: &RgbaImage, degrees: f32) -> Option<RgbaImage> {
    if !degrees.is_finite() {
        return None;
    }
    let mut out = img.clone();
    blood::hue_rotate(&mut out, degrees);
    Some(out)
}

/// Levels with a black point, white point and gamma PER channel (R, G, B):
/// each channel runs the input half of one `adjust_levels` stage
/// (`LevelsStage::input`) in its 8-bit form (`LevelsStage::apply8`: the
/// stage curve, `t^(1/gamma)` and its toe, on codes), so the Auto commands
/// that run it and a master-only levels adjustment with the triple repeated
/// produce the same bytes. `None` unless EVERY channel has
/// `0 <= black < white <= 1` and gamma in [0.1, 10] (NaN fails every
/// comparison). Alpha untouched.
pub(crate) fn levels_channels(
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
    blood::levels_channels(&mut out, &stages);
    Some(out)
}

/// Luma threshold: every color channel becomes 0 or 255 depending on whether
/// the pixel's 8-bit luma reaches `level` — the ONE kernel the adjustment
/// layer also runs (`adjust_math::threshold`). Requires `level` in
/// [0, 1]; alpha untouched.
pub(crate) fn threshold(img: &RgbaImage, level: f32) -> Option<RgbaImage> {
    if !(0.0..=1.0).contains(&level) {
        return None;
    }
    let mut out = img.clone();
    blood::threshold_bytes(&mut out, level);
    Some(out)
}

/// Reduces each color channel to `levels` values through the ONE
/// `adjust_math::posterize` (the 8-bit bins measured against Photoshop).
/// Requires `levels` in 2..=64; alpha untouched.
pub(crate) fn posterize(img: &RgbaImage, levels: u32) -> Option<RgbaImage> {
    if !(2..=64).contains(&levels) {
        return None;
    }
    let mut out = img.clone();
    blood::posterize_bytes(&mut out, levels);
    Some(out)
}

/// Mosaic of `block` x `block` cells anchored at (0, 0); partial edge cells
/// use their actual extent. Each cell becomes its ALPHA-WEIGHTED mean color
/// (`sum c*a / sum a`; a cell whose alpha sums to zero becomes fully
/// transparent black) with the plain mean alpha. Requires `block` in
/// 1..=1024; `block == 1` is the identity (still a fresh image).
pub(crate) fn pixelate(img: &RgbaImage, block: u32) -> Option<RgbaImage> {
    if !(1..=1024).contains(&block) {
        return None;
    }
    let mut out = img.clone();
    if block == 1 {
        return Some(out);
    }
    let (w, h) = (img.width() as usize, img.height() as usize);
    blood::pixelate_bytes(img, w, h, block as usize, &mut out);
    Some(out)
}

/// Additive uniform noise in [-amount, +amount] (normalized scale) per COLOR
/// channel, independent per channel, deterministic from `seed` (SplitMix64,
/// pixels visited in row-major order, channels r, g, b). Requires `amount`
/// in (0, 1]; alpha untouched.
pub(crate) fn noise(img: &RgbaImage, amount: f32, seed: u64) -> Option<RgbaImage> {
    if !(amount > 0.0 && amount <= 1.0) {
        return None;
    }
    let mut out = img.clone();
    blood::noise_bytes(&mut out, amount, seed);
    Some(out)
}

/// The two relief filters over bytes.
fn relief(img: &RgbaImage, emboss: bool) -> RgbaImage {
    let (w, h) = img.dimensions();
    let mut out = RgbaImage::new(w, h);
    blood::relief_bytes(img, w as usize, h as usize, emboss, &mut out);
    out
}

/// Sobel edge magnitude on the Rec. 709 luma plane, `sqrt(gx^2 + gy^2)`
/// clamped to [0, 1], rendered as opaque grayscale (r = g = b, alpha 255).
pub(crate) fn edge_detect(img: &RgbaImage) -> RgbaImage {
    relief(img, false)
}

/// Emboss: the 3x3 relief kernel `[[-2,-1,0],[-1,1,1],[0,1,2]]` applied to
/// the Rec. 709 luma plane plus a 0.5 bias, clamped to [0, 1], rendered as
/// opaque grayscale (r = g = b, alpha 255). Borders replicate.
pub(crate) fn emboss(img: &RgbaImage) -> RgbaImage {
    relief(img, true)
}

/// The next three of the shared deterministic deltas, for one pixel's red, green and blue; every
/// legacy and native RGB sample consumes one.
pub(crate) fn noise_deltas(rng: &mut SplitMix64, amount: f32) -> [f32; 3] {
    let mut out = [0.0; 3];
    blood::noise_deltas(rng.state(), amount, &mut out);
    out
}

/// The unclamped Sobel gradient `[gx, gy]` at the sample `at(0, 0)`, with
/// caller-owned sampling and edge policy. The one Sobel implementation: Find
/// Edges clamps its magnitude, the Magnetic Lasso's edge
/// strength (`edge_trace`) scales it per channel.
pub(crate) fn sobel_gradient(at: impl Fn(i64, i64) -> f32) -> [f32; 2] {
    let around: [f32; 9] = std::array::from_fn(|i| at(i as i64 % 3 - 1, i as i64 / 3 - 1));
    let mut out = [0.0; 2];
    blood::sobel_gradient(&around, &mut out);
    out
}

/// The relief plane (Emboss, or Edge Detect's Sobel magnitude) of the
/// straight samples `read` yields: the Rec. 709 luma of each 3×3
/// neighbourhood (clamped edges), the kernel's value as an opaque grey
/// `[v, v, v, 1]`, each channel finished with `range.display_bounded`. At
/// `Unit` that is the 16-bit plane `selected_filter` has always built.
///
/// Emboss and Edge Detect at 32 bits: the float route builds the plane on
/// the layer's DISPLAY-ENCODED copy (`display_encoding`), so the 0.5 grey
/// Emboss adds and the edge magnitude are display values, as at 16 bits:
/// the kernel's weights sum to 1, so a flat region embosses to its encoded
/// luma plus 0.5, and a flat black one to the display's mid-grey (linear
/// 0.2140 in sRGB), not to linear 0.5. The finish keeps an SDR layer inside 0…1 exactly as at 16 bits; only
/// content already above white or below zero can reach past it.
pub(crate) fn relief_plane(
    read: impl Fn(usize) -> [f32; 4],
    dimensions: (u32, u32),
    emboss: bool,
    range: &SampleRange,
    job: JobContext<'_>,
) -> Result<Vec<[f32; 4]>, String> {
    let (w, h) = (dimensions.0 as usize, dimensions.1 as usize);
    let mut out = zeros(w * h, [0.0; 4])?;
    let read = Read(read);
    let host = Hosted::<dyn Pixels>::new(&read);
    let answer = blood::relief_plane(
        w,
        h,
        emboss,
        &range.record(),
        &mut out,
        host.context(),
        blood::host(&job),
    );
    host.settle(answer)?;
    Ok(out)
}

/// Exact integer cell sums become straight mean RGB and mean alpha in caller
/// code units. Byte/native outputs choose their own final storage boundary.
pub(crate) fn pixelate_mean(sum_ca: [u64; 3], sum_a: u64, count: u64) -> [f64; 4] {
    let [r, g, b] = sum_ca;
    let mut out = [0.0; 4];
    blood::pixelate_mean(&[r, g, b, sum_a], count, &mut out);
    out
}

/// Pixelate over straight f32 samples: each `block`-square cell anchored at
/// (0, 0) (partial edge cells their actual extent) becomes its premultiplied
/// mean in binary64, alpha the plain mean; a mean
/// alpha below 2^-24 (`sampling::EXTENDED_ALPHA_FLOOR`) is transparent black,
/// as every float mean's is.
///
/// Pixelate at 32 bits runs on the STORED linear samples: a cell is the
/// light a coarser sensor would have recorded over it, so a highlight in a
/// cell lifts the whole cell by its share of energy. No colour is clamped.
pub(crate) fn pixelate_plane_f32(
    read: impl Fn(usize) -> [f32; 4],
    dimensions: (u32, u32),
    block: u32,
    job: JobContext<'_>,
) -> Result<Vec<[f32; 4]>, String> {
    let (w, h) = (dimensions.0 as usize, dimensions.1 as usize);
    let mut out = zeros(w * h, [0.0; 4])?;
    let read = Read(read);
    let host = Hosted::<dyn Pixels>::new(&read);
    let answer = blood::pixelate_plane(
        w,
        h,
        block as usize,
        &mut out,
        host.context(),
        blood::host(&job),
    );
    host.settle(answer)?;
    Ok(out)
}

/// Add Noise on one pixel's red, green and blue at 32 bits: `v·(1 + δ)` in binary64, with `δ` the
/// draw [`noise_deltas`] makes at every depth (the same stream, so a seed is
/// the same grain). Add Noise at 32 bits is RELATIVE in linear light: black
/// stays black and a highlight gets grain in proportion to its light, where
/// the 16-bit additive `v + δ` on display codes would vanish into a
/// highlight's headroom and swamp the shadows of a linear layer.
pub(crate) fn noise_relative(rgb: &mut [f32], rng: &mut SplitMix64, amount: f32) {
    blood::noise_relative(rng.state(), amount, rgb);
}
