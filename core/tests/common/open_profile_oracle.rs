//! The Rust `core/src/open_profile.rs` (the CMYK TIFF gate and the flat opens' samples), `core/src/dr_image.rs` and
//! `core/src/doc_preservation.rs` (a JPEG's pixels and density), `core/src/precision_preservation.rs` (the scans) and
//! `core/src/cmyk_export_ink.rs`, as Phase 4.17c replaced them.

use tiff::decoder::Decoder;
use tiff::tags::Tag;
use tiff::ColorType;

const MAX_PIXELS: u64 = 100_000_000;
pub const PLANAR_STRIPS: &str = "a planar CMYK TIFF needs one strip or tile set per sample";

/// How the first extra sample stores the transparency.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlphaKind {
    /// ExtraSamples 1: the inks are premultiplied by alpha.
    Associated,
    /// ExtraSamples 2: straight inks.
    Unassociated,
}

/// A CMYK TIFF as the gate describes it (`open_profile::cmyk_tiff_layout`).
#[derive(Clone, Copy, Debug)]
pub struct CmykTiffLayout {
    pub width: u32,
    pub height: u32,
    /// Bytes a sample: 1 or 2.
    pub bytes: u64,
    /// SamplesPerPixel, 4…56.
    pub samples: u16,
    /// PlanarConfiguration 2.
    pub planar: bool,
    pub alpha: Option<AlphaKind>,
    /// Extra samples past the four inks and the transparency, not read.
    pub extras: u16,
}

impl CmykTiffLayout {
    fn decoded_samples(&self) -> u64 {
        4 + u64::from(self.alpha.is_some())
    }

    pub fn decoded_bytes(&self) -> u64 {
        u64::from(self.width) * u64::from(self.height) * self.decoded_samples() * self.bytes
    }
}

pub fn image_tiff_limits(output_bytes: u64) -> tiff::decoder::Limits {
    let max_alloc = image::Limits::default().max_alloc.unwrap_or(u64::MAX);
    let intermediate = max_alloc.saturating_sub(output_bytes);
    let mut limits = tiff::decoder::Limits::default();
    limits.decoding_buffer_size = usize::try_from(max_alloc - intermediate).unwrap_or(usize::MAX);
    limits.intermediate_buffer_size = usize::try_from(intermediate).unwrap_or(usize::MAX);
    limits.ifd_value_size = limits.intermediate_buffer_size;
    limits
}

pub fn cmyk_tiff_layout<R: std::io::Read + std::io::Seek>(
    decoder: &mut Decoder<R>,
    path: &str,
) -> Result<CmykTiffLayout, String> {
    let fail = |what: String| format!("failed to decode {path}: {what}");
    let (w, h) = decoder.dimensions().map_err(|e| fail(e.to_string()))?;
    let pixels = u64::from(w) * u64::from(h);
    if w == 0 || h == 0 || pixels > MAX_PIXELS {
        return Err(fail(format!(
            "a {w} x {h} image is outside the {MAX_PIXELS}-pixel limit"
        )));
    }
    // `tiff`'s own colour type: CMYKA when the first extra sample is the
    // transparency (`cmyk_tiff_read`).
    let (depth, transparent): (u64, bool) =
        match decoder.colortype().map_err(|e| fail(e.to_string()))? {
            ColorType::CMYK(8) => (1, false),
            ColorType::CMYK(16) => (2, false),
            ColorType::CMYKA(8) => (1, true),
            ColorType::CMYKA(16) => (2, true),
            other => {
                return Err(fail(format!(
                    "{other:?} is not 8- or 16-bit CMYK this open converts"
                )))
            }
        };
    let samples: u16 = decoder
        .find_tag_unsigned(Tag::SamplesPerPixel)
        .map_err(|e| fail(e.to_string()))?
        .unwrap_or(1);
    if !(4..=56).contains(&samples) || (transparent && samples < 5) {
        return Err(fail(format!(
            "a CMYK image with {samples} samples per pixel is not read by this open"
        )));
    }
    let planar: u16 = decoder
        .find_tag_unsigned(Tag::PlanarConfiguration)
        .map_err(|e| fail(e.to_string()))?
        .unwrap_or(1);
    if !matches!(planar, 1 | 2) {
        return Err(fail(format!(
            "PlanarConfiguration {planar} is not a CMYK layout this open reads"
        )));
    }
    let first_extra: Option<u16> = decoder
        .find_tag_unsigned_vec::<u16>(Tag::ExtraSamples)
        .map_err(|e| fail(e.to_string()))?
        .and_then(|extras| extras.first().copied());
    let alpha = transparent.then(|| {
        if first_extra == Some(1) {
            AlphaKind::Associated
        } else {
            AlphaKind::Unassociated
        }
    });
    let layout = CmykTiffLayout {
        width: w,
        height: h,
        bytes: depth,
        samples,
        planar: planar == 2,
        alpha,
        extras: samples - 4 - u16::from(transparent),
    };
    // One strip or tile set a plane: `tiff` indexes a planar file's chunks
    // by plane, so a short offset list must refuse here, not in the decode.
    let rows = decoder
        .find_tag_unsigned::<u32>(Tag::RowsPerStrip)
        .map_err(|e| fail(e.to_string()))?;
    let tile = (
        decoder
            .find_tag_unsigned::<u32>(Tag::TileWidth)
            .map_err(|e| fail(e.to_string()))?,
        decoder
            .find_tag_unsigned::<u32>(Tag::TileLength)
            .map_err(|e| fail(e.to_string()))?,
    );
    let (chunks, offsets) = match tile {
        (Some(tw), Some(th)) if tw > 0 && th > 0 => (
            u64::from(w.div_ceil(tw)) * u64::from(h.div_ceil(th)),
            decoder
                .find_tag_unsigned_vec::<u64>(Tag::TileOffsets)
                .map_err(|e| fail(e.to_string()))?
                .map_or(0, |v| v.len() as u64),
        ),
        _ => (
            u64::from(h.div_ceil(rows.unwrap_or(h).clamp(1, h))),
            decoder
                .find_tag_unsigned_vec::<u64>(Tag::StripOffsets)
                .map_err(|e| fail(e.to_string()))?
                .map_or(0, |v| v.len() as u64),
        ),
    };
    let planes = if layout.planar {
        u64::from(layout.samples)
    } else {
        1
    };
    if offsets != chunks * planes {
        return Err(fail(if layout.planar {
            PLANAR_STRIPS.into()
        } else {
            format!("a CMYK TIFF with {offsets} strips or tiles needs {chunks}")
        }));
    }
    // The two limits `tiff` enforces under these exact limits: the output
    // buffer (decoder/mod.rs, `DecodingResult::new`) and each compressed
    // strip or tile (decoder/image.rs, `expand_chunk`).
    let bytes = layout.decoded_bytes();
    let limits = image_tiff_limits(bytes);
    let max = limits.decoding_buffer_size as u64;
    if bytes > max {
        return Err(fail(format!(
            "a {w} x {h} {}-bit CMYK image is {bytes} bytes, over the {max}-byte decode limit",
            8 * depth
        )));
    }
    let beside = limits.intermediate_buffer_size as u64;
    for tag in [Tag::StripByteCounts, Tag::TileByteCounts] {
        let counts: Vec<u64> = decoder
            .find_tag_unsigned_vec(tag)
            .map_err(|e| fail(e.to_string()))?
            .unwrap_or_default();
        if let Some(n) = counts.into_iter().find(|&n| n > beside) {
            return Err(fail(format!(
                "a {n}-byte strip or tile is over the {beside} bytes the decode leaves beside \
                 the image"
            )));
        }
    }
    Ok(layout)
}

/// One pixel of `cmyk_tiff_to_srgb8`: its memo key, its device values and its alpha.
pub fn ink(s: &[u16; 5], bytes: u64) -> (u64, [f64; 4], u8) {
    let alpha = ((u32::from(s[4]) + 128) / 257) as u8;
    if bytes == 1 {
        let codes: [u8; 4] = std::array::from_fn(|i| (s[i] / 257) as u8);
        let device = std::array::from_fn(|i| f64::from(codes[i]) / 255.0);
        (ink8_key(&codes), device, alpha)
    } else {
        let key = s[..4]
            .iter()
            .fold(0u64, |acc, &sample| (acc << 16) | u64::from(sample));
        let device = std::array::from_fn(|i| f64::from(s[i]) / 65535.0);
        (key, device, alpha)
    }
}

/// The memo key of four 8-bit samples.
pub fn ink8_key(s: &[u8]) -> u64 {
    u64::from(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

pub fn gray_code(c: f64) -> u8 {
    (255.0 * c.clamp(0.0, 1.0)).round() as u8
}

pub fn clamp_jfif_density(ppi: f32) -> u16 {
    f64::from(ppi).round().clamp(1.0, f64::from(u16::MAX)) as u16
}

pub fn over_white(src: [u8; 4]) -> [u8; 3] {
    let mut dst = [0; 3];
    let alpha = f32::from(src[3]) / 255.0;
    for (d, &s) in dst.iter_mut().zip(src.iter()) {
        *d = (f32::from(s) * alpha + 255.0 * (1.0 - alpha)).round() as u8;
    }
    dst
}

/// `reopened_resolution`'s JPEG header.
pub fn jfif_header(dpi: [f32; 2]) -> Vec<u8> {
    let mut header = b"\xff\xd8\xff\xe0\x00\x10JFIF\0\x01\x02\x01".to_vec();
    header.extend_from_slice(&clamp_jfif_density(dpi[0]).to_be_bytes());
    header.extend_from_slice(&clamp_jfif_density(dpi[1]).to_be_bytes());
    header.extend_from_slice(&[0, 0]);
    header
}

pub fn interleaved(s: &[u16; 5], eight: bool) -> [u16; 4] {
    std::array::from_fn(|c| {
        if eight {
            ((u32::from(s[c]) + 128) / 257) as u16
        } else {
            s[c]
        }
    })
}

/// A run's facts: an alpha below the whole, a colour at alpha 0, an alpha between.
pub fn scan8(run: &[[u8; 4]]) -> [bool; 3] {
    let (mut all, mut lifted, mut colour) = (u32::MAX, 0u32, 0u32);
    for p in run {
        let word = u32::from_le_bytes(*p);
        all &= word;
        lifted = lifted.max(((word >> 24) + 1) & 0xFF);
        colour |= if word < 1 << 24 { word } else { 0 };
    }
    [all >> 24 != 0xFF, colour != 0, lifted > 1]
}

pub fn scan16(run: &[[u16; 4]]) -> [bool; 2] {
    let (mut alpha, mut colour) = (u16::MAX, 0u16);
    for p in run {
        alpha &= p[3];
        colour |= if p[3] == 0 { p[0] | p[1] | p[2] } else { 0 };
    }
    [alpha != u16::MAX, colour != 0]
}

pub fn scan32(run: &[[f32; 4]]) -> [bool; 2] {
    let (mut not_opaque, mut coloured) = (false, false);
    for p in run {
        not_opaque |= p[3] != 1.0;
        coloured |= (p[3] == 0.0) & ((p[0] != 0.0) | (p[1] != 0.0) | (p[2] != 0.0));
    }
    [not_opaque, coloured]
}

pub fn scan_ink(run: &[[u16; 5]]) -> [bool; 2] {
    let (mut alpha, mut ink) = (u16::MAX, 0u16);
    for p in run {
        alpha &= p[4];
        ink |= if p[4] == 0 {
            p[0] | p[1] | p[2] | p[3]
        } else {
            0
        };
    }
    [alpha != u16::MAX, ink != 0]
}
