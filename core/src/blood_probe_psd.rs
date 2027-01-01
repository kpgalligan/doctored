//! A PSD's parts, for `core/tests/blood_psd_*.rs`: its layers and groups through the reader's own adapter under plain types, and what
//! the import hands it of a whole file; and the containers, descriptors, planes, masks and small records as the core has them.

use std::borrow::Cow;

pub use crate::blend::BlendMode;
pub use crate::psd_comp_records::{ChainState, FileComp, Setting};
use crate::psd_container::Container;
pub use crate::psd_descriptor::{Descriptor, Item, RefItem};
pub use crate::psd_feature_markers::FeatureMarkers;
pub use crate::psd_framing::LayeredContainer;
use crate::psd_group_records::GroupRecords;
pub use crate::psd_layer_pixels::{Channel, LayerPixels, PeakInputs};
use crate::psd_layer_records::Psd;
pub use crate::psd_raster_masks::{MaskBudget, MaskRecord, VectorMaskRole};
pub use crate::psd_samplers::SamplerImport;

/// A file's depth and colour mode, its layers and its groups by id.
#[derive(Debug, PartialEq)]
pub struct Read {
    pub depth: String,
    pub color_mode: String,
    pub layers: Vec<Layer>,
    pub groups: Vec<Group>,
}

/// A layer's name, opacity, two flags, blend number and group.
pub type Layer = (String, u8, [bool; 2], i32, Option<u32>);

/// A group's id, name, group and the place of its layers.
pub type Group = (u32, String, Option<u32>, usize, usize);

pub fn psd_layers(bytes: &[u8]) -> Result<Read, String> {
    let psd = Psd::from_bytes(bytes)?;
    let layer = |l: &crate::psd_layer_records::PsdLayer| {
        let flags = [l.visible(), l.is_clipping_mask()];
        let (name, blend) = (l.name().to_string(), l.blend_mode());
        (name, l.opacity(), flags, blend, l.parent_id())
    };
    let mut groups: Vec<Group> = psd
        .groups()
        .iter()
        .map(|(&id, g)| {
            let held = g.contained_layers();
            (
                id,
                g.name().to_string(),
                g.parent_id(),
                held.start,
                held.end,
            )
        })
        .collect();
    groups.sort_unstable();
    Ok(Read {
        depth: format!("{:?}", psd.depth()),
        color_mode: format!("{:?}", psd.color_mode()),
        layers: psd.layers().iter().map(layer).collect(),
        groups,
    })
}

/// The view `psd_import::parse` hands the reader of a PSD's, PSB's or big-endian layered TIFF's records, or why it makes none.
pub fn psd_view(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let read = Container::read(bytes)?;
    let container = read.duotone_gray().unwrap_or(read);
    let records = GroupRecords::read(
        container.layer_info()?,
        container.sample_bytes(),
        crate::psd_paths::MaskRoom::of(&container),
        container.kind.large(),
        container.color,
        None,
        None,
        None,
        &crate::psd_patterns::PatternTable::default(),
        None,
        None,
    )?;
    Ok(records.metadata_psd())
}

// --------------------------------------------------------- the descriptors --

pub fn descriptor_read(body: &[u8]) -> Result<(Descriptor, usize), String> {
    crate::psd_descriptor::read_prefix(body)
}

pub fn descriptor_read_whole(body: &[u8]) -> Result<Descriptor, String> {
    crate::psd_descriptor::read(body)
}

pub fn descriptor_read_with_references(body: &[u8]) -> Result<Descriptor, String> {
    crate::psd_descriptor::read_with_references(body)
}

pub fn descriptor_write(descriptor: &Descriptor, string_ids: &[[u8; 4]]) -> Vec<u8> {
    crate::psd_descriptor::write_with_string_ids(descriptor, string_ids)
}

pub fn comps_read(body: &[u8]) -> Result<Vec<FileComp>, String> {
    crate::psd_comp_records::read_comps(body)
}

pub fn comps_write(comps: &[FileComp]) -> Vec<u8> {
    crate::psd_comp_records::write_comps(comps)
}

/// A record's chain, each style as the codec writes it and the fill it was read at.
pub type Chain = Vec<ChainState<(Option<Vec<u8>>, u64)>>;

pub fn comp_chain(shmd: &[u8]) -> Result<Option<Chain>, String> {
    crate::psd_comp_records::chain(shmd, |style, fill| {
        (style.map(crate::psd_descriptor::write), fill.to_bits())
    })
}

pub fn comp_write_shmd(layer: i32, origin: (f64, f64), settings: Vec<Setting>) -> Vec<u8> {
    crate::psd_comp_records::write_shmd(layer, origin, settings)
}

// ---------------------------------------------- the containers and records --

pub type ResourceEntry<'a> = (u16, &'a [u8], &'a [u8]);

pub fn resource_entries(resources: &[u8]) -> Result<Vec<ResourceEntry<'_>>, String> {
    crate::psd_container::resource_entries(resources)
}

pub fn resource_in(resources: &[u8], wanted: u16) -> Result<Option<&[u8]>, String> {
    crate::psd_container::resource_in(resources, wanted)
}

pub fn long_length(key: &[u8]) -> bool {
    crate::psd_framing::long_length(key)
}

pub fn samplers_encode(samplers: &[crate::doc_sampler::ColorSampler]) -> Vec<u8> {
    crate::psd_samplers::encode(samplers)
}

pub fn lock_block(locks: u32) -> Option<([u8; 4], Vec<u8>)> {
    crate::psd_locks::block(locks)
}

pub fn lock_background_body(locks: u32) -> [u8; 4] {
    crate::psd_locks::background_body(locks)
}

// ------------------------------------------------------------- the planes --

pub fn zip_header(bytes: &[u8]) -> Result<(), String> {
    crate::psd_zip::validate_zip_header(bytes)
}

pub fn zip_predicted32(samples_be: &[u8], width: usize) -> Vec<u8> {
    crate::psd_zip::zip_predicted32(samples_be, width)
}

pub fn unpack_zip_rows(
    encoded: &[u8],
    row_bytes: usize,
    kept_rows: usize,
    sample_bytes: usize,
    predicted: bool,
) -> Result<Vec<u8>, String> {
    crate::psd_zip::unpack_zip_rows(encoded, row_bytes, kept_rows, sample_bytes, predicted)
}

pub fn plane_bytes(
    bytes: &[u8],
    row_bytes: usize,
    height: usize,
    sample_bytes: usize,
    large: bool,
) -> Result<Cow<'_, [u8]>, String> {
    crate::psd_layer_pixels::plane_bytes(bytes, row_bytes, height, sample_bytes, large)
}

/// `psd_layer_pixels::admit` of layers, `sizes` its source bytes, metadata bytes, canvas pixels, sample bytes, planes and
/// scratch.
pub fn admit(
    layers: &[LayerPixels<'_>],
    flags: [&[bool]; 2],
    groups: usize,
    sizes: [u64; 6],
    masks: MaskBudget,
) -> Result<(), String> {
    let [source, metadata, canvas, sample_bytes, planes, scratch] = sizes;
    let (source, metadata) = (source as usize, metadata as usize);
    crate::psd_layer_pixels::admit(
        layers,
        flags[0],
        flags[1],
        groups,
        source,
        metadata,
        canvas,
        masks,
        sample_bytes,
        planes,
        scratch,
    )
}

pub fn import_envelope_bytes() -> u64 {
    crate::psd_layer_pixels::import_envelope_bytes()
}

pub fn peak_forecast(inputs: PeakInputs) -> u64 {
    crate::psd_layer_pixels::peak_forecast(inputs)
}
