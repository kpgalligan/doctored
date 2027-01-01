//! A PSD's records, for `core/tests/blood_psd_{groups,comps,paths,spots,notes}.rs`: the walk of them, the layer comps, the paths and vector
//! masks, the spot channels and the report's sentences, each through the core's own adapter under plain types.

use super::probe_psd_styles::FxColours;
use crate::blend::BlendMode;
use crate::doc_comps::LayerComp;
use crate::doc_path::PathEntry;
use crate::path_geometry::PathShape;
use crate::psd_background::BottomExport;
use crate::psd_comps::{self, BuiltLayer, CompSource, Owner};
use crate::psd_container::Container;
use crate::psd_export_encode::Record as Written;
use crate::psd_feature_markers::FeatureMarkers;
use crate::psd_fill_layer::{CarriedFill, FillKind, Form};
use crate::psd_group_records::GroupRecords;
use crate::psd_layer_effects::{self as effects, StyleBody};
use crate::psd_layer_pixels::Channel;
use crate::psd_layer_records::Psd;
use crate::psd_patterns::PatternTable;
use crate::psd_raster_masks::{MaskRecord, VectorMaskRole};
use crate::psd_record_notes::{self as notes, Note, Record, ReportLines};
use crate::style::{GlobalLight, Knockout, LayerStyle};

// ---------------------------------------------------------------- the walk --

/// Of a file's records: the canvas, the file's path anchors, the sample bytes, whether it is a PSB, and the colour mode.
#[derive(Clone, Copy, Debug)]
pub struct Kind {
    pub canvas: (u32, u32),
    pub path_anchors: usize,
    pub sample_bytes: u64,
    pub large: bool,
    pub color: u16,
}

/// A layer's or a folder's state.
#[derive(Debug, PartialEq)]
pub struct State<'a> {
    /// In `f32` bits.
    pub opacity: u32,
    pub blend: BlendMode,
    /// Visible, open, clipped and a scene.
    pub flags: [bool; 4],
    pub parent: Option<u32>,
    /// As its `Debug` has it, the file's bytes of it told by their place.
    pub mask: String,
    /// Its losses and its observations.
    pub features: (Vec<String>, Vec<String>),
    pub locks: u32,
    pub adjustment: Option<[u8; 4]>,
    pub label: u8,
    pub reference: (i32, i32),
    /// The `shmd`, the carried `vmsk` and the baked one.
    pub bodies: [Option<&'a [u8]>; 3],
}

/// A layer's rectangle and channels beside its state.
pub type Layer<'a> = (State<'a>, [i32; 4], Vec<(i16, &'a [u8])>);

/// What the walk answers, none of what it has no key for decoded.
#[derive(Debug, PartialEq)]
pub struct Walk<'a> {
    pub groups: Vec<State<'a>>,
    pub layers: Vec<Layer<'a>>,
    pub dividers: (Vec<String>, Vec<String>),
    pub background: Option<bool>,
    pub view: Vec<u8>,
}

/// The records of `info` as a file without a profile or patterns has them.
fn records<'a>(info: &'a [u8], kind: Kind) -> Result<GroupRecords<'a>, String> {
    GroupRecords::read(
        info,
        kind.sample_bytes,
        crate::psd_paths::MaskRoom {
            canvas: kind.canvas,
            path_anchors: kind.path_anchors,
        },
        kind.large,
        kind.color,
        None,
        None,
        None,
        &PatternTable::default(),
        None,
        None,
    )
}

pub fn walk<'a>(info: &'a [u8], kind: Kind) -> Result<Walk<'a>, String> {
    let read = records(info, kind)?;
    let state = |features: FeatureMarkers| {
        (
            features.predicates(),
            features.locks(),
            features.adjustment_key(),
        )
    };
    let group = |g: &crate::psd_group_records::Group<'a>| {
        let (said, locks, adjustment) = state(g.features);
        State {
            opacity: g.opacity.to_bits(),
            blend: g.blend,
            flags: [g.visible, g.open, g.clipped, g.scene],
            parent: g.parent(),
            mask: format!("{:?}", g.mask),
            features: said,
            locks,
            adjustment,
            label: g.label,
            reference: g.reference,
            bodies: [g.shmd, g.vmsk, g.bake],
        }
    };
    let layer = |i: usize| {
        let (said, locks, adjustment) = state(read.layer_features[i]);
        let pixels = &read.layers[i];
        let state = State {
            opacity: 0,
            blend: BlendMode::Normal,
            flags: [false; 4],
            parent: read.layer_parent(i),
            mask: format!("{:?}", read.masks[i]),
            features: said,
            locks,
            adjustment,
            label: read.layer_labels[i],
            reference: read.layer_references[i],
            bodies: [read.layer_shmd[i], read.layer_vmsk[i], read.layer_bake[i]],
        };
        let channels = pixels.channels.iter().map(|c| (c.kind, c.bytes));
        (state, pixels.bounds, channels.collect())
    };
    Ok(Walk {
        groups: read.groups.iter().map(group).collect(),
        layers: (0..read.layers.len()).map(layer).collect(),
        dividers: read.divider_features.predicates(),
        background: read.bottom.as_ref().map(|b| b.background),
        view: read.metadata_psd(),
    })
}

// --------------------------------------------------------------- the comps --

/// The report's sentences about a file's comps, and the comps its import installs on layers built of every record (layer `k`, top-down,
/// then the folders), each named `L` and its number, with the id after that and no style.
pub fn comps(bytes: &[u8]) -> Result<(Vec<String>, Vec<LayerComp>), String> {
    let container = Container::read(bytes)?;
    let kind = Kind {
        canvas: (container.width, container.height),
        path_anchors: 0,
        sample_bytes: container.sample_bytes(),
        large: container.kind.large(),
        color: container.color,
    };
    let read = records(container.layer_info()?, kind)?;
    let mut sources: Vec<CompSource> = (0..read.layers.len()).map(CompSource::Layer).collect();
    sources.extend((1..=read.groups.len() as u32).map(CompSource::Group));
    let losses = psd_comps::report_losses(&container, &read);
    let layer = |k: usize| {
        Some(BuiltLayer {
            id: k as u64 + 1,
            name: format!("L{k}"),
            style: None,
        })
    };
    let comps = psd_comps::imported(&container, &read, &sources, layer);
    Ok((losses, comps))
}

/// A record's layer as the writer reads it.
#[derive(Clone, Debug)]
pub struct Layered {
    pub id: u64,
    pub visible: bool,
    pub offset: (i32, i32),
    pub pixel: bool,
    pub opacity: f32,
    pub blend: BlendMode,
    pub style: Option<String>,
    pub baked: bool,
    pub stamped: bool,
}

pub type Blocks = Vec<([u8; 4], Vec<u8>)>;

/// The blocks each record gets for `comps`, a closing divider's layer `None`, and resource 1065's body.
pub fn stamped(
    owners: &[Option<Layered>],
    comps: &[LayerComp],
    light: GlobalLight,
    colours: FxColours<'_>,
) -> (Vec<Blocks>, Option<Vec<u8>>) {
    let owner = |o: &Option<Layered>| {
        o.as_ref().map(|o| Owner {
            id: o.id,
            visible: o.visible,
            offset: o.offset,
            pixel: o.pixel,
            opacity: o.opacity,
            blend: o.blend,
            style: o.style.clone(),
            baked: o.baked,
            stamped: o.stamped,
        })
    };
    let made: Vec<Option<Owner>> = owners.iter().map(owner).collect();
    let mut records: Vec<Written> = owners.iter().map(|_| blank(Vec::new())).collect();
    psd_comps::stamp_records(&mut records, &made, comps, &|style| {
        psd_comps::effect_style_items(style, light, colours.live())
    });
    let body = psd_comps::resource(comps).pop().map(|block| block.body);
    (records.into_iter().map(|r| r.blocks).collect(), body)
}

fn blank(blocks: Blocks) -> Written {
    Written {
        bounds: [0; 4],
        channels: Vec::new(),
        blend: *b"norm",
        opacity: 255,
        clipping: 0,
        flags: 0,
        mask: None,
        name: String::new(),
        divider: None,
        adjustment: None,
        blocks,
        ranges: Vec::new(),
    }
}

// --------------------------------------------------- the paths and the masks --

pub fn run_paths(run: &[u8], canvas: (u32, u32)) -> (Vec<PathEntry>, Vec<String>) {
    crate::psd_paths::run_paths(run, canvas)
}

pub fn path_export_losses(entries: &[PathEntry], canvas: (u32, u32)) -> Vec<String> {
    crate::psd_paths::export_losses(entries, canvas)
}

/// The path resources a writer writes: each one's id, name and body.
pub fn path_resources(entries: &[PathEntry], canvas: (u32, u32)) -> Vec<(u16, String, Vec<u8>)> {
    let blocks = crate::psd_paths::resources(entries, canvas);
    let plain = |b: crate::psd_export_encode::ResourceBlock| (b.id, b.name, b.body);
    blocks.into_iter().map(plain).collect()
}

/// A `vmsk` body's shape and whether it is enabled and linked, when it is a mask the import carries.
pub fn vmsk_shape(body: &[u8], canvas: (u32, u32)) -> Option<(PathShape, bool, bool)> {
    crate::psd_paths::vmsk_shape(body, canvas)
}

pub fn vmsk_body(
    shape: &PathShape,
    [enabled, linked]: [bool; 2],
    canvas: (u32, u32),
) -> Option<Vec<u8>> {
    crate::psd_paths::vmsk_body(shape, enabled, linked, canvas)
}

/// The shape a bake draws, whether it starts from all pixels and whether it is inverted last.
pub fn bake(body: &[u8], canvas: (u32, u32)) -> Option<(PathShape, bool, bool)> {
    crate::psd_vector_mask_bake::Bake::read(body, canvas).map(|b| (b.shape, b.full, b.invert))
}

/// A shape's coverage of a whole canvas, as a bake draws it.
pub fn shape_coverage(shape: &PathShape, canvas: (u32, u32)) -> Result<Vec<u16>, String> {
    let job = crate::job_control::JobContext::NONE;
    shape.coverage((0, 0), canvas.0, canvas.1, true, job)
}

pub fn coverage_bytes(coverage: &[u16]) -> Vec<u8> {
    let mut out = vec![0; coverage.len()];
    crate::blood::coverage_bytes(coverage, &mut out);
    out
}

// ------------------------------------------------------- the spot channels --

/// Each kept channel's index, name, Lab and solidity, how many saved channels are not kept, and the losses.
pub type Spots = (Vec<(usize, String, [f64; 3], u8)>, usize, Vec<String>);

/// A file's spot channels, their observation, and each kept one's plane.
#[allow(clippy::type_complexity)]
pub fn spots(
    bytes: &[u8],
) -> Result<(Spots, Option<String>, Vec<Result<Vec<u8>, String>>), String> {
    let container = Container::read(bytes)?;
    let read = container.spot_records();
    let sample_bytes = container.sample_bytes() as usize;
    let plane = |saved: usize| container.spot_plane(saved, sample_bytes);
    let planes = read.kept.iter().map(|(saved, _, _)| plane(*saved));
    let planes = planes.chain([plane(60)]).collect();
    let observation = read.observation();
    let kept = read.kept.into_iter();
    let kept = kept.map(|(index, name, ink)| (index, name, ink.lab(), ink.solidity()));
    Ok((
        (kept.collect(), read.alpha, read.losses),
        observation,
        planes,
    ))
}

/// The spot channels of an 8BIM run alone, as a flat TIFF's are found.
pub fn spot_candidates(run: &[u8], count: usize, merged: bool, canvas: (u32, u32)) -> Spots {
    let mut out = Vec::new();
    let kept = crate::psd_spot::heard(&mut out, |context, losses| {
        let (width, height) = canvas;
        crate::blood::spot_candidates(run, count, merged, &[width, height], context, losses)
    });
    let kept = kept
        .into_iter()
        .map(|(index, name, ink)| (index, name, ink.lab(), ink.solidity()));
    (kept.collect(), count, out)
}

pub fn native_name(name: &str) -> &str {
    crate::psd_spot::native_name(name)
}

/// The losses of `n` channels past the limits, and of planes not readable for `reason`.
pub fn spot_losses(n: usize, reason: &str) -> [String; 2] {
    [
        crate::psd_spot::channel_limit_loss(n),
        crate::psd_spot::planes_unreadable_loss(reason),
    ]
}

// --------------------------------------------------------------- the notes --

/// `psd_record_notes::Note` of plain parts.
#[derive(Clone, Debug)]
pub enum PlainNote {
    /// A carried style, its effects by their types, and whether its fill, ranges, knockout and interior flag are carried.
    Style(LayerStyle, Vec<&'static str>, [bool; 4]),
    StyleDeclined(String),
    StyleRefused(String, String),
    Adjustment(&'static str),
    AdjustmentRefused(String, String, String),
    AdjustmentDeclined(String, String),
    UnknownRecord,
    /// A carried fill: its kind (pattern, gradient, solid or ink), its form, whether a colour is wide, and a gradient's losses.
    Fill(usize, usize, bool, Vec<String>),
    FillDeclined([u8; 4], String),
    FillRefused(String, String),
    MaskAbsent,
    MaskFromPath,
    MaskDropped(&'static str),
    /// Whether it is rendered, and its position relative.
    Mask(bool, bool),
}

/// A record: a folder's id, or a layer's place.
#[derive(Clone, Copy, Debug)]
pub enum Named {
    Layer(usize),
    Group(u32),
}

impl Named {
    fn live(self) -> Record {
        match self {
            Named::Layer(i) => Record::Layer(i),
            Named::Group(id) => Record::Group(id),
        }
    }
}

const FORMS: [Form; 3] = [Form::PixelLess, Form::Irrelevant, Form::Unflagged];

fn worded(record: Record, note: &PlainNote, lines: &mut ReportLines) {
    noted(note, &mut |note| notes::word(record, &[note], lines));
}

/// Hands `word` the note of such parts.
pub(crate) fn noted(note: &PlainNote, word: &mut dyn FnMut(Note<'_>)) {
    match note {
        PlainNote::Style(style, effects, [fill, ranges, knockout, interior]) => {
            word(Note::Style(&StyleBody::Carried(effects::Carried {
                style: style.clone(),
                effects: effects.clone(),
                fill: *fill,
                ranges: *ranges,
                knockout: *knockout,
                interior: *interior,
            })))
        }
        PlainNote::StyleDeclined(reason) => word(Note::Style(&StyleBody::Declined {
            reason: reason.clone(),
        })),
        PlainNote::StyleRefused(document, reason) => word(Note::StyleRefused { document, reason }),
        PlainNote::Adjustment(kind) => word(Note::Adjustment(&crate::psd_adjustment::Carried {
            key: *b"levl",
            kind,
            meta: String::new(),
        })),
        PlainNote::AdjustmentRefused(kind, document, reason) => word(Note::AdjustmentRefused {
            kind,
            document,
            reason,
        }),
        PlainNote::AdjustmentDeclined(kind, reason) => {
            word(Note::AdjustmentDeclined { kind, reason })
        }
        PlainNote::UnknownRecord => word(Note::UnknownRecord),
        PlainNote::Fill(kind, form, wide, losses) => {
            let linear = wide.then_some([0.5; 3]);
            let kind = match kind {
                0 => FillKind::Pattern {
                    fill: serde_json::Map::new(),
                    linked: true,
                },
                1 => FillKind::Gradient(crate::psd_gradient_fill::GradientCarry {
                    fill: crate::style::GradientFill::default(),
                    linear: linear.map(|l| vec![l]),
                    inks: None,
                    losses: losses.clone(),
                }),
                2 => FillKind::Solid {
                    color: [0.0; 3],
                    linear,
                },
                _ => FillKind::SolidInk { ink: [0.0; 4] },
            };
            let form = FORMS[*form];
            word(Note::Fill(&CarriedFill { kind, form }))
        }
        PlainNote::FillDeclined(key, reason) => word(Note::FillDeclined { key: *key, reason }),
        PlainNote::FillRefused(kind, document) => word(Note::FillRefused { kind, document }),
        PlainNote::MaskAbsent => word(Note::Mask(MaskRecord::Absent)),
        PlainNote::MaskFromPath => word(Note::Mask(MaskRecord::FromPath)),
        PlainNote::MaskDropped(reason) => word(Note::Mask(MaskRecord::Dropped(reason))),
        PlainNote::Mask(rendered, relative) => {
            let mut body = [0; 20];
            (body[11], body[15]) = (4, 4);
            body[17] = u8::from(*relative) | u8::from(*rendered) << 3;
            let channels = [Channel {
                kind: -2,
                bytes: &[0, 0],
            }];
            let role = if *rendered {
                VectorMaskRole::Rendered
            } else {
                VectorMaskRole::None
            };
            // Classifying refuses nothing.
            if let Ok(mask) = MaskRecord::classify(&body, &channels, false, false, role) {
                word(Note::Mask(mask));
            }
        }
    }
}

/// The report's two lists for notes of the records of a metadata view, and lines of the file's own.
pub fn report(
    view: &[u8],
    lines: &[(Option<Named>, Vec<PlainNote>, String)],
) -> Result<(Vec<String>, Vec<String>), String> {
    let psd = Psd::from_bytes(view)?;
    let mut out = ReportLines::default();
    for (record, notes, sentence) in lines {
        match record {
            None if notes.is_empty() => out.file_loss(sentence.clone()),
            None => out.file_observation(sentence.clone()),
            Some(record) => {
                for note in notes {
                    worded(record.live(), note, &mut out);
                }
            }
        }
    }
    Ok(out.finish(&psd))
}

pub fn label(view: &[u8], record: Named) -> Result<String, String> {
    Ok(notes::label(&Psd::from_bytes(view)?, record.live()))
}

pub fn knockout_clause(knockout: Knockout, interior: bool) -> Option<String> {
    effects::knockout_clause(knockout, interior)
}

// ----------------------------------------------------------- the Background --

/// What the writer does with entry 0: 0 an ordinary record, 1 the Background's, 2 one it cannot write. `role` is 0 for no mark, 1 for a
/// Background's and 2 for an ordinary entry's.
pub fn background_decide(qualifies: bool, role: usize, reached: bool, writable: bool) -> usize {
    use crate::doc_background::BackgroundRole;
    let role = [
        None,
        Some(BackgroundRole::Background),
        Some(BackgroundRole::Ordinary),
    ][role];
    match crate::psd_background::decide(qualifies, role, reached, writable) {
        BottomExport::Ordinary => 0,
        BottomExport::Background => 1,
        BottomExport::Unwritable => 2,
    }
}

/// A record's channels' ids, flags and blocks as the Background's.
pub fn background_shape(channels: &[i16], blocks: Blocks, locks: u32) -> (Vec<i16>, u8, Blocks) {
    let mut record = blank(blocks);
    record.channels = channels.iter().map(|&id| (id, Vec::new())).collect();
    crate::psd_background::shape_record(&mut record, locks);
    let ids = record.channels.iter().map(|(id, _)| *id).collect();
    (ids, record.flags, record.blocks)
}
