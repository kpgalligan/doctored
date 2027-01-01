//! Shared native-format capacity checks for saving, record preflight and
//! document edits. Counts measure serialized planes, even when their pixel
//! storage is Arc-shared: reopening allocates each record independently.
//!
//! Capacity counts serialized planes even when editing shares their allocations; all records are
//! preflighted before any PNG pixels or raw masks are allocated.
//!
//! The caps, their sentences and what an edit may keep past one are Blood's (`blood/drdc_capacity.blood`); a document's walks are here.

use super::*;
use crate::blood;
use crate::blood_host::refusable;
use crate::native_sources::decoder_cap;

/// Settles a check of `blood/drdc_capacity.blood`.
fn checked(check: impl FnOnce(u64) -> i32) -> Result<(), String> {
    refusable(check).map(|_| ())
}

pub(crate) fn canvas_size(width: u32, height: u32) -> Result<(), String> {
    checked(|refusal| blood::native_canvas_size(width, height, refusal))
}

pub(crate) fn layer_count(count: usize) -> Result<u32, String> {
    checked(|refusal| blood::native_layer_count(count, refusal))?;
    Ok(count as u32)
}

pub(crate) fn layer_pixels(pixels: u64) -> Result<(), String> {
    checked(|refusal| blood::native_layer_pixels(pixels, refusal))
}

pub(crate) fn mask_dimensions((w, h): (u32, u32)) -> Result<(), String> {
    checked(|refusal| blood::native_mask_dimensions(w, h, refusal))
}

pub(crate) fn mask_pixels(pixels: u64) -> Result<(), String> {
    checked(|refusal| blood::native_mask_pixels(pixels, refusal))
}

/// Refuses more than the canvas area a stack's groups may ask the compositor for.
pub(crate) fn group_pixels(pixels: u64) -> Result<(), String> {
    checked(|refusal| blood::native_group_pixels(pixels, refusal))
}

pub(crate) fn channel_count(count: usize, width: u32, height: u32) -> Result<u32, String> {
    checked(|refusal| blood::native_channel_count(count, width, height, refusal))?;
    Ok(count as u32)
}

/// Refuses a PNG that decodes past the image decoder's own allocation limit.
pub(crate) fn decoded_bytes(bytes: u64) -> Result<(), String> {
    checked(|refusal| blood::native_decoded_bytes(bytes, decoder_cap(), refusal))
}

/// WARP retains original planes in addition to every independently decoded
/// serialized fallback plane. The byte writer and reader both use this
/// admission, against the byte format's `MAX_DRDC_DECODED_BYTES`.
pub fn warp_decoded_capacity(
    originals: u64,
    fallback_rgba: u64,
    fallback_masks: u64,
    channels: u64,
    retained_sources: u64,
) -> Result<(), String> {
    let parts = [
        originals,
        fallback_rgba,
        fallback_masks,
        channels,
        retained_sources,
    ];
    checked(|refusal| blood::native_warp_decoded(&parts, refusal))
}

pub(crate) fn slot_length(len: usize, cap: u32, what: &str) -> Result<u32, String> {
    checked(|refusal| blood::native_slot_length(len, cap, what.as_bytes(), refusal))?;
    Ok(len as u32)
}

fn sizes(dims: impl IntoIterator<Item = (u32, u32)>) -> Vec<[u32; 2]> {
    dims.into_iter().map(Into::into).collect()
}

fn total_pixels(dims: impl IntoIterator<Item = (u32, u32)>) -> u64 {
    let mut total = 0;
    blood::native_total_pixels(&sizes(dims), &mut total);
    total
}

fn layer_dimensions_fit(
    before: &DrDocument,
    dims: &[(u32, u32)],
    before_source_pixels: u64,
    after_source_pixels: u64,
) -> bool {
    let largest_before = before
        .layers
        .iter()
        .map(|l| l.pixels.byte_len())
        .max()
        .unwrap_or(0);
    let held = sizes(before.layers.iter().map(|l| l.pixels.dimensions()));
    let sources = [before_source_pixels, after_source_pixels];
    let (dims, mut fit) = (sizes(dims.iter().copied()), false);
    blood::native_layers_fit(
        &held,
        &dims,
        &sources,
        largest_before,
        decoder_cap(),
        &mut fit,
    );
    fit
}

impl DrDocument {
    /// The whole in-memory native contract, checked before PNG encoding or
    /// destination creation. Malformed masks are errors, never silently omitted.
    pub(crate) fn native_save_preflight(&self) -> Result<(), String> {
        canvas_size(self.width, self.height)?;
        layer_count(self.layers.len())?;
        layer_pixels(total_pixels(
            self.layers.iter().map(|l| l.pixels.dimensions()),
        ))?;
        let (warp_encoded, warp_originals) = crate::warp_native::byte_capacity(self)?;
        if warp_encoded != 0 {
            let source_pixels = crate::native_sources::byte_sources(self)?.pixel_count();
            warp_decoded_capacity(
                warp_originals,
                total_pixels(self.layers.iter().map(|l| l.pixels.dimensions())).saturating_mul(4),
                self.layers
                    .iter()
                    .filter_map(|l| l.mask.as_ref())
                    .map(|m| m.byte_len())
                    .sum(),
                u64::from(self.width) * u64::from(self.height) * self.channels.len() as u64,
                source_pixels.saturating_mul(4),
            )?;
        }
        crate::native_sources::byte_sources(self)?.validate_fallbacks(|index| {
            self.layers
                .get(index)
                .map(|layer| (layer.pixels.dimensions(), layer.offset))
        })?;
        crate::native_sources::byte_sources(self)?.preflight(total_pixels(
            self.layers.iter().map(|l| l.pixels.dimensions()),
        ))?;
        if !validate_structure(&self.layers) {
            return Err("malformed layer group structure".to_string());
        }
        group_pixels(isolated_group_pixels(&self.layers, self.width, self.height))?;
        // A vector mask's raster part is one more mask plane of its layer
        // (`doc_vector_mask`), written in the PATH table.
        let raster_parts = self.vector_mask_raster_dimensions();
        mask_pixels(
            self.layers
                .iter()
                .filter_map(|l| l.mask.as_ref())
                .map(|m| u64::from(m.width()) * u64::from(m.height()))
                .sum::<u64>()
                .saturating_add(total_pixels(raster_parts.iter().copied())),
        )?;
        for dims in raster_parts {
            mask_dimensions(dims)?;
        }
        for layer in &self.layers {
            let (w, h) = layer.pixels.dimensions();
            if w == 0 || h == 0 {
                return Err("invalid layer pixel size".to_string());
            }
            decoded_bytes(u64::from(w) * u64::from(h) * 4)?;
            if let Some(mask) = &layer.mask {
                mask_dimensions(mask.dimensions())?;
                if !layer.mask_properties.valid(mask.dimensions()) {
                    return Err("invalid mask properties or feather extent".to_string());
                }
            }
            if let Some(meta) = &layer.meta {
                slot_length(meta.len(), MAX_DRDC_META_LEN, "layer meta")?;
            }
            if let Some(style) = &layer.style {
                slot_length(style.to_json().len(), MAX_DRDC_META_LEN, "layer style")?;
            }
        }
        channel_count(self.channels.len(), self.width, self.height)?;
        for channel in &self.channels {
            if channel.data.dimensions() != (self.width, self.height) {
                return Err("channel plane dimensions do not match the canvas".to_string());
            }
        }
        for (what, bytes) in [
            ("ICC profile", Some(self.profile.bytes().as_ref())),
            ("EXIF packet", self.metadata.exif.as_deref()),
            ("XMP packet", self.metadata.xmp.as_deref()),
            ("IPTC packet", self.metadata.iptc.as_deref()),
        ] {
            if let Some(bytes) = bytes {
                slot_length(bytes.len(), MAX_DRDC_BLOB_LEN, what)?;
            }
        }
        slot_length(
            self.guides
                .iter()
                .filter(|g| g.position.is_finite())
                .count(),
            MAX_GUIDES as u32,
            "guide count",
        )?;
        Ok(())
    }

    /// A growth check, not a blanket refusal of an imported/legacy oversized
    /// document: same-sized edits and capacity-reducing edits remain available
    /// so users can remove layers, downsize, undo, or export their work.
    pub(crate) fn native_layers_fit_dimensions(
        &self,
        dims: impl IntoIterator<Item = (u32, u32)>,
    ) -> bool {
        let source_pixels = match crate::native_sources::byte_sources(self) {
            Ok(sources) => sources.pixel_count(),
            Err(_) => return false,
        };
        let dims: Vec<_> = dims.into_iter().collect();
        layer_dimensions_fit(self, &dims, source_pixels, source_pixels)
    }

    /// Source edits can change both asset storage and fallback dimensions.
    /// The future view may contain placeholder fallbacks, so use the planned
    /// dimensions while retaining the original document's growth allowance.
    pub(crate) fn native_source_layers_fit_dimensions(
        &self,
        future_view: &Self,
        dims: impl IntoIterator<Item = (u32, u32)>,
    ) -> bool {
        let dims: Vec<_> = dims.into_iter().collect();
        if dims.len() != future_view.layers.len() {
            return false;
        }
        match (
            crate::native_sources::byte_sources(self),
            crate::native_sources::byte_sources(future_view),
        ) {
            (Ok(before), Ok(after)) => {
                after.preflight(0).is_ok()
                    && layer_dimensions_fit(self, &dims, before.pixel_count(), after.pixel_count())
            }
            _ => false,
        }
    }

    pub(crate) fn native_masks_fit_dimensions(
        &self,
        dims: impl IntoIterator<Item = (u32, u32)>,
    ) -> bool {
        // The raster parts of live vector masks (`doc_vector_mask`) are mask
        // planes no caller lists: they count on both sides.
        let parts = total_pixels(self.vector_mask_raster_dimensions());
        let before = sizes(
            self.layers
                .iter()
                .filter_map(|l| l.mask.as_ref().map(|m| m.dimensions())),
        );
        let mut fit = false;
        blood::native_masks_fit(&before, &sizes(dims), parts, &mut fit);
        fit
    }

    /// Final safety net for the shared document-edit FFI path. Expensive
    /// growth paths also call the dimensions check before allocating pixels.
    pub(crate) fn native_edit_fits(&self, next: &Self) -> bool {
        let mask_total = |d: &DrDocument| {
            let masks = d.layers.iter().filter_map(|l| l.mask.as_ref());
            total_pixels(masks.map(|m| m.dimensions()))
                .saturating_add(total_pixels(d.vector_mask_raster_dimensions()))
        };
        let grouped = |d: &DrDocument| isolated_group_pixels(&d.layers, d.width, d.height);
        let counted = |d: &DrDocument| [d.channels.len() as u32, d.width, d.height];
        let within = || {
            let mut fit = false;
            blood::native_edit_fits(
                &[mask_total(self), mask_total(next)],
                &[grouped(self), grouped(next)],
                [counted(self), counted(next)].as_flattened(),
                &mut fit,
            );
            fit
        };
        self.native_source_layers_fit_dimensions(
            next,
            next.layers.iter().map(|l| l.pixels.dimensions()),
        ) && next.layers.iter().all(|l| {
            l.mask
                .as_ref()
                .is_none_or(|m| l.mask_properties.valid(m.dimensions()))
        }) && within()
    }
}
