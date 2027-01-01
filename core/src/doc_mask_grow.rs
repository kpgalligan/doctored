//! Byte layer-mask GROWTH: a mask whose stored plane has to take samples
//! outside its rect (`mask_grow` holds the arithmetic and the reason).
//!
//! `paint_mask` grows to the overlay samples that change coverage out there;
//! a filled or gradiented mask is read over the canvas with
//! [`DrDocument::layer_mask_canvas_image`] and written back by
//! `apply_layer_mask`, which stores only what the edit needs; `invert_mask`
//! grows to the whole canvas under a selection. All three publish through
//! `with_mask_on`, so a group's own offset, which mirrors its mask's
//! (`doc_align`), always follows. The typed twin is `precision_scalar_edit`.

use crate::doc::{DrDocument, LayerKind};
use crate::doc_plane::gray_image;
use crate::mask_grow::{grown, union_with_canvas, PlaneRect};
use crate::pixels::{GrayImage, RgbaImage};

impl DrDocument {
    /// Entry `idx`'s stored mask rect; `None` without a mask.
    pub(crate) fn mask_rect(&self, idx: usize) -> Option<PlaneRect> {
        let layer = self.layers.get(idx)?;
        Some((
            layer.mask.as_ref()?.dimensions(),
            layer.mask_properties.offset,
        ))
    }

    /// Whether entry `idx`'s mask may be stored over `to`: the mask model's
    /// padded extent and the native mask budget.
    pub(crate) fn mask_fits_on(&self, idx: usize, to: PlaneRect) -> bool {
        self.layers
            .get(idx)
            .is_some_and(|l| l.mask_properties.valid(to.0))
            && self.native_masks_fit_dimensions(self.layers.iter().enumerate().filter_map(
                |(i, l)| {
                    l.mask
                        .as_ref()
                        .map(|m| if i == idx { to.0 } else { m.dimensions() })
                },
            ))
    }

    /// Entry `idx`'s stored samples re-laid into `to`, which holds the stored
    /// rect; the samples it adds read the outside coverage. `None` without a
    /// mask or when the mask may not be stored over `to`.
    pub(crate) fn mask_samples_on(&self, idx: usize, to: PlaneRect) -> Option<Vec<u8>> {
        let from = self.mask_rect(idx)?;
        if to != from && !self.mask_fits_on(idx, to) {
            return None;
        }
        let layer = self.layers.get(idx)?;
        let image = layer.mask.as_ref()?.to_image().ok()?;
        grown(
            image.as_raw(),
            from,
            to,
            layer.mask_properties.outside_coverage,
        )
    }

    /// The document with entry `idx`'s mask stored as `samples` over `to`.
    /// Every other mask property is kept, and unchanged tiles stay shared.
    pub(crate) fn with_mask_on(&self, idx: usize, to: PlaneRect, samples: Vec<u8>) -> Option<Self> {
        let image = GrayImage::from_raw(to.0 .0, to.0 .1, samples)?;
        let before = self.layers.get(idx)?.mask.as_ref()?;
        let mut out = self.clone();
        let next = &mut out.layers[idx];
        next.mask = Some(before.rebuilt(image));
        next.mask_properties.offset = to.1;
        if next.kind == LayerKind::Group {
            next.offset = to.1;
        }
        Some(out)
    }

    /// Entry `idx`'s mask over the smallest rect that holds both its stored
    /// plane and the canvas, as opaque grayscale, with that rect's canvas
    /// offset: the source of an edit that may write anywhere on the canvas.
    /// Give the result to `apply_layer_mask`. `None` without a mask or when
    /// the mask may not be stored at that size.
    pub fn layer_mask_canvas_image(&self, idx: usize) -> Option<(RgbaImage, (i32, i32))> {
        let to = union_with_canvas(self.mask_rect(idx)?, (self.width, self.height))?;
        let samples = self.mask_samples_on(idx, to)?;
        Some((gray_image(&samples, to.0 .0, to.0 .1)?, to.1))
    }
}
