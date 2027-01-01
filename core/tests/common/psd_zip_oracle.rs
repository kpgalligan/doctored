//! `core/src/psd_zip.rs` as it was before Blood took it (`blood/psd_zip.blood`): the parity tests' oracle.

use miniz_oxide::inflate::core::inflate_flags::{
    TINFL_FLAG_PARSE_ZLIB_HEADER, TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF,
};
use miniz_oxide::inflate::core::{decompress, DecompressorOxide};
use miniz_oxide::inflate::TINFLStatus;

/// The two-byte zlib header the compression word is followed by: RFC 1950's
/// deflate method (CM 8) and the check that the header word is a multiple of
/// 31. `bytes` are the channel bytes AFTER the compression word.
pub fn validate_zip_header(bytes: &[u8]) -> Result<(), String> {
    let invalid = || "PSD ZIP channel has an invalid zlib header".to_string();
    let (Some(cmf), Some(flg)) = (bytes.first(), bytes.get(1)) else {
        return Err(invalid());
    };
    if cmf & 0x0f != 8 || (u16::from(*cmf) << 8 | u16::from(*flg)) % 31 != 0 {
        return Err(invalid());
    }
    Ok(())
}

/// Undo the per-row delta of compression word 3 in place: within each row of
/// `row_bytes`, every sample after the first is its stored difference plus the
/// previous sample, wrapping. `sample_bytes` is 1 or 2 (big-endian), or 4 for
/// Photoshop's 32-bit byte-plane form (module doc): the delta is undone per
/// BYTE across the whole row, then the row's four byte planes are
/// re-interleaved into big-endian f32 samples.
fn undo_prediction(out: &mut [u8], row_bytes: usize, sample_bytes: usize) -> Result<(), String> {
    if row_bytes == 0 {
        return Ok(());
    }
    if sample_bytes == 4 {
        if !row_bytes.is_multiple_of(4) {
            return Err(
                "PSD ZIP predicted plane has a row length that is not whole samples".into(),
            );
        }
        let width = row_bytes / 4;
        let mut planes = vec![0u8; row_bytes];
        for row in out.chunks_exact_mut(row_bytes) {
            let mut previous = 0u8;
            for (index, (stored, byte)) in row.iter().zip(planes.iter_mut()).enumerate() {
                *byte = if index == 0 {
                    *stored
                } else {
                    previous.wrapping_add(*stored)
                };
                previous = *byte;
            }
            for (x, sample) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                for (k, byte) in sample.iter_mut().enumerate() {
                    *byte = planes[k * width + x];
                }
            }
        }
        return Ok(());
    }
    if sample_bytes == 2 {
        if !row_bytes.is_multiple_of(2) {
            return Err("PSD ZIP predicted plane has an odd row length".into());
        }
        for row in out.chunks_exact_mut(row_bytes) {
            let mut previous = 0u16;
            for (index, sample) in row.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                let value = u16::from_be_bytes([sample[0], sample[1]]);
                let value = if index == 0 {
                    value
                } else {
                    previous.wrapping_add(value)
                };
                sample.copy_from_slice(&value.to_be_bytes());
                previous = value;
            }
        }
    } else {
        for row in out.chunks_exact_mut(row_bytes) {
            let mut previous = 0u8;
            for (index, sample) in row.iter_mut().enumerate() {
                if index != 0 {
                    *sample = previous.wrapping_add(*sample);
                }
                previous = *sample;
            }
        }
    }
    Ok(())
}

/// The encode twin of [`undo_prediction`]'s 32-bit arm: rows of `width`
/// big-endian f32 (`samples_be`, a whole number of rows) as Photoshop's
/// byte-plane form — each row's four byte planes (every sample's first byte,
/// then every second, third and fourth), every byte after the row's first
/// replaced by its wrapping difference from the byte before it — deflated
/// into one zlib stream. The result is a word-3 channel's payload, the bytes
/// after its compression word; the byte planes are the same in either file
/// byte order. Level 6 is `miniz_oxide`'s default; the reader does not
/// depend on it.
pub fn zip_predicted32(samples_be: &[u8], width: usize) -> Vec<u8> {
    let row_bytes = width * 4;
    let mut predicted = Vec::with_capacity(samples_be.len());
    if row_bytes > 0 {
        let mut planes = vec![0u8; row_bytes];
        for row in samples_be.chunks(row_bytes) {
            let (columns, used) = (row.len() / 4, row.len() / 4 * 4);
            for (x, sample) in row.as_chunks::<4>().0.iter().enumerate() {
                for (k, byte) in sample.iter().enumerate() {
                    planes[k * columns + x] = *byte;
                }
            }
            let mut previous = 0u8;
            for (index, byte) in planes[..used].iter().enumerate() {
                predicted.push(if index == 0 {
                    *byte
                } else {
                    byte.wrapping_sub(previous)
                });
                previous = *byte;
            }
        }
    }
    miniz_oxide::deflate::compress_to_vec_zlib(&predicted, 6)
}

/// One whole plane: inflate to EXACTLY `row_bytes * rows` bytes and undo the
/// prediction when `predicted`.
fn unpack_plane(
    encoded: &[u8],
    row_bytes: usize,
    rows: usize,
    sample_bytes: usize,
    predicted: bool,
) -> Result<Vec<u8>, String> {
    validate_zip_header(encoded)?;
    let expected = row_bytes
        .checked_mul(rows)
        .ok_or("PSD ZIP plane size overflow")?;
    let mut out = inflate_exact(encoded, expected).map_err(|failure| {
        match failure {
            Exact::Failed => "PSD ZIP channel could not be decompressed",
            Exact::Length => "PSD ZIP channel decompressed to the wrong plane length",
            Exact::Trailing => "PSD ZIP channel has trailing data",
        }
        .to_string()
    })?;
    if predicted {
        undo_prediction(&mut out, row_bytes, sample_bytes)?;
    }
    Ok(out)
}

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

/// Inflate one 16-bit plane to EXACTLY `row_bytes * rows` bytes and undo the
/// per-row prediction when `predicted`. A stream that inflates to a different
/// length, that is malformed, or that is FOLLOWED by bytes the zlib stream
/// does not own refuses — the RLE path refuses trailing data the same way.
/// The output buffer handed to the inflater is the admitted plane size, so
/// nothing larger is ever allocated.
pub fn unpack_zip16(
    encoded: &[u8],
    row_bytes: usize,
    rows: usize,
    predicted: bool,
) -> Result<Vec<u8>, String> {
    unpack_plane(encoded, row_bytes, rows, 2, predicted)
}

/// The 32-bit twin of [`unpack_zip16`]: the same exact-length
/// inflate and refusals, with compression word 3's byte-plane prediction
/// undone (module doc) so the result is `rows` rows of big-endian f32.
pub fn unpack_zip32(
    encoded: &[u8],
    row_bytes: usize,
    rows: usize,
    predicted: bool,
) -> Result<Vec<u8>, String> {
    unpack_plane(encoded, row_bytes, rows, 4, predicted)
}

/// The 8-bit twin of [`unpack_zip16`]: the same exact-length inflate and the
/// same refusals, with compression word 3's delta taken per BYTE.
pub fn unpack_zip8(
    encoded: &[u8],
    row_bytes: usize,
    rows: usize,
    predicted: bool,
) -> Result<Vec<u8>, String> {
    unpack_plane(encoded, row_bytes, rows, 1, predicted)
}

/// The first `kept_rows` rows of a stream that may hold more — the stored
/// composite, whose one stream runs through every channel of the file. The
/// output buffer is exactly `row_bytes * kept_rows` bytes and inflation stops
/// when it is full, so rows past the kept ones are never inflated and the
/// bytes that encode them are NOT read or checked. A stream that ends, or
/// fails, before the kept rows are complete is `Err`.
pub fn unpack_zip_rows(
    encoded: &[u8],
    row_bytes: usize,
    kept_rows: usize,
    sample_bytes: usize,
    predicted: bool,
) -> Result<Vec<u8>, String> {
    validate_zip_header(encoded)?;
    let expected = row_bytes
        .checked_mul(kept_rows)
        .ok_or("PSD ZIP plane size overflow")?;
    let mut out = vec![0u8; expected];
    let (status, _, produced) = decompress(
        &mut DecompressorOxide::new(),
        encoded,
        &mut out,
        0,
        TINFL_FLAG_PARSE_ZLIB_HEADER | TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF,
    );
    // `HasMoreOutput` is the full buffer with stream left over: the rows this
    // caller does not keep.
    if !matches!(status, TINFLStatus::Done | TINFLStatus::HasMoreOutput) {
        return Err("PSD ZIP composite could not be decompressed".into());
    }
    if produced != expected {
        return Err("PSD ZIP composite ends before its color planes".into());
    }
    if predicted {
        undo_prediction(&mut out, row_bytes, sample_bytes)?;
    }
    Ok(out)
}
