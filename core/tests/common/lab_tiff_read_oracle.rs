//! `core/src/lab_tiff_read.rs` as it was before Blood took the header's rule and the samples (`blood/lab_tiff_read.blood`).

use std::ops::BitXorAssign;

use crate::lab_encode_oracle::{storage_code, LabFileEncoding};
use crate::precision_png_oracle::pixel_count;
use crate::tiff_directory_oracle::{bytes_reader, Directory, COMPRESSIONS};
use crate::unpremultiply_oracle::{straighten_u16, straighten_u8};

pub const BOOKKEEPING_BYTES: u64 = 1024 * 1024;
/// `lab_limits::OPEN_BYTES_PER_PIXEL`.
pub const OPEN_BYTES_PER_PIXEL: u64 = 24;

/// A flat Lab TIFF's facts (`lab_source_at`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LabTiff {
    pub width: u32,
    pub height: u32,
    pub bits: u16,
    pub encoding: LabFileEncoding,
    pub alpha: bool,
    /// The alpha is ExtraSamples 1: the colour is stored multiplied by it
    /// (module doc).
    pub associated: bool,
}

/// What the header walk found: the facts and the byte patches the
/// `Overlay` applies (offset, replacement).
pub struct Header {
    pub tiff: LabTiff,
    pub patches: Vec<(u64, Vec<u8>)>,
}

/// The ONE header walk. `read(offset, length)` returns exactly `length`
/// bytes of the file or `None`; it is asked only for the header, the first
/// directory and its out-of-line SHORT arrays (`tiff_directory`).
pub fn walk(read: &mut dyn FnMut(u64, usize) -> Option<Vec<u8>>) -> Option<Header> {
    let found = Directory::first(read)?;
    let width = found.scalar(256)?;
    let height = found.scalar(257)?;
    let photometric = found.scalar(262)?;
    let encoding = match photometric {
        8 => LabFileEncoding::CieLab,
        9 => LabFileEncoding::IccLab,
        _ => return None,
    };
    let samples = found.scalar(277).unwrap_or(1);
    if !COMPRESSIONS.contains(&found.scalar(259).unwrap_or(1)) {
        return None;
    }
    if found.scalar(284).unwrap_or(1) != 1 {
        return None;
    }
    let bits: Vec<u16> = found
        .shorts(258, 64, read)??
        .into_iter()
        .map(|(v, _)| v)
        .collect();
    let extras: Vec<u16> = found
        .shorts(338, 64, read)?
        .unwrap_or_default()
        .into_iter()
        .map(|(v, _)| v)
        .collect();
    let (alpha, associated) = match (samples, extras.as_slice()) {
        (3, []) => (false, false),
        (4, [1]) => (true, true),
        (4, [2]) => (true, false),
        _ => return None,
    };
    let depth = *bits.first()?;
    if !matches!(depth, 8 | 16)
        || bits.len() != samples as usize
        || bits.iter().any(|&b| b != depth)
    {
        return None;
    }
    let mut patches = Vec::new();
    if let Some(formats) = found.shorts(339, 64, read)? {
        let values: Vec<u16> = formats.iter().map(|(v, _)| *v).collect();
        let signed = encoding == LabFileEncoding::CieLab
            && matches!(values.as_slice(), [1, 2, 2] | [1, 2, 2, 1]);
        if !signed && values.iter().any(|&v| v != 1) {
            return None;
        }
        for (value, at) in formats {
            if value != 1 {
                patches.push((at, found.short_bytes(1)));
            }
        }
    }
    // The patch is a SHORT, so a LONG Photometric (which `scalar` reads) is
    // not claimed and keeps today's open.
    let entry = found.entry(262)?;
    if entry.kind != 3 {
        return None;
    }
    patches.push((entry.at, found.short_bytes(2)));
    Some(Header {
        tiff: LabTiff {
            width,
            height,
            bits: depth,
            encoding,
            alpha,
            associated,
        },
        patches,
    })
}

/// One associated pixel `[L, a, b, alpha]` at the file's depth made straight
/// in place in its offset form (module doc): a\*/b\* XOR `flip` (the half
/// code for CIELab, 0 for ICCLab), the colour divided by alpha through
/// `straighten` (`unpremultiply`'s pixel at that depth), then a\*/b\* back.
pub fn straighten_offset<T: Copy + BitXorAssign>(
    pixel: &mut [T],
    flip: T,
    straighten: fn(&mut [T]),
) {
    for sample in pixel.iter_mut().skip(1).take(2) {
        *sample ^= flip;
    }
    straighten(pixel);
    for sample in pixel.iter_mut().skip(1).take(2) {
        *sample ^= flip;
    }
}

/// The header walk over bytes already read.
pub fn header(bytes: &[u8]) -> Option<Header> {
    walk(&mut bytes_reader(bytes))
}

/// The open's working memory: the Lab open's own charge
/// (`lab_limits::OPEN_BYTES_PER_PIXEL` a pixel, measured; phase 3a charged
/// Gray's 41), the file and the bookkeeping, plus the decoded u16 samples
/// past 4 B a pixel — pixels × (samples × 2 − 4) — and, at 8 bits, the raw
/// bytes held while they are widened (pixels × samples).
pub fn open_scratch(
    width: u32,
    height: u32,
    encoded: u64,
    samples: u16,
    bits: u16,
) -> Result<u64, String> {
    let pixels = pixel_count(width, height)? as u64;
    let samples = u64::from(samples);
    let extra =
        pixels * (samples * 2).saturating_sub(4) + if bits == 8 { pixels * samples } else { 0 };
    Ok(pixels * OPEN_BYTES_PER_PIXEL + encoded + BOOKKEEPING_BYTES + extra)
}

/// The admitted plan of opening a Lab TIFF of these facts from a file of
/// `encoded` bytes (the open's own `open_scratch`).
pub fn open_plan(tiff: &LabTiff, encoded: u64) -> Result<u64, String> {
    open_scratch(
        tiff.width,
        tiff.height,
        encoded,
        3 + u16::from(tiff.alpha),
        tiff.bits,
    )
}

/// The decoder's 8-bit samples as codes, as the open made them.
pub fn codes8(facts: LabTiff, mut raw: Vec<u8>) -> Vec<u16> {
    let samples = 3 + usize::from(facts.alpha);
    let code = |channel: usize, sample: u16| -> u16 {
        if channel == 3 {
            if facts.bits == 8 {
                sample * 257
            } else {
                sample
            }
        } else {
            storage_code(facts.encoding, facts.bits, channel, sample)
        }
    };
    let cielab = facts.encoding == LabFileEncoding::CieLab;
    if facts.associated {
        let flip = if cielab { 0x80 } else { 0 };
        for pixel in raw.chunks_exact_mut(samples) {
            straighten_offset(pixel, flip, straighten_u8);
        }
    }
    raw.iter()
        .enumerate()
        .map(|(i, &v)| code(i % samples, u16::from(v)))
        .collect()
}

/// The decoder's 16-bit samples as codes, as the open made them.
pub fn codes16(facts: LabTiff, mut raw: Vec<u16>) -> Vec<u16> {
    let samples = 3 + usize::from(facts.alpha);
    let code = |channel: usize, sample: u16| -> u16 {
        if channel == 3 {
            if facts.bits == 8 {
                sample * 257
            } else {
                sample
            }
        } else {
            storage_code(facts.encoding, facts.bits, channel, sample)
        }
    };
    let cielab = facts.encoding == LabFileEncoding::CieLab;
    if facts.associated {
        let flip = if cielab { 0x8000 } else { 0 };
        for pixel in raw.chunks_exact_mut(samples) {
            straighten_offset(pixel, flip, straighten_u16);
        }
    }
    for (i, v) in raw.iter_mut().enumerate() {
        *v = code(i % samples, *v);
    }
    raw
}

/// An upright row of the codes.
pub fn row_of(
    codes: &[u16],
    samples: usize,
    (sw, sh): (usize, usize),
    orientation: u8,
    y: u32,
    row: &mut [[u16; 4]],
) {
    for (x, pixel) in row.iter_mut().enumerate() {
        let (sx, sy) = crate::pixel_orientation_oracle::source(x, y as usize, sw, sh, orientation);
        let at = (sy * sw + sx) * samples;
        let alpha = if samples == 4 { codes[at + 3] } else { 65535 };
        *pixel = [codes[at], codes[at + 1], codes[at + 2], alpha];
    }
}
