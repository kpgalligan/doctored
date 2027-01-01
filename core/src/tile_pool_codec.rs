//! The tile pool's key and codec (13C-1, `tile_pool`): [`key`], the one
//! derivation of a payload's content key, the sample types the pool stores
//! ([`PoolSample`]: tag, component size, little-endian layout), and the
//! payload codec. Names no document type.
//!
//! **Key.** SHA-256 over `"DRTP"`, a tag byte (the sample type, or
//! [`TAG_BLOB`]), width u32 LE, height u32 LE, then the samples in
//! little-endian layout ([`PoolSample::put_le`]). The tag and the size are in
//! the key so equal bytes of two sample types, or of one plane cut two ways,
//! never share a payload.
//!
//! **Codec** (one byte per entry: 0 raw, 1 deflate, 2 shuffle-deflate). A u8
//! payload is deflated once; a u16 or f32 payload is deflated plain AND
//! byte-shuffled (each component's k-th bytes together), and the smaller is
//! kept; raw is kept when neither shrinks it. Why both: the spike measured
//! the shuffle winning on noisy high-depth data (RGBA16 with six noisy low
//! bits, 64.2% of raw against 78.5%) and losing on clean data (RGBA16
//! promoted from 8-bit, 48.6% against 36.1%), so neither alone is right. The
//! second deflate is paid only for a tile the pool has not seen. Level 1, the
//! fastest that still compresses: level 6 bought 8 to 12 points at a cost no
//! quiet machine has measured yet (13C-6), and the level is not in the format.
//! Deflate and inflate are `psd_zip`'s, the crate's one zlib seam.
//!
//! The key, the little-endian layout and the shuffle are Blood's (`blood/tile_pool_codec.blood`).

use crate::blood;
use crate::codecs::{deflate, ZLIB};
use crate::tile_store::Sample;

/// A payload's content key.
pub type Key = [u8; 32];

pub const TAG_GRAY8: u8 = 1;
pub const TAG_GRAY16: u8 = 2;
pub const TAG_RGBA8: u8 = 3;
pub const TAG_RGBA16: u8 = 4;
pub const TAG_CMYKA16: u8 = 5;
pub const TAG_RGBA32F: u8 = 6;
/// A chunk of a blob payload: width = the chunk's length, height = 0.
pub const TAG_BLOB: u8 = 0x80;

/// A blob payload is keyed in chunks of this many bytes, counted from its
/// first byte: the largest tile payload (a 256² RGBA32F tile), so every
/// payload the pool holds is at most 1 MiB.
pub const BLOB_CHUNK_BYTES: usize = 1 << 20;

/// The deflate level (module doc).
const LEVEL: u8 = 1;

pub(crate) const RAW: u8 = 0;
pub(crate) const DEFLATE: u8 = 1;
pub(crate) const SHUFFLE: u8 = 2;

/// The content key of `bytes` (module doc).
pub fn key(tag: u8, width: u32, height: u32, bytes: &[u8]) -> Key {
    let mut out = [0; 32];
    blood::pool_key(tag, width, height, bytes, &mut out);
    out
}

/// The first 16 hex digits of a key: how an error names a payload.
pub fn key_text(key: &Key) -> String {
    key[..8].iter().map(|b| format!("{b:02x}")).collect()
}

/// A sample type the pool stores: its tag, its component size (the
/// shuffle's element) and its little-endian layout.
pub trait PoolSample: Sample {
    const TAG: u8;
    const ELEMENT: usize;
    const BYTES: usize;
    /// Appends the samples' little-endian bytes.
    fn put_le(samples: &[Self], out: &mut Vec<u8>);
    /// The samples of their `BYTES` little-endian bytes each.
    fn from_le(bytes: &[u8]) -> Box<[Self]>;
}

/// Appends the little-endian bytes of `samples`, which `write` lays.
fn put<T>(samples: &[T], out: &mut Vec<u8>, write: impl FnOnce(&[T], &mut [u8]) -> i32) {
    let from = out.len();
    out.resize(from + size_of_val(samples), 0);
    write(samples, &mut out[from..]);
}

impl PoolSample for u8 {
    const TAG: u8 = TAG_GRAY8;
    const ELEMENT: usize = 1;
    const BYTES: usize = 1;
    fn put_le(samples: &[Self], out: &mut Vec<u8>) {
        out.extend_from_slice(samples);
    }
    fn from_le(bytes: &[u8]) -> Box<[Self]> {
        bytes.into()
    }
}

impl PoolSample for u16 {
    const TAG: u8 = TAG_GRAY16;
    const ELEMENT: usize = 2;
    const BYTES: usize = 2;
    fn put_le(samples: &[Self], out: &mut Vec<u8>) {
        put(samples, out, blood::pool_put_le16);
    }
    fn from_le(bytes: &[u8]) -> Box<[Self]> {
        let mut out = vec![0; bytes.len() / Self::BYTES];
        blood::pool_from_le16(bytes, &mut out);
        out.into()
    }
}

impl PoolSample for [u8; 4] {
    const TAG: u8 = TAG_RGBA8;
    const ELEMENT: usize = 1;
    const BYTES: usize = 4;
    fn put_le(samples: &[Self], out: &mut Vec<u8>) {
        out.extend_from_slice(samples.as_flattened());
    }
    fn from_le(bytes: &[u8]) -> Box<[Self]> {
        bytes.as_chunks().0.into()
    }
}

impl PoolSample for [u16; 4] {
    const TAG: u8 = TAG_RGBA16;
    const ELEMENT: usize = 2;
    const BYTES: usize = 8;
    fn put_le(samples: &[Self], out: &mut Vec<u8>) {
        put(samples.as_flattened(), out, blood::pool_put_le16);
    }
    fn from_le(bytes: &[u8]) -> Box<[Self]> {
        let mut out = vec![[0; 4]; bytes.len() / Self::BYTES];
        blood::pool_from_le16(bytes, out.as_flattened_mut());
        out.into()
    }
}

impl PoolSample for [u16; 5] {
    const TAG: u8 = TAG_CMYKA16;
    const ELEMENT: usize = 2;
    const BYTES: usize = 10;
    fn put_le(samples: &[Self], out: &mut Vec<u8>) {
        put(samples.as_flattened(), out, blood::pool_put_le16);
    }
    fn from_le(bytes: &[u8]) -> Box<[Self]> {
        let mut out = vec![[0; 5]; bytes.len() / Self::BYTES];
        blood::pool_from_le16(bytes, out.as_flattened_mut());
        out.into()
    }
}

impl PoolSample for [f32; 4] {
    const TAG: u8 = TAG_RGBA32F;
    const ELEMENT: usize = 4;
    const BYTES: usize = 16;
    fn put_le(samples: &[Self], out: &mut Vec<u8>) {
        put(samples.as_flattened(), out, blood::pool_put_le32);
    }
    fn from_le(bytes: &[u8]) -> Box<[Self]> {
        let mut out = vec![[0.0; 4]; bytes.len() / Self::BYTES];
        blood::pool_from_le32(bytes, out.as_flattened_mut());
        out.into()
    }
}

/// Byte planes: every element's k-th byte together, k = 0, 1, …
pub(crate) fn shuffle(bytes: &[u8], element: usize) -> Vec<u8> {
    let mut out = vec![0_u8; bytes.len()];
    blood::pool_shuffle(bytes, element, &mut out);
    out
}

pub(crate) fn unshuffle(planes: &[u8], element: usize) -> Vec<u8> {
    let mut out = vec![0_u8; planes.len()];
    blood::pool_unshuffle(planes, element, &mut out);
    out
}

/// The stored form of `bytes` and its codec (module doc).
pub(crate) fn encode(bytes: &[u8], element: usize) -> (u8, Vec<u8>) {
    let mut best = (DEFLATE, deflate(bytes, LEVEL, ZLIB));
    if element > 1 {
        let shuffled = deflate(&shuffle(bytes, element), LEVEL, ZLIB);
        if shuffled.len() < best.1.len() {
            best = (SHUFFLE, shuffled);
        }
    }
    if best.1.len() >= bytes.len() {
        return (RAW, bytes.to_vec());
    }
    best
}

pub(crate) fn decode(
    codec: u8,
    stored: &[u8],
    element: usize,
    expected: usize,
) -> Result<Vec<u8>, String> {
    match codec {
        RAW if stored.len() == expected => Ok(stored.to_vec()),
        DEFLATE => crate::psd_zip::inflate_zlib_exact(stored, expected),
        SHUFFLE if expected.is_multiple_of(element) => Ok(unshuffle(
            &crate::psd_zip::inflate_zlib_exact(stored, expected)?,
            element,
        )),
        _ => Err("stored payload does not match its codec".into()),
    }
}
