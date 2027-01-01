//! Quick Mask's reproducible stroke application. The live preview consumes a
//! premultiplied RGBA overlay; Actions/MCP consume its run-length gray/alpha
//! representation. Both finish at the same integer source-over operation.
//! Mutates caller-owned selection coverage only, like `doc_select` helpers.
//!
//! `selection_paint.rs` shares Quick Mask's exact integer stroke application between raw live
//! overlays and recorded run-length replay, validating before caller-buffer mutation.
//!
//! The application is `blood/selection_paint.blood`.

use crate::blood;

/// Exact scalar source-over shared by legacy byte Quick Mask and its additive
/// u16 contract. The caller validates premultiplied gray <= alpha <= maximum.
pub(crate) fn paint_scalar(before: u64, gray: u64, alpha: u64, maximum: u64) -> u64 {
    let mut out = 0;
    blood::selection_paint_scalar(before, gray, alpha, maximum, &mut out);
    out
}

/// Validates the entire overlay before mutating the selection. Red is the
/// historical gray source (the Quick Mask UI renders monochrome). `scale`
/// multiplies premultiplied gray and alpha with the existing floor rule.
/// Returns false for wrong length or invalid premultiplied red; true for a
/// valid stroke including one that leaves every byte unchanged.
pub(crate) fn paint_overlay(mask: &mut [u8], overlay: &[u8], scale: u8) -> bool {
    let mut valid = false;
    blood::selection_paint_overlay(mask, overlay, scale, &mut valid);
    valid
}

/// RLE records are UInt32 little-endian run length, premultiplied gray, alpha.
/// Lengths must be positive, cover exactly the mask, and have gray <= alpha.
/// Every record is validated before a write, so a malformed final record cannot
/// partially change a caller's selection. Scale is already baked in records.
pub(crate) fn paint_runs(mask: &mut [u8], runs: &[u8]) -> bool {
    let mut valid = false;
    blood::selection_paint_runs(mask, runs, &mut valid);
    valid
}
