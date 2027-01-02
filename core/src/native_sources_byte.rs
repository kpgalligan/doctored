//! Byte fallback documents retain original assets at their genuine sample depth.
use super::{validate_binding, Binding, PendingSources, SourceTable};
use crate::blood;
use crate::blood_host::refusable;
use crate::doc::{DrDocument, LayerKind};
use crate::doc_bindings::{lent, Told};
use crate::icc::IccProfile;
use crate::job_control::JobContext;
use crate::retained_source::RetainedSource8;
use std::sync::Arc;

pub(crate) fn byte_sources(doc: &DrDocument) -> Result<SourceTable, String> {
    let mut live = Vec::new();
    for (index, layer) in doc.layers.iter().enumerate() {
        if let Some(source) = layer.effective_source(&doc.profile) {
            if layer.kind != LayerKind::Raster || layer.meta.is_some() {
                return Err(
                    "embedded source requires an ordinary raster fallback without layer metadata"
                        .into(),
                );
            }
            live.push((index, source));
        }
    }
    table_of(live)
}

/// The table of live sources, each with its layer's index.
fn table_of(
    live: impl IntoIterator<Item = (usize, RetainedSource8)>,
) -> Result<SourceTable, String> {
    let mut table = SourceTable::new(8);
    for (index, source) in live {
        table.push(
            source.asset,
            Binding {
                layer: index,
                asset: 0,
                transform: source.transform,
                filter: source.filter,
                link: source.link,
                dropped: false,
            },
        )?;
    }
    Ok(table)
}

/// The pixels of the masters of live sources; `None` where they make no table, or when `capped` one past the byte format's cap.
pub(crate) fn byte_table_pixels(
    live: impl IntoIterator<Item = (usize, RetainedSource8)>,
    capped: bool,
) -> Option<u64> {
    let table = table_of(live).ok()?;
    let fits = !capped || table.preflight(0).is_ok();
    fits.then(|| table.pixel_count())
}

/// `document_checks.blood`'s `Bound.sources`, `held` the blocks of the live sources: their masters' pixels and 1, or 4 where they make
/// no table, or when `capped` one past the byte format's cap.
#[no_mangle]
extern "C" fn drb_host_sources(held: *const u64, count: u64, capped: u32, pixels: &mut u64) -> i32 {
    let found = std::panic::catch_unwind(|| {
        // SAFETY: Blood passes a list of its own, each the number of a block that a layer of the document it was given holds.
        let held = unsafe { std::slice::from_raw_parts(held, count as usize) };
        let source = |number: &u64| {
            // SAFETY: as the list.
            let block = unsafe { lent(number) };
            block.value::<Told<RetainedSource8>>().value.clone()
        };
        byte_table_pixels(held.iter().map(source).enumerate(), capped != 0)
    });
    match found {
        Ok(Some(found)) => {
            *pixels = found;
            1
        }
        Ok(None) => 4,
        Err(_) => 0,
    }
}
impl PendingSources<'_> {
    pub fn preflight_byte(
        &self,
        layers: &[crate::doc::Layer],
        fallback_dimensions: &[(u32, u32)],
        fallback_pixels: u64,
    ) -> Result<u64, String> {
        self.validate_raw_descriptors()?;
        let mut bytes = 0;
        refusable(|refusal| blood::native_fallback_bytes(fallback_pixels, &mut bytes, refusal))?;
        self.inspect_pixels(&mut bytes, crate::drdc::MAX_DRDC_DECODED_BYTES)?;
        for binding in &self.bindings {
            let layer = &layers[binding.layer];
            if layer.kind != LayerKind::Raster || layer.meta.is_some() {
                return Err(
                    "embedded source requires an ordinary raster fallback without layer metadata"
                        .into(),
                );
            }
            validate_binding(
                binding,
                self.assets[binding.asset].dimensions,
                fallback_dimensions[binding.layer],
                layer.offset,
            )?;
        }
        Ok(bytes)
    }
    pub fn materialize_byte(
        self,
        layers: &mut [crate::doc::Layer],
        document_profile: &Arc<IccProfile>,
        profiles: Vec<Arc<IccProfile>>,
    ) -> Result<(), String> {
        let (assets, bindings) = self.decode_assets(profiles, JobContext::NONE)?;
        for binding in bindings {
            let layer = &mut layers[binding.layer];
            // A layer whose bytes are its 8-bit asset's IS that plane, as at
            // place time: adopt the asset's tiles under a fresh identity.
            if let Some(asset) = assets[binding.asset].rgba8() {
                if layer.pixels.same_bytes(asset) {
                    layer.pixels = asset.reidentified();
                }
            }
            layer.retained_source = Some(RetainedSource8 {
                asset: assets[binding.asset].clone(),
                transform: binding.transform,
                filter: binding.filter,
                rendered: layer.pixels.clone(),
                rendered_offset: layer.offset,
                rendered_profile: document_profile.clone(),
                link: binding.link,
            });
        }
        Ok(())
    }
}
