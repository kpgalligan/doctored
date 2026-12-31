//! `core/src/bitmap_codec.rs` as it was before Blood took the headers and the rows (`blood/bitmap_codec.blood`): the parity tests' oracle.

use std::io::{Cursor, Write};

use doctored_core::blood::probe_files::{gray_icc, iccp_profile, png_head, MAX_BLOB_LEN};
use doctored_core::metadata::Resolution;

use crate::tiff_directory_oracle::{bytes_reader, Directory, Overlay, COMPRESSIONS};

const PNG_SIGNATURE: [u8; 8] = *b"\x89PNG\r\n\x1a\n";

fn stride(width: u32) -> usize {
    (width as usize).div_ceil(8)
}

fn reserved_vec<T>(count: usize) -> Result<Vec<T>, String> {
    Ok(Vec::with_capacity(count))
}

/// `gray_io::png_chunk_data`.
pub fn png_chunk_data(head: &[u8]) -> Vec<(&[u8], &[u8])> {
    let mut out = Vec::new();
    let mut at = 8usize;
    while let Some(chunk) = head.get(at..at + 8) {
        let size = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]) as usize;
        let Some(data) = head.get(at + 8..at + 8 + size) else {
            break;
        };
        out.push((&chunk[4..8], data));
        at += size + 12;
    }
    out
}

/// `dr_path_bitmap_source`'s answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BitmapSource {
    Png = 1,
    Tiff = 2,
    Bmp = 3,
}

/// What the header walk learnt of a 1-bit file (module doc).
#[derive(Clone, Debug, PartialEq)]
pub struct BitmapFacts {
    pub source: BitmapSource,
    pub width: u32,
    pub height: u32,
    /// The PNG `iCCP` or TIFF ICC, a Gray profile; never for a BMP.
    pub icc: Option<Vec<u8>>,
    /// A PNG `sRGB` chunk (sGray).
    pub srgb: bool,
    /// The stored bits are the plane's inverse: a WhiteIsZero TIFF or a
    /// white-first BMP palette.
    pub white_is_zero: bool,
    /// A BMP's pixels per metre (x, y), both positive.
    pub ppm: Option<(u32, u32)>,
}

/// The largest embedded TIFF profile read (`indexed_tiff`'s cap).
const MAX_ICC_BYTES: u32 = 16 * 1024 * 1024;

/// The BMP headers read: the file header, the largest DIB header and the
/// two-entry palette.
pub const BMP_HEAD_BYTES: usize = 14 + 124 + 8;

/// Metres per inch, BMP's pixels-per-metre unit.
const METRES_PER_INCH: f64 = 0.0254;

/// Which 1-bit file `bytes` is and what its header says (module doc);
/// `None` for every other file.
pub fn facts(bytes: &[u8]) -> Option<BitmapFacts> {
    if bytes.starts_with(&PNG_SIGNATURE) {
        return png_facts(png_head(bytes)?);
    }
    if bytes.starts_with(b"II*\0") || bytes.starts_with(b"MM\0*") {
        return tiff_facts(&mut bytes_reader(bytes));
    }
    if bytes.starts_with(b"BM") {
        return bmp_head(bytes).map(|(_, facts)| facts);
    }
    None
}

/// The facts of a PNG head (its signature and every chunk before the first
/// IDAT) when it is a 1-bit gray PNG (module doc).
pub fn png_facts(head: &[u8]) -> Option<BitmapFacts> {
    if head.len() < 33 || &head[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes(head[16..20].try_into().ok()?);
    let height = u32::from_be_bytes(head[20..24].try_into().ok()?);
    if head[24] != 1 || head[25] != 0 {
        return None;
    }
    let chunks = png_chunk_data(head);
    if chunks
        .iter()
        .any(|(kind, _)| *kind == b"acTL" || *kind == b"tRNS")
    {
        return None;
    }
    let icc = match chunks.iter().find(|(kind, _)| *kind == b"iCCP") {
        Some((_, data)) => {
            let icc = iccp_profile(data)?;
            if !gray_icc(&icc) {
                return None;
            }
            Some(icc)
        }
        None => None,
    };
    Some(BitmapFacts {
        source: BitmapSource::Png,
        width,
        height,
        icc,
        srgb: chunks.iter().any(|(kind, _)| *kind == b"sRGB"),
        white_is_zero: false,
        ppm: None,
    })
}

/// The facts of the TIFF the bytes `read` serves when it is a 1-bit gray
/// TIFF (module doc), header work only.
pub fn tiff_facts(read: &mut dyn FnMut(u64, usize) -> Option<Vec<u8>>) -> Option<BitmapFacts> {
    let found = Directory::first(read)?;
    let photometric = found.entry(262)?;
    let white_is_zero = match (photometric.kind, found.scalar(262)?) {
        (3, 0) => true,
        (3, 1) => false,
        _ => return None,
    };
    let width = found.scalar(256)?;
    let height = found.scalar(257)?;
    if found.scalar(277).unwrap_or(1) != 1
        || !COMPRESSIONS.contains(&found.scalar(259).unwrap_or(1))
        || found.scalar(284).unwrap_or(1) != 1
        || found.scalar(266).unwrap_or(1) != 1
        || found.entry(338).is_some()
    {
        return None;
    }
    if let Some(bits) = found.shorts(258, 1, read)? {
        if bits.iter().any(|(v, _)| *v != 1) {
            return None;
        }
    }
    if let Some(formats) = found.shorts(339, 1, read)? {
        if formats.iter().any(|(v, _)| *v != 1) {
            return None;
        }
    }
    let icc = match found.entry(34675).copied() {
        None => None,
        Some(entry) => {
            if !matches!(entry.kind, 1 | 7) || entry.count <= 4 || entry.count > MAX_ICC_BYTES {
                return None;
            }
            let bytes = read(found.offset_of(&entry), entry.count as usize)?;
            if !gray_icc(&bytes) {
                return None;
            }
            Some(bytes)
        }
    };
    Some(BitmapFacts {
        source: BitmapSource::Tiff,
        width,
        height,
        icc,
        srgb: false,
        white_is_zero,
        ppm: None,
    })
}

/// Where a BMP's rows are: the pixel data's offset, a stored row's bytes
/// (padded to four) and whether the rows run top-down.
struct BmpRows {
    offset: usize,
    line: usize,
    top_down: bool,
}

fn le16(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn le32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

/// A BMP head's rows and facts when it is a 1-bit black-and-white BMP
/// (module doc); `head` is at least the file and DIB headers and the
/// palette.
fn bmp_head(head: &[u8]) -> Option<(BmpRows, BitmapFacts)> {
    if !head.starts_with(b"BM") {
        return None;
    }
    let offset = le32(head, 10)? as usize;
    let dib = le32(head, 14)? as usize;
    if !matches!(dib, 40 | 108 | 124) {
        return None;
    }
    let width = le32(head, 18)? as i32;
    let height = le32(head, 22)? as i32;
    if width <= 0 || height == 0 || height == i32::MIN {
        return None;
    }
    if le16(head, 26)? != 1 || le16(head, 28)? != 1 || le32(head, 30)? != 0 {
        return None;
    }
    if !matches!(le32(head, 46)?, 0 | 2) {
        return None;
    }
    let palette = head.get(14 + dib..14 + dib + 8)?;
    let entry = |i: usize| [palette[4 * i], palette[4 * i + 1], palette[4 * i + 2]];
    let white_first = match (entry(0), entry(1)) {
        ([0, 0, 0], [255, 255, 255]) => false,
        ([255, 255, 255], [0, 0, 0]) => true,
        _ => return None,
    };
    if offset < 14 + dib + 8 {
        return None;
    }
    let (xppm, yppm) = (le32(head, 38)? as i32, le32(head, 42)? as i32);
    let width = width as u32;
    let rows = BmpRows {
        offset,
        line: (width as usize).div_ceil(32) * 4,
        top_down: height < 0,
    };
    let facts = BitmapFacts {
        source: BitmapSource::Bmp,
        width,
        height: height.unsigned_abs(),
        icc: None,
        srgb: false,
        white_is_zero: white_first,
        ppm: (xppm > 0 && yppm > 0).then_some((xppm as u32, yppm as u32)),
    };
    Some((rows, facts))
}

/// The facts of a BMP head read from a file (`bitmap_io::bitmap_source_at`).
pub fn bmp_facts(head: &[u8]) -> Option<BitmapFacts> {
    bmp_head(head).map(|(_, facts)| facts)
}

/// A BMP's pixels per metre as the resolution in pixels per inch.
pub fn ppm_resolution((x, y): (u32, u32)) -> Resolution {
    let ppi = |ppm: u32| (f64::from(ppm) * METRES_PER_INCH) as f32;
    Resolution {
        x: ppi(x),
        y: ppi(y),
    }
    .sane()
}

/// Zeroes each `stride(width)`-byte row's bits past `width`, IN PLACE on
/// the caller-owned plane: the one pad-bit clear (module doc).
pub fn clear_pad_bits(packed: &mut [u8], width: u32) {
    let line = stride(width);
    let used = width % 8;
    if used == 0 || line == 0 {
        return;
    }
    let keep = !(0xFFu8 >> used);
    for row in packed.chunks_exact_mut(line) {
        row[line - 1] &= keep;
    }
}

/// Every bit of a `width`-wide plane inverted, then its pad bits cleared:
/// PSD's polarity (1 black) both ways, and an inverted file source's rows.
pub fn flip_polarity(packed: &[u8], width: u32) -> Vec<u8> {
    let mut out: Vec<u8> = packed.iter().map(|byte| !byte).collect();
    clear_pad_bits(&mut out, width);
    out
}

/// The packed plane of a file [`facts`] answered for (module doc): MSB
/// first, 1 white, pad bits 0.
pub fn decode(bytes: &[u8], facts: &BitmapFacts, path: &str) -> Result<Vec<u8>, String> {
    let fail = |what: &str| format!("failed to decode {path}: {what}");
    let line = stride(facts.width);
    let size = line
        .checked_mul(facts.height as usize)
        .ok_or_else(|| fail("the image is too large"))?;
    let mut packed = match facts.source {
        BitmapSource::Png => png_rows(bytes, facts, line, path)?,
        BitmapSource::Tiff => tiff_rows(bytes, facts, size, path)?,
        BitmapSource::Bmp => bmp_rows(bytes, line, size, path)?,
    };
    if packed.len() != size {
        return Err(fail("the sample count differs from the dimensions"));
    }
    if facts.white_is_zero {
        return Ok(flip_polarity(&packed, facts.width));
    }
    clear_pad_bits(&mut packed, facts.width);
    Ok(packed)
}

/// A 1-bit gray PNG's rows, which are the plane's rows.
fn png_rows(bytes: &[u8], facts: &BitmapFacts, line: usize, path: &str) -> Result<Vec<u8>, String> {
    let fail = |what: String| format!("failed to decode {path}: {what}");
    let mut decoder = png::Decoder::new_with_limits(
        Cursor::new(bytes),
        png::Limits {
            bytes: usize::MAX / 2,
        },
    );
    decoder.set_transformations(png::Transformations::IDENTITY);
    let mut reader = decoder.read_info().map_err(|e| fail(e.to_string()))?;
    let size = reader
        .output_buffer_size()
        .ok_or_else(|| fail("the image is too large".into()))?;
    let mut raw = reserved_vec(size)?;
    raw.resize(size, 0u8);
    let info = reader
        .next_frame(&mut raw)
        .map_err(|e| fail(e.to_string()))?;
    if (info.width, info.height) != (facts.width, facts.height) || info.line_size < line {
        return Err(fail("the decoded size differs from the header".into()));
    }
    if info.line_size == line {
        raw.truncate(line * facts.height as usize);
        return Ok(raw);
    }
    let mut out = reserved_vec(line * facts.height as usize)?;
    for row in raw.chunks_exact(info.line_size).take(facts.height as usize) {
        out.extend_from_slice(&row[..line]);
    }
    Ok(out)
}

/// A 1-bit gray TIFF's rows, Photometric patched to 1 when it is 0 (module
/// doc).
fn tiff_rows(
    bytes: &[u8],
    facts: &BitmapFacts,
    size: usize,
    path: &str,
) -> Result<Vec<u8>, String> {
    let fail = |what: String| format!("failed to decode {path}: {what}");
    let found = Directory::first(&mut bytes_reader(bytes))
        .ok_or_else(|| fail("the TIFF directory cannot be read".into()))?;
    let photometric = found
        .entry(262)
        .ok_or_else(|| fail("the TIFF has no photometric interpretation".into()))?;
    let patches = if facts.white_is_zero {
        vec![(photometric.at, found.short_bytes(1))]
    } else {
        Vec::new()
    };
    let decoder = tiff::decoder::Decoder::new(Overlay::new(bytes, &patches))
        .map_err(|e| fail(e.to_string()))?;
    let mut limits = tiff::decoder::Limits::default();
    limits.decoding_buffer_size = size.max(MAX_BLOB_LEN as usize);
    limits.ifd_value_size = MAX_BLOB_LEN as usize;
    let mut decoder = decoder.with_limits(limits);
    let stored = decoder.dimensions().map_err(|e| fail(e.to_string()))?;
    if stored != (facts.width, facts.height) {
        return Err(fail("the directory's dimensions disagree".into()));
    }
    let mut raw = match decoder.read_image().map_err(|e| fail(e.to_string()))? {
        tiff::decoder::DecodingResult::U8(raw) => raw,
        _ => return Err(fail("the TIFF's samples are not 1-bit".into())),
    };
    if raw.len() < size {
        return Err(fail("the sample count differs from the dimensions".into()));
    }
    raw.truncate(size);
    Ok(raw)
}

/// A 1-bit BMP's rows, top row first, each cut to the plane's stride.
fn bmp_rows(bytes: &[u8], line: usize, size: usize, path: &str) -> Result<Vec<u8>, String> {
    let fail = |what: &str| format!("failed to decode {path}: {what}");
    let (rows, facts) = bmp_head(bytes).ok_or_else(|| fail("the BMP header cannot be read"))?;
    let height = facts.height as usize;
    let end = rows
        .line
        .checked_mul(height)
        .and_then(|n| n.checked_add(rows.offset))
        .ok_or_else(|| fail("the image is too large"))?;
    if end > bytes.len() {
        return Err(fail("the pixel data is truncated"));
    }
    let mut out = reserved_vec(size)?;
    for y in 0..height {
        let stored = if rows.top_down { y } else { height - 1 - y };
        let at = rows.offset + stored * rows.line;
        out.extend_from_slice(&bytes[at..at + line]);
    }
    Ok(out)
}

/// The plane as a 1 bpp BMP: a 14-byte file header, a 40-byte
/// BITMAPINFOHEADER (BI_RGB, two colours, the resolution in pixels per
/// metre), the palette black then white (so a bit 1 is white, the plane's
/// own polarity) and the rows bottom-up, each padded to four bytes. A BMP
/// carries no profile and no metadata. The rows are written through
/// `cancel_io::Polled`, polling `job` as they move.
pub fn encode_bmp(
    packed: &[u8],
    dims: (u32, u32),
    resolution: Resolution,
) -> Result<Vec<u8>, String> {
    let line = stride(dims.0);
    let height = dims.1 as usize;
    if packed.len() as u64 != line as u64 * u64::from(dims.1) {
        return Err("encoding failed: the Bitmap plane does not match the dimensions".into());
    }
    let (Ok(width), Ok(rows)) = (i32::try_from(dims.0), i32::try_from(dims.1)) else {
        return Err("encoding failed: a BMP is at most 2147483647 pixels a side".into());
    };
    let padded = (dims.0 as usize).div_ceil(32) * 4;
    let offset = 14 + 40 + 8;
    let image = padded as u64 * height as u64;
    let Ok(total) = u32::try_from(offset as u64 + image) else {
        return Err("encoding failed: a BMP file is at most 4 GiB".into());
    };
    let ppm = |ppi: f32| (f64::from(ppi) / METRES_PER_INCH).round() as i32;
    let resolution = resolution.sane();
    let mut out = reserved_vec(total as usize)?;
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&total.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&(offset as u32).to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&rows.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(image as u32).to_le_bytes());
    out.extend_from_slice(&ppm(resolution.x).to_le_bytes());
    out.extend_from_slice(&ppm(resolution.y).to_le_bytes());
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&[0, 0, 0, 0, 255, 255, 255, 0]);
    let mut sink = out;
    let pad = [0u8; 4];
    let rows = (|| -> std::io::Result<()> {
        for y in (0..height).rev() {
            sink.write_all(&packed[y * line..(y + 1) * line])?;
            sink.write_all(&pad[..padded - line])?;
        }
        Ok(())
    })();
    rows.map_err(|e| format!("encoding failed: {e}"))?;
    Ok(sink)
}
