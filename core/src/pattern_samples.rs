//! KERNEL: a pattern tile's NATIVE samples (`designs/pattern-tiles.md`) —
//! the numbers a tile defined from a CMYK, 16-bit or 32-bit float document
//! keeps BESIDE its straight RGBA8 raster (`pattern_tile::PatternTile`).
//!
//! # The kinds
//!
//! | Kind | Texel | Range |
//! |---|---|---|
//! | `rgb16` | R, G, B, A as `u16` | the document's own 16-bit codes |
//! | `rgb32` | R, G, B, A as `f32` | linear light, colour finite within ±65504, alpha 0…1 |
//! | `cmyk16` | C, M, Y, K, A as `u16` | the document's own codes, 65535 = full ink |
//!
//! Row 0 at the top, `width × height` texels, the RGBA8 raster's order. The
//! RGBA8 raster stays on every tile: it is the swatch, and every document
//! that does not store these numbers reads it exactly as before.
//!
//! # Who reads them
//!
//! A document reads samples only of a kind it stores, VERBATIM — they are
//! never converted into another kind:
//!
//! * `rgb16` and `rgb32` build the RGB level ([`TileSamples::rgb_texels`]):
//!   an RGB or Indexed document at 8 or 16 bits reads code / 65535 (an
//!   `rgb32` value clamped to 0…1 by the sampler, as the RGBA8 raster's
//!   code / 255 is), a 32-bit document the value itself, light above white
//!   kept (`pattern_tile::PatternSampler::linear`). A Grayscale document
//!   reads them only while every texel is neutral (`gray_style`).
//! * `cmyk16` builds a CMYK document's ink level ([`TileSamples::ink`]),
//!   each texel's ink verbatim (an 8-bit CMYK document's paint stores codes
//!   off its 8-bit grid too); no RGB reader reads it.
//! * A Lab document, a Bitmap custom pattern and a bevel texture's height
//!   read the RGBA8 raster at every kind.
//!
//! # The codec
//!
//! The JSON's `native.data` (`style_pattern_fill`) is the little-endian bytes
//! of every component in texel order ([`TileSamples::to_le_bytes`],
//! [`TileSamples::from_le_bytes`]); a wrong kind, length or range refuses.
//! The `rgb32` range is a 32-bit float document's own stored range
//! (`float_document::FLOAT_RANGE_MAX`), so every sample a float composite
//! can hand Define Pattern is admitted and nothing larger is.
//!
//! The codec, the texels, the turn and the ink codes are Blood's (`blood/pattern_samples.blood`); the kinds, the
//! lengths and what is asked of a conversion are here.

use crate::blood;

/// The texels [`TileSamples::map_inks`] maps at a time.
const BATCH: usize = 64;

/// A tile's native samples (module doc), `width × height` texels.
#[derive(Clone, Debug, PartialEq)]
pub enum TileSamples {
    Rgb16(Vec<u16>),
    Rgb32(Vec<f32>),
    Cmyk16(Vec<u16>),
}

/// A sample kind's facts: its JSON name, its components per texel and its
/// bytes per component.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SampleKind {
    Rgb16,
    Rgb32,
    Cmyk16,
}

impl SampleKind {
    /// The kind named `name` in the JSON; `None` for any other.
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "rgb16" => Some(Self::Rgb16),
            "rgb32" => Some(Self::Rgb32),
            "cmyk16" => Some(Self::Cmyk16),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Rgb16 => "rgb16",
            Self::Rgb32 => "rgb32",
            Self::Cmyk16 => "cmyk16",
        }
    }

    /// Components per texel, alpha last.
    pub fn channels(self) -> usize {
        match self {
            Self::Rgb16 | Self::Rgb32 => 4,
            Self::Cmyk16 => 5,
        }
    }

    /// Bytes per component in the codec and in memory.
    pub fn width(self) -> usize {
        match self {
            Self::Rgb16 | Self::Cmyk16 => 2,
            Self::Rgb32 => 4,
        }
    }

    /// Decoded bytes per texel.
    pub fn texel_bytes(self) -> u64 {
        (self.channels() * self.width()) as u64
    }
}

impl TileSamples {
    pub fn kind(&self) -> SampleKind {
        match self {
            Self::Rgb16(_) => SampleKind::Rgb16,
            Self::Rgb32(_) => SampleKind::Rgb32,
            Self::Cmyk16(_) => SampleKind::Cmyk16,
        }
    }

    /// The number of components held.
    pub fn len(&self) -> usize {
        match self {
            Self::Rgb16(v) | Self::Cmyk16(v) => v.len(),
            Self::Rgb32(v) => v.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The decoded bytes these samples hold.
    pub fn bytes(&self) -> u64 {
        (self.len() * self.kind().width()) as u64
    }

    /// The address of the held components (the resource inventory's key).
    pub fn address(&self) -> usize {
        match self {
            Self::Rgb16(v) | Self::Cmyk16(v) => v.as_ptr() as usize,
            Self::Rgb32(v) => v.as_ptr() as usize,
        }
    }

    /// Every component, little-endian, in texel order (module doc's codec).
    pub fn to_le_bytes(&self) -> Vec<u8> {
        let mut out = vec![0; self.len() * self.kind().width()];
        match self {
            Self::Rgb16(v) | Self::Cmyk16(v) => blood::pattern_to_bytes16(v, &mut out),
            Self::Rgb32(v) => blood::pattern_to_bytes32(v, &mut out),
        };
        out
    }

    /// `bytes` read back as `kind` for `texels` texels: `Err` names what is
    /// wrong — a length other than `texels × kind.texel_bytes()`, or an
    /// `rgb32` component outside its range (module doc's table).
    pub fn from_le_bytes(
        kind: SampleKind,
        bytes: &[u8],
        texels: usize,
    ) -> Result<Self, &'static str> {
        let expected = texels
            .checked_mul(kind.texel_bytes() as usize)
            .ok_or("length")?;
        if bytes.len() != expected {
            return Err("length");
        }
        let count = texels * kind.channels();
        if kind == SampleKind::Rgb32 {
            let mut v = vec![0.0; count];
            if blood::pattern_from_bytes32(bytes, &mut v) != blood::DONE {
                return Err("range");
            }
            return Ok(Self::Rgb32(v));
        }
        let mut v = vec![0; count];
        blood::pattern_from_bytes16(bytes, &mut v);
        Ok(if kind == SampleKind::Rgb16 {
            Self::Rgb16(v)
        } else {
            Self::Cmyk16(v)
        })
    }

    /// The RGB level's texels, premultiplied unit R, G, B, A, and whether
    /// they reach beyond 0…1 (`rgb32`: the level is EXTENDED, module doc);
    /// `None` for `cmyk16`, which no RGB reader reads.
    pub fn rgb_texels(&self) -> Option<(Vec<[f32; 4]>, bool)> {
        let mut out = vec![[0.0; 4]; self.len() / 4];
        match self {
            Self::Rgb16(v) => {
                blood::pattern_texels16(v, &mut out);
                Some((out, false))
            }
            Self::Rgb32(v) => {
                blood::pattern_texels32(v, &mut out);
                Some((out, true))
            }
            Self::Cmyk16(_) => None,
        }
    }

    /// Texel `i` of a `cmyk16` tile: straight unit C, M, Y, K and alpha;
    /// `None` for an RGB kind or past the end.
    pub fn ink(&self, i: usize) -> Option<([f32; 4], f32)> {
        let Self::Cmyk16(v) = self else {
            return None;
        };
        let t = v.get(i * 5..i * 5 + 5)?;
        let mut out = [0.0; 5];
        blood::pattern_ink(t, &mut out);
        let [c, m, y, k, a] = out;
        Some(([c, m, y, k], a))
    }

    /// Whether an RGB reader would read a colour here: some `rgb16` or
    /// `rgb32` texel whose R, G and B differ (`gray_style`'s question). A
    /// `cmyk16` tile answers false: an RGB reader never reads it.
    pub fn coloured(&self) -> bool {
        let mut out = false;
        match self {
            Self::Rgb16(v) => {
                blood::pattern_coloured16(v, &mut out);
            }
            Self::Rgb32(v) => {
                blood::pattern_coloured32(v, &mut out);
            }
            Self::Cmyk16(_) => {}
        }
        out
    }

    /// These samples with texel `i` taken from texel `order[i]`: an exact
    /// turn or flip (`reference_point::turned_tile`, whose index raster comes
    /// from the one pixel implementation, `ops::rotate*` and `ops::flip_*`).
    /// `None` when an index lies past the end.
    pub fn permuted(&self, order: &[usize]) -> Option<Self> {
        let (n, mut found) = (self.kind().channels(), false);
        let codes = |v: &[u16], found: &mut bool| {
            let mut out = vec![0; order.len() * n];
            blood::pattern_permuted16(v, order, n, &mut out, found);
            out
        };
        let turned = match self {
            Self::Rgb16(v) => Self::Rgb16(codes(v, &mut found)),
            Self::Cmyk16(v) => Self::Cmyk16(codes(v, &mut found)),
            Self::Rgb32(v) => {
                let mut out = vec![0.0; order.len() * n];
                blood::pattern_permuted32(v, order, n, &mut out, &mut found);
                Self::Rgb32(out)
            }
        };
        found.then_some(turned)
    }

    /// A `cmyk16` tile with each texel's ink mapped by `f` (unit C, M, Y, K
    /// in and out, alpha kept, each output component rounded to the nearest
    /// code); any other kind unchanged. Convert to Profile's leg
    /// (`cmyk_profile::converted_inks`).
    pub fn map_inks(
        &self,
        f: &mut dyn FnMut([u16; 4]) -> Result<[f32; 4], String>,
    ) -> Result<Self, String> {
        let Self::Cmyk16(v) = self else {
            return Ok(self.clone());
        };
        let texels = v.as_chunks::<5>().0;
        let mut out = vec![0; texels.len() * 5];
        // `f` is asked for a batch of texels, in order, before their codes are written.
        for (texels, out) in texels.chunks(BATCH).zip(out.chunks_mut(5 * BATCH)) {
            let mut inks = [[0.0; 4]; BATCH];
            for (ink, t) in inks.iter_mut().zip(texels) {
                *ink = f([t[0], t[1], t[2], t[3]])?;
            }
            blood::pattern_ink_codes(&inks[..texels.len()], texels, out);
        }
        Ok(Self::Cmyk16(out))
    }
}
