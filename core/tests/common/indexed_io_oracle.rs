//! `core/src/indexed_io.rs` as it was before Blood took the walks, the rows and the turn (`blood/indexed_io.blood`).

use std::io::{Cursor, Read};

use doctored_core::blood::probe_files::{self as live_files, declared_profile};
use doctored_core::blood::probe_modes as live;
use doctored_core::icc::IccProfile;

use crate::indexed_tiff_oracle::PaletteTiff;
use crate::job_oracle::{reserved_vec, JobContext};
use crate::precision_png_oracle::pixel_count;

pub const MAX_DRDC_BLOB_LEN: u32 = 16 * 1024 * 1024;
pub const BOOKKEEPING_BYTES: u64 = 1024 * 1024;
/// Bytes a canvas pixel the open charges beside the encoded file: the
/// decoded and the oriented index planes (2 B/px), the RGBA16 tiles of the
/// "Index" layer (8 B/px) and the opened document's display preparation the
/// host runs right after. Held by `scripts/indexed-admission/measure.py`
/// (`open-indexed-png`) to ⌈1.25 × its measured peak⌉: it started at Gray's
/// open shape (`gray_io::OPEN_BYTES_PER_PIXEL`, 41), which missed at 24 MP
/// (792.8 MB measured, 33.0 B/px) by 0.5 %, so it was raised to 42; a miss
/// raises this term.
pub const OPEN_BYTES_PER_PIXEL: u64 = 42;

pub const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

pub type Rgb = [u8; 3];

/// `dr_path_indexed_source`'s answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndexedSource {
    Png = 1,
    Gif = 2,
    Tiff = 3,
}

/// What the header walk learnt of an indexed file.
pub struct Facts {
    pub width: u32,
    pub height: u32,
    /// PNG bit depth (1, 2, 4 or 8); 8 for a GIF.
    pub depth: u8,
    pub palette: Vec<Rgb>,
    /// The PNG `tRNS` or GIF transparent index; a palette TIFF's comes from
    /// its decode (`indexed_tiff::decode`).
    pub transparent: Option<u8>,
    /// The PNG `iCCP` (or the profile its bare `gAMA`/`cHRM` describes) or
    /// TIFF ICC profile; never for a GIF.
    pub icc: Option<Vec<u8>>,
    /// A palette TIFF's own facts, for its decode.
    pub tiff: Option<PaletteTiff>,
}

/// Whether `magic` starts a classic TIFF.
pub fn is_tiff(magic: &[u8]) -> bool {
    magic.starts_with(b"II*\0") || magic.starts_with(b"MM\0*")
}

/// A palette TIFF's facts as the open's.
pub fn tiff_facts(tiff: PaletteTiff) -> Facts {
    Facts {
        width: tiff.width,
        height: tiff.height,
        depth: tiff.bits as u8,
        palette: tiff.palette.clone(),
        transparent: None,
        icc: tiff.icc.clone(),
        tiff: Some(tiff),
    }
}

/// Which indexed container `bytes` is and what its header says (module
/// doc); `None` for every other file.
pub fn facts(bytes: &[u8]) -> Option<(IndexedSource, Facts)> {
    if bytes.starts_with(PNG_SIGNATURE) {
        return png_facts(live_files::png_head(bytes)?).map(|f| (IndexedSource::Png, f));
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return gif_facts(&mut Cursor::new(bytes)).map(|f| (IndexedSource::Gif, f));
    }
    if is_tiff(bytes) {
        return crate::indexed_tiff_oracle::palette_tiff_of(bytes)
            .map(|t| (IndexedSource::Tiff, tiff_facts(t)));
    }
    None
}

/// The head's facts when it is an indexed PNG `open_indexed` accepts.
pub fn png_facts(head: &[u8]) -> Option<Facts> {
    if head.len() < 33 || &head[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes(head[16..20].try_into().ok()?);
    let height = u32::from_be_bytes(head[20..24].try_into().ok()?);
    let (depth, colour) = (head[24], head[25]);
    if colour != 3 || !matches!(depth, 1 | 2 | 4 | 8) {
        return None;
    }
    let chunks = crate::bitmap_codec_oracle::png_chunk_data(head);
    if chunks.iter().any(|(kind, _)| *kind == b"acTL") {
        return None;
    }
    let plte = chunks.iter().find(|(kind, _)| *kind == b"PLTE")?.1;
    if plte.len() % 3 != 0 || !(2..=256).contains(&(plte.len() / 3)) {
        return None;
    }
    let palette: Vec<Rgb> = plte
        .as_chunks::<3>()
        .0
        .iter()
        .map(|c| [c[0], c[1], c[2]])
        .collect();
    let transparent = match chunks.iter().find(|(kind, _)| *kind == b"tRNS") {
        None => None,
        Some((_, alphas)) => {
            if alphas.len() > palette.len() || alphas.iter().any(|&a| a != 0 && a != 255) {
                return None;
            }
            let mut clear = alphas.iter().enumerate().filter(|(_, &a)| a == 0);
            let first = clear.next().map(|(i, _)| i as u8);
            if clear.next().is_some() {
                return None;
            }
            first
        }
    };
    let icc = match chunks.iter().find(|(kind, _)| *kind == b"iCCP") {
        Some((_, data)) => {
            let icc = live_files::iccp_profile(data)?;
            let profile = IccProfile::parse(&icc)?;
            if !live::is_rgb_profile(&profile) {
                return None;
            }
            Some(icc)
        }
        None => declared_profile(head, false),
    };
    crate::precision_png_oracle::png_profile_contract(head, icc.is_some(), false).ok()?;
    Some(Facts {
        width,
        height,
        depth,
        palette,
        transparent,
        icc,
        tiff: None,
    })
}

pub fn read_n(reader: &mut impl Read, n: usize) -> Option<Vec<u8>> {
    let mut out = vec![0u8; n];
    reader.read_exact(&mut out).ok()?;
    Some(out)
}

pub fn read_u8(reader: &mut impl Read) -> Option<u8> {
    let mut byte = [0u8; 1];
    reader.read_exact(&mut byte).ok()?;
    Some(byte[0])
}

/// Skips a run of data sub-blocks through its zero terminator, returning the
/// first sub-block's bytes.
pub fn sub_blocks(reader: &mut impl Read) -> Option<Vec<u8>> {
    let mut first = None;
    loop {
        let size = usize::from(read_u8(reader)?);
        if size == 0 {
            return Some(first.unwrap_or_default());
        }
        let block = read_n(reader, size)?;
        first.get_or_insert(block);
    }
}

pub fn color_table(reader: &mut impl Read, packed: u8) -> Option<Vec<Rgb>> {
    let count = 2usize << (packed & 7);
    let bytes = read_n(reader, count * 3)?;
    Some(
        bytes
            .as_chunks::<3>()
            .0
            .iter()
            .map(|c| [c[0], c[1], c[2]])
            .collect(),
    )
}

/// The GIF header walk (module doc).
pub fn gif_facts(reader: &mut impl Read) -> Option<Facts> {
    let header = read_n(reader, 13)?;
    let width = u32::from(u16::from_le_bytes([header[6], header[7]]));
    let height = u32::from(u16::from_le_bytes([header[8], header[9]]));
    let global = if header[10] & 0x80 != 0 {
        Some(color_table(reader, header[10])?)
    } else {
        None
    };
    let mut pending: Option<u8> = None;
    let mut image: Option<(Vec<Rgb>, Option<u8>)> = None;
    // A file that ends after its image, with no trailer, still holds the
    // one image.
    while let Some(block) = read_u8(reader) {
        match block {
            0x21 => {
                let label = read_u8(reader)?;
                let first = sub_blocks(reader)?;
                match label {
                    0xF9 if first.len() >= 4 => {
                        pending = (first[0] & 1 != 0).then_some(first[3]);
                    }
                    0xFF if first.starts_with(b"ICCRGBG1") => return None,
                    _ => {}
                }
            }
            0x2C => {
                if image.is_some() {
                    return None;
                }
                let descriptor = read_n(reader, 9)?;
                let field =
                    |at: usize| u32::from(u16::from_le_bytes([descriptor[at], descriptor[at + 1]]));
                if field(0) != 0 || field(2) != 0 || field(4) != width || field(6) != height {
                    return None;
                }
                let local = if descriptor[8] & 0x80 != 0 {
                    Some(color_table(reader, descriptor[8])?)
                } else {
                    None
                };
                let palette = local.or_else(|| global.clone())?;
                read_u8(reader)?;
                sub_blocks(reader)?;
                image = Some((palette, pending.take()));
            }
            0x3B => break,
            _ => return None,
        }
    }
    let (palette, transparent) = image?;
    if transparent.is_some_and(|t| usize::from(t) >= palette.len()) {
        return None;
    }
    Some(Facts {
        width,
        height,
        depth: 8,
        palette,
        transparent,
        icc: None,
        tiff: None,
    })
}

/// The open's working memory: `OPEN_BYTES_PER_PIXEL` a pixel, the encoded
/// file and bookkeeping.
pub fn open_scratch(width: u32, height: u32, encoded: u64) -> Result<u64, String> {
    Ok(pixel_count(width, height)? as u64 * OPEN_BYTES_PER_PIXEL + encoded + BOOKKEEPING_BYTES)
}

/// Rows of `line` bytes holding `depth`-bit samples (1, 2, 4 or 8, most
/// significant bits first) as one byte a pixel; `None` when `packed` is
/// short. The PNG and palette TIFF decodes' one unpacking.
pub fn unpack_rows(
    mut packed: Vec<u8>,
    w: usize,
    h: usize,
    depth: u8,
    line: usize,
) -> Option<Vec<u8>> {
    if line.checked_mul(h)? > packed.len() || line * 8 < w * usize::from(depth) {
        return None;
    }
    if depth == 8 && line == w {
        packed.truncate(w * h);
        return Some(packed);
    }
    let depth = usize::from(depth);
    let mask = ((1u16 << depth) - 1) as u8;
    let mut out = reserved_vec(w * h).ok()?;
    for y in 0..h {
        let row = &packed[y * line..(y + 1) * line];
        for x in 0..w {
            let bit = x * depth;
            let shift = 8 - depth - bit % 8;
            out.push((row[bit / 8] >> shift) & mask);
        }
    }
    Some(out)
}

/// The turn of the decoded plane, as the open had it.
pub fn turned(
    stored: &[u8],
    (sw, sh): (usize, usize),
    orientation: u8,
    job: JobContext<'_>,
) -> Result<Vec<u8>, String> {
    let (w, h) = crate::pixel_orientation_oracle::dimensions(sw, sh, orientation);
    let mut out = reserved_vec(w * h)?;
    for y in 0..h {
        for x in 0..w {
            let (sx, sy) = crate::pixel_orientation_oracle::source(x, y, sw, sh, orientation);
            out.push(stored[sy * sw + sx]);
        }
        job.every(y * w)?;
    }
    Ok(out)
}
