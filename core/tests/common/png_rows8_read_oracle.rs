//! `core/src/png_rows8_read.rs` as it was before Blood took the chunk walk (`blood/png_rows8_read.blood`): the parity tests' oracle.

use crate::job_oracle::JobContext;

const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
/// IHDR's length and type as the first chunk spells them.
const IHDR_HEAD: [u8; 8] = [0, 0, 0, 13, b'I', b'H', b'D', b'R'];
/// The signature, IHDR's length and type, and its 13 data bytes.
const HEAD_BYTES: usize = 8 + 8 + 13;
/// A chunk's length, type and CRC around its data.
const CHUNK_FRAMING_BYTES: u64 = 12;

/// Whether `png` is in the writer's form for `channels` (4: RGBA, colour
/// type 6; 1: gray, colour type 0): the PNG signature, an IHDR of bit depth
/// 8, that colour type, compression 0, filter 0 and interlace 0, and a chunk
/// walk that meets nothing but IHDR, IDAT and IEND and ends at the span's
/// end. Anything else, a malformed head or chunk walk included, is
/// `Ok(false)`, and the caller decodes the PNG whole. `Err` when the span
/// cannot be read, or when `job` is cancelled during the walk.
///
/// The walk reads one chunk head at a time, and a span of very many empty
/// chunks (only a hand-made file holds one: the writer emits three) would
/// be one long unpolled stretch, so it polls `job` once every
/// `job_control::EVERY_INTERVAL` (4096) chunks, through `JobContext::every`
/// counted from the first chunk: the writer's three never reach the
/// interval, so a native open of the writer's planes keeps its checkpoint
/// count. (The 16-bit reader's walk, `precision_png_rows::decode_native_png`
/// over `payload_chunks`, polls at every chunk.)
pub fn writer_form(png: &[u8], channels: u8, job: JobContext<'_>) -> Result<bool, String> {
    let colour = match channels {
        4 => 6,
        1 => 0,
        _ => return Ok(false),
    };
    let length = png.len() as u64;
    if length < HEAD_BYTES as u64 {
        return Ok(false);
    }
    let mut head = [0_u8; HEAD_BYTES];
    head.copy_from_slice(&png[..HEAD_BYTES]);
    let ihdr = &head[16..];
    if head[..8] != SIGNATURE
        || head[8..16] != IHDR_HEAD
        || ihdr[8] != 8
        || ihdr[9] != colour
        || ihdr[10..13] != [0, 0, 0]
    {
        return Ok(false);
    }
    let mut at = SIGNATURE.len() as u64;
    let mut read = 0_usize;
    while at < length {
        if length - at < CHUNK_FRAMING_BYTES {
            return Ok(false);
        }
        read += 1;
        job.every(read)?;
        let mut chunk = [0_u8; 8];
        chunk.copy_from_slice(&png[at as usize..at as usize + 8]);
        if !matches!(&chunk[4..], b"IHDR" | b"IDAT" | b"IEND") {
            return Ok(false);
        }
        let size = u64::from(u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
        at += size + CHUNK_FRAMING_BYTES;
    }
    Ok(at == length)
}
