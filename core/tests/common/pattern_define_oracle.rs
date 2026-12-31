//! The Rust kernel `blood/pattern_define.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::pattern_samples_oracle::TileSamples;

/// `float_document::FLOAT_RANGE_MAX`.
const FLOAT_RANGE_MAX: f32 = 65504.0;

/// `linear` (straight RGBA, linear light, one pixel per entry) as tile bytes
/// (module doc): four codes per pixel, a NaN component read as 0.
pub fn tile_from_linear(linear: &[[f32; 4]]) -> Vec<u8> {
    linear.iter().flat_map(|pixel| pixel.map(code)).collect()
}

/// One component's code: `round(255 · clamp(v, 0, 1))`, NaN as 0.
fn code(v: f32) -> u8 {
    if v.is_nan() {
        return 0;
    }
    (f64::from(v).clamp(0.0, 1.0) * 255.0).round() as u8
}

/// A 16-bit RGB or Gray composite's samples (module doc): `None` when every
/// code is a multiple of 257.
pub fn samples_from_rgba16(pixels: &[[u16; 4]]) -> Option<TileSamples> {
    pixels
        .iter()
        .flatten()
        .any(|c| !c.is_multiple_of(257))
        .then(|| TileSamples::Rgb16(pixels.iter().flatten().copied().collect()))
}

/// A float composite's samples (module doc), each component held to the
/// stored range first: `None` when every one reads back from its raster
/// code exactly.
pub fn samples_from_linear(linear: &[[f32; 4]]) -> Option<TileSamples> {
    let held: Vec<f32> = linear
        .iter()
        .flat_map(|pixel| {
            let colour = |v: f32| {
                if v.is_nan() {
                    0.0
                } else {
                    v.clamp(-FLOAT_RANGE_MAX, FLOAT_RANGE_MAX)
                }
            };
            let alpha = |v: f32| if v.is_nan() { 0.0 } else { v.clamp(0.0, 1.0) };
            [
                colour(pixel[0]),
                colour(pixel[1]),
                colour(pixel[2]),
                alpha(pixel[3]),
            ]
        })
        .collect();
    held.iter()
        .any(|&v| f32::from(code(v)) / 255.0 != v)
        .then_some(TileSamples::Rgb32(held))
}

/// A CMYK composite's samples (module doc): its C, M, Y, K and alpha, always.
pub fn samples_from_cmyk(pixels: &[[u16; 5]]) -> TileSamples {
    TileSamples::Cmyk16(pixels.iter().flatten().copied().collect())
}
