//! Native brush coverage as the byte path's paint overlay: the canvas u16
//! coverage `brush_coverage::rasterize` produces, one straight RGB8 ink and an
//! optional canvas u8 selection become the premultiplied RGBA8 overlay
//! `dr_doc_painting_layer` and its siblings take. The 8-bit Pencil commits
//! through it (`dr_brush_overlay_rgba8`), so its pixels are the core's aliased
//! coverage rather than a CoreGraphics rasterization, and the per-pixel work
//! stays out of Swift.
//!
//! The rule and its arithmetic are Blood's (`blood/brush_overlay.blood`); this module lays the
//! inks out as the flat bytes it reads.

/// Samples whose inks are laid out at once by [`overlay_rgba8_inked`].
const INK_RUN: usize = 4096;

/// Writes the premultiplied RGBA8 overlay of `coverage` in `ink` into `out`
/// (`4 · coverage.len()` bytes), multiplied by `selection` when given (one byte
/// per coverage sample). The caller has checked every length.
pub fn overlay_rgba8(coverage: &[u16], ink: [u8; 3], selection: Option<&[u8]>, out: &mut [u8]) {
    let [r, g, b] = ink;
    crate::blood::brush_overlay(coverage, &[r, g, b, 0], selection.unwrap_or(&[]), out);
}

/// [`overlay_rgba8`] with each pixel's straight ink `ink(i)` (the coloured
/// stroke's, `brush_colour`: `round(S · 255)` of its straight ink `S`), then
/// the same rule per pixel.
pub fn overlay_rgba8_inked(
    coverage: &[u16],
    ink: impl Fn(usize) -> [u8; 3],
    selection: Option<&[u8]>,
    out: &mut [u8],
) {
    let mut inks = vec![[0u8; 4]; INK_RUN.min(coverage.len())];
    let runs = coverage.chunks(INK_RUN).zip(out.chunks_mut(4 * INK_RUN));
    for (run, (samples, pixels)) in runs.enumerate() {
        let start = run * INK_RUN;
        let inks = &mut inks[..samples.len()];
        for (offset, slot) in inks.iter_mut().enumerate() {
            let [r, g, b] = ink(start + offset);
            *slot = [r, g, b, 0];
        }
        let selected = selection.map_or(&[][..], |selection| {
            &selection[start..start + samples.len()]
        });
        crate::blood::brush_overlay(samples, inks.as_flattened(), selected, pixels);
    }
}
