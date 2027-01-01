//! The typed native file's reader, for `core/tests/blood_typed_read.rs`: whole files through the live reader with everything a document
//! then holds under plain types, what only Rust can say of a style, a description or a profile, and the checks between tables by
//! themselves.

use super::probe_native::Input;
use super::{TypedPending, TypedPlan};
use crate::blood_host::refusable;
use crate::doc_comps::LayerComp;
use crate::gray_document::{GrayDepth, GrayPolicy};
use crate::job_control::{DrJobControl, JobContext};
use crate::native_sources::Master;
use crate::native_stream::{NativeFile, Reader};
use crate::precision_document::{Content, PrecisionDocument, PrecisionDocumentLayer};
use crate::style::LayerStyle;

// --------------------------------------------------------------- a whole file --

/// A mask: its place, its size, whether it is enabled and linked, its density's and its feather's bits, what it covers outside itself,
/// and its samples.
pub type Mask = ((i32, i32), (u32, u32), [bool; 2], [u32; 2], u8, Vec<u16>);

/// A record; `kind` is 0 for a raster, 1 for an isolated group, 2 for a pass-through one and 3 for an adjustment.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RecordRead {
    pub kind: u32,
    pub name: String,
    pub opacity: u32,
    pub visible: bool,
    pub offset: (i32, i32),
    pub size: (u32, u32),
    /// A raster's samples, each one's bits.
    pub pixels: Vec<u32>,
    /// How many records a group has.
    pub children: usize,
    pub adjustment: Option<String>,
    pub mask: Option<Mask>,
    pub blend: i32,
    pub clipped: bool,
    pub blend_if: Option<Vec<[u8; 9]>>,
    pub style: Option<String>,
    pub label: u8,
    pub locks: u32,
    pub link: u32,
    pub open: bool,
    pub reference: (i32, i32),
    pub description: Option<String>,
    /// The identity of its retained source's master, and its map, as the document's building leaves it ([`settled`]).
    pub source: Option<(String, Vec<u64>)>,
    pub warped: bool,
    pub pictured: bool,
    pub id: u64,
}

/// A channel: its name, its samples, its colour, its opacity's bits, whether the colour shows what is selected, its provenance and its
/// ink.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChannelRead {
    pub name: String,
    pub samples: Vec<u16>,
    pub color: [u8; 3],
    pub opacity: u32,
    pub selected: bool,
    pub provenance: Option<String>,
    pub ink: Option<([u64; 3], u8)>,
}

/// Everything a file says, its records in postorder.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileRead {
    pub size: (u32, u32),
    pub profile: Vec<u8>,
    pub resolution: [u32; 2],
    pub packets: [Option<Vec<u8>>; 3],
    pub records: Vec<RecordRead>,
    pub channels: Vec<ChannelRead>,
    pub linear: bool,
    /// A float document's operator and white point.
    pub tone_map: Option<(u32, u32)>,
    /// Each comp's name and its comment; what its entries are bound to is `comps_native`'s.
    pub comps: Vec<(String, String)>,
    pub origin: [u64; 2],
    pub guides: Vec<(u8, u64)>,
    pub light: [u32; 2],
    pub samplers: Vec<[u32; 3]>,
    pub paths: Vec<(String, usize)>,
    pub vector_masks: usize,
    /// The record of the Background mark, and its role.
    pub background: Option<(usize, u32)>,
    /// The mode's word, its depth and its profile, if it has them.
    pub mode: Option<(u32, u32, Vec<u8>)>,
    /// A Duotone document's inks' names, an Indexed one's palette with its plane, or a Bitmap one's plane.
    pub more: Vec<Vec<u8>>,
}

/// A comp, but for what its entries are bound to.
pub fn comp(comp: &LayerComp) -> (String, String) {
    (comp.name.clone(), comp.comment.clone())
}

fn pixels_of(layer: &PrecisionDocumentLayer) -> Vec<u32> {
    match &layer.content {
        Content::Raster { image, .. } => match image.runs_rgba32() {
            Some(runs) => runs.flatten().flatten().map(|v| v.to_bits()).collect(),
            None => (image.runs_rgba16().into_iter().flatten())
                .flatten()
                .flatten()
                .map(|&v| v.into())
                .collect(),
        },
        Content::CmykRaster { image, .. } => {
            let (width, height) = image.dimensions();
            let rows = (0..height).flat_map(|y| image.row_segments(y, 0, width));
            rows.flat_map(|(_, run)| run.as_flattened().iter().map(|&v| v.into()))
                .collect()
        }
        _ => Vec::new(),
    }
}

fn record(layer: &PrecisionDocumentLayer) -> RecordRead {
    let (kind, offset, size) = match &layer.content {
        Content::Raster { image, offset } => (0, *offset, image.dimensions()),
        Content::CmykRaster { image, offset } => (0, *offset, image.dimensions()),
        Content::Group(_) => (1, (0, 0), (0, 0)),
        Content::PassThrough(_) => (2, (0, 0), (0, 0)),
        Content::Adjustment(_) | Content::CmykAdjustment(_) => (3, (0, 0), (0, 0)),
    };
    let mask = layer.mask.as_ref().map(|m| {
        let p = &m.properties;
        (
            p.offset,
            m.plane.dimensions(),
            [m.enabled, p.linked],
            [p.density.to_bits(), p.feather.to_bits()],
            p.outside_coverage,
            m.plane.samples(),
        )
    });
    let range = |r: crate::style::BlendIfRange| {
        let mut bytes = [r.channel as u8; 9];
        bytes[1..5].copy_from_slice(&r.this_layer);
        bytes[5..].copy_from_slice(&r.underlying);
        bytes
    };
    RecordRead {
        kind,
        name: layer.name.to_string(),
        opacity: layer.opacity.to_bits(),
        visible: layer.visible,
        offset,
        size,
        pixels: pixels_of(layer),
        children: layer.children().map_or(0, <[_]>::len),
        adjustment: match &layer.content {
            Content::Adjustment(state) => Some(state.description().into()),
            Content::CmykAdjustment(state) => Some(state.description().into()),
            _ => None,
        },
        mask,
        blend: layer.blend_mode.to_c(),
        clipped: layer.clipped,
        blend_if: (layer.blend_if.as_ref()).map(|b| b.ranges().map(range).collect()),
        style: layer.style.as_ref().map(|s| s.to_json()),
        label: layer.label,
        locks: layer.locks,
        link: layer.link,
        open: layer.open,
        reference: layer.reference,
        description: layer.description.as_ref().map(|d| d.to_string()),
        source: layer
            .retained_source
            .as_ref()
            .map(|s| (s.asset.id.clone(), signless(s.transform))),
        warped: layer.warp.is_some(),
        pictured: layer.generated.is_some(),
        id: layer.id,
    }
}

fn read(d: &PrecisionDocument) -> FileRead {
    let held = &d.metadata;
    let channels = d.channels.iter().map(|c| ChannelRead {
        name: c.name().into(),
        samples: c.plane().samples(),
        color: c.metadata.overlay_color,
        opacity: c.metadata.overlay_opacity.to_bits(),
        selected: c.metadata.color_indicates_selected,
        provenance: c.metadata.provenance.as_ref().map(|p| p.to_string()),
        ink: (c.metadata.spot).map(|ink| (ink.lab().map(f64::to_bits), ink.solidity())),
    });
    let duotone = d.gray.as_ref().and_then(|gray| gray.duotone());
    let (mode, more) = if let Some(cmyk) = &d.cmyk {
        let word = crate::cmyk_native::version(d);
        let profile = cmyk.profile_bytes().to_vec();
        (Some((word, cmyk.depth().bits(), profile)), Vec::new())
    } else if let Some(lab) = &d.lab {
        (Some((107, lab.depth().bits(), Vec::new())), Vec::new())
    } else if let Some(indexed) = &d.indexed {
        let more = vec![
            indexed.palette().as_flattened().to_vec(),
            indexed.transparent().into_iter().collect(),
            indexed.indices().to_vec(),
        ];
        (Some((108, 0, Vec::new())), more)
    } else if let Some(gray) = &d.gray {
        let (word, more) = match (&d.bitmap, duotone) {
            (Some(bitmap), _) => (110, vec![bitmap.packed().to_vec()]),
            (_, Some(inks)) => {
                let names = inks.inks().iter().map(|ink| ink.name.clone().into_bytes());
                (109, names.collect())
            }
            _ => (106, Vec::new()),
        };
        (
            Some((word, gray.depth().bits(), gray.bytes().to_vec())),
            more,
        )
    } else {
        (None, Vec::new())
    };
    FileRead {
        size: (d.width, d.height),
        profile: d.profile.bytes().to_vec(),
        resolution: [d.resolution.x.to_bits(), d.resolution.y.to_bits()],
        packets: [&held.exif, &held.xmp, &held.iptc]
            .map(|packet| packet.as_deref().map(<[u8]>::to_vec)),
        records: (0..d.records)
            .filter_map(|i| d.layer(i))
            .map(record)
            .collect(),
        channels: channels.collect(),
        linear: d.linear_light.is_some() || d.float.is_some(),
        tone_map: d.float.as_ref().map(|float| tone_map(float.tone_map())),
        comps: d.comps.iter().map(comp).collect(),
        origin: [d.ruler_origin.0.to_bits(), d.ruler_origin.1.to_bits()],
        guides: (d.guides.iter())
            .map(|g| {
                let across = g.orientation == crate::doc_guide::GuideOrientation::Vertical;
                (across.into(), g.position.to_bits())
            })
            .collect(),
        light: [d.global_light.angle, d.global_light.altitude].map(f32::to_bits),
        samplers: (d.color_samplers.iter())
            .map(|s| [s.x, s.y, s.sample_size.into()])
            .collect(),
        paths: (d.paths.entries.iter())
            .map(|e| (e.name.clone(), e.shape.anchor_count()))
            .collect(),
        vector_masks: d.paths.vector_masks.len(),
        background: (d.background.as_ref())
            .and_then(|b| Some((d.layer_index_by_id(b.layer)?, b.role.code()))),
        mode,
        more,
    }
}

fn tone_map(map: crate::float_document::ToneMap) -> (u32, u32) {
    match map {
        crate::float_document::ToneMap::Clip => (0, 0),
        crate::float_document::ToneMap::Reinhard { white } => (1, white.to_bits()),
    }
}

/// What the live reader makes of a file, its positional reads, and the most its job reserved.
pub struct Opened {
    pub made: Result<FileRead, String>,
    pub reads: u64,
    pub reserved: u64,
}

pub fn open(input: Input<'_>, limit: u64, other: u64, control: &DrJobControl) -> Opened {
    let job = JobContext::new(control);
    let run = |reader: Reader<'_>| {
        crate::precision_native::parse_within(reader, limit, other, job, None).map(|d| read(&d))
    };
    let (made, reads) = match input {
        Input::Bytes(bytes) => (run(Reader::new(bytes)), 0),
        Input::Typed { path, limit, cut } => match NativeFile::open(path, limit, other) {
            Err(why) => (Err(why), 0),
            Ok(file) => {
                if let Some(length) = cut {
                    let file = std::fs::OpenOptions::new().write(true).open(path);
                    file.and_then(|file| file.set_len(length))
                        .expect("the file is the test's own");
                }
                (run(Reader::over_file(&file)), file.reads())
            }
        },
        Input::Byte { .. } => unreachable!("a typed file is read by the typed reader"),
    };
    Opened {
        made,
        reads,
        reserved: control.scratch_bytes(),
    }
}

// --------------------------------------------- what only Rust can say of a file --

/// Whether a style holds what a word with no table claims; none of them claims a Blend If.
pub fn style_carries(word: u32, style: &LayerStyle) -> bool {
    match word {
        88 | 89 => crate::style_instances::is_stacked(style),
        90 => crate::style_pattern::holds_pattern(style),
        93 => crate::pattern_angle_native::holds_angle(style),
        94 => crate::gradient_options_native::holds_options(style),
        95 => crate::stroke_pattern_native::holds_stroke_pattern(style),
        96 => crate::contour_native::holds_contour(style),
        97 => crate::noise_native::holds_noise(style),
        98 => crate::texture_native::holds_texture(style),
        99 => crate::glow_gradient_native::holds_glow_gradient(style),
        100 => crate::wide_color_native::holds_wide(style),
        103 => crate::gradient_smoothness_native::holds_smoothness(style),
        104 => crate::gradient_midpoint_native::holds_midpoints(style),
        115 => crate::pattern_samples_native::holds_samples(style),
        _ => false,
    }
}

/// The same of a file's comps.
pub fn comps_carry(word: u32, comps: &[LayerComp]) -> bool {
    match word {
        88 | 89 => crate::style_instances::comps_stacked(comps),
        90 => crate::style_pattern::comps_pattern(comps),
        93 => crate::pattern_angle_native::comps_angle(comps),
        94 => crate::gradient_options_native::comps_options(comps),
        95 => crate::stroke_pattern_native::comps_stroke_pattern(comps),
        96 => crate::contour_native::comps_contour(comps),
        97 => crate::noise_native::comps_noise(comps),
        98 => crate::texture_native::comps_texture(comps),
        99 => crate::glow_gradient_native::comps_glow_gradient(comps),
        100 => crate::wide_color_native::comps_wide(comps),
        101 => crate::blend_if_channels_native::comps_multichannel(comps),
        103 => crate::gradient_smoothness_native::comps_smoothness(comps),
        104 => crate::gradient_midpoint_native::comps_midpoints(comps),
        115 => crate::pattern_samples_native::comps_samples(comps),
        _ => false,
    }
}

/// The same of an artwork description, or for 62, 64, 71 and 111 of an adjustment's.
pub fn text_carries(word: u32, text: &str) -> bool {
    match word {
        62 => crate::levels_native::meta_carries(text),
        64 => crate::curves_native::meta_carries(text),
        71 => crate::look_native::meta_carries(text),
        111 => crate::gradient_map_method_native::describes_method(text),
        102 => crate::large_description_native::is_large(text),
        103 => crate::gradient_smoothness_native::describes_smoothness(text),
        104 => crate::gradient_midpoint_native::describes_midpoints(text),
        105 => crate::fill_align_native::describes_align(text),
        115 => crate::pattern_samples_native::describes_samples(text),
        _ => false,
    }
}

/// A style's pad, and whether it has an enabled effect, and a knockout or a blended interior.
pub fn style_numbers(style: &LayerStyle) -> (u32, [bool; 2]) {
    let keyed = style.knockout != crate::style::Knockout::None || style.blend_interior_as_group;
    (style.pad(), [style.has_enabled_effects(), keyed])
}

/// A CMYK profile's refusal as a document's.
pub fn cmyk_profile(profile: &[u8], depth: u32) -> Result<(), String> {
    let depth = crate::cmyk_document::CmykDepth::from_bits(depth).ok_or("a depth")?;
    crate::cmyk_document::CmykPolicy::new(profile, depth).map(|_| ())
}

/// The profile a Gray document's body has for the Gray `profile`, or that one's refusal.
pub fn gray_twin(profile: &[u8], depth: u32) -> Result<Vec<u8>, String> {
    let depth = GrayDepth::from_bits(depth).ok_or("a depth")?;
    let policy = GrayPolicy::new(profile, depth)?;
    Ok(crate::icc_builtin::twin_blob(policy.bytes())?.to_vec())
}

/// A Gray profile to make files of, and the one a Lab document's body has.
pub fn gray_profile() -> Vec<u8> {
    crate::icc_builtin::gray_blob(crate::gray_working::GrayWorkingSpace::DotGain20).to_vec()
}
/// The profile of a CMYK document's view, which its body has.
pub fn cmyk_view() -> Vec<u8> {
    crate::icc::IccProfile::display_p3().bytes().to_vec()
}
pub fn lab_twin() -> Vec<u8> {
    crate::icc_builtin::lab_twin_blob().to_vec()
}

/// A retained source's map as a document that is built with it has it, moved by nothing (`retained_source`'s `effective_source`).
pub fn settled(map: crate::source_transform::SourceTransform) -> Option<Vec<u64>> {
    let map = crate::source_transform::translated(map, 0.0, 0.0).ok()?;
    Some(signless(map))
}

/// A map's bits, a zero's sign left out, which each building may turn.
fn signless(map: crate::source_transform::SourceTransform) -> Vec<u64> {
    map.numbers().iter().map(|v| (v + 0.0).to_bits()).collect()
}

/// Whether the JSON of a PATH table has a clipping path, and a subpath's operation.
pub fn paths_carry(text: &[u8], layers: usize) -> [bool; 2] {
    let Ok((list, masks, _)) = crate::path_native::from_json(text, layers) else {
        return [false; 2];
    };
    let masks: Vec<_> = masks.into_iter().map(|(mask, _)| mask).collect();
    [
        crate::clipping_path_native::carries(&list),
        crate::subpath_ops_native::carries(&list, &masks),
    ]
}

/// A channel with no settings of its own.
pub fn plain_channel() -> ChannelRead {
    let plain = crate::precision_channel_metadata::ChannelMetadata::default();
    ChannelRead {
        color: plain.overlay_color,
        opacity: plain.overlay_opacity.to_bits(),
        selected: plain.color_indicates_selected,
        ..ChannelRead::default()
    }
}

// ----------------------------------------------------------- by themselves --

/// The claims of a CMYK document's words, and the three that are asked with them: 0 a Blend If on a plate, 1 a stacked style, 2 a channel
/// or a vector mask, 3 a WARP table.
pub fn claim(which: u32, words: &[u32], carries: bool) -> Result<(), String> {
    refusable(|refusal| super::typed_claim(which, words, carries, refusal)).map(|_| ())
}

/// A style's plane, as every gate counts it.
pub fn plane_pixels(size: (u32, u32), pad: u32) -> Result<u64, String> {
    crate::precision_style_render::plane_pixels(size, pad)
}

fn plan_of(decoded: u64) -> [TypedPlan; 1] {
    [TypedPlan {
        decoded,
        ..TypedPlan::default()
    }]
}

/// The decoded bytes after a WARP table's originals.
pub fn warp_capacity(decoded: u64, originals: u64) -> (Result<(), String>, u64) {
    let mut plan = plan_of(decoded);
    let made = refusable(|refusal| super::typed_warp_capacity(originals, &mut plan, refusal));
    (made.map(|_| ()), plan[0].decoded)
}

/// The masks' pixels and the decoded bytes after the raster parts of a PATH table.
pub fn mask_parts(decoded: u64, masks: u64, parts: &[[u32; 2]]) -> (Result<(), String>, [u64; 2]) {
    let mut plan = plan_of(decoded);
    plan[0].mask_pixels = masks;
    let made = refusable(|refusal| super::typed_mask_parts(parts, &mut plan, refusal));
    (made.map(|_| ()), [plan[0].mask_pixels, plan[0].decoded])
}

/// Whether a source bound to a record of this kind, place and size goes with its master and its map.
pub fn source_fits(
    kind: u32,
    (offset, size): ((i32, i32), (u32, u32)),
    master: (u32, u32),
    map: &[f64],
) -> Result<(), String> {
    let mut node = TypedPending::default();
    (node.record.kind, node.record.offset, node.record.size) = (kind, offset.into(), size.into());
    let (masters, mut plan) = ([Master::new(master, 16)], plan_of(0));
    refusable(|refusal| {
        super::typed_sources(
            &[node],
            &[[0, 0]],
            map,
            &[map.len()],
            &masters,
            &[0, 0],
            &mut plan,
            refusal,
        )
    })
    .map(|_| ())
}
