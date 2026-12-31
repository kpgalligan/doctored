//! KERNEL: Edit ▸ Define Pattern's tile from a 32-bit float composite, and
//! the native samples a defined tile keeps (`designs/pattern-tiles.md`).
//!
//! # The raster
//!
//! A pattern tile's raster is straight RGBA8 at every depth (`pattern_tile`),
//! and a 32-bit document reads a texel's code / 255 as LINEAR light (a
//! Pattern Overlay's and Fill…'s 32-bit rule). The float row of Define
//! Pattern's raster is therefore that reading's inverse: each linear
//! component, alpha included, clamped to 0…1 and rounded to the nearest code,
//! `round(255 · clamp(v, 0, 1))`, with no display curve and no tone map.
//! Every other depth and mode defines its raster through an existing
//! conversion (the clipboard payload's 8-bit form,
//! `dr_clipboard_payload_rgba8`).
//!
//! # The samples
//!
//! What the raster cannot hold, the tile keeps as native samples
//! (`pattern_samples`), so a fill in the same kind of document gives the
//! source back exactly: a CMYK composite ALWAYS keeps its ink (`cmyk16`; the
//! raster is sRGB, never ink); a 16-bit RGB or Gray composite keeps `rgb16`
//! unless every code is a multiple of 257 (an 8-bit code, which the raster
//! holds); a float composite keeps `rgb32` unless every component reads back
//! from its raster code exactly (`code / 255 == v`). The float samples are
//! the stored range's: NaN read as 0, a colour component held to ±65504 and
//! alpha to 0…1, as a float document holds them. A Lab composite keeps
//! none. So a pattern defined from 8-bit-representable pixels is the tile
//! it always was.
//!
//! The codes and the questions are Blood's (`blood/pattern_define.blood`).

use crate::blood;
use crate::pattern_samples::TileSamples;

/// `linear` (straight RGBA, linear light, one pixel per entry) as tile bytes
/// (module doc): four codes per pixel, a NaN component read as 0.
pub fn tile_from_linear(linear: &[[f32; 4]]) -> Vec<u8> {
    let mut out = vec![0; linear.len() * 4];
    blood::pattern_from_linear(linear, &mut out);
    out
}

/// A 16-bit RGB or Gray composite's samples (module doc): `None` when every
/// code is a multiple of 257.
pub fn samples_from_rgba16(pixels: &[[u16; 4]]) -> Option<TileSamples> {
    let mut needed = false;
    blood::pattern_needs_rgb16(pixels, &mut needed);
    needed.then(|| TileSamples::Rgb16(pixels.as_flattened().to_vec()))
}

/// A float composite's samples (module doc), each component held to the
/// stored range first: `None` when every one reads back from its raster
/// code exactly.
pub fn samples_from_linear(linear: &[[f32; 4]]) -> Option<TileSamples> {
    let (mut held, mut needed) = (vec![0.0; linear.len() * 4], false);
    blood::pattern_hold_linear(linear, &mut held, &mut needed);
    needed.then_some(TileSamples::Rgb32(held))
}

/// A CMYK composite's samples (module doc): its C, M, Y, K and alpha, always.
pub fn samples_from_cmyk(pixels: &[[u16; 5]]) -> TileSamples {
    TileSamples::Cmyk16(pixels.iter().flatten().copied().collect())
}
