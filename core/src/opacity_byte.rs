//! BYTE Opacity and Fill (#2, measured against Photoshop): below 32 bits a
//! layer's Opacity and Fill composite at `code / 255`, never at the exact
//! unit value the layer stores.
//!
//! The evidence (`scripts/photoshop-probe/effects_578_take.py`, its RECORDED
//! section): stroke-composite-578 take1's 16-bit interior of a rect at a 50 %
//! Fill reads 151.093 / 207.304 / 167.148, which 128 / 255 predicts (151.094 /
//! 207.314 / 167.157) and an exact 0.5 does not (151.5); at 30 % it reads
//! 192.479, which 77 / 255 predicts (192.494). Fitted offline over that take's
//! Fill rows and cmyk-blend-547 take1's opacity-50 rows, the byte rounded half
//! up won every cell (Fill and Opacity at 8 and 16 bits) against the exact
//! value and the truncated byte.
//!
//! What reads it: every 8-bit, 16-bit and CMYK composite path quantizes a
//! layer's, group's or clip base's opacity and a style's Fill here, and every
//! predicate on them (`< 1`, `> 0`, `>= 1`) reads the same quantized value, so
//! the regional renderer decides exactly what the full one composites. 32-bit
//! float composites the exact value (`composite(…, true)`). The stored value
//! never changes: only composites and the PSD bytes (`code`, so the byte
//! written is the byte composited) read it. Effect opacities are untouched.
//!
//! Where the Fill and the Opacity scale the same contribution together, the
//! product of the two bytes is itself rounded to a byte ([`joint`], fitted
//! on effects-578 take1's `both_50`).
//!
//! Fill and Opacity quantize identically, which keeps
//! `style_composite::composite_pixels_into`'s identity: a Fill edit and an
//! opacity edit of the same value composite byte for byte alike.
//!
//! The kernel is Blood's (`blood/opacity_byte.blood`, under the same names); this module is its Rust
//! face.

use crate::blood;

/// The byte for a unit opacity or Fill: `floor(v·255 + 0.5 + slack)` on the
/// sanitized value widened to f64. Idempotent on `n/255`.
pub fn code(unit: f32) -> u8 {
    let mut out = 0;
    blood::opacity_code(unit, &mut out);
    out
}

/// The unit value a composite below 32 bits reads: `code(unit) / 255`.
pub fn quantized(unit: f32) -> f32 {
    composite(unit, false)
}

/// The unit value a composite reads: exact (sanitized) when `float` (32-bit
/// float), else [`quantized`].
pub fn composite(unit: f32, float: bool) -> f32 {
    let mut out = 0.0;
    blood::opacity_composite(unit, float, &mut out);
    out
}

/// The ONE weight where a Fill and an Opacity scale the same contribution in
/// one product — a layer's own pixels composited straight onto the
/// backdrop: below 32 bits the product of the two bytes rounded to a byte
/// again, in a float scene the exact product. `fill` and `opacity` are the values a composite
/// already reads ([`composite`]).
pub fn joint(fill: f32, opacity: f32, float: bool) -> f32 {
    let mut out = 0.0;
    blood::opacity_joint(fill, opacity, float, &mut out);
    out
}
