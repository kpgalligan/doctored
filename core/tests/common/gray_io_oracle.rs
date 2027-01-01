//! `core/src/gray_io.rs` as it was before `blood/gray_io.blood`, but for the document: an open's pixels are a plain plane.

use std::io::{Cursor, Read, Seek};

use doctored_core::blood::probe_codecs as live;
use doctored_core::blood::probe_files::declared_profile;
use image::{ColorType, ImageDecoder};
use tiff::decoder::{Decoder as TiffDecoder, DecodingResult};
use tiff::tags::Tag;

use crate::job_oracle::{reserved_vec, JobContext};
use crate::pixel_orientation_oracle as pixel_orientation;
use crate::precision_codec_oracle::png_limits;
use crate::precision_png_oracle::{pixel_count, png_profile_contract};
use crate::unpremultiply_oracle as unpremultiply;

#[path = "inflate_oracle.rs"]
mod inflate_oracle;
use inflate_oracle::inflate_zlib_bounded;

const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
const MAX_DRDC_BLOB_LEN: u32 = 16 * 1024 * 1024;
const BOOKKEEPING_BYTES: u64 = 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraySource {
    Png = 1,
    Tiff = 2,
    Jpeg = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrayDepth {
    Eight = 8,
    Sixteen = 16,
}

/// A chunk's type and data, in order (the head's chunks only).
pub fn png_chunk_data(head: &[u8]) -> Vec<(&[u8], &[u8])> {
    let mut out = Vec::new();
    let mut at = 8usize;
    while let Some(first) = head.get(at..at + 8) {
        let size = u32::from_be_bytes(first[..4].try_into().unwrap()) as usize;
        let Some(data) = head.get(at + 8..at + 8 + size) else {
            break;
        };
        out.push((&head[at + 4..at + 8], data));
        at += size + 12;
    }
    out
}

/// Bytes a canvas pixel the open charges beside the encoded file: the
/// decoded samples (up to 4 B/px), the RGBA16 tiles (8 B/px) and the opened
/// document's display preparation the host runs right after.
/// `scripts/gray-admission/measure.py` holds every open plan to ⌈1.25 × its
/// measured peak⌉ (40 missed `open-png16` and `open-png8` at 24 MP, 770 MB
/// measured, by 0.1 %, so it was raised to 41); a miss raises this term.
pub const OPEN_BYTES_PER_PIXEL: u64 = 41;

/// The most PNG header bytes [`png_head_from`] collects: an `iCCP` holds a
/// profile of at most `MAX_DRDC_BLOB_LEN`, and a real header stays far below.
const PNG_HEADER_CAP: usize = 32 << 20;

/// Which gray container `bytes` is (module doc); `None` for every other file.
pub fn gray_source(bytes: &[u8]) -> Option<GraySource> {
    if bytes.starts_with(PNG_SIGNATURE) {
        return png_source(png_head(bytes)?).then_some(GraySource::Png);
    }
    if bytes.starts_with(&[0xFF, 0xD8]) {
        return jpeg_source(bytes).then_some(GraySource::Jpeg);
    }
    if crate::metadata_tiff_oracle::is_tiff(bytes) {
        return tiff_source(Cursor::new(bytes)).then_some(GraySource::Tiff);
    }
    None
}

/// A PNG's signature and every chunk before its first IDAT, from the whole
/// file; `None` for a truncated chunk run.
pub fn png_head(bytes: &[u8]) -> Option<&[u8]> {
    let mut at = 8usize;
    loop {
        let head = bytes.get(at..at + 8)?;
        if &head[4..8] == b"IDAT" || &head[4..8] == b"IEND" {
            return Some(&bytes[..at]);
        }
        let size = u32::from_be_bytes(head[..4].try_into().ok()?) as usize;
        at = at.checked_add(size)?.checked_add(12)?;
        if at > bytes.len() {
            return None;
        }
    }
}

/// [`png_head`] read from a file, chunk by chunk, never past the first IDAT.
pub fn png_head_from(reader: &mut impl Read) -> Option<Vec<u8>> {
    let mut out = vec![0u8; 8];
    reader.read_exact(&mut out).ok()?;
    loop {
        let mut head = [0u8; 8];
        reader.read_exact(&mut head).ok()?;
        if &head[4..8] == b"IDAT" || &head[4..8] == b"IEND" {
            return Some(out);
        }
        let size = u32::from_be_bytes(head[..4].try_into().ok()?) as usize;
        let total = size.checked_add(12)?;
        if out.len() + total > PNG_HEADER_CAP {
            return None;
        }
        out.extend_from_slice(&head);
        let at = out.len();
        out.resize(at + size + 4, 0);
        reader.read_exact(&mut out[at..]).ok()?;
    }
}

/// The facts of a gray PNG head: (bit depth, has `sRGB`, the `iCCP` profile
/// or the one a bare `gAMA` describes).
type PngFacts = (u8, bool, Option<Vec<u8>>);

/// The head's facts when it is a gray PNG `open_gray` accepts (module doc).
fn png_facts(head: &[u8]) -> Option<PngFacts> {
    if head.len() < 33 || &head[12..16] != b"IHDR" {
        return None;
    }
    let (depth, colour) = (head[24], head[25]);
    if !matches!(depth, 8 | 16) || !matches!(colour, 0 | 4) {
        return None;
    }
    let chunks = png_chunk_data(head);
    let srgb = chunks.iter().any(|(kind, _)| *kind == b"sRGB");
    let icc = match chunks.iter().find(|(kind, _)| *kind == b"iCCP") {
        Some((_, data)) => Some(iccp_profile(data)?),
        None => declared_profile(head, true),
    };
    live::gray_interpretation(icc.as_deref(), "the file").ok()?;
    png_profile_contract(head, icc.is_some(), true).ok()?;
    Some((depth, srgb, icc))
}

fn png_source(head: &[u8]) -> bool {
    png_facts(head).is_some()
}

/// An `iCCP` chunk's profile: a 1–79 byte name, NUL, method 0, then zlib.
pub fn iccp_profile(data: &[u8]) -> Option<Vec<u8>> {
    let nul = data.iter().take(80).position(|&b| b == 0)?;
    if nul == 0 || data.get(nul + 1) != Some(&0) {
        return None;
    }
    inflate_zlib_bounded(&data[nul + 2..], MAX_DRDC_BLOB_LEN as usize).ok()
}

/// A JPEG header's frame: one component at 8-bit precision, and its APP2 ICC
/// absent or Gray.
fn jpeg_source(bytes: &[u8]) -> bool {
    let Some((precision, components)) = jpeg_frame(bytes) else {
        return false;
    };
    if precision != 8 || components != 1 {
        return false;
    }
    let icc = live::embedded_icc(bytes);
    live::gray_interpretation(icc.as_deref(), "the file").is_ok()
}

/// The first SOF segment's (precision, component count).
pub fn jpeg_frame(bytes: &[u8]) -> Option<(u8, u8)> {
    let mut at = 2usize;
    loop {
        if *bytes.get(at)? != 0xFF {
            return None;
        }
        let mut marker = *bytes.get(at + 1)?;
        while marker == 0xFF {
            at += 1;
            marker = *bytes.get(at + 1)?;
        }
        at += 2;
        match marker {
            0x01 | 0xD0..=0xD7 => continue,
            0xD9 | 0xDA => return None,
            _ => {}
        }
        let length = usize::from(u16::from_be_bytes([*bytes.get(at)?, *bytes.get(at + 1)?]));
        if matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) {
            return Some((*bytes.get(at + 2)?, *bytes.get(at + 7)?));
        }
        at += length;
    }
}

/// IFD0 of a gray TIFF `open_gray` accepts (module doc).
fn tiff_source<R: Read + Seek>(reader: R) -> bool {
    tiff_icc(reader).is_some()
}

/// IFD0's ICC (`Some(None)` when absent) when it is a gray TIFF `open_gray`
/// accepts; `None` otherwise.
pub fn tiff_icc<R: Read + Seek>(reader: R) -> Option<Option<Vec<u8>>> {
    let decoder = TiffDecoder::new(reader).ok()?;
    let mut limits = tiff::decoder::Limits::default();
    limits.ifd_value_size = MAX_DRDC_BLOB_LEN as usize;
    let mut decoder = decoder.with_limits(limits);
    let photometric = decoder
        .find_tag_unsigned::<u16>(Tag::PhotometricInterpretation)
        .ok()??;
    let samples = decoder
        .find_tag_unsigned::<u16>(Tag::SamplesPerPixel)
        .ok()?
        .unwrap_or(1);
    let bits = decoder
        .find_tag_unsigned_vec::<u16>(Tag::BitsPerSample)
        .ok()?
        .unwrap_or_else(|| vec![1]);
    let formats = decoder
        .find_tag_unsigned_vec::<u16>(Tag::SampleFormat)
        .ok()?;
    let extras = decoder
        .find_tag_unsigned_vec::<u16>(Tag::ExtraSamples)
        .ok()?;
    let planar = decoder
        .find_tag_unsigned::<u16>(Tag::PlanarConfiguration)
        .ok()?
        .unwrap_or(1);
    if photometric != 1 || !matches!(samples, 1 | 2) {
        return None;
    }
    let depth = *bits.first()?;
    if !matches!(depth, 8 | 16) || bits.iter().any(|&b| b != depth) {
        return None;
    }
    if formats.is_some_and(|v| v.iter().any(|&f| f != 1)) {
        return None;
    }
    if samples == 2 && (!matches!(extras.as_deref(), Some([1 | 2])) || planar != 1) {
        return None;
    }
    if samples == 1 && extras.is_some_and(|v| !v.is_empty()) {
        return None;
    }
    let icc = decoder.get_tag_u8_vec(Tag::IccProfile).ok();
    live::gray_interpretation(icc.as_deref(), "the file").ok()?;
    Some(icc)
}

/// The decoded gray samples: `channels` (1 or 2) u16 samples a pixel,
/// 8-bit codes already ×257.
pub struct GraySamples {
    pub samples: Vec<u16>,
    pub channels: usize,
    pub stored: (u32, u32),
    pub depth: GrayDepth,
}

/// The open's working memory: [`OPEN_BYTES_PER_PIXEL`] a pixel, the encoded
/// file and bookkeeping. New Grayscale charges it with no file
/// (`PrecisionDocument::new_gray`).
pub fn open_scratch(width: u32, height: u32, encoded: u64) -> Result<u64, String> {
    Ok(pixel_count(width, height)? as u64 * OPEN_BYTES_PER_PIXEL + encoded + BOOKKEEPING_BYTES)
}

fn widened(raw: Vec<u8>, sixteen: bool) -> Vec<u16> {
    if sixteen {
        raw.as_chunks::<2>()
            .0
            .iter()
            .map(|b| u16::from_ne_bytes([b[0], b[1]]))
            .collect()
    } else {
        raw.into_iter().map(|v| u16::from(v) * 257).collect()
    }
}

/// The decoded samples of a gray file `gray_source` answered `source` for,
/// admitted as [`open_scratch`] first (`open_gray`, and the clipboard's gray
/// TIFF, `gray_clipboard`).
pub fn decode_samples(
    bytes: &[u8],
    source: GraySource,
    path: &str,
    limit: u64,
    other: u64,
    job: JobContext<'_>,
) -> Result<GraySamples, String> {
    let fail = |what: String| format!("failed to decode {path}: {what}");
    let admit_open = |(w, h): (u32, u32)| -> Result<(), String> {
        let scratch = open_scratch(w, h, bytes.len() as u64)?;
        live::admit(0, scratch, other, limit)?;
        job.reserve(scratch)
    };
    match source {
        GraySource::Png | GraySource::Jpeg => {
            let decoder: Box<dyn image::ImageDecoder> = if source == GraySource::Png {
                Box::new(
                    image::codecs::png::PngDecoder::with_limits(
                        Cursor::new(bytes),
                        png_limits(u64::MAX / 4),
                    )
                    .map_err(|e| fail(e.to_string()))?,
                )
            } else {
                Box::new(
                    image::codecs::jpeg::JpegDecoder::new(Cursor::new(bytes))
                        .map_err(|e| fail(e.to_string()))?,
                )
            };
            let stored = decoder.dimensions();
            admit_open(stored)?;
            let (channels, sixteen) = match decoder.color_type() {
                ColorType::L8 => (1, false),
                ColorType::La8 => (2, false),
                ColorType::L16 => (1, true),
                ColorType::La16 => (2, true),
                _ => return Err(fail("the image is not grayscale".into())),
            };
            let mut raw = reserved_vec(decoder.total_bytes() as usize)?;
            raw.resize(decoder.total_bytes() as usize, 0);
            job.check()?;
            decoder
                .read_image(&mut raw)
                .map_err(|e| fail(e.to_string()))?;
            job.check()?;
            Ok(GraySamples {
                samples: widened(raw, sixteen),
                channels,
                stored,
                depth: if sixteen {
                    GrayDepth::Sixteen
                } else {
                    GrayDepth::Eight
                },
            })
        }
        GraySource::Tiff => {
            let mut decoder =
                TiffDecoder::new(Cursor::new(bytes)).map_err(|e| fail(e.to_string()))?;
            let stored = decoder.dimensions().map_err(|e| fail(e.to_string()))?;
            admit_open(stored)?;
            let mut limits = tiff::decoder::Limits::default();
            limits.decoding_buffer_size = ((u64::from(stored.0) * u64::from(stored.1) * 4)
                as usize)
                .max(MAX_DRDC_BLOB_LEN as usize);
            limits.ifd_value_size = MAX_DRDC_BLOB_LEN as usize;
            let mut decoder = decoder.with_limits(limits);
            let channels = decoder
                .find_tag_unsigned::<u16>(Tag::SamplesPerPixel)
                .map_err(|e| fail(e.to_string()))?
                .unwrap_or(1) as usize;
            // An associated alpha (ExtraSamples 1): the gray was stored
            // multiplied by it, and is divided out at the file's own depth
            // before an 8-bit code is widened (`unpremultiply`).
            let associated = channels == 2
                && decoder
                    .find_tag_unsigned_vec::<u16>(Tag::ExtraSamples)
                    .map_err(|e| fail(e.to_string()))?
                    .and_then(|v| v.first().copied())
                    == Some(1);
            job.check()?;
            let (samples, depth) = match decoder.read_image().map_err(|e| fail(e.to_string()))? {
                DecodingResult::U8(mut raw) => {
                    if associated {
                        for (i, pixel) in raw.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                            job.every(i)?;
                            unpremultiply::straighten_u8(pixel);
                        }
                    }
                    (widened(raw, false), GrayDepth::Eight)
                }
                DecodingResult::U16(mut raw) => {
                    if associated {
                        for (i, pixel) in raw.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                            job.every(i)?;
                            unpremultiply::straighten_u16(pixel);
                        }
                    }
                    (raw, GrayDepth::Sixteen)
                }
                _ => return Err(fail("the TIFF's samples are not 8 or 16-bit".into())),
            };
            job.check()?;
            Ok(GraySamples {
                samples,
                channels,
                stored,
                depth,
            })
        }
    }
}

/// The document's rows, upright.
pub fn upright(decoded: &GraySamples, orientation: u8) -> ((u32, u32), Vec<[u16; 4]>) {
    let (sw, sh) = (decoded.stored.0 as usize, decoded.stored.1 as usize);
    let (w, h) = pixel_orientation::dimensions(sw, sh, orientation);
    let channels = decoded.channels;
    let samples = &decoded.samples;
    let mut out = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let (sx, sy) = pixel_orientation::source(x, y, sw, sh, orientation);
            let at = (sy * sw + sx) * channels;
            let gray = samples[at];
            let alpha = if channels == 2 {
                samples[at + 1]
            } else {
                65535
            };
            out.push([gray, gray, gray, alpha]);
        }
    }
    ((w as u32, h as u32), out)
}
