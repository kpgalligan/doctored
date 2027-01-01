//! `core/src/cmyk_io.rs`' samples and charges as they were before `blood/cmyk_io.blood`.

use crate::cmyk_composite_oracle::{codes, on_paper};
use crate::precision_png_oracle::pixel_count;

pub type CmykSample = [u16; 5];

pub const BOOKKEEPING_BYTES: u64 = 1024 * 1024;
/// Where an upright pixel `(x, y)` reads from in the stored samples.
pub type SourceOf = dyn Fn(usize, usize) -> (usize, usize);

/// The samples turned upright by an EXIF orientation (module doc).
pub fn oriented(
    samples: Vec<CmykSample>,
    (w, h): (u32, u32),
    orientation: doctored_core::pixels::Orientation,
) -> (Vec<CmykSample>, (u32, u32)) {
    use doctored_core::pixels::Orientation::*;
    let (w, h) = (w as usize, h as usize);
    let (dw, dh, map): (usize, usize, Box<SourceOf>) = match orientation {
        NoTransforms => return (samples, (w as u32, h as u32)),
        Rotate90 => (h, w, Box::new(move |x, y| (y, h - 1 - x))),
        Rotate180 => (w, h, Box::new(move |x, y| (w - 1 - x, h - 1 - y))),
        Rotate270 => (h, w, Box::new(move |x, y| (w - 1 - y, x))),
        FlipHorizontal => (w, h, Box::new(move |x, y| (w - 1 - x, y))),
        FlipVertical => (w, h, Box::new(move |x, y| (x, h - 1 - y))),
        Rotate90FlipH => (h, w, Box::new(|x, y| (y, x))),
        Rotate270FlipH => (h, w, Box::new(move |x, y| (w - 1 - y, h - 1 - x))),
    };
    let mut out = Vec::with_capacity(samples.len());
    for y in 0..dh {
        for x in 0..dw {
            let (sx, sy) = map(x, y);
            out.push(samples[sy * w + sx]);
        }
    }
    (out, (dw as u32, dh as u32))
}

/// Bytes a canvas pixel the open charges beside the encoded file: the
/// decoded samples (up to 8 B/px), the contiguous CMYKA16 copy (10 B/px) and
/// the tiles (10 B/px), and — the larger — the opened document's display
/// preparation the host runs right after (the document, its view render and
/// display bytes, ≈ 27 B/px). `scripts/cmyk-admission/measure.py` holds every
/// open plan to ⌈1.25 × its measured peak⌉ (28 missed the 8-bit TIFF and the
/// JPEG at 24 MP, 640 MB measured); a miss raises this term.
pub const OPEN_BYTES_PER_PIXEL: u64 = 35;

/// The open's working memory: `OPEN_BYTES_PER_PIXEL` a pixel, the encoded
/// file the open holds, the decoded bytes of a TIFF's transparency and extra
/// samples past its four inks (`extra`, 0 for every other file) and
/// bookkeeping.
pub fn open_scratch(w: u32, h: u32, encoded: usize, extra: u64) -> Result<u64, String> {
    Ok(pixel_count(w, h)? as u64 * OPEN_BYTES_PER_PIXEL
        + encoded as u64
        + extra
        + BOOKKEEPING_BYTES)
}

/// A JPEG's inks as samples, as the open made them.
pub fn opaque(ink: &[u8]) -> Vec<CmykSample> {
    ink.as_chunks::<4>()
        .0
        .iter()
        .map(|s| [s[0], s[1], s[2], s[3], 255].map(|c| u16::from(c) * 257))
        .collect()
}

/// A row of the flattened composite, as `cmyk_flat_samples` made it.
pub fn flat_row(acc: &[[f32; 5]], eight: bool) -> Vec<u16> {
    let mut out = Vec::new();
    for ink in acc {
        let paper = on_paper(*ink);
        let c = codes([paper[0], paper[1], paper[2], paper[3], 1.0]);
        for v in &c[..4] {
            out.push(match eight {
                false => *v,
                true => ((u32::from(*v) + 128) / 257) as u16,
            });
        }
    }
    out
}

/// A flat PSD's four planes, as `flat_psd` made them.
pub fn stored_planes(samples: &[u16], (w, h): (u32, u32), eight: bool) -> Vec<Vec<u8>> {
    let max = if eight { 255u16 } else { 65535 };
    let count = w as usize * h as usize;
    let width = if eight { 1 } else { 2 };
    let mut planes: Vec<Vec<u8>> = (0..4).map(|_| Vec::with_capacity(count * width)).collect();
    for pixel in samples.as_chunks::<4>().0 {
        for (plane, v) in planes.iter_mut().zip(pixel) {
            // PSD stores CMYK as `max − ink` (module doc).
            let stored = max - *v;
            if eight {
                plane.push(stored as u8);
            } else {
                plane.extend_from_slice(&stored.to_be_bytes());
            }
        }
    }
    planes
}

/// A save's charge, `stack` being the render's own.
pub fn save_scratch(pixels: u64, w: u32, per_pixel: u64, stack: u64) -> u64 {
    pixels * per_pixel + u64::from(w) * 20 + stack + BOOKKEEPING_BYTES
}
