//! `core/src/precision_png.rs` and the sums of `precision_png_rows.rs` as they were before `blood/precision_png.blood` and
//! `blood/precision_png_rows.blood`, over a plane of pixels whose rows come in runs of a tile's width.

use std::io::{Seek, SeekFrom, Write};

use doctored_core::blood::probe_codecs::Puts;
use doctored_core::blood::probe_files::declared;

use crate::job_oracle::{reserved_vec, JobContext};

const PNG_SIGNATURE: [u8; 8] = *b"\x89PNG\r\n\x1a\n";
const MAX_PIXELS: u64 = 100_000_000;
const MAX_DRDC_PNG_LEN: u32 = 1024 * 1024 * 1024;
const NATIVE_FIXED: u64 = 4 * 1024 * 1024;

pub fn pixel_count(width: u32, height: u32) -> Result<usize, String> {
    let count = u64::from(width) * u64::from(height);
    if count == 0 || count > MAX_PIXELS {
        return Err("precision prototype dimensions exceed the supported pixel limit".into());
    }
    usize::try_from(count).map_err(|_| "precision pixel count exceeds addressable memory".into())
}

pub fn png_header(bytes: &[u8], native: bool) -> Result<((u32, u32), u8), String> {
    if bytes.len() < 33
        || bytes[..8] != PNG_SIGNATURE
        || &bytes[8..16] != b"\0\0\0\rIHDR"
        || crc32fast::hash(&bytes[12..29]) != u32::from_be_bytes(bytes[29..33].try_into().unwrap())
    {
        return Err("high-depth decode: invalid PNG header".into());
    }
    let w = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
    let h = u32::from_be_bytes(bytes[20..24].try_into().unwrap());
    // Colour types 0 and 4 are 16-bit GRAY and GRAY+ALPHA (Phase 11D); they
    // are an INPUT form only, interpreted by `gray16_import`, and a NATIVE
    // payload is still exactly type 6.
    if bytes[24] != 16 || !matches!(bytes[25], 0 | 2 | 4 | 6) || (native && bytes[25] != 6) {
        return Err("high-depth depth: genuine Gray/GrayA/RGB/RGBA16 PNG input is required".into());
    }
    if bytes[26] != 0 || bytes[27] != 0 || bytes[28] > 1 {
        return Err("high-depth format: unsupported PNG coding".into());
    }
    // The banded native reader (`precision_png_rows`) decodes rows
    // straight into tiles, which Adam7 cannot do; no Doctored writer emits
    // an interlaced plane (`put_native_png` writes interlace 0).
    if native && bytes[28] != 0 {
        return Err("high-depth native: layer PNG must not be interlaced".into());
    }
    pixel_count(w, h)?;
    let channels = match bytes[25] {
        0 => 1,
        4 => 2,
        2 => 3,
        _ => 4,
    };
    Ok(((w, h), channels))
}

pub fn png_chunks(
    bytes: &[u8],
    mut visit: impl FnMut(&[u8]) -> Result<(), String>,
) -> Result<(), String> {
    let mut at = 8_usize;
    while at < bytes.len() {
        let head = bytes
            .get(at..at + 8)
            .ok_or("high-depth decode: truncated PNG chunk")?;
        let size = u32::from_be_bytes(head[..4].try_into().unwrap()) as usize;
        let end = at
            .checked_add(size)
            .and_then(|v| v.checked_add(12))
            .filter(|&v| v <= bytes.len())
            .ok_or("high-depth decode: truncated PNG chunk")?;
        visit(&head[4..8])?;
        at = end;
    }
    Ok(())
}

/// Which PNG colour chunks may sit beside which profile declaration.
///
/// `has_icc` means "a profile that PARSED" — for a gray image a GRAY ICC
/// read through `icc_lut::ProofProfile` (`gray` true), for an RGB one the
/// `IccProfile` the open reads — the `iCCP`'s, or the one a bare
/// `gAMA`/`cHRM` describes (`png_declared::profile`), which the caller reads
/// in its place. So `gAMA`/`cHRM` with no parsed profile and no `sRGB` is
/// either a declaration `png_declared` could not use, refused with its
/// clause, or a gray image's lone `cHRM`, which is not read: it declares
/// nothing, so the file opens untagged. `gray` decides which chunks a gray
/// image reads (`png_declared`'s module doc).
pub fn png_profile_contract(bytes: &[u8], has_icc: bool, gray: bool) -> Result<(), String> {
    let (mut srgb, mut transfer, mut icc) = (false, false, false);
    png_chunks(bytes, |kind| {
        match kind {
            b"sRGB" => srgb = true,
            b"gAMA" | b"cHRM" => transfer = true,
            b"iCCP" => icc = true,
            b"cICP" | b"mDCV" | b"cLLI" => {
                return Err("high-depth profile: PNG HDR/CICP interpretation is unavailable".into())
            }
            _ => {}
        }
        Ok(())
    })?;
    if icc && !has_icc {
        return Err("high-depth profile: embedded PNG profile could not be decoded".into());
    }
    if transfer && !has_icc && !srgb {
        declared(bytes, gray).map_err(|clause| format!("high-depth profile: {clause}"))?;
    }
    Ok(())
}

pub fn inspect_native_png(bytes: &[u8]) -> Result<(u32, u32), String> {
    let (dimensions, _) = png_header(bytes, true)?;
    Ok(dimensions)
}

/// The PNG signature's length (`PNG_SIGNATURE`).
const PNG_SIGNATURE_BYTES: u64 = PNG_SIGNATURE.len() as u64;
/// A chunk's length, type and CRC around its data.
const PNG_CHUNK_FRAMING_BYTES: u64 = 12;
/// IHDR's data.
const PNG_IHDR_DATA_BYTES: u64 = 13;
/// The zlib stream's 2-byte header plus its Adler-32.
const ZLIB_FRAMING_BYTES: u64 = 6;
/// A stored deflate block's BFINAL/BTYPE byte plus LEN and NLEN.
const STORED_BLOCK_HEADER_BYTES: u64 = 5;
/// The most data one stored deflate block carries.
const STORED_BLOCK_MAX_BYTES: u64 = 65_535;
/// png's `MAX_IDAT_CHUNK_LEN` (`u32::MAX >> 1`).
const IDAT_CHUNK_MAX_BYTES: u64 = (1 << 31) - 1;

/// The exact stored length of a native RGBA16 PNG of `dimensions` (derived
/// in the module doc's `# Encoded bound`).
pub fn native_png_encoded_bound(dimensions: (u32, u32)) -> Result<u64, String> {
    const OVERFLOW: &str = "high-depth native PNG bound overflow";
    pixel_count(dimensions.0, dimensions.1)?;
    let (w, h) = (u64::from(dimensions.0), u64::from(dimensions.1));
    // R: per row, filter byte 0 then 8 bytes per RGBA16 pixel.
    let rows = w
        .checked_mul(8)
        .and_then(|v| v.checked_add(1))
        .and_then(|v| v.checked_mul(h))
        .ok_or(OVERFLOW)?;
    // Z: stored blocks of at most 65,535 bytes inside the zlib framing.
    let zlib = rows
        .div_ceil(STORED_BLOCK_MAX_BYTES)
        .checked_mul(STORED_BLOCK_HEADER_BYTES)
        .and_then(|v| v.checked_add(rows))
        .and_then(|v| v.checked_add(ZLIB_FRAMING_BYTES))
        .ok_or(OVERFLOW)?;
    // L: signature, IHDR, the IDAT chunks, IEND.
    zlib.div_ceil(IDAT_CHUNK_MAX_BYTES)
        .checked_mul(PNG_CHUNK_FRAMING_BYTES)
        .and_then(|v| v.checked_add(zlib))
        .and_then(|v| v.checked_add(PNG_SIGNATURE_BYTES))
        .and_then(|v| v.checked_add(PNG_CHUNK_FRAMING_BYTES + PNG_IHDR_DATA_BYTES))
        .and_then(|v| v.checked_add(PNG_CHUNK_FRAMING_BYTES))
        .ok_or_else(|| OVERFLOW.into())
}
/// Decode scratch per pixel of the largest native raster PNG decoded WHOLE
/// (measured in the module doc; was 32): HEAD's whole-plane figure
/// before the banded reader (`precision_png_rows`). It is now the float reopen
/// figure and an 8-bit original's banded term (`image::load_from_memory`
/// decodes it unbanded) in `precision_native_plan::reopen_scratch`, and no
/// longer caps the 16-bit reopen figure; the reader, the
/// asset inspector and the edit-time reopen envelope all read it through
/// [`native_png_decode_scratch`], so the writer never produces a file its
/// reader refuses.
pub const NATIVE_DECODE_BYTES_PER_PIXEL: u64 = 27;

pub fn native_png_decode_scratch(dimensions: (u32, u32)) -> Result<u64, String> {
    Ok(
        pixel_count(dimensions.0, dimensions.1)? as u64 * NATIVE_DECODE_BYTES_PER_PIXEL
            + NATIVE_FIXED,
    )
}
/// The writer's transient beside `out`: one row plus the fixed allowance
/// ([`put_native_png`] streams the rows, measured in the module doc).
pub fn native_png_encode_scratch(dimensions: (u32, u32)) -> Result<u64, String> {
    pixel_count(dimensions.0, dimensions.1)?;
    Ok(8 * u64::from(dimensions.0) + NATIVE_FIXED)
}

/// The bytes of a native PNG around its zlib stream: the signature, IHDR,
/// the one IDAT's framing and IEND.
const PNG_FRAMING_BYTES: u64 = PNG_SIGNATURE_BYTES
    + PNG_CHUNK_FRAMING_BYTES
    + PNG_IHDR_DATA_BYTES
    + 2 * PNG_CHUNK_FRAMING_BYTES;
/// IEND: zero length, the type and its fixed CRC.
const PNG_IEND: [u8; 12] = [0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xAE, 0x42, 0x60, 0x82];

/// The plane's row in runs that end where a tile does.
fn row_segments(pixels: &[[u16; 4]], width: usize, y: usize) -> impl Iterator<Item = &[[u16; 4]]> {
    pixels[y * width..(y + 1) * width].chunks(256)
}

pub fn put_native_png(
    out: &mut Puts,
    pixels: &[[u16; 4]],
    (width, height): (u32, u32),
    bound: u64,
    job: JobContext<'_>,
) -> Result<(), String> {
    const ENCODING: &str = "high-depth PNG encoding failed";
    let length = native_png_encoded_bound((width, height))?;
    let zlib = length - PNG_FRAMING_BYTES;
    if length > u64::from(MAX_DRDC_PNG_LEN) || zlib > IDAT_CHUNK_MAX_BYTES {
        return Err("encoded high-depth PNG exceeds its admitted bound".into());
    }
    if (out.bytes.len() as u64)
        .checked_add(8 + length)
        .is_none_or(|size| size > bound)
    {
        return Err("high-depth native encoding exceeds its admitted size".into());
    }
    if out.full {
        return Err("could not allocate high-depth native output".into());
    }
    out.put(&length.to_le_bytes())?;
    let start = out.bytes.len() as u64;
    out.put(&PNG_SIGNATURE)?;
    let mut ihdr = [0_u8; 17];
    ihdr[..4].copy_from_slice(b"IHDR");
    ihdr[4..8].copy_from_slice(&width.to_be_bytes());
    ihdr[8..12].copy_from_slice(&height.to_be_bytes());
    // 16 bits, colour type 6 (RGBA), deflate, adaptive filtering, no interlace.
    ihdr[12..].copy_from_slice(&[16, 6, 0, 0, 0]);
    out.put(&(PNG_IHDR_DATA_BYTES as u32).to_be_bytes())?;
    out.put(&ihdr)?;
    out.put(&crc32fast::hash(&ihdr).to_be_bytes())?;
    out.put(&(zlib as u32).to_be_bytes())?;
    out.put(b"IDAT")?;
    job.report(0.1, 1)?;
    let mut row = reserved_vec(8 * width as usize)?;
    row.resize(8 * width as usize, 0_u8);
    let mut compressor = fdeflate::StoredOnlyCompressor::new(IdatWindow::new(&mut *out)?)
        .map_err(|e| format!("{ENCODING}: {e}"))?;
    let mut i = 0;
    for y in 0..height {
        let mut at = 0;
        for run in row_segments(pixels, width as usize, y as usize) {
            for pixel in run {
                job.every(i)?;
                i += 1;
                for value in pixel {
                    row[at..at + 2].copy_from_slice(&value.to_be_bytes());
                    at += 2;
                }
            }
        }
        if at != row.len() {
            return Err(format!("{ENCODING}: row {y} is short"));
        }
        compressor
            .write_data(&[0])
            .and_then(|()| compressor.write_data(&row))
            .map_err(|e| format!("{ENCODING}: {e}"))?;
    }
    let window = compressor
        .finish()
        .map_err(|e| format!("{ENCODING}: {e}"))?;
    let crc = window.close()?;
    job.report(0.3, 1)?;
    out.put(&crc.to_be_bytes())?;
    out.put(&PNG_IEND)?;
    job.check()?;
    if out.bytes.len() as u64 - start != length {
        return Err("high-depth native: encoded PNG length differs from its planned bound".into());
    }
    Ok(())
}

/// The IDAT's zlib bytes on their way to the sink: a `Write + Seek`
/// window that keeps at least the last [`IDAT_WINDOW_KEEP_BYTES`] bytes
/// uncommitted, because `StoredOnlyCompressor` seeks back over the stored
/// block it just filled (65,535 bytes and its 5-byte header) to patch the
/// header. Older bytes are final: they go to the sink and into the IDAT CRC,
/// which starts over the chunk type. A seek outside the window is an error
/// (the compressor never makes one). `write` never returns `Err`, because
/// `finish` unwraps its last write: the first sink error is kept and
/// returned by [`IdatWindow::close`]. The 8-bit row encoder's stored pass
/// (`png_rows8`) writes through it too.
pub struct IdatWindow<'s> {
    sink: &'s mut Puts,
    crc: crc32fast::Hasher,
    buffer: Vec<u8>,
    /// The stream offset of `buffer[0]`.
    base: u64,
    /// The stream offset the next write lands at.
    pos: u64,
    error: Option<String>,
}

/// Two stored blocks with their headers: more than one seek-back can span.
const IDAT_WINDOW_KEEP_BYTES: usize = 2 * 65_540;
/// The window commits once it holds this much, so with one ≤ 65,535-byte
/// write on top it stays under 256 KiB (`NATIVE_STREAM_WINDOW_BYTES`' writer
/// share).
const IDAT_WINDOW_COMMIT_BYTES: usize = 192 * 1024;

impl<'s> IdatWindow<'s> {
    pub fn new(sink: &'s mut Puts) -> Result<Self, String> {
        let mut crc = crc32fast::Hasher::new();
        crc.update(b"IDAT");
        let mut buffer = Vec::new();
        buffer
            .try_reserve_exact(IDAT_WINDOW_COMMIT_BYTES + 64 * 1024)
            .map_err(|_| "could not allocate high-depth native output")?;
        Ok(Self {
            sink,
            crc,
            buffer,
            base: 0,
            pos: 0,
            error: None,
        })
    }

    /// Commits the first `count` buffered bytes.
    fn commit(&mut self, count: usize) {
        let bytes = &self.buffer[..count];
        self.crc.update(bytes);
        if self.error.is_none() {
            if let Err(e) = self.sink.put(bytes) {
                self.error = Some(e);
            }
        }
        self.buffer.drain(..count);
        self.base += count as u64;
    }

    /// Commits the rest and answers the IDAT CRC, or the first sink error.
    pub fn close(mut self) -> Result<u32, String> {
        let rest = self.buffer.len();
        self.commit(rest);
        match self.error {
            Some(e) => Err(e),
            None => Ok(self.crc.finalize()),
        }
    }
}

impl Write for IdatWindow<'_> {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        let at = (self.pos - self.base) as usize;
        let overlap = (self.buffer.len() - at).min(data.len());
        self.buffer[at..at + overlap].copy_from_slice(&data[..overlap]);
        self.buffer.extend_from_slice(&data[overlap..]);
        self.pos += data.len() as u64;
        let end = self.base + self.buffer.len() as u64;
        if self.pos == end && self.buffer.len() >= IDAT_WINDOW_COMMIT_BYTES {
            self.commit(self.buffer.len() - IDAT_WINDOW_KEEP_BYTES);
        }
        Ok(data.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Seek for IdatWindow<'_> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let end = self.base + self.buffer.len() as u64;
        let target = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::End(delta) => end.checked_add_signed(delta),
            SeekFrom::Current(delta) => self.pos.checked_add_signed(delta),
        };
        match target {
            Some(at) if (self.base..=end).contains(&at) => {
                self.pos = at;
                Ok(at)
            }
            _ => Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "seek outside the native IDAT window",
            )),
        }
    }
}

/// `precision_png_rows`' figure for a plane decoded by rows.
pub fn native_png_band_scratch(dimensions: (u32, u32)) -> Result<u64, String> {
    const NATIVE_BAND_ROWS: u64 = 16;
    pixel_count(dimensions.0, dimensions.1)?;
    Ok(NATIVE_BAND_ROWS * (8 * u64::from(dimensions.0) + 1) + NATIVE_FIXED)
}

/// `decode_native_png` without its tiles: `tiled` polls as they do before the rows of each band.
pub fn decode_native_png(
    png: &[u8],
    dimensions: (u32, u32),
    job: JobContext<'_>,
) -> Result<Vec<[u16; 4]>, String> {
    let decode_error =
        |e: png::DecodingError| format!("high-depth native: layer PNG decode failed: {e}");
    job.check()?;
    if inspect_native_png(png.get(..33).ok_or("the span is short")?)? != dimensions {
        return Err("high-depth native: layer PNG dimensions changed".into());
    }
    png_chunks(png, |kind| {
        job.check()?;
        if matches!(kind, b"IHDR" | b"IDAT" | b"IEND") {
            Ok(())
        } else {
            Err("high-depth native: layer PNG must contain pixels only".into())
        }
    })?;
    let limit = usize::try_from(native_png_band_scratch(dimensions)?)
        .map_err(|_| "high-depth native: layer PNG exceeds the decoder limit")?;
    let source = std::io::Cursor::new(png);
    let mut decoder = png::Decoder::new_with_limits(source, png::Limits { bytes: limit });
    decoder.set_transformations(png::Transformations::IDENTITY);
    let mut reader = decoder.read_info().map_err(decode_error)?;
    let info = reader.info();
    if info.interlaced {
        return Err("high-depth native: layer PNG must not be interlaced".into());
    }
    if (info.width, info.height) != dimensions
        || info.bit_depth != png::BitDepth::Sixteen
        || info.color_type != png::ColorType::Rgba
    {
        return Err("high-depth native: layer PNG dimensions changed".into());
    }
    job.check()?;
    let row_bytes = 8 * dimensions.0 as usize;
    let mut i = 0_usize;
    let mut out = Vec::new();
    for y in 0..dimensions.1 {
        if y % 256 == 0 {
            job.check()?;
        }
        let data = reader
            .next_row()
            .map_err(decode_error)?
            .ok_or("high-depth native: layer PNG is truncated")?
            .data();
        if data.len() != row_bytes {
            return Err("high-depth native: layer PNG row length differs".into());
        }
        for bytes in data.as_chunks::<8>().0 {
            job.every(i)?;
            i += 1;
            out.push(std::array::from_fn(|c| {
                u16::from_be_bytes([bytes[2 * c], bytes[2 * c + 1]])
            }));
        }
    }
    if reader.next_row().map_err(decode_error)?.is_some() {
        return Err("high-depth native: layer PNG has extra rows".into());
    }
    job.check()?;
    Ok(out)
}
