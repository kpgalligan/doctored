//! The typed native file's own tables, its layout and its capacity plan, for `core/tests/blood_typed_{tables,layout,plan}.rs`: each
//! through its own adapter under plain types.

use super::probe_native::{over, Input, Read};
use crate::bitmap_document::BitmapPolicy;
use crate::doc_guide::Guide;
use crate::duotone_ink::{DuotoneInk, DuotoneInks};
use crate::indexed_document::IndexedPolicy;
use crate::job_control::{DrJobControl, JobContext};
use crate::native_sources::Master;
use crate::native_stream::{gather, NativeSink};
use crate::precision_blend_native::Blended;
use crate::precision_channel_metadata::ChannelMetadata;
use crate::precision_native::{append, append_fields, PrecisionNativePlan};
use crate::precision_native_plan as plan;
use crate::style::{BlendIf, BlendIfRange, GlobalLight};

// ------------------------------------------------------------------ the tables --

/// A channel's settings: its colour, its opacity's bits, whether the colour shows what is selected, and its provenance.
pub type Settings = ([u8; 3], u32, bool, Option<String>);

/// A Duotone description: each ink's name, its Lab and its slots, and the overprints.
pub type Duotone = (
    Vec<(String, [u64; 3], [Option<u64>; 13])>,
    Vec<Option<[u64; 3]>>,
);

/// The ruler's origin, and each guide's orientation and position.
pub type Guides = ([u64; 2], Vec<(u8, u64)>);

/// A record's ranges: each one's channel and its two ramps.
pub type Ranges = Vec<[u8; 9]>;

/// A table's entries; a float is its bits.
#[derive(Clone, Debug, PartialEq)]
pub enum Table {
    Clipped(Vec<usize>),
    Closed(Vec<usize>),
    Locks(Vec<(u32, u32)>),
    Light([u32; 2]),
    Guides(Option<Guides>),
    /// As it is written, every record's mode and whether it is an adjustment's; as it is read, each entry's index and its mode.
    Modes(Vec<(u32, bool)>),
    Blended(Vec<(usize, u32)>),
    BlendIf(Vec<(usize, Ranges)>),
    /// Each style's JSON, and whether it holds native pattern samples.
    Styles(Vec<(usize, String, bool)>),
    Channels(Vec<Settings>),
    Artwork(Vec<(usize, String)>),
    Cmyk(u32, Vec<u8>),
    Gray(u32, Vec<u8>),
    Lab(u32),
    Duotone(Duotone),
    /// The palette, the transparent index, the size and the indices.
    Indexed(Vec<[u8; 3]>, Option<u8>, [u32; 2], Vec<u8>),
    Bitmap([u32; 2], Vec<u8>),
    Float(u32, u32),
}

/// What a table is read with: which, by its place in [`Table`] but for the one that is only written, how many records (or channels)
/// the file has, its canvas, the blend modes' word, whether the file claims the word a table asks for (101, 115), and the
/// descriptions' cap.
#[derive(Clone, Copy, Debug)]
pub struct Asked {
    pub which: usize,
    pub records: usize,
    pub canvas: [u32; 2],
    pub version: u32,
    pub claimed: bool,
    pub cap: usize,
}

fn range(bytes: &[u8; 9]) -> BlendIfRange {
    let ramp = |at: usize| std::array::from_fn(|i| bytes[at + i]);
    use crate::style::BlendIfChannel::*;
    BlendIfRange {
        channel: [Gray, Red, Green, Blue, Cyan, Magenta, Yellow, Black][usize::from(bytes[0])],
        this_layer: ramp(1),
        underlying: ramp(5),
    }
}

/// Ranges as they are held, whatever they are: an edit would put them in order.
fn blend_if(ranges: &[[u8; 9]]) -> BlendIf {
    let mut ranges = ranges.iter().map(range);
    let first = ranges.next().expect("an entry has a range");
    let mut held = BlendIf::single(first.channel, first.this_layer, first.underlying);
    for (slot, range) in held.extra.iter_mut().zip(ranges) {
        *slot = Some(range);
    }
    held
}

fn stored(blend_if: &BlendIf) -> Ranges {
    let bytes = |r: BlendIfRange| {
        let [a, b, c, d] = r.this_layer;
        let [e, f, g, h] = r.underlying;
        [r.channel as u8, a, b, c, d, e, f, g, h]
    };
    blend_if.ranges().map(bytes).collect()
}

fn settings((color, opacity, selected, provenance): &Settings) -> ChannelMetadata {
    ChannelMetadata {
        overlay_color: *color,
        overlay_opacity: f32::from_bits(*opacity),
        color_indicates_selected: *selected,
        provenance: provenance.clone().map(std::sync::Arc::new),
        spot: None,
    }
}

fn inks((inks, overprints): &Duotone) -> Result<DuotoneInks, String> {
    let inks = inks.iter().map(|(name, lab, curve)| DuotoneInk {
        name: name.clone(),
        lab: lab.map(f64::from_bits),
        curve: curve.map(|slot| slot.map(f64::from_bits)),
    });
    let overprints = (overprints.iter()).map(|lab| lab.map(|lab| lab.map(f64::from_bits)));
    DuotoneInks::new(inks.collect(), overprints.collect())
}

/// Whether the crate takes such a description, palette or plane.
pub fn duotone(description: &Duotone) -> Result<(), String> {
    inks(description).map(|_| ())
}

pub fn indexed(
    palette: &[[u8; 3]],
    transparent: Option<u8>,
    [width, height]: [u32; 2],
    indices: &[u8],
) -> Result<(), String> {
    IndexedPolicy::new(
        palette.to_vec(),
        transparent,
        indices.to_vec(),
        width,
        height,
    )
    .map(|_| ())
}

pub fn bitmap([width, height]: [u32; 2], packed: &[u8]) -> Result<(), String> {
    BitmapPolicy::new(packed.to_vec(), width, height).map(|_| ())
}

/// Whether a style's JSON, as the reader takes it, holds native pattern samples.
pub fn holds_samples(style: &crate::style::LayerStyle) -> bool {
    crate::pattern_samples_native::holds_samples(style)
}

/// A table written after what `out` has; the modes' are made whole and put whole.
pub fn write_table(
    table: &Table,
    out: &mut Vec<u8>,
    bound: u64,
    control: &DrJobControl,
) -> Result<(), String> {
    let job = JobContext::new(control);
    match table {
        Table::Clipped(indices) => crate::precision_clip_native::encode(indices, out, bound, job),
        Table::Closed(indices) => {
            crate::precision_group_open_native::encode(indices, out, bound, job)
        }
        Table::Locks(entries) => crate::precision_lock_native::encode(entries, out, bound, job),
        Table::Light(light) => {
            let [angle, altitude] = light.map(f32::from_bits);
            let light = GlobalLight { angle, altitude };
            crate::precision_light_native::encode(light, out, bound, job)
        }
        Table::Guides(guides) => {
            let guides = guides.as_ref().map(|(origin, guides)| {
                let guides = guides.iter().map(|&(o, at)| (o, f64::from_bits(at)));
                (origin.map(f64::from_bits).into(), guides.collect())
            });
            crate::precision_guide_native::encode(&guides, out, bound, job)
        }
        Table::Modes(modes) => {
            crate::precision_blend_native::encode(&blended(modes), out, bound, job)
        }
        Table::Blended(_) => unreachable!("the writer is told every record"),
        Table::BlendIf(entries) => {
            let entries = entries.iter().map(|(i, ranges)| (*i, blend_if(ranges)));
            let entries: Vec<_> = entries.collect();
            crate::precision_blend_if_native::encode(&entries, out, bound, job)
        }
        Table::Styles(entries) => crate::precision_style_native::encode(entries, out, bound, job),
        Table::Channels(channels) => {
            let channels: Vec<_> = channels.iter().map(settings).collect();
            let channels: Vec<_> = channels.iter().collect();
            crate::precision_channel_metadata::encode(&channels, out, bound, job)
        }
        Table::Artwork(entries) => {
            let entries: Vec<_> = entries.iter().map(|(i, t)| (*i, t.as_str())).collect();
            crate::artwork_native::encode(&entries, out, bound, job)
        }
        Table::Cmyk(depth, profile) => {
            let table = |fields, _| super::cmyk_table_encode(*depth, profile.len(), fields);
            append_fields(out, table, &[profile], bound, job)
        }
        Table::Gray(depth, profile) => {
            let mut whole = Vec::new();
            let table = |fields, _| super::gray_table_encode(*depth, profile.len(), fields);
            gather(&mut whole, table, &[profile])?;
            append(out, &whole, bound, job)
        }
        Table::Lab(bits) => {
            let depth = crate::lab_document::LabDepth::from_bits(*bits).expect("8 or 16");
            let policy = crate::lab_document::LabPolicy::for_depth(depth);
            crate::lab_native::encode(Some(&policy), out, bound, job)
        }
        Table::Duotone(description) => {
            crate::duotone_native::encode(Some(&inks(description)?), out, bound, job)
        }
        Table::Indexed(palette, transparent, [w, h], indices) => {
            let policy =
                IndexedPolicy::new(palette.clone(), *transparent, indices.clone(), *w, *h)?;
            crate::indexed_native::encode(Some(&policy), out, bound, job)
        }
        Table::Bitmap([width, height], packed) => {
            let policy = BitmapPolicy::new(packed.clone(), *width, *height)?;
            crate::bitmap_native::encode(Some(&policy), out, bound, job)
        }
        Table::Float(operator, white) => {
            let white = f32::from_bits(*white);
            let map = crate::float_document::ToneMap::from_code(*operator, white)?;
            crate::float_native::encode(Some(map), out, bound, job)
        }
    }
}

fn blended(modes: &[(u32, bool)]) -> Vec<Blended> {
    let blended = |&(mode, adjusts): &(u32, bool)| Blended {
        mode,
        adjusts: adjusts.into(),
    };
    modes.iter().map(blended).collect()
}

/// The word of records with these modes and how many are written.
pub fn claimed(modes: &[(u32, bool)]) -> Option<(u32, usize)> {
    crate::precision_blend_native::claimed(&blended(modes))
}

/// A table read, with the reader after it and how many positional reads of a file were made.
pub fn read_table(input: Input<'_>, asked: &Asked, control: &DrJobControl) -> (Read<Table>, u64) {
    let (records, job) = (asked.records, JobContext::new(control));
    over(input, 0, |reader| {
        Ok(match asked.which {
            0 => Table::Clipped(crate::precision_clip_native::parse(reader, records, job)?),
            1 => Table::Closed(crate::precision_group_open_native::parse(
                reader, records, job,
            )?),
            2 => Table::Locks(crate::precision_lock_native::parse(reader, records, job)?),
            3 => {
                let light = crate::precision_light_native::parse(reader)?;
                Table::Light([light.angle, light.altitude].map(f32::to_bits))
            }
            4 => {
                let [w, h] = asked.canvas;
                let (origin, guides) = crate::precision_guide_native::parse(reader, w, h, job)?;
                let guide = |g: &Guide| (g.orientation.to_c() as u8, g.position.to_bits());
                let origin = <[f64; 2]>::from(origin).map(f64::to_bits);
                Table::Guides(Some((origin, guides.iter().map(guide).collect())))
            }
            5 => {
                let entries =
                    crate::precision_blend_native::parse(reader, records, asked.version, job)?;
                let entry = |&(i, mode): &(usize, crate::blend::BlendMode)| (i, mode.to_c() as u32);
                Table::Blended(entries.iter().map(entry).collect())
            }
            6 => {
                let entries =
                    crate::precision_blend_if_native::parse(reader, records, asked.claimed, job)?;
                Table::BlendIf(entries.iter().map(|(i, b)| (*i, stored(b))).collect())
            }
            7 => {
                let entries =
                    crate::precision_style_native::parse(reader, records, asked.claimed, job)?;
                let entry = |(i, style): &(usize, std::sync::Arc<crate::style::LayerStyle>)| {
                    (*i, style.to_json(), holds_samples(style))
                };
                Table::Styles(entries.iter().map(entry).collect())
            }
            8 => {
                let entries = crate::precision_channel_metadata::parse(reader, records, job)?;
                let entry = |(m, text): &(ChannelMetadata, &str)| {
                    let text = (!text.is_empty()).then(|| text.to_string());
                    let opacity = m.overlay_opacity.to_bits();
                    (m.overlay_color, opacity, m.color_indicates_selected, text)
                };
                Table::Channels(entries.iter().map(entry).collect())
            }
            9 => {
                let entries = crate::artwork_native::parse(reader, records, asked.cap)?;
                Table::Artwork(entries.iter().map(|(i, t)| (*i, t.to_string())).collect())
            }
            10 => {
                let (depth, profile) = crate::cmyk_native::stated(reader)?;
                Table::Cmyk(depth.bits(), profile.to_vec())
            }
            11 => {
                let (depth, profile) = crate::gray_native::stated(reader)?;
                Table::Gray(depth.bits(), profile.to_vec())
            }
            12 => Table::Lab(crate::lab_native::parse(reader)?.depth().bits()),
            13 => {
                let made = crate::duotone_native::parse(reader)?;
                let ink = |ink: &DuotoneInk| {
                    let curve = ink.curve.map(|slot| slot.map(f64::to_bits));
                    (ink.name.clone(), ink.lab.map(f64::to_bits), curve)
                };
                let overprints = made.overprints().iter();
                Table::Duotone((
                    made.inks().iter().map(ink).collect(),
                    overprints
                        .map(|lab| lab.map(|lab| lab.map(f64::to_bits)))
                        .collect(),
                ))
            }
            14 => {
                let made = crate::indexed_native::parse(reader)?;
                Table::Indexed(
                    made.palette().to_vec(),
                    made.transparent(),
                    made.dimensions().into(),
                    made.indices().to_vec(),
                )
            }
            15 => {
                let made = crate::bitmap_native::parse(reader)?;
                Table::Bitmap(made.dimensions().into(), made.packed().to_vec())
            }
            _ => {
                let map = crate::float_native::parse(reader)?;
                Table::Float(map.code(), map.white().to_bits())
            }
        })
    })
}

/// The refusal of a mode's document for the first of its checks that `failed`.
pub fn mode_check(word: u32, failed: &[bool]) -> Result<(), String> {
    crate::native_modes::check(word, failed)
}

/// The word of a CMYK document that needs these rungs, from the top.
pub fn cmyk_version(needs: [bool; 6]) -> u32 {
    let needs = (needs.iter().rev()).fold(0, |bits, &on| bits << 1 | u32::from(on));
    let mut version = 0;
    super::cmyk_version(needs, &mut version);
    version
}

// ------------------------------------------------------------------- the layout --

/// What is put, a field at a time.
#[derive(Default)]
struct Pieces {
    bytes: u64,
    pieces: Vec<Vec<u8>>,
}

impl NativeSink for Pieces {
    fn position(&self) -> u64 {
        self.bytes
    }
    fn put(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.bytes += bytes.len() as u64;
        self.pieces.push(bytes.to_vec());
        Ok(())
    }
}

fn laid(layout: impl FnOnce(u64, u64) -> i32, own: &[&[u8]]) -> Result<Vec<Vec<u8>>, String> {
    let mut out = Pieces::default();
    append_fields(&mut out, layout, own, u64::MAX, JobContext::NONE)?;
    Ok(out.pieces)
}

/// Every run of the words `carried`, one after another.
pub fn words(carried: &[u32]) -> Result<Vec<Vec<Vec<u8>>>, String> {
    (0..5)
        .map(|run| laid(|fields, _| super::typed_words(carried, run, fields), &[]))
        .collect()
}

/// A body up to its records, as `write_native` asks for it, with what goes before its source table and whether it has descriptions.
pub struct Body<'a> {
    pub sources: u32,
    pub described: bool,
    pub storage: u32,
    pub numbers: [u32; 4],
    pub profile: &'a [u8],
    pub ppi: [f32; 2],
    pub packets: [Option<&'a [u8]>; 3],
}

pub type Pieced = Vec<Vec<u8>>;

pub fn body(body: &Body<'_>) -> Result<(Pieced, Pieced, bool), String> {
    let lengths = body.packets.map(|p| p.map_or(usize::MAX, <[u8]>::len));
    let own: Vec<&[u8]> = std::iter::once(body.profile)
        .chain(body.packets.into_iter().flatten())
        .collect();
    let (sources, described) = (body.sources, body.described);
    let head = |fields, _| {
        super::typed_body_head(
            sources,
            described,
            body.storage,
            &body.numbers,
            body.profile.len(),
            &body.ppi,
            &lengths,
            fields,
        )
    };
    let prefix = |fields, _| super::typed_source_prefix(sources, described, fields);
    let mut pooled = false;
    super::typed_pooled(sources, &mut pooled);
    Ok((laid(head, &own)?, laid(prefix, &[])?, described || pooled))
}

/// A record by its fields; `flags` are whether it is visible and has a mask, and whether that is enabled and linked.
#[derive(Clone, Copy, Debug)]
pub struct RecordFacts {
    pub kind: u32,
    pub flags: [bool; 4],
    pub opacity: f32,
    pub offset: [i32; 2],
    pub mask_offset: [i32; 2],
    pub mask_size: [u32; 2],
    pub density: f32,
    pub feather: f32,
    pub size: [u32; 2],
    pub length: u64,
}

/// A record up to its mask's samples and after them, around its name and its description.
pub fn record(
    f: &RecordFacts,
    name: &[u8],
    description: Option<&[u8]>,
) -> Result<[Pieced; 2], String> {
    let record = [crate::precision_native::Record {
        kind: f.kind,
        flags: (f.flags.iter().rev()).fold(0, |bits, &on| bits << 1 | u32::from(on)),
        opacity: f.opacity,
        offset: f.offset,
        mask_offset: f.mask_offset,
        mask_size: f.mask_size,
        density: f.density,
        feather: f.feather,
        size: f.size,
        length: f.length,
    }];
    let own: Vec<_> = description.into_iter().collect();
    Ok([
        laid(
            |fields, _| super::typed_record_start(&record, name.len(), fields),
            &[name],
        )?,
        laid(
            |fields, _| super::typed_record_content(&record, fields),
            &own,
        )?,
    ])
}

pub fn channel(name: &[u8], size: [u32; 2]) -> Result<Pieced, String> {
    let start = |fields, _| super::typed_channel_start(name.len(), &size, fields);
    laid(start, &[name])
}

// --------------------------------------------------------------------- the plan --

/// The planes of a file: its canvas, its rasters, its originals with their depths, its masks, and how many channels it has.
#[derive(Clone, Debug)]
pub struct Planes {
    pub canvas: (u32, u32),
    pub rasters: Vec<(u32, u32)>,
    pub originals: Vec<((u32, u32), u8)>,
    pub masks: Vec<(u32, u32)>,
    pub channels: usize,
}

fn figures(plan: PrecisionNativePlan) -> [u64; 5] {
    [
        plan.encoded_bound,
        plan.serialized_pixel_bytes,
        plan.reopen_retained_bytes,
        plan.decode_scratch_bytes,
        plan.write_scratch_bytes,
    ]
}

/// The plan under a working limit. `beside` is the header, the preparation, the profile's bytes and the WARP originals'.
pub fn finish_plan(
    planes: &Planes,
    beside: [u64; 4],
    [float, cmyk]: [bool; 2],
    limit: u64,
) -> Result<[u64; 5], String> {
    let originals = planes.originals.iter();
    let originals: Vec<_> = originals
        .map(|&(size, depth)| Master::new(size, depth.into()))
        .collect();
    let rasters = (&planes.rasters[..], &originals[..]);
    let (masks, channels) = (&planes.masks, planes.channels);
    let storage = plan::storage(float, cmyk);
    plan::finish_plan(
        planes.canvas,
        rasters,
        masks,
        channels,
        beside,
        storage,
        limit,
    )
    .map(figures)
}

pub fn reopen_scratch(
    [retained, held, banded, whole]: [u64; 4],
    float: bool,
    pixels: u64,
    cmyk: bool,
) -> Result<u64, String> {
    plan::reopen_scratch(retained, held, banded, whole, float, pixels, cmyk)
}

pub fn capacity(kind: u32, dimensions: (u32, u32), mut total: u64) -> (Result<u64, String>, u64) {
    let ((width, height), mut counted) = (dimensions, 0);
    let count =
        |refusal| super::typed_capacity(kind, width, height, &mut total, &mut counted, refusal);
    let made = crate::blood_host::refusable(count).map(|_| counted);
    (made, total)
}

pub fn counts_fit(
    canvas: [u32; 2],
    rasters: usize,
    masks: usize,
    channels: usize,
) -> Result<(), String> {
    let fit = |refusal| super::typed_counts_fit(&canvas, rasters, masks, channels, refusal);
    crate::blood_host::refusable(fit).map(|_| ())
}

pub fn addition(records: usize, name: usize) -> Result<u64, String> {
    let mut out = 0;
    crate::blood_host::refusable(|refusal| {
        super::typed_addition(records, name, &mut out, refusal)
    })?;
    Ok(out)
}

pub fn flattened(profile: usize, packets: &[usize]) -> Result<u64, String> {
    let mut out = 0;
    crate::blood_host::refusable(|refusal| {
        super::typed_flattened(profile, packets, &mut out, refusal)
    })?;
    Ok(out)
}

/// A document by what its header counts, in the order of `blood/precision_native_plan.blood`'s records: the flags of `form`, the
/// fields of `Counts` after `records`, then its lists. A record is its kind, its name's bytes and its description's.
#[derive(Clone, Debug, Default)]
pub struct Headed {
    pub form: [bool; 7],
    pub version: u32,
    pub light: [f32; 2],
    pub records: u64,
    pub counts: [u64; 29],
    pub nodes: Vec<[u64; 3]>,
    pub names: Vec<usize>,
    pub provenances: Vec<usize>,
    pub packets: Vec<usize>,
    pub styles: Vec<usize>,
    pub descriptions: Vec<usize>,
    pub inks: Vec<usize>,
    pub masks: usize,
    pub channels: usize,
}

pub fn header(h: &Headed) -> Result<u64, String> {
    let [guides, locks, closed, labels, references, spots, clipped, outside, blend_ifs, blended, comps, profile, extra, cmyk, gray, overprints, colors, indices, packed, projective, refusals, refusal_bytes, samplers, variations, paths, paths_held, sources, warp, words] =
        h.counts;
    let counts = [plan::Counts {
        form: (h.form.iter().rev()).fold(0, |bits, &on| bits << 1 | u32::from(on)),
        version: h.version,
        light: h.light,
        records: h.records,
        guides,
        locks,
        closed,
        labels,
        references,
        spots,
        clipped,
        outside,
        blend_ifs,
        blended,
        comps,
        profile,
        extra,
        cmyk,
        gray,
        overprints,
        colors,
        indices,
        packed,
        projective,
        refusals,
        refusal_bytes,
        samplers,
        variations,
        paths,
        paths_held,
        sources,
        warp,
        words,
    }];
    let nodes: Vec<_> = (h.nodes.iter())
        .map(|&[kind, name, description]| plan::Node {
            kind,
            name,
            description,
        })
        .collect();
    let mut out = 0;
    crate::blood_host::refusable(|refusal| {
        super::typed_header(
            &counts,
            &nodes,
            &h.names,
            &h.provenances,
            &h.packets,
            &h.styles,
            &h.descriptions,
            &h.inks,
            h.masks,
            h.channels,
            &mut out,
            refusal,
        )
    })?;
    Ok(out)
}
