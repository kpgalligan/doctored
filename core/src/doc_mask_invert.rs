//! Byte layer-mask INVERT over the whole canvas (`dr_doc_invert_mask`).
//!
//! A mask's coverage is its stored plane inside the stored rect and the
//! constant `outside_coverage` everywhere else, so an Invert that only
//! rewrote the stored samples left the rest of the canvas as it was. This op
//! inverts the coverage the canvas sees:
//!
//! - No selection: every stored sample becomes `255 − v` and
//!   `outside_coverage` flips 0 ↔ 255. The stored rect, offset, link,
//!   density, feather and enabled flag are kept.
//! - With a selection: the stored plane first grows to the union of its rect
//!   and the canvas, filled with `outside_coverage` (`mask_grow`), which
//!   changes no effective coverage; each stored sample then becomes
//!   `scalar_result(v, 255 − v, coverage)`, `doc_scope`'s scoped scalar
//!   writeback with its off-canvas-is-0 rule. `outside_coverage` is kept:
//!   nothing outside the canvas is selected. A group's mask grows alike.
//!
//! A Mask edit under `doc_lock` (only Lock All refuses). The typed twin is
//! `precision_scalar_edit`'s mask-invert rule.

use crate::doc::DrDocument;
use crate::doc_lock::EditKind;
use crate::doc_scope::scalar_result;
use crate::mask_grow::union_with_canvas;

impl DrDocument {
    /// Inverts entry `idx`'s mask coverage over the whole canvas (module
    /// doc); `selection` is canvas-sized coverage or `None` for no selection.
    /// `None` for an out-of-range index, a missing mask, a selection that is
    /// not canvas-sized, Lock All, a grown plane the mask model or the native
    /// mask budget refuses, or a selection that changes no sample.
    pub fn invert_mask(&self, idx: usize, selection: Option<&[u8]>) -> Option<Self> {
        self.under_locks(idx, EditKind::Mask, |doc| {
            let layer = doc.layers.get(idx)?;
            let before = layer.mask.as_ref()?;
            let canvas = (doc.width, doc.height);
            let Some(selection) = selection else {
                let mut plane = before.to_image().ok()?;
                for value in plane.samples_mut().iter_mut() {
                    *value = 255 - *value;
                }
                let mut out = doc.clone();
                let next = &mut out.layers[idx];
                next.mask = Some(before.rebuilt(plane));
                next.mask_properties.outside_coverage =
                    255 - layer.mask_properties.outside_coverage;
                return Some(out);
            };
            if selection.len() != canvas.0 as usize * canvas.1 as usize {
                return None;
            }
            let to = union_with_canvas(doc.mask_rect(idx)?, canvas)?;
            let mut samples = doc.mask_samples_on(idx, to)?;
            let ((w, _), (ox, oy)) = to;
            let mut changed = false;
            for (i, value) in samples.iter_mut().enumerate() {
                let cx = (i % w as usize) as i64 + i64::from(ox);
                let cy = (i / w as usize) as i64 + i64::from(oy);
                if cx < 0 || cy < 0 || cx >= i64::from(canvas.0) || cy >= i64::from(canvas.1) {
                    continue;
                }
                let coverage = selection[cy as usize * canvas.0 as usize + cx as usize];
                let after = scalar_result(*value, 255 - *value, coverage);
                changed |= after != *value;
                *value = after;
            }
            if !changed {
                return None;
            }
            doc.with_mask_on(idx, to, samples)
        })
    }
}
