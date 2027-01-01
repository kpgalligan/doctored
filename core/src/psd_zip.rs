//! ZIP (zlib) PSD plane decoding for layer channels, mask channels and the
//! stored composite, at 8, 16 and 32 bits.
//!
//! Adobe's compression word table (Photoshop File Formats, "Channel image
//! data") is `0 = Raw`, `1 = RLE (PackBits)`, `2 = ZIP without prediction`,
//! `3 = ZIP with prediction`. Words 2 and 3 are a raw zlib stream of the
//! plane's `rows * row_bytes` bytes. Word 3 additionally DELTA-encodes each
//! row: every sample after the first holds its difference from the previous
//! one, so decoding adds the running sum back, wrapping, and a row never
//! predicts across into the next one. At 8 bits the sample is a byte; at 16 it
//! is a big-endian u16. Photoshop 26.10.0 writes word 3 for every layer and
//! mask channel of a 16-bit file. At 32 bits word 3 is Photoshop's
//! byte-plane form instead: each row of `w` big-endian f32 is stored as four
//! planes of `w` bytes (every sample's first byte, then every second, third
//! and fourth), and the delta runs over every byte of that `w · 4`-byte row;
//! decoding adds the bytes back across the whole row, wrapping, then
//! re-interleaves the four planes into big-endian f32.
//!
//! The inflate and the deflate are the codec crate's (`../../codecs`). Blood
//! (`blood/psd_zip.blood`) checks the header, inflates, judges the answer and
//! undoes the per-row prediction, each in ONE place; the buffers are made
//! here. Its encode twin, [`zip_predicted32`], is the one place a 32-bit plane
//! is predicted and deflated: the little-endian layered TIFF's channels
//! (`tiff_layers_order`), which Photoshop writes as word 3. Its users:
//!
//! - `unpack_zip32` / `unpack_zip16` / `unpack_zip8`: one layer or mask plane. The admitted
//!   plane size IS the output buffer, a stream that inflates to any other
//!   length refuses, and so do bytes after the zlib stream.
//! - `unpack_zip_rows`: the stored composite, which is ONE stream of
//!   `channels * height` rows. Only the first `kept_rows` are inflated, into a
//!   buffer of exactly that size, so a file's saved channels are never
//!   inflated and the header's channel count sizes no allocation.
//! - `inflate_zlib_exact`: the tile pool's payload codec
//!   (`tile_pool`, 13C-1), through the same exact-length inflate as the planes.
//! - `inflate_raw_exact`: a zipped Action bundle's entries
//!   (`zip_store`), raw deflate without the zlib framing, through the same
//!   exact-length inflate.
//!
//! Corrupt input is an error, never a panic, and each caller's limit IS the
//! inflate limit, so a zip bomb cannot allocate past it. `LayerPixels::validate`
//! frames the zlib header; `decode`/`decode16`/`attach`/`attach_typed` decode.

use crate::blood;
use crate::blood_host::refusable;
use crate::codecs::{deflate, ZLIB};

/// The two-byte zlib header the compression word is followed by: RFC 1950's
/// deflate method (CM 8) and the check that the header word is a multiple of
/// 31. `bytes` are the channel bytes AFTER the compression word.
pub(crate) fn validate_zip_header(bytes: &[u8]) -> Result<(), String> {
    refusable(|refusal| blood::zip_header(bytes, refusal)).map(drop)
}

/// The encode twin of word 3's 32-bit decode: rows of `width`
/// big-endian f32 (`samples_be`, a whole number of rows) as Photoshop's
/// byte-plane form — each row's four byte planes (every sample's first byte,
/// then every second, third and fourth), every byte after the row's first
/// replaced by its wrapping difference from the byte before it — deflated
/// into one zlib stream. The result is a word-3 channel's payload, the bytes
/// after its compression word; the byte planes are the same in either file
/// byte order. Level 6 is `miniz_oxide`'s default; the reader does not
/// depend on it.
pub(crate) fn zip_predicted32(samples_be: &[u8], width: usize) -> Vec<u8> {
    let mut predicted = vec![0; samples_be.len()];
    blood::zip_predict32(samples_be, width, &mut predicted);
    deflate(&predicted, 6, ZLIB)
}

/// Bits of `blood::zip_unpack`'s `form`.
const PREDICTED: u32 = 1;
const FIRST: u32 = 2;

/// `rows` rows out of a stream, which holds just those, or more with
/// [`FIRST`] in `form`; the prediction is undone with [`PREDICTED`].
fn unpack(
    encoded: &[u8],
    row_bytes: usize,
    rows: usize,
    sample_bytes: usize,
    form: u32,
) -> Result<Vec<u8>, String> {
    validate_zip_header(encoded)?;
    let expected = row_bytes
        .checked_mul(rows)
        .ok_or("PSD ZIP plane size overflow")?;
    let mut out = vec![0u8; expected];
    refusable(|refusal| {
        blood::zip_unpack(encoded, &mut out, row_bytes, sample_bytes, form, refusal)
    })?;
    Ok(out)
}

/// One whole plane.
fn unpack_plane(
    encoded: &[u8],
    row_bytes: usize,
    rows: usize,
    sample_bytes: usize,
    predicted: bool,
) -> Result<Vec<u8>, String> {
    let form = if predicted { PREDICTED } else { 0 };
    unpack(encoded, row_bytes, rows, sample_bytes, form)
}

/// ONE stream inflated into a buffer of exactly `expected` bytes: a
/// malformed stream, any other length or bytes after the stream refuse. The
/// output buffer is the expected size, so nothing larger is allocated.
fn inflate_exact(encoded: &[u8], expected: usize, entry: bool) -> Result<Vec<u8>, String> {
    let mut out = vec![0u8; expected];
    refusable(|refusal| blood::zip_inflate(encoded, &mut out, entry, refusal))?;
    Ok(out)
}

/// The tile pool's payload inflate: one zlib stream to EXACTLY `expected`
/// bytes (`unpack_plane`'s rule, without the PSD header framing). `Err` names
/// what was wrong with the stream.
pub(crate) fn inflate_zlib_exact(encoded: &[u8], expected: usize) -> Result<Vec<u8>, String> {
    inflate_exact(encoded, expected, false)
}

/// A ZIP entry's inflate: one raw deflate stream to EXACTLY `expected` bytes,
/// by [`inflate_exact`]'s rule — a malformed stream, another length or bytes
/// after the stream refuse.
pub(crate) fn inflate_raw_exact(encoded: &[u8], expected: usize) -> Result<Vec<u8>, String> {
    inflate_exact(encoded, expected, true)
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
pub(crate) fn unpack_zip_rows(
    encoded: &[u8],
    row_bytes: usize,
    kept_rows: usize,
    sample_bytes: usize,
    predicted: bool,
) -> Result<Vec<u8>, String> {
    let form = FIRST | if predicted { PREDICTED } else { 0 };
    unpack(encoded, row_bytes, kept_rows, sample_bytes, form)
}
