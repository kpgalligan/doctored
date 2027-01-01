//! A PSD's parts, for `core/tests/blood_psd_*.rs`: its layers and groups through the reader's own adapter under plain types, and what
//! the import hands it of a whole file; and the containers, descriptors, planes, masks and small records as the core has them.

use std::borrow::Cow;

pub use crate::blend::BlendMode;
pub use crate::psd_comp_records::{ChainState, FileComp};
use crate::psd_container::Container;
use crate::psd_descriptor::{listed, Hear};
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

/// A descriptor's body written again with `string_ids`, how many bytes of it were read, and its values' kinds.
pub type Rewritten = (Vec<u8>, usize, Vec<usize>);

/// A descriptor's body read, with its `obj ` references or refusing them, and written.
pub fn descriptor_rewritten(
    body: &[u8],
    references: bool,
    string_ids: &[[u8; 4]],
) -> Result<Rewritten, String> {
    let mut used = 0;
    let lists = listed(|context, refusal| {
        crate::blood::descriptor_rewritten(
            body, references, string_ids, &mut used, context, refusal,
        )
    })?;
    Ok((lists.bytes, used, lists.counts))
}

pub fn comps_read(body: &[u8]) -> Result<Vec<FileComp>, String> {
    crate::psd_comp_records::read_comps(body)
}

pub fn comps_write(comps: &[FileComp]) -> Vec<u8> {
    crate::psd_comp_records::write_comps(comps)
}

/// The `Lefx` each state of a record's chain holds, as the codec writes it.
pub fn comp_chain_styles(shmd: &[u8]) -> Result<Vec<Option<Vec<u8>>>, String> {
    let lists = listed(|context, refusal| crate::blood::comp_chain_styles(shmd, context, refusal))?;
    let mut hear = Hear::new(&lists);
    let mut out = Vec::new();
    while !hear.is_done() {
        out.push(hear.flag().then(|| hear.piece()));
    }
    Ok(out)
}

// ---------------------------------------------- the containers and records --

pub type ResourceEntry<'a> = (u16, &'a [u8], &'a [u8]);

/// Every image resource of an 8BIM run as `(id, Pascal name bytes, body)`, in file order.
pub fn resource_entries(resources: &[u8]) -> Result<Vec<ResourceEntry<'_>>, String> {
    let lists = listed(|context, refusal| {
        crate::blood::container_resource_entries(resources, context, refusal)
    })?;
    let entry = |&[id, name, name_end, body, body_end]: &[usize; 5]| {
        (
            id as u16,
            &resources[name..name_end],
            &resources[body..body_end],
        )
    };
    Ok(lists.counts.as_chunks().0.iter().map(entry).collect())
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
    let flag = |flags: &[bool], index: usize| flags.get(index).copied().unwrap_or(false);
    let extent = |(index, layer): (usize, &LayerPixels<'_>)| {
        crate::psd_layer_pixels::Extent::of(layer, flag(flags[0], index), flag(flags[1], index))
    };
    let extents: Vec<_> = layers.iter().enumerate().map(extent).collect();
    crate::psd_layer_pixels::admit(
        &extents,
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
