//! KERNEL: Oklab (Björn Ottosson, "A perceptual color space for image
//! processing", 2020) to and from LINEAR sRGB, the ONE Oklab in the core. It
//! imports nothing from the crate: the sRGB transfer pair is the caller's
//! (`adjust_math::srgb_to_linear` / `linear_to_srgb`), never a copy here.
//!
//! The forward is `lms = M1 · rgb`, `(L, a, b) = M2 · cbrt(lms)`; the inverse
//! is `lms' = M2⁻¹ · (L, a, b)`, `rgb = M1⁻¹ · lms'³`, with Ottosson's
//! published matrices AND his published inverses (not inverses computed
//! here), so the numbers are the ones every other implementation of the
//! space carries. The arithmetic is f32; the constants are written with the
//! published digits (as f64, so no digit is dropped in the source) and
//! rounded to f32 where they are used.
//!
//! The first caller is the Gradient Map's Perceptual method
//! (`adjust_map`'s module doc): the Perceptual interpolation is the Classic
//! law over the stops' Oklab values, as measured against Photoshop.
//!
//! The kernel is Blood's (`blood/oklab.blood`, under the same names); this module is its Rust
//! face.

/// A LINEAR sRGB triple to Oklab (L, a, b): white is (1, 0, 0). `cbrt` is
/// odd, so a negative LMS (an out-of-gamut input) stays finite.
pub fn linear_to_oklab(rgb: [f32; 3]) -> [f32; 3] {
    let mut out = [0.0; 3];
    crate::blood::oklab(&rgb, false, &mut out);
    out
}

/// Oklab (L, a, b) back to LINEAR sRGB, the inverse of [`linear_to_oklab`]
/// within f32 rounding. An Oklab point between in-gamut colours may land a
/// little outside [0, 1]: the caller's encode clamps.
pub fn oklab_to_linear(lab: [f32; 3]) -> [f32; 3] {
    let mut out = [0.0; 3];
    crate::blood::oklab(&lab, true, &mut out);
    out
}
