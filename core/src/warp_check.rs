//! Layer ▸ Warp's preflight, for the sheet and `warp_layer`.
//!
//! `warp_rects` is the one lookup of the planes a set samples, the target's
//! rectangle and the linked mask's, which every `warp_plan` (`doc_warp`,
//! `precision_warp`, `cmyk_warp`) reads. A re-edit's rectangles are the
//! binding's originals', never the rendered planes'.
//!
//! `warp_check` answers where a set's nodes land and, when the field breaks
//! the contraction bound, WHICH displacement is at fault and the values it
//! may take instead. A plan only says that the bound is broken. The bound and
//! the range are `warp.rs`'s (`contraction_faults`, `node_range`); this file
//! chooses the node to name. Only a node that is MOVED in the fault's
//! component is named: a still neighbour often has a range of its own, and
//! moving it would hide the fault instead of undoing it. Every cell at fault
//! has a moved corner, because four zeros sum to 0.
use serde_json::{json, Value};

use crate::doc::{DrDocument, LayerKind};
use crate::precision_document::PrecisionDocument;
use crate::precision_warp::rect;
use crate::warp::{WarpEdit, WarpFault, WarpField, WarpRects, WarpTarget};

/// The node to name for a fault, and the values its displacement may take.
type NamedNode = (usize, [f64; 2]);

/// The corners of a fault's cell whose displacement in its component is not
/// 0: top-left, top-right, bottom-left, bottom-right.
fn moved_corners(field: &WarpField, fault: WarpFault) -> impl Iterator<Item = usize> + '_ {
    let columns = field.columns as usize;
    let first = fault.row * columns + fault.column;
    [first, first + 1, first + columns, first + columns + 1]
        .into_iter()
        .filter(move |&node| field.displacements[node][fault.component] != 0.0)
}

/// The fault to report, with the node to name and its range: the first fault
/// that moving `preferred` alone repairs around it, else the first fault with
/// its first moved corner that has a range, else the first fault alone.
fn chosen_fault(
    field: &WarpField,
    rects: &WarpRects,
    preferred: Option<usize>,
) -> Option<(WarpFault, Option<NamedNode>)> {
    let mut faults = field.contraction_faults(rects.target);
    let mut sampled = vec![rects.target];
    if let Some(mask) = rects.linked_mask {
        sampled.push(mask);
        for fault in field.contraction_faults(mask) {
            if !faults.contains(&fault) {
                faults.push(fault);
            }
        }
    }
    let ranged = |fault: WarpFault, node: usize| {
        let range = field.node_range(&sampled, node, fault.component)?;
        Some((fault, Some((node, range))))
    };
    let first = *faults.first()?;
    preferred
        .and_then(|node| {
            faults
                .iter()
                .filter(|&&fault| moved_corners(field, fault).any(|corner| corner == node))
                .find_map(|&fault| ranged(fault, node))
        })
        .or_else(|| moved_corners(field, first).find_map(|node| ranged(first, node)))
        .or(Some((first, None)))
}

/// [`DrDocument::warp_check`]'s answer over the rectangles a set samples.
fn report(field: &WarpField, rects: &WarpRects, preferred: Option<usize>) -> Value {
    let fault = chosen_fault(field, rects, preferred).map(|(fault, named)| {
        json!({"cell":[fault.column,fault.row],
            "component":if fault.component == 0 { "dx" } else { "dy" },
            "node":named.map(|(node, _)| node),"range":named.map(|(_, range)| range)})
    });
    let (x, y, w, h) = rects.target;
    json!({"schema_version":1,"source_rect":[i64::from(x),i64::from(y),i64::from(w),i64::from(h)],
        "nodes":field.points(rects.target),"fault":fault})
}

/// The layer, target and field of a set; a clear or a bake has none to check.
fn set_parts(edit: &WarpEdit) -> Result<(usize, WarpTarget, &WarpField), String> {
    let WarpEdit::Set {
        layer,
        target,
        field,
        ..
    } = edit
    else {
        return Err("warp check needs a set request".into());
    };
    field.validate()?;
    Ok((*layer, *target, field))
}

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

    /// Where a set's nodes land and what breaks the contraction bound:
    /// `{"schema_version":1,"source_rect":[x,y,w,h],"nodes":[[x,y],…],
    /// "fault":null}`, or `"fault":{"cell":[column,row],"component":"dx"|"dy",
    /// "node":n|null,"range":[min,max]|null}`. `nodes` are the displaced
    /// lattice over the target's rectangle, row-major, in canvas pixels.
    /// `preferred` is the node to name when it is at fault. Refuses a clear or
    /// a bake and what `warp_rects` refuses; locks are the plan's.
    pub fn warp_check(&self, edit: &WarpEdit, preferred: Option<usize>) -> Result<Value, String> {
        let (layer, target, field) = set_parts(edit)?;
        Ok(report(field, &self.warp_rects(layer, target)?, preferred))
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

    /// [`DrDocument::warp_check`] on a typed document.
    pub fn warp_check(&self, edit: &WarpEdit, preferred: Option<usize>) -> Result<Value, String> {
        let (layer, target, field) = set_parts(edit)?;
        Ok(report(field, &self.warp_rects(layer, target)?, preferred))
    }
}
