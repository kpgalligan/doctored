//! What the plain edits of a byte document, the checks after an edit and the bindings' rules ask that no C function shows, for their parity tests
//! (`core/tests/blood_document_setters.rs` and `blood_document_checks.rs`). Nothing else calls this.

use std::sync::Arc;

use crate::blood;
use crate::doc::{DrDocument, GrayRaster, Layer};
use crate::doc_gen_variations::{generated_tag, GeneratedBinding8};
use crate::doc_lock::EditKind;
use crate::icc::IccProfile;
use crate::native_sources::byte_table_pixels;
use crate::retained_source::RetainedSource8;
use crate::source_transform::{compose, SourceTransform};
use crate::warp::WarpBinding8;

/// A vector mask's record: its layer's id, the plane it baked and its raster part as the addresses they are known by, and that part's size.
pub type VectorTold = (u64, Option<u64>, Option<(u64, (u32, u32))>);

pub fn fits(before: &DrDocument, next: &DrDocument) -> bool {
    before.native_edit_fits(next)
}

pub fn settled(d: DrDocument) -> DrDocument {
    d.detaching_invalid_sources()
}

/// Whether [`settled`] makes another document of it.
pub fn settles(d: &DrDocument) -> bool {
    d.made(blood::document_settled).is_some()
}

pub fn vector_masks(d: &DrDocument) -> Vec<VectorTold> {
    let records = d.paths.vector_masks.iter();
    let told = records.map(|record| {
        let raster = record.raster.as_ref().map(|raster| &raster.plane);
        (
            record.layer_id,
            record.baked.as_ref().map(GrayRaster::storage_identity),
            raster.map(|plane| (plane.storage_identity(), plane.dimensions())),
        )
    });
    told.collect()
}

/// The pixels of a table of these sources, `None` where they make none or, when `capped`, one past the cap.
pub fn table_pixels(live: Vec<(usize, RetainedSource8)>, capped: bool) -> Option<u64> {
    byte_table_pixels(live, capped)
}

pub fn effective_warp(layer: &Layer, profile: &Arc<IccProfile>) -> Option<WarpBinding8> {
    layer.effective_warp(profile)
}

pub fn effective_variations(layer: &Layer, profile: &Arc<IccProfile>) -> Option<GeneratedBinding8> {
    layer.effective_generated(profile)
}

pub fn is_generated_tag(meta: Option<&str>) -> bool {
    generated_tag(meta)
}

pub fn mask_is_valid(layer: &Layer, dims: (u32, u32)) -> bool {
    layer.mask_properties.valid(dims)
}

/// The mask edit's gate as Rust's own edits go through it, which makes an edit around a live vector mask.
pub fn under_mask_locks(
    d: &DrDocument,
    idx: usize,
    op: impl FnOnce(&DrDocument) -> Option<DrDocument>,
) -> Option<DrDocument> {
    d.under_locks(idx, EditKind::Mask, op)
}

pub fn placed(d: &DrDocument, idx: usize, x: i32, y: i32) -> Option<DrDocument> {
    d.with_layer_placement(idx, x, y)
}

pub fn translate_entry(layers: &mut [Layer], i: usize, dx: i32, dy: i32) -> bool {
    crate::doc_align::translate_entry(layers, i, dx, dy)
}

/// What align and distribute make of the deltas they settled.
pub fn moved_once(d: &DrDocument, deltas: &[(usize, i32, i32)]) -> Option<DrDocument> {
    d.moved_once(deltas)
}

pub fn movable_set(d: &DrDocument, idx: &[usize]) -> Option<Vec<usize>> {
    d.movable_set(idx)
}

pub fn prune_lone_links(links: &mut [u32]) {
    crate::doc_align::prune_lone_links(links);
}

pub fn composed(
    after: SourceTransform,
    before: SourceTransform,
) -> Result<SourceTransform, String> {
    compose(after, before)
}

/// The document's background mark: the layer it names, and whether that is an ordinary one.
pub fn mark(d: &DrDocument) -> Option<(u64, bool)> {
    let mark = d.background?;
    Some((mark.layer, mark.role.code() == 2))
}
