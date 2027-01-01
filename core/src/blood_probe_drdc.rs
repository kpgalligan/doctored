//! The byte native file's layout, its small tables, its larger tables' framing and its save plan, for
//! `core/tests/blood_drdc_{tables,layout}.rs`: each through its own adapter under plain types.

use std::sync::Arc;

use super::probe_native::{over, Input, Read};
use crate::doc_background::BackgroundRole;
use crate::doc_sampler::ColorSampler;
use crate::drdc::LayerRecord;
use crate::drdc_save_plan::{Counts, LayerSize};
use crate::generated_native::{self, Picture};
use crate::job_control::{DrJobControl, JobContext};
use crate::native_sources::{Binding, Master, PendingAsset, PendingSources};
use crate::native_stream::{gather, Payload};
use crate::path_native::Outline;
use crate::precision_sampling::GeometryFilter;
use crate::source_transform::SourceTransform;
use crate::spot_channel::SpotInk;
use crate::warp_native::EntrySize;

// ------------------------------------------------------------ the small tables --

/// A table's entries; an f64 is its bits.
#[derive(Clone, Debug, PartialEq)]
pub enum Table {
    Evaluation(bool),
    Outside(Vec<usize>),
    Labels(Vec<(usize, u8)>),
    Ids(Vec<u64>),
    Background(Option<(usize, u32)>),
    References(Vec<(usize, (i32, i32))>),
    Spots(Vec<(usize, [u64; 3], u8)>),
    Samplers(Vec<[u32; 3]>),
    Refusals(Vec<(u32, String)>),
    Maps(Vec<(u32, [u64; 9])>),
    /// Written here, and read by `comps_native` still.
    Comps(Vec<u8>),
}

/// What a table is read with: which, by its place in [`Table`], how many records the file has (a spot table's are channels), its
/// canvas, its masters' sizes, and its bindings' layers, masters and maps.
#[derive(Clone, Debug)]
pub struct Asked {
    pub which: usize,
    pub records: usize,
    pub canvas: [u32; 2],
    pub masters: Vec<(u32, u32)>,
    pub bindings: Vec<(usize, usize, [f64; 6])>,
}

fn inks(entries: &[(usize, [u64; 3], u8)]) -> Result<Vec<(usize, SpotInk)>, String> {
    let ink = |lab: [u64; 3], solidity| SpotInk::new(lab.map(f64::from_bits), solidity);
    (entries.iter())
        .map(|&(index, lab, solidity)| Ok((index, ink(lab, solidity)?)))
        .collect()
}

fn samplers(entries: &[[u32; 3]]) -> Vec<ColorSampler> {
    let sampler = |&[x, y, size]: &[u32; 3]| ColorSampler {
        x,
        y,
        sample_size: size as u8,
    };
    entries.iter().map(sampler).collect()
}

fn refusals(entries: &[(u32, String)]) -> Vec<(u32, &str)> {
    (entries.iter())
        .map(|(i, text)| (*i, text.as_str()))
        .collect()
}

/// A table written after what `out` has; one that is made whole is put whole.
pub fn write_table(
    table: &Table,
    out: &mut Vec<u8>,
    bound: u64,
    control: &DrJobControl,
) -> Result<(), String> {
    let job = JobContext::new(control);
    let mut whole = |table: Result<Vec<u8>, String>| table.map(|table| out.extend(table));
    match table {
        Table::Samplers(entries) => whole(crate::sampler_native::encode(&samplers(entries))),
        Table::Refusals(entries) => whole(crate::source_refusal_native::encode(&refusals(entries))),
        Table::Maps(entries) => {
            let maps = entries.iter().map(|&(i, m)| (i, m.map(f64::from_bits)));
            whole(crate::source_transform_native::encode(
                &maps.collect::<Vec<_>>(),
            ))
        }
        Table::Evaluation(present) => crate::evaluation_native::encode(*present, out, bound, job),
        Table::Outside(indices) => crate::mask_outside_native::encode(indices, out, bound, job),
        Table::Labels(entries) => crate::label_native::encode(entries, out, bound, job),
        Table::Ids(ids) => crate::identity_native::encode(ids, out, bound, job),
        Table::Background(entry) => {
            let entry = entry.and_then(|(i, role)| Some((i, BackgroundRole::from_code(role)?)));
            crate::background_native::encode(entry, out, bound, job)
        }
        Table::References(entries) => crate::reference_native::encode(entries, out, bound, job),
        Table::Spots(entries) => {
            crate::spot_channel_native::encode(&inks(entries)?, out, bound, job)
        }
        Table::Comps(payload) => crate::comps_native::encode(payload, out, bound, job),
    }
}

pub fn table_size(table: &Table) -> u64 {
    match table {
        Table::Evaluation(present) => crate::evaluation_native::header_bytes(*present),
        Table::Outside(indices) => crate::mask_outside_native::header_bytes(indices.len()),
        Table::Labels(entries) => crate::label_native::header_bytes(entries.len()),
        Table::Ids(ids) => crate::identity_native::header_bytes(ids.len()),
        Table::Background(entry) => crate::background_native::header_bytes(
            entry.and_then(|(i, role)| Some((i, BackgroundRole::from_code(role)?))),
        ),
        Table::References(entries) => crate::reference_native::header_bytes(entries.len()),
        Table::Spots(entries) => crate::spot_channel_native::header_bytes(entries.len()),
        Table::Samplers(entries) => crate::sampler_native::encoded_len(&samplers(entries)),
        Table::Refusals(entries) => crate::source_refusal_native::encoded_len(&refusals(entries)),
        Table::Maps(entries) => crate::source_transform_native::encoded_len(entries.len()),
        Table::Comps(payload) => crate::comps_native::header_bytes(payload.len() as u64),
    }
}

fn pending(asked: &Asked) -> PendingSources<'static> {
    let mut sources = PendingSources::default();
    sources.assets = (asked.masters.iter())
        .map(|&dimensions| PendingAsset {
            id: "",
            revision_id: "",
            depth: 8,
            profile: &[],
            dimensions,
            png: Payload::Bytes(&[]),
            profile_refusal: None,
        })
        .collect();
    sources.bindings = (asked.bindings.iter())
        .map(|&(layer, asset, matrix)| Binding {
            layer,
            asset,
            transform: SourceTransform::Affine(matrix),
            filter: GeometryFilter::Nearest,
            link: None,
            dropped: false,
        })
        .collect();
    sources
}

/// A table read, with the reader after it and how many positional reads of a file were made.
pub fn read_table(input: Input<'_>, asked: &Asked, control: &DrJobControl) -> (Read<Table>, u64) {
    let (records, job) = (asked.records, JobContext::new(control));
    over(input, 0, |reader| {
        Ok(match asked.which {
            0 => crate::evaluation_native::parse(reader).map(|()| Table::Evaluation(true))?,
            1 => Table::Outside(crate::mask_outside_native::parse(reader, records, job)?),
            2 => Table::Labels(crate::label_native::parse(reader, records, job)?),
            3 => Table::Ids(crate::identity_native::parse(reader, records, job)?),
            4 => {
                let (index, role) = crate::background_native::parse(reader, records)?;
                Table::Background(Some((index, role.code())))
            }
            5 => Table::References(crate::reference_native::parse(reader, records, job)?),
            6 => {
                let entries = crate::spot_channel_native::parse(reader, records, job)?;
                let ink = |(i, k): &(usize, SpotInk)| (*i, k.lab().map(f64::to_bits), k.solidity());
                Table::Spots(entries.iter().map(ink).collect())
            }
            7 => {
                let [width, height] = asked.canvas;
                let held = crate::sampler_native::parse(reader, width, height)?;
                let sampler = |s: &ColorSampler| [s.x, s.y, s.sample_size.into()];
                Table::Samplers(held.iter().map(sampler).collect())
            }
            8 => {
                let mut sources: PendingSources<'_> = pending(asked);
                crate::source_refusal_native::parse(reader, &mut sources)?;
                let held = (0..).zip(sources.assets.iter().map(|a| a.profile_refusal));
                Table::Refusals(held.filter_map(|(i, t)| Some((i, t?.into()))).collect())
            }
            _ => {
                let mut sources = pending(asked);
                crate::source_transform_native::parse(reader, &mut sources, records)?;
                let maps = sources.bindings.iter().filter_map(|b| match b.transform {
                    SourceTransform::Projective(m) => Some((b.layer as u32, m.map(f64::to_bits))),
                    SourceTransform::Affine(_) => None,
                });
                Table::Maps(maps.collect())
            }
        })
    })
}

// ------------------------------------------------------------------- the layout --

fn laid(layout: impl FnOnce(u64, u64) -> i32) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    gather(&mut out, layout, &[])?;
    Ok(out)
}

pub fn head(
    carried: &[u32],
    version: u32,
    size: [u32; 2],
    layers: usize,
    light: [f32; 2],
) -> Result<Vec<u8>, String> {
    laid(|fields, _| super::drdc_head(carried, version, &size, layers, &light, fields))
}

/// A layer's record by its fields; `flags` are in `blood/drdc.blood`'s order.
#[derive(Clone, Copy, Debug)]
pub struct LayerFacts {
    pub offset: (i32, i32),
    pub opacity: f32,
    pub blend: u32,
    pub flags: [bool; 8],
    pub locks: u32,
    pub link: u32,
    pub depth: u16,
    pub mask: (u32, u32),
    pub mask_offset: (i32, i32),
    pub density: f32,
    pub feather: f32,
}

fn record(f: &LayerFacts) -> LayerRecord {
    LayerRecord {
        offset: f.offset.into(),
        opacity: f.opacity,
        blend: f.blend,
        flags: (f.flags.iter().rev()).fold(0, |all, &on| all << 1 | u32::from(on)),
        locks: f.locks,
        link: f.link,
        depth: f.depth.into(),
        mask_size: f.mask.into(),
        mask_offset: f.mask_offset.into(),
        density: f.density,
        feather: f.feather,
    }
}

/// A layer's four pieces: what stands before its pixels, its mask's samples, its meta and its style (by their lengths), and after.
pub type LayerPieces = (
    Vec<u8>,
    Result<Vec<u8>, String>,
    Result<Vec<u8>, String>,
    Result<Vec<u8>, String>,
    Vec<u8>,
);

pub fn layer(
    facts: &LayerFacts,
    name: &str,
    meta: Option<usize>,
    style: Option<usize>,
) -> Result<LayerPieces, String> {
    let record = [record(facts)];
    let length = |slot: Option<usize>| slot.unwrap_or(usize::MAX);
    Ok((
        laid(|fields, _| super::drdc_layer_start(&record, name.as_bytes(), fields))?,
        laid(|fields, refusal| super::drdc_layer_mask(&record, fields, refusal)),
        laid(|fields, refusal| super::drdc_layer_meta(length(meta), fields, refusal)),
        laid(|fields, refusal| super::drdc_layer_style(&record, length(style), fields, refusal)),
        laid(|fields, _| super::drdc_layer_end(&record, fields))?,
    ))
}

pub fn group_pixels(layers: &[LayerFacts], width: u32, height: u32) -> u64 {
    let (layers, mut out): (Vec<_>, _) = (layers.iter().map(record).collect(), 0);
    super::drdc_group_pixels(&layers, width, height, &mut out);
    out
}

pub fn channel_list(count: usize, canvas: [u32; 2]) -> Result<Vec<u8>, String> {
    laid(|fields, refusal| super::drdc_channel_list(count, &canvas, fields, refusal))
}

pub fn channel(
    name: &str,
    color: [u8; 3],
    opacity: f32,
    selected: bool,
    plane: [u32; 2],
    canvas: [u32; 2],
) -> Result<Vec<u8>, String> {
    let name = name.as_bytes();
    laid(|fields, refusal| {
        super::drdc_channel_start(
            name, &color, opacity, selected, &plane, &canvas, fields, refusal,
        )
    })
}

/// The resolution, then each packet by its length.
pub fn tail(ppi: [f32; 2], packets: [Option<usize>; 4]) -> Result<Vec<u8>, String> {
    let mut out = laid(|fields, _| super::drdc_tail(&ppi, fields))?;
    for (which, packet) in packets.into_iter().enumerate() {
        let length = packet.unwrap_or(usize::MAX);
        out.extend(laid(|fields, refusal| {
            super::drdc_packet(which, length, fields, refusal)
        })?);
    }
    Ok(out)
}

pub fn guides(
    origin: [f64; 2],
    orientations: &[u8],
    positions: &[f64],
    canvas: [u32; 2],
) -> Result<Vec<u8>, String> {
    laid(|fields, refusal| {
        super::drdc_guides(&origin, orientations, positions, &canvas, fields, refusal)
    })
}

pub fn sane_position(position: f64, extent: f64) -> Option<f64> {
    crate::doc_guide::sane_position(position, extent)
}

pub fn sane_origin(origin: (f64, f64), w: u32, h: u32) -> (f64, f64) {
    crate::doc_guide::sane_origin(origin, w, h)
}

// ---------------------------------------------------------------- the save plan --

/// A layer's size, its name's bytes, and its mask's, its meta's and its style's.
pub type PlannedLayer = ((u32, u32), u64, [Option<u64>; 3]);

/// A document by what its plan counts, in the order of `blood/drdc_save_plan.blood`'s records.
#[derive(Clone, Debug)]
pub struct Planned {
    pub layers: Vec<PlannedLayer>,
    pub channels: Vec<usize>,
    pub packets: Vec<usize>,
    /// Each master's size and depth.
    pub masters: Vec<((u32, u32), u32)>,
    pub canvas: (u32, u32),
    /// The fields of `Counts` after the canvas.
    pub counts: [u64; 14],
}

pub fn save_plan(p: &Planned) -> Result<[u64; 3], String> {
    let length = |slot: Option<u64>| slot.unwrap_or(u64::MAX);
    let layers: Vec<_> = (p.layers.iter())
        .map(|&((width, height), name, [mask, meta, style])| LayerSize {
            width,
            height,
            name,
            mask: length(mask),
            meta: length(meta),
            style: length(style),
        })
        .collect();
    let masters: Vec<_> = (p.masters.iter())
        .map(|&(size, depth)| Master::new(size, depth))
        .collect();
    let [profile, guides, sources, sources_held, comps, projective, refusals, samplers, warp, paths, paths_held, variations, streamed, words] =
        p.counts;
    let counts = [Counts {
        width: p.canvas.0,
        height: p.canvas.1,
        profile,
        guides,
        sources,
        sources_held,
        comps,
        projective,
        refusals,
        samplers,
        warp,
        paths,
        paths_held,
        variations,
        streamed,
        words,
    }];
    let mut out = [0; 3];
    crate::blood_host::refusable(|refusal| {
        super::drdc_save_plan(
            &layers,
            &p.channels,
            &p.packets,
            &masters,
            &counts,
            &mut out,
            refusal,
        )
    })?;
    Ok(out)
}

pub fn byte_png_bound(dimensions: (u32, u32), channels: u32) -> Result<u64, String> {
    crate::drdc_save_plan::byte_png_bound(dimensions, channels)
}

// --------------------------------------------------------- the larger tables --

pub use crate::gen_variations::{GeneratedVariations, Variation};

/// A document's variations written, and the size they were reserved.
pub fn variations(entries: &[(usize, Arc<GeneratedVariations>)]) -> (Result<Vec<u8>, String>, u64) {
    (
        generated_native::encode(entries),
        generated_native::encoded_len(entries),
    )
}

/// The writer's checks over pictures by their tags' and PNGs' bytes, and the document's total after them.
pub fn variation_check(
    pictures: &[[u64; 2]],
    selected: usize,
    mut total: u64,
) -> (Result<(), String>, u64) {
    let pictures: Vec<_> = (pictures.iter())
        .map(|&[tag, png]| Picture {
            width: 1,
            height: 1,
            tag,
            png,
        })
        .collect();
    let check = |refusal| super::generated_check(&pictures, selected, &mut total, refusal);
    let made = crate::blood_host::refusable(check).map(|_| ());
    (made, total)
}

pub fn variation_document(total: u64) -> Result<(), String> {
    crate::gen_variations::check_document(total)
}

/// The bound of a PATH table and what is held beside it. `outline` are its paths, its masks, its names' bytes, its subpaths, its
/// anchors, and whether it has a clipping path and operations.
pub fn path_sizes(outline: [u64; 7], planes: &[[u32; 2]], sample_bytes: u64) -> [u64; 2] {
    let [entries, masks, names, subpaths, anchors, clipping, ops] = outline;
    let outline = [Outline {
        entries,
        masks,
        names,
        subpaths,
        anchors,
        clipping,
        ops,
    }];
    let mut out = [0; 2];
    super::path_sizes(&outline, planes, sample_bytes, &mut out);
    out
}

/// A PATH table up to its planes, around `text`, and the whole table's size.
pub fn path_head(
    text: &[u8],
    planes: &[[u32; 2]],
    sample_bytes: u64,
) -> Result<(Vec<u8>, u64), String> {
    let (mut out, mut size) = (Vec::new(), 0);
    let layout = |fields, refusal| {
        super::path_head(text.len(), planes, sample_bytes, &mut size, fields, refusal)
    };
    gather(&mut out, layout, &[text])?;
    Ok((out, size))
}

pub fn path_plane(
    size: [u32; 2],
    sample_bytes: u64,
    held: u64,
    held_sample: u64,
) -> Result<Vec<u8>, String> {
    laid(|fields, refusal| {
        super::path_plane(&size, sample_bytes, held, held_sample, fields, refusal)
    })
}

pub fn path_plane_fits(width: u32, height: u32) -> bool {
    let mut fits = false;
    super::path_plane_fits(width, height, &mut fits);
    fits
}

/// A warp's lattice and the sizes of its originals: the pixels', then the mask's.
pub type WarpSizes = ((u32, u32), Option<(u32, u32)>, Option<(u32, u32)>);

pub fn warp_capacity(entries: &[WarpSizes], sample_bytes: u64) -> Result<(u64, u64), String> {
    let entries: Vec<_> = (entries.iter())
        .map(|&((columns, rows), pixels, mask)| EntrySize {
            columns,
            rows,
            pixels: pixels.unwrap_or_default().into(),
            mask: mask.unwrap_or_default().into(),
            held: u32::from(pixels.is_some()) | u32::from(mask.is_some()) << 1,
        })
        .collect();
    let mut out = [0; 2];
    let sum = |refusal| super::warp_capacity(&entries, sample_bytes, &mut out, refusal);
    crate::blood_host::refusable(sum)?;
    Ok(out.into())
}

/// The table's head, then one entry up to its samples: whether it is its mask's, bicubic and its mask linked, what the mask covers
/// outside itself, its lattice and its displacements; then a plane's header at `bytes` a pixel.
#[allow(clippy::too_many_arguments)]
pub fn warp_entry(
    count: usize,
    layer: usize,
    form: [bool; 3],
    outside: u8,
    lattice: [u32; 2],
    displacements: &[[f64; 2]],
    plane: Option<((i32, i32), (u32, u32))>,
    bytes: u64,
) -> Result<Vec<u8>, String> {
    let form = (form.iter().rev()).fold(0, |all, &on| all << 1 | u32::from(on));
    let mut out = laid(|fields, _| super::warp_head(count, fields))?;
    out.extend(laid(|fields, _| {
        super::warp_field(layer, form, outside, &lattice, displacements, fields)
    })?);
    crate::warp_native::put_plane(&mut out, plane, bytes)?;
    Ok(out)
}
