//! The inflate and deflate calls of `core/src/psd_zip.rs` as they were before the codec crate had them (`codecs/`, Phase 4b): what the
//! parity tests' oracles inflate with.
#![allow(dead_code)]

use miniz_oxide::inflate::core::inflate_flags::{
    TINFL_FLAG_PARSE_ZLIB_HEADER, TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF,
};
use miniz_oxide::inflate::core::{decompress, DecompressorOxide};
use miniz_oxide::inflate::TINFLStatus;

/// Why [`inflate_exact`] refused.
enum Exact {
    Failed,
    Length,
    Trailing,
}

/// ONE zlib stream inflated into a buffer of exactly `expected` bytes: a
/// malformed stream, any other length or bytes after the stream refuse. The
/// output buffer is the expected size, so nothing larger is allocated.
fn inflate_exact(encoded: &[u8], expected: usize) -> Result<Vec<u8>, Exact> {
    inflate_exact_framed(encoded, expected, TINFL_FLAG_PARSE_ZLIB_HEADER)
}

/// [`inflate_exact`]'s body, for a zlib stream (`framing` is
/// `TINFL_FLAG_PARSE_ZLIB_HEADER`) or a raw deflate one (`0`, a ZIP entry's).
fn inflate_exact_framed(encoded: &[u8], expected: usize, framing: u32) -> Result<Vec<u8>, Exact> {
    let mut out = vec![0u8; expected];
    let (status, consumed, produced) = decompress(
        &mut DecompressorOxide::new(),
        encoded,
        &mut out,
        0,
        framing | TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF,
    );
    if status != TINFLStatus::Done {
        return Err(Exact::Failed);
    }
    if produced != expected {
        return Err(Exact::Length);
    }
    if consumed != encoded.len() {
        return Err(Exact::Trailing);
    }
    Ok(out)
}

/// The tile pool's payload deflate (`tile_pool`'s codec, 13C-1): one zlib
/// stream of `bytes` at `level`, through the same `miniz_oxide` encoder
/// [`zip_predicted32`] uses.
pub fn deflate_zlib(bytes: &[u8], level: u8) -> Vec<u8> {
    miniz_oxide::deflate::compress_to_vec_zlib(bytes, level)
}

/// The tile pool's payload inflate: one zlib stream to EXACTLY `expected`
/// bytes (`unpack_plane`'s rule, without the PSD header framing). `Err` names
/// what was wrong with the stream.
pub fn inflate_zlib_exact(encoded: &[u8], expected: usize) -> Result<Vec<u8>, String> {
    inflate_exact(encoded, expected).map_err(|failure| {
        match failure {
            Exact::Failed => "zlib stream could not be decompressed",
            Exact::Length => "zlib stream inflated to the wrong length",
            Exact::Trailing => "zlib stream has trailing data",
        }
        .to_string()
    })
}

/// A ZIP entry's deflate (`zip_store`): one RAW deflate stream (no zlib
/// header or checksum) of `bytes` at `level`, through the same encoder.
pub fn deflate_raw(bytes: &[u8], level: u8) -> Vec<u8> {
    miniz_oxide::deflate::compress_to_vec(bytes, level)
}

/// A ZIP entry's inflate: one raw deflate stream to EXACTLY `expected` bytes,
/// by [`inflate_exact`]'s rule — a malformed stream, another length or bytes
/// after the stream refuse.
pub fn inflate_raw_exact(encoded: &[u8], expected: usize) -> Result<Vec<u8>, String> {
    inflate_exact_framed(encoded, expected, 0).map_err(|failure| {
        match failure {
            Exact::Failed => "the deflate stream could not be decompressed",
            Exact::Length => "the deflate stream inflated to another size than declared",
            Exact::Trailing => "the deflate stream has trailing data",
        }
        .to_string()
    })
}

/// Inflate ONE complete zlib stream (RFC 1950 header parsed, Adler-32 verified) whose
/// output may not exceed `limit` bytes; never allocates more than `limit` output bytes.
/// Err on a malformed/truncated stream, a checksum mismatch, output past `limit`, or any
/// byte after the stream ends (the same trailing-data rule as `unpack_zip16`).
pub fn inflate_zlib_bounded(encoded: &[u8], limit: usize) -> Result<Vec<u8>, String> {
    let flags = TINFL_FLAG_PARSE_ZLIB_HEADER | TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF;
    // The output buffer starts at twice the input and doubles, never past
    // `limit`; the non-wrapping flag makes the whole buffer the back-reference
    // window, so each call resumes at `produced` in the same (grown) buffer.
    let mut out = vec![0u8; encoded.len().saturating_mul(2).min(limit)];
    let mut state = DecompressorOxide::new();
    let mut consumed = 0usize;
    let mut produced = 0usize;
    loop {
        let input = encoded
            .get(consumed..)
            .ok_or("zlib stream consumed past its end")?;
        let (status, used, wrote) = decompress(&mut state, input, &mut out, produced, flags);
        consumed = consumed.saturating_add(used);
        produced = produced.saturating_add(wrote);
        match status {
            TINFLStatus::Done => {
                if consumed != encoded.len() {
                    return Err("zlib stream has trailing data".into());
                }
                out.truncate(produced);
                return Ok(out);
            }
            TINFLStatus::HasMoreOutput => {
                if out.len() >= limit {
                    return Err("zlib stream inflates past its limit".into());
                }
                let grown = out.len().saturating_mul(2).max(1).min(limit);
                out.resize(grown, 0);
            }
            _ => return Err("zlib stream could not be decompressed".into()),
        }
    }
}
