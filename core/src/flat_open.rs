//! What the opens of the colour modes' flat files share (`indexed_io`, `indexed_tiff`, `bitmap_io`, `lab_tiff_read`): a file's kind by its
//! first bytes, the patches a TIFF's decoder is shown and the most it may decode. All of it is Blood's (`blood/flat_open.blood`).

use crate::blood;

/// A file's kind by its first bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FileKind {
    Other,
    Png,
    Gif,
    /// A classic TIFF.
    Tiff,
    Bmp,
}

/// What `bytes` start as.
pub(crate) fn kind_of(bytes: &[u8]) -> FileKind {
    let mut kind = 0;
    blood::flat_kind(bytes, &mut kind);
    match kind {
        1 => FileKind::Png,
        2 => FileKind::Gif,
        3 => FileKind::Tiff,
        4 => FileKind::Bmp,
        _ => FileKind::Other,
    }
}

/// A SHORT in the file's byte order, laid over its bytes at `at` (`Patch` in `blood/flat_open.blood`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Patch {
    at: u64,
    bytes: [u8; 2],
    unused: [u8; 6],
}

/// `patches` as `tiff_directory::Overlay` lays them.
pub(crate) fn overlaid(patches: &[Patch]) -> Vec<(u64, Vec<u8>)> {
    patches
        .iter()
        .map(|patch| (patch.at, patch.bytes.to_vec()))
        .collect()
}

/// The limits of a TIFF's decode of an image of `per_pixel` bytes a pixel.
pub(crate) fn decoding_limits(width: u32, height: u32, per_pixel: u64) -> tiff::decoder::Limits {
    let mut most = 0;
    blood::flat_decoding_bytes(width, height, per_pixel, &mut most);
    let mut limits = tiff::decoder::Limits::default();
    limits.decoding_buffer_size = most as usize;
    limits.ifd_value_size = crate::drdc::MAX_DRDC_BLOB_LEN as usize;
    limits
}
