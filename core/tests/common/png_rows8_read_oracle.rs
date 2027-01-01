//! `core/src/png_rows8_read.rs` as it was before Blood took its walks (`blood/png_rows8_read.blood`), with the stored sizes of
//! `core/src/precision_png.rs` it reads: the parity tests' oracle.

use std::io::Read;

use crate::job_oracle::JobContext;

/// A span in memory, by the live `Payload`'s names.
struct Payload<'a>(&'a [u8]);

impl Payload<'_> {
    fn len(&self) -> u64 {
        self.0.len() as u64
    }

    fn read_at(&self, at: u64, out: &mut [u8]) -> Result<(), String> {
        let bytes = self.0.get(at as usize..).and_then(|b| b.get(..out.len()));
        out.copy_from_slice(bytes.ok_or("unexpected end of file")?);
        Ok(())
    }
}

/// The zlib stream's 2-byte header plus its Adler-32.
const ZLIB_FRAMING_BYTES: u64 = 6;
/// A stored deflate block's BFINAL/BTYPE byte plus LEN and NLEN.
pub const STORED_BLOCK_HEADER_BYTES: u64 = 5;
/// The most data one stored deflate block carries.
pub const STORED_BLOCK_MAX_BYTES: u64 = 65_535;
/// The exact length of the zlib stream fdeflate's `StoredOnlyCompressor`
/// writes for `raw` bytes (at least one): stored blocks of at most 65,535
/// bytes inside the zlib framing. `None` when it overflows. Never
/// `StoredOnlyCompressor::compressed_size`, which for a whole number of full
/// blocks counts the last one as empty, 65,535 bytes short.
pub fn stored_zlib_bytes(raw: u64) -> Option<u64> {
    raw.div_ceil(STORED_BLOCK_MAX_BYTES)
        .checked_mul(STORED_BLOCK_HEADER_BYTES)
        .and_then(|v| v.checked_add(raw))
        .and_then(|v| v.checked_add(ZLIB_FRAMING_BYTES))
}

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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// A sound PNG, decoded by `png`.
    Sound,
    /// Stored blocks behind an IDAT length one block short.
    ShortIdat,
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
pub fn writer_form(png: &[u8], channels: u8, job: JobContext<'_>) -> Result<Option<Form>, String> {
    let colour = match channels {
        4 => 6,
        1 => 0,
        _ => return Ok(None),
    };
    let png = &Payload(png);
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
pub fn mend_flat_png(bytes: &mut [u8], job: JobContext<'_>) -> Result<(), String> {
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
                let length = short_idat(&Payload(bytes), at, size, rows, job)?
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

/// The data of full stored blocks, one after another.
pub struct StoredBlocks<R> {
    pub input: R,
    /// What is left of the block at hand.
    pub left: usize,
}

impl<R: Read> StoredBlocks<R> {
    pub fn fill(&mut self, mut out: &mut [u8]) -> std::io::Result<()> {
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
