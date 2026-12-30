//! One multiresolution scalar blur schedule, shared by legacy byte styles and
//! typed masks. Byte resizes retain image's established rounding; float fields
//! use the existing cancellable triangle resampler with no quantization.
//!
//! The schedule is Blood's (`blood/plane_blur.blood`), which asks `blood_host` for the `image` crate's byte
//! resize; the plans are here.
use crate::blood;
use crate::gaussian_plane;
use crate::job_control::JobContext;
use crate::style_render::{downsample_factor, feather_radius, reduced_sigma};

/// The byte blur, polling `job` — the byte twin of [`floats`] (Phase
/// 13A-5a).
pub(crate) fn bytes_with_job(
    plane: &mut [u8],
    w: u32,
    h: u32,
    sigma: f32,
    job: JobContext<'_>,
) -> Result<(), String> {
    let answer = blood::plane_blur_u8(plane, w, h, sigma, blood::host(&job));
    if answer == blood::CANCELLED && !job.cancelled() {
        // Nothing asked it to stop, so the resize refused its samples.
        return Err("invalid scalar blur source".into());
    }
    blood::finished(answer)
}
pub(crate) fn floats(
    plane: &mut [f32],
    w: u32,
    h: u32,
    sigma: f32,
    job: JobContext<'_>,
) -> Result<(), String> {
    blood::finished(blood::plane_blur_f32(plane, w, h, sigma, blood::host(&job)))
}

/// Includes caller's full plane, extension, separable sampling intermediates,
/// returned upsample and Gaussian scratch. Every extended image is bounded.
pub(crate) fn float_plan(w: u32, h: u32, sigma: f32) -> Result<(u64, u64), String> {
    let factor = downsample_factor(sigma);
    let we = w
        .div_ceil(factor)
        .checked_mul(factor)
        .ok_or("scalar blur extent overflow")?;
    let he = h
        .div_ceil(factor)
        .checked_mul(factor)
        .ok_or("scalar blur extent overflow")?;
    let pixels = crate::precision_image::pixel_count(we, he)? as u64;
    let reduced = pixels / u64::from(factor).pow(2);
    let actual_sigma = if factor == 1 {
        sigma
    } else {
        reduced_sigma(sigma, factor)
    };
    let taps =
        u64::from(gaussian_plane::nearest_odd(feather_radius(actual_sigma) * 2.0 + 1.0).max(3));
    let work = pixels * 32 + reduced * 2 * taps;
    Ok((pixels * 32 + taps * 4 + 4096, work))
}

/// [`float_plan`]'s WORK figure alone — `float_plan` is the master formula
/// (the factor, the extent rounded up to it, the reduced plane, the actual
/// sigma, the taps, `pixels·32 + reduced·2·taps`) — INFALLIBLE: u64
/// saturating arithmetic throughout and no `pixel_count` refusal, so a work
/// term built on it can never add a refusal to a plan that admits the blur
/// (Phase 13A-5b-iii-b-2, the byte regional plan's mask term). Agrees with
/// `float_plan` on every extent `float_plan` admits.
pub(crate) fn float_work(w: u32, h: u32, sigma: f32) -> u64 {
    let factor = u64::from(downsample_factor(sigma));
    let we = u64::from(w).div_ceil(factor).saturating_mul(factor);
    let he = u64::from(h).div_ceil(factor).saturating_mul(factor);
    let pixels = we.saturating_mul(he);
    let reduced = pixels / factor.pow(2);
    let actual_sigma = if factor == 1 {
        sigma
    } else {
        reduced_sigma(sigma, factor as u32)
    };
    let taps =
        u64::from(gaussian_plane::nearest_odd(feather_radius(actual_sigma) * 2.0 + 1.0).max(3));
    pixels
        .saturating_mul(32)
        .saturating_add(reduced.saturating_mul(2).saturating_mul(taps))
}
