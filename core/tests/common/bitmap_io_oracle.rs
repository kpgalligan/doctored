//! `core/src/bitmap_io.rs`' turn and charge as they were before `blood/bitmap_io.blood`.

use crate::bitmap_method_oracle::{is_white, pack_row, stride};
use crate::job_oracle::{reserved_vec, JobContext};
use crate::precision_png_oracle::pixel_count;

pub const BOOKKEEPING_BYTES: u64 = 1024 * 1024;
/// Bytes a canvas pixel the open charges beside the encoded file: the
/// decoded and the oriented packed planes (an eighth of a byte each), the
/// RGBA16 tiles of the "Bitmap" layer (8 B/px) and the opened document's
/// display preparation the host runs right after. It starts at Indexed's
/// measured open shape (`indexed_io::OPEN_BYTES_PER_PIXEL`, 42), the same
/// layer and display under a smaller plane. Held by
/// `scripts/bitmap-admission/measure.py` (`open-bitmap-png`,
/// `open-bitmap-tiff`, `open-bitmap-psd`) to ⌈1.25 × its measured peak⌉; a
/// miss raises this term.
pub const OPEN_BYTES_PER_PIXEL: u64 = 42;

/// The open's working memory: `OPEN_BYTES_PER_PIXEL` a pixel, the encoded
/// file and bookkeeping. The PSD open charges the same (`bitmap_psd`).
pub fn open_scratch(width: u32, height: u32, encoded: u64) -> Result<u64, String> {
    Ok(pixel_count(width, height)? as u64 * OPEN_BYTES_PER_PIXEL + encoded + BOOKKEEPING_BYTES)
}

/// The stored `sw × sh` plane turned by EXIF `orientation` (1 keeps it):
/// each output bit read from its source pixel (`pixel_orientation`), each
/// row packed by `bitmap_method::pack_row`.
pub fn oriented(
    stored: Vec<u8>,
    (sw, sh): (u32, u32),
    orientation: u8,
    job: JobContext<'_>,
) -> Result<(Vec<u8>, u32, u32), String> {
    if orientation == 1 {
        return Ok((stored, sw, sh));
    }
    let (sw, sh) = (sw as usize, sh as usize);
    let (w, h) = crate::pixel_orientation_oracle::dimensions(sw, sh, orientation);
    let (from, to) = (stride(sw as u32), stride(w as u32));
    let mut out = reserved_vec(to * h)?;
    out.resize(to * h, 0u8);
    let mut bits = vec![0u8; w];
    for (y, row) in out.chunks_exact_mut(to.max(1)).enumerate().take(h) {
        for (x, bit) in bits.iter_mut().enumerate() {
            let (sx, sy) = crate::pixel_orientation_oracle::source(x, y, sw, sh, orientation);
            *bit = u8::from(is_white(&stored[sy * from..(sy + 1) * from], sx));
        }
        pack_row(&bits, row);
        job.every(y * w)?;
    }
    Ok((out, w as u32, h as u32))
}
