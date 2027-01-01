//! What `core/src/indexed_export.rs` refused and charged, and `core/src/indexed_clipboard.rs` charged, before `blood/indexed_export.blood`
//! and `blood/indexed_clipboard.blood`.

use crate::precision_png_oracle::pixel_count;

const BOOKKEEPING_BYTES: u64 = 1024 * 1024;
const EXPORT_BYTES_PER_PIXEL: u64 = 6;
const PASTE_MERGE_BYTES_PER_PIXEL: u64 = 72;

/// The kept-depth refusal (module doc).
const KEPT_DEPTH: &str = "An Indexed Color export with profile document keeps the palette at 8 \
                          bits; choose bit_depth 8, or profile srgb, display-p3 or file to export \
                          RGB.";

/// The kept refusal while the one layer is hidden (module doc, phase 3a).
const HIDDEN_LAYER: &str =
    "The Index layer is hidden: show it before exporting or saving a copy that keeps Indexed Color.";

/// The kept size-or-sharpen refusal (module doc).
const KEPT_SIZE: &str = "An Indexed Color export with profile document keeps every index, so it \
                         takes no size or sharpen; choose profile srgb, display-p3 or file to \
                         export a resized or sharpened RGB copy.";

pub fn refusal(hidden: bool, bit_depth: u8, resized: bool, sharpened: bool) -> Option<String> {
    if hidden {
        return Some(HIDDEN_LAYER.into());
    }
    if bit_depth != 8 {
        return Some(KEPT_DEPTH.into());
    }
    (resized || sharpened).then(|| KEPT_SIZE.into())
}

pub fn scratch(w: u32, h: u32) -> Result<u64, String> {
    let canvas = pixel_count(w, h)? as u64;
    Ok(canvas * EXPORT_BYTES_PER_PIXEL + BOOKKEEPING_BYTES)
}

/// A paste's: `rgb` is an RGB payload's own term.
pub fn paste_scratch(rgb: Option<u64>, n: u64, canvas: u64, reindex: u64) -> u64 {
    rgb.unwrap_or_else(|| n.saturating_mul(16))
        .saturating_add(
            canvas
                .saturating_add(n)
                .saturating_mul(PASTE_MERGE_BYTES_PER_PIXEL),
        )
        .saturating_add(reindex)
}
