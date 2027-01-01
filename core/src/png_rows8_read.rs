//! The banded 8-bit native reader (13C-2b): a byte layer plane, channel
//! plane or embedded 8-bit source stored in the writer's form is decoded row
//! by row through png's own row reader (`png::Reader::next_row`,
//! `Transformations::IDENTITY`) straight into 256×256 tiles
//! (`TilePlane::from_rows_with_job`), and a raw mask record is read one row
//! at a time from its span. So an open holds one PNG row, png's small
//! unfiltering window and one tile band beside the decoded tiles, instead of
//! the decoder's whole-plane buffer and the file it was read from.
//!
//! **The master copy** of the shape is `precision_png_rows::decode_native_png`
//! (the RGBA16 reader: limits, identity transformations, the header re-check,
//! `next_row` into the plane, the truncated, row-length and extra-row
//! refusals). This is its twin because the samples and colour types differ:
//! an 8-bit row is copied straight into `[u8; 4]` or `u8` samples, where a
//! 16-bit one is big-endian pairs, and a gray plane is colour type 0.
//!
//! **The writer's form** ([`writer_form`]) is what `png_rows8` writes, and
//! what `image`'s `PngEncoder` wrote before it: 8 bits, colour type 6 (RGBA)
//! or 0 (gray), not interlaced, and no chunk but IHDR, IDAT and IEND. Any
//! other stored PNG (an RGB, 16-bit, gray-alpha, interlaced or annotated one
//! from an older or another writer) is the caller's to decode whole, as the
//! reader always did.
//!
//! **A short IDAT length** ([`Form::ShortIdat`]). Releases 0.4.5 to 0.4.10
//! wrote an IDAT length 65,535 bytes too small when a plane took the stored
//! form and its filtered rows, `(channels·w + 1)·h` bytes, filled whole
//! 65,535-byte blocks: the length is one block short and everything else, the
//! record's own length included, is right. Such a plane is recognised from
//! all of it ([`short_idat`]) and its rows are read straight out of the
//! stored blocks. Anything that differs in one of those facts is read, and
//! refused, as it always was; a sound plane costs no further read. Those
//! releases' 8-bit flat PNGs have the same short length, behind whatever
//! chunks precede the IDAT: [`mend_flat_png`] puts the true one into the
//! bytes a flat open read, before anything decodes them.
//!
//! Errors are bare sentences; each caller adds its plane's prefix.
//! [`band_scratch8`] is what one plane holds beside its tiles, the 8-bit
//! reopen plan's transient (`drdc_reopen_plan`).

use std::io::Read;

use crate::cancel_io::Polled;
use crate::job_control::JobContext;
use crate::native_stream::Payload;
use crate::precision_codec::NATIVE_FIXED;
use crate::precision_png::{stored_zlib_bytes, STORED_BLOCK_HEADER_BYTES, STORED_BLOCK_MAX_BYTES};
use crate::precision_png_rows::NATIVE_BAND_ROWS;
use crate::tile_store::{Sample, TilePlane};

const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
/// IHDR's length and type as the first chunk spells them.
const IHDR_HEAD: [u8; 8] = [0, 0, 0, 13, b'I', b'H', b'D', b'R'];
/// The signature, IHDR's length and type, and its 13 data bytes.
const HEAD_BYTES: usize = 8 + 8 + 13;
/// A chunk's length, type and CRC around its data.
const CHUNK_FRAMING_BYTES: u64 = 12;
/// Where the writer's IDAT starts: the signature and the whole IHDR chunk.
const IDAT_AT: u64 = 33;
/// A chunk's length and type, before its data.
const CHUNK_HEAD_BYTES: u64 = 8;
/// IEND: zero length, the type and its fixed CRC.
const IEND: [u8; 12] = [0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xAE, 0x42, 0x60, 0x82];

/// How a PNG in the writer's form is stored (module doc).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Form {
    /// A sound PNG, decoded by `png`.
    Sound,
    /// Stored blocks behind an IDAT length one block short.
    ShortIdat,
}

/// The banded reader's transient for one plane `width` pixels wide with
/// `channels` samples a pixel: `NATIVE_BAND_ROWS` PNG rows (`channels·w + 1`
/// bytes each, the filter byte included) plus the fixed codec allowance, the
/// 16-bit reader's figure at one byte a sample. Also png's own allocation
/// limit for the decode.
pub(crate) fn band_scratch8(width: u32, channels: u8) -> u64 {
    NATIVE_BAND_ROWS * (u64::from(channels) * u64::from(width) + 1) + NATIVE_FIXED
}

/// The writer's form `png` is in for `channels` (4: RGBA, colour type 6; 1:
/// gray, colour type 0): the PNG signature, an IHDR of bit depth 8, that
/// colour type, compression 0, filter 0 and interlace 0, and a chunk walk
/// that meets nothing but IHDR, IDAT and IEND and ends at the span's end, or
/// an IDAT the walk finds [`short_idat`]. Anything else, a malformed head or
/// chunk walk included, is `Ok(None)`, and the caller decodes the PNG whole.
/// `Err` when the span cannot be read, or when `job` is cancelled.
///
/// The walk reads one chunk head at a time, and a span of very many empty
/// chunks (only a hand-made file holds one: the writer emits three) would
/// be one long unpolled stretch, so it polls `job` once every
/// `job_control::EVERY_INTERVAL` (4096) chunks, through `JobContext::every`
/// counted from the first chunk: the writer's three never reach the
/// interval, so a native open of the writer's planes keeps its checkpoint
/// count. (The 16-bit reader's walk, `precision_png_rows::decode_native_png`
/// over `payload_chunks`, polls at every chunk.)
pub(crate) fn writer_form(
    png: &Payload<'_>,
    channels: u8,
    job: JobContext<'_>,
) -> Result<Option<Form>, String> {
    let colour = match channels {
        4 => 6,
        1 => 0,
        _ => return Ok(None),
    };
    let length = png.len();
    if length < HEAD_BYTES as u64 {
        return Ok(None);
    }
    let mut head = [0_u8; HEAD_BYTES];
    png.read_at(0, &mut head)?;
    let ihdr = &head[16..];
    if head[..8] != SIGNATURE
        || head[8..16] != IHDR_HEAD
        || ihdr[8] != 8
        || ihdr[9] != colour
        || ihdr[10..13] != [0, 0, 0]
    {
        return Ok(None);
    }
    let mut at = SIGNATURE.len() as u64;
    let mut read = 0_usize;
    while at < length {
        if length - at < CHUNK_FRAMING_BYTES {
            return Ok(None);
        }
        read += 1;
        job.every(read)?;
        let mut chunk = [0_u8; 8];
        png.read_at(at, &mut chunk)?;
        if !matches!(&chunk[4..], b"IHDR" | b"IDAT" | b"IEND") {
            return Ok(None);
        }
        let size = u64::from(u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
        if at == IDAT_AT && chunk[4..] == *b"IDAT" {
            let row = u64::from(channels) * u64::from(big_u32(ihdr, 0)) + 1;
            if short_idat(png, at, size, (row, u64::from(big_u32(ihdr, 4))), job)?.is_some() {
                return Ok(Some(Form::ShortIdat));
            }
        }
        at += size + CHUNK_FRAMING_BYTES;
    }
    Ok((at == length).then_some(Form::Sound))
}

/// The true length of a flat 8-bit PNG's IDAT written over a short one
/// (module doc): `bytes` is the whole file, and only the four bytes of that
/// length change. RGBA8 is the one form the flat writer has, its IDAT the
/// first after the profile, metadata and resolution chunks, and IEND follows
/// it. Any other file is left as it is. `Err` only when `job` is cancelled
/// (polled as [`writer_form`]'s walk).
pub(crate) fn mend_flat_png(bytes: &mut [u8], job: JobContext<'_>) -> Result<(), String> {
    if bytes.len() < HEAD_BYTES
        || bytes[..8] != SIGNATURE
        || bytes[8..16] != IHDR_HEAD
        || bytes[24..29] != [8, 6, 0, 0, 0]
    {
        return Ok(());
    }
    let rows = (
        4 * u64::from(big_u32(bytes, 16)) + 1,
        u64::from(big_u32(bytes, 20)),
    );
    let length = bytes.len() as u64;
    let mut at = IDAT_AT;
    let mut read = 0_usize;
    while at + CHUNK_FRAMING_BYTES <= length {
        read += 1;
        job.every(read)?;
        let head = at as usize;
        let size = u64::from(big_u32(bytes, head));
        match &bytes[head + 4..head + 8] {
            b"IDAT" => {
                let length = short_idat(&Payload::Bytes(bytes), at, size, rows, job)?
                    .and_then(|length| u32::try_from(length).ok());
                if let Some(length) = length {
                    bytes[head..head + 4].copy_from_slice(&length.to_be_bytes());
                }
                return Ok(());
            }
            b"IEND" => return Ok(()),
            _ => at += size + CHUNK_FRAMING_BYTES,
        }
    }
    Ok(())
}

/// The big-endian u32 at `at`.
fn big_u32(bytes: &[u8], at: usize) -> u32 {
    u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

/// The true length of the IDAT at `idat`, whose chunk head states `stated`
/// bytes, when it is the writer's stored stream of `height` rows of `row`
/// bytes (the filter byte included) behind a length one block short (module
/// doc); `None` for any other. The numbers
/// decide first, from what the walk already read: the rows fill whole
/// blocks, `stated` is 65,535 under their stream's true length, and the span
/// holds exactly that stream and IEND. Only then is the stream read, a block
/// at a time (within [`band_scratch8`]'s fixed part), polling `job` at each:
/// every block header, filter byte 0 at each row, a CRC that fails where
/// `stated` puts it and matches 65,535 bytes further on, and IEND after it.
fn short_idat(
    png: &Payload<'_>,
    idat: u64,
    stated: u64,
    (row, height): (u64, u64),
    job: JobContext<'_>,
) -> Result<Option<u64>, String> {
    const HEADER: usize = STORED_BLOCK_HEADER_BYTES as usize;
    const FULL: usize = HEADER + STORED_BLOCK_MAX_BYTES as usize;
    /// Where the short length ends in the last block: it counts that block's
    /// header and, as four bytes of its data, the checksum.
    const STATED_END: usize = HEADER + 4;
    let Some(filtered) = row.checked_mul(height).filter(|&n| n > 0) else {
        return Ok(None);
    };
    let Some(zlib) = stored_zlib_bytes(filtered) else {
        return Ok(None);
    };
    if !filtered.is_multiple_of(STORED_BLOCK_MAX_BYTES)
        || stated.checked_add(STORED_BLOCK_MAX_BYTES) != Some(zlib)
        || zlib.checked_add(idat + CHUNK_FRAMING_BYTES + IEND.len() as u64) != Some(png.len())
    {
        return Ok(None);
    }
    let mut head = [0_u8; 2];
    let zlib_at = idat + CHUNK_HEAD_BYTES;
    png.read_at(zlib_at, &mut head)?;
    if head != [0x78, 0x01] {
        return Ok(None);
    }
    let mut crc = crc32fast::Hasher::new();
    crc.update(b"IDAT");
    crc.update(&head);
    let mut block = Vec::new();
    if block.try_reserve_exact(FULL).is_err() {
        return Ok(None);
    }
    block.resize(FULL, 0_u8);
    let blocks = filtered / STORED_BLOCK_MAX_BYTES;
    let mut at = zlib_at + head.len() as u64;
    // The filter byte's place in the block at hand, or past it.
    let mut filter = 0;
    for index in 0..blocks {
        job.check()?;
        png.read_at(at, &mut block)?;
        at += FULL as u64;
        let last = index + 1 == blocks;
        if block[..HEADER] != [u8::from(last), 0xFF, 0xFF, 0, 0] {
            return Ok(None);
        }
        while filter < STORED_BLOCK_MAX_BYTES {
            if block[HEADER + filter as usize] != 0 {
                return Ok(None);
            }
            filter += row;
        }
        filter -= STORED_BLOCK_MAX_BYTES;
        let (stated_part, rest) = block.split_at(if last { STATED_END } else { 0 });
        crc.update(stated_part);
        if last && crc.clone().finalize().to_be_bytes() == rest[..4] {
            return Ok(None);
        }
        crc.update(rest);
    }
    // The checksum, the chunk's CRC and IEND.
    let mut tail = [0_u8; 4 + 4 + IEND.len()];
    png.read_at(at, &mut tail)?;
    crc.update(&tail[..4]);
    Ok((tail[4..8] == crc.finalize().to_be_bytes() && tail[8..] == IEND).then_some(zlib))
}

/// Decodes a writer's-form RGBA8 PNG of `dimensions` into a tiled plane, row
/// by row (module doc). Nothing is shared between tiles, as a decoded layer
/// plane never was.
pub(crate) fn decode_rgba8(
    png: &Payload<'_>,
    form: Form,
    dimensions: (u32, u32),
    job: JobContext<'_>,
) -> Result<TilePlane<[u8; 4]>, String> {
    decode(png, form, dimensions, 4, false, job, |data, row| {
        row.copy_from_slice(data.as_chunks::<4>().0);
    })
}

/// Decodes a writer's-form gray PNG of `dimensions` into a tiled plane, row
/// by row (module doc). A uniform tile is shared, so a uniform channel stays
/// a few tiles, as `GrayRaster::new` keeps one.
pub(crate) fn decode_gray8(
    png: &Payload<'_>,
    form: Form,
    dimensions: (u32, u32),
    job: JobContext<'_>,
) -> Result<TilePlane<u8>, String> {
    decode(png, form, dimensions, 1, true, job, |data, row| {
        row.copy_from_slice(data);
    })
}

/// A raw mask span (`w·h` bytes, row 0 first) as a tiled plane, one
/// `read_at` per row, a uniform tile shared as [`decode_gray8`] shares one.
/// The caller guarantees `w·h ≤ MAX_PIXELS`: the tile store refuses a larger
/// plane.
pub(crate) fn raw_gray8(
    raw: &Payload<'_>,
    (width, height): (u32, u32),
    job: JobContext<'_>,
) -> Result<TilePlane<u8>, String> {
    if raw.len() != u64::from(width) * u64::from(height) {
        return Err("raw mask length differs from its dimensions".into());
    }
    TilePlane::from_rows_shared_with_job(
        width,
        height,
        |y, row| raw.read_at(u64::from(y) * u64::from(width), row),
        job,
    )
}

/// The row decode both PNG planes share: png's reader over the span through
/// `cancel_io::Polled`, limited to [`band_scratch8`], the header checked
/// against the form and `dimensions` the caller preflighted, each row handed
/// to `unpack`, then the end of the frame. A [`Form::ShortIdat`] plane's rows
/// come from [`decode_stored`] instead.
fn decode<S: Sample>(
    png: &Payload<'_>,
    form: Form,
    (width, height): (u32, u32),
    channels: u8,
    share: bool,
    job: JobContext<'_>,
    unpack: impl Fn(&[u8], &mut [S]),
) -> Result<TilePlane<S>, String> {
    job.check()?;
    if form == Form::ShortIdat {
        return decode_stored(png, (width, height), channels, share, job, unpack);
    }
    let limit = usize::try_from(band_scratch8(width, channels))
        .map_err(|_| "PNG exceeds the decoder limit")?;
    let mut decoder =
        png::Decoder::new_with_limits(Polled::new(png.reader(), job), png::Limits { bytes: limit });
    decoder.set_transformations(png::Transformations::IDENTITY);
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let info = reader.info();
    let colour = if channels == 4 {
        png::ColorType::Rgba
    } else {
        png::ColorType::Grayscale
    };
    if info.interlaced
        || (info.width, info.height) != (width, height)
        || info.bit_depth != png::BitDepth::Eight
        || info.color_type != colour
    {
        return Err("PNG header changed after preflight".into());
    }
    job.check()?;
    let row_bytes = usize::from(channels) * width as usize;
    let fill = |_: u32, row: &mut [S]| -> Result<(), String> {
        let data = reader
            .next_row()
            .map_err(|e| e.to_string())?
            .ok_or("PNG is truncated")?
            .data();
        if data.len() != row_bytes {
            return Err("PNG row length differs".into());
        }
        unpack(data, row);
        Ok(())
    };
    let plane = tiled((width, height), share, job, fill)?;
    // The end of the frame: png advances over the rest of the image data,
    // checking its CRCs, as its whole-frame read does.
    if reader.next_row().map_err(|e| e.to_string())?.is_some() {
        return Err("PNG has extra rows".into());
    }
    job.check()?;
    Ok(plane)
}

/// The tiles of the rows `fill` answers, a uniform tile shared with `share`.
fn tiled<S: Sample>(
    (width, height): (u32, u32),
    share: bool,
    job: JobContext<'_>,
    fill: impl FnMut(u32, &mut [S]) -> Result<(), String>,
) -> Result<TilePlane<S>, String> {
    if share {
        TilePlane::from_rows_shared_with_job(width, height, fill, job)
    } else {
        TilePlane::from_rows_with_job(width, height, fill, job)
    }
}

/// The rows of a [`Form::ShortIdat`] plane: the stored blocks read in order,
/// each row's filter byte (0, which [`short_idat`] checked) and the block
/// headers stepped over. Holds one row beside the reader.
fn decode_stored<S: Sample>(
    png: &Payload<'_>,
    (width, height): (u32, u32),
    channels: u8,
    share: bool,
    job: JobContext<'_>,
    unpack: impl Fn(&[u8], &mut [S]),
) -> Result<TilePlane<S>, String> {
    let row_bytes = usize::from(channels) * width as usize;
    let filtered = (row_bytes as u64 + 1) * u64::from(height);
    let form_bytes = stored_zlib_bytes(filtered)
        .and_then(|zlib| zlib.checked_add(IDAT_AT + CHUNK_FRAMING_BYTES + IEND.len() as u64));
    if form_bytes != Some(png.len()) {
        return Err("PNG header changed after preflight".into());
    }
    let mut line = Vec::new();
    line.try_reserve_exact(row_bytes + 1)
        .map_err(|_| "could not allocate native input")?;
    line.resize(row_bytes + 1, 0_u8);
    let mut blocks = StoredBlocks {
        input: Polled::new(png.reader(), job),
        left: 0,
    };
    // Up to the first block: the PNG's head and the zlib header.
    blocks
        .input
        .read_exact(&mut [0_u8; (IDAT_AT + CHUNK_HEAD_BYTES) as usize + 2])
        .map_err(|e| e.to_string())?;
    let plane = tiled((width, height), share, job, |_, row: &mut [S]| {
        blocks.fill(&mut line).map_err(|e| e.to_string())?;
        unpack(&line[1..], row);
        Ok(())
    })?;
    job.check()?;
    Ok(plane)
}

/// The data of full stored blocks, one after another.
struct StoredBlocks<R> {
    input: R,
    /// What is left of the block at hand.
    left: usize,
}

impl<R: Read> StoredBlocks<R> {
    fn fill(&mut self, mut out: &mut [u8]) -> std::io::Result<()> {
        while !out.is_empty() {
            if self.left == 0 {
                self.input
                    .read_exact(&mut [0_u8; STORED_BLOCK_HEADER_BYTES as usize])?;
                self.left = STORED_BLOCK_MAX_BYTES as usize;
            }
            let take = self.left.min(out.len());
            let (run, rest) = out.split_at_mut(take);
            self.input.read_exact(run)?;
            self.left -= take;
            out = rest;
        }
        Ok(())
    }
}
