//! The planes one Layer ▸ Warp set samples: `warp_rects` is the one lookup of
//! the target's and the linked mask's rectangles, which every `warp_plan`
//! (`doc_warp`, `precision_warp`, `cmyk_warp`) reads. A re-edit's rectangles
//! are the binding's originals', never the rendered planes'.
use crate::doc::{DrDocument, LayerKind};
use crate::precision_document::PrecisionDocument;
use crate::precision_warp::rect;
use crate::warp::{WarpRects, WarpTarget};

impl DrDocument {
    /// The rectangles a set on `layer` samples. Refuses a bad index, a pixel
    /// target with no raster and a mask target with no mask.
    pub(crate) fn warp_rects(&self, layer: usize, target: WarpTarget) -> Result<WarpRects, String> {
        let layer = self.layers.get(layer).ok_or("invalid warp layer index")?;
        // A binding of the other target says nothing about this one's planes
        // (a plan has already refused the switch).
        let current = layer
            .effective_warp(&self.profile)
            .filter(|b| b.target == target);
        let mask = || {
            let mask = current
                .as_ref()
                .and_then(|b| b.source_mask.as_ref())
                .or(layer.mask.as_ref())?;
            let offset = current
                .as_ref()
                .map_or(layer.mask_properties.offset, |b| b.source_mask_offset);
            Some(rect(offset, mask.dimensions()))
        };
        if target == WarpTarget::Mask {
            return Ok(WarpRects {
                target: mask().ok_or("warp target has no mask")?,
                linked_mask: None,
            });
        }
        if layer.kind != LayerKind::Raster {
            return Err("warp pixels require a raster layer".into());
        }
        let pixels = current
            .as_ref()
            .and_then(|b| b.source_pixels.as_ref())
            .unwrap_or(&layer.pixels);
        let offset = current.as_ref().map_or(layer.offset, |b| b.source_offset);
        let linked = layer.mask.is_some() && layer.mask_properties.linked;
        Ok(WarpRects {
            target: rect(offset, pixels.dimensions()),
            linked_mask: linked.then(mask).flatten(),
        })
    }
}

impl PrecisionDocument {
    /// [`DrDocument::warp_rects`] on a typed document. A CMYK layer's planes
    /// are its ink and its mask, with no binding; an Indexed document's are
    /// its RGB storage's.
    pub(crate) fn warp_rects(&self, layer: usize, target: WarpTarget) -> Result<WarpRects, String> {
        if self.is_indexed() {
            return self.without_indexed().warp_rects(layer, target);
        }
        let layer = self.layer(layer).ok_or("invalid warp layer index")?;
        let current = layer
            .effective_warp(&self.profile)
            .filter(|b| b.target == target);
        let mask = || {
            let own = layer.mask.as_ref()?;
            let plane = current
                .as_ref()
                .and_then(|b| b.source_mask.as_ref())
                .unwrap_or(&own.plane);
            let offset = current
                .as_ref()
                .map_or(own.properties.offset, |b| b.source_mask_offset);
            Some(rect(offset, plane.dimensions()))
        };
        if target == WarpTarget::Mask {
            return Ok(WarpRects {
                target: mask().ok_or("warp target has no mask")?,
                linked_mask: None,
            });
        }
        let size = if self.is_cmyk() {
            layer.cmyk_source().map(|image| image.dimensions())
        } else {
            current
                .as_ref()
                .and_then(|b| b.source_pixels.as_ref())
                .or_else(|| layer.source())
                .map(|image| image.dimensions())
        };
        let offset = current.as_ref().map_or(layer.offset(), |b| b.source_offset);
        let linked = layer.mask.as_ref().is_some_and(|m| m.properties.linked);
        Ok(WarpRects {
            target: rect(offset, size.ok_or("warp pixels require a raster layer")?),
            linked_mask: linked.then(mask).flatten(),
        })
    }
}
