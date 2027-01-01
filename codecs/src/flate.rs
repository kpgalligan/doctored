//! Deflate, inflate and CRC-32 over buffers in memory: `miniz_oxide` and `crc32fast`.

use miniz_oxide::inflate::core::inflate_flags::{
    TINFL_FLAG_PARSE_ZLIB_HEADER, TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF,
};
use miniz_oxide::inflate::core::{decompress, DecompressorOxide};
use miniz_oxide::inflate::TINFLStatus;

use crate::{bytes, guarded, lent, lent_mut, DrcBytes, DONE, MORE, REFUSED};

/// A stream's `framing`: deflate alone, as in a ZIP entry, or inside zlib's header and checksum.
pub const RAW: u32 = 0;
pub const ZLIB: u32 = 1;

fn flags(framing: u32) -> u32 {
    let header = if framing == RAW {
        0
    } else {
        TINFL_FLAG_PARSE_ZLIB_HEADER
    };
    header | TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF
}

/// Inflates the stream at the start of `input` into `out`. [`DONE`] when it ended, [`MORE`] when `out` filled first, whose
/// bytes stand, and [`REFUSED`] for a malformed, cut or wrongly summed one. `read` and `written` say how far it came on each
/// side: what follows a stream, and one shorter than `out`, are the caller's to judge.
#[no_mangle]
pub unsafe extern "C" fn drc_inflate(
    input: *const u8,
    input_len: usize,
    out: *mut u8,
    out_len: usize,
    framing: u32,
    read: *mut usize,
    written: *mut usize,
) -> u32 {
    guarded(|| {
        let (input, out) = unsafe { (lent(input, input_len), lent_mut(out, out_len)) };
        let mut state = DecompressorOxide::new();
        let (status, consumed, produced) = decompress(&mut state, input, out, 0, flags(framing));
        unsafe {
            read.write(consumed);
            written.write(produced);
        }
        match status {
            TINFLStatus::Done => DONE,
            TINFLStatus::HasMoreOutput => MORE,
            _ => REFUSED,
        }
    })
}

/// The same of a stream whose length nobody states, handed over in `out`: never more than `limit` bytes, nor memory for
/// more. [`MORE`] when the stream goes on past `limit`; only [`DONE`] hands anything over.
#[no_mangle]
pub unsafe extern "C" fn drc_inflate_grown(
    input: *const u8,
    input_len: usize,
    limit: usize,
    framing: u32,
    read: *mut usize,
    out: *mut DrcBytes,
) -> u32 {
    guarded(|| {
        let input = unsafe { lent(input, input_len) };
        // The output buffer starts at twice the input and doubles, never past
        // `limit`; the non-wrapping flag makes the whole buffer the back-reference
        // window, so each call resumes at `produced` in the same (grown) buffer.
        let mut text = vec![0u8; input.len().saturating_mul(2).min(limit)];
        let mut state = DecompressorOxide::new();
        let (mut consumed, mut produced) = (0, 0);
        loop {
            let rest = &input[consumed..];
            let (status, used, wrote) =
                decompress(&mut state, rest, &mut text, produced, flags(framing));
            consumed += used;
            produced += wrote;
            unsafe { read.write(consumed) };
            match status {
                TINFLStatus::Done => {
                    text.truncate(produced);
                    unsafe { bytes::give(out, text) };
                    return DONE;
                }
                TINFLStatus::HasMoreOutput => {
                    if text.len() >= limit {
                        return MORE;
                    }
                    let grown = text.len().saturating_mul(2).max(1).min(limit);
                    text.resize(grown, 0);
                }
                _ => return REFUSED,
            }
        }
    })
}

/// Deflates `input` at `level` (0 to 10) into one stream, handed over in `out`.
#[no_mangle]
pub unsafe extern "C" fn drc_deflate(
    input: *const u8,
    input_len: usize,
    level: u8,
    framing: u32,
    out: *mut DrcBytes,
) -> u32 {
    guarded(|| {
        let input = unsafe { lent(input, input_len) };
        let stream = if framing == RAW {
            miniz_oxide::deflate::compress_to_vec(input, level)
        } else {
            miniz_oxide::deflate::compress_to_vec_zlib(input, level)
        };
        unsafe { bytes::give(out, stream) };
        DONE
    })
}

/// The CRC-32 of PNG and ZIP over `data`, going on from the `crc` of what came before it, 0 at the start.
#[no_mangle]
pub unsafe extern "C" fn drc_crc32(crc: u32, data: *const u8, len: usize) -> u32 {
    let mut hasher = crc32fast::Hasher::new_with_initial(crc);
    hasher.update(unsafe { lent(data, len) });
    hasher.finalize()
}
