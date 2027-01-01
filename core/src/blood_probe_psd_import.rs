//! A PSD's import, for `core/tests/blood_psd_import*.rs`: each rule, plan, plane and sentence through the core's own adapter under plain types.

pub use super::probe_psd_records::PlainNote;
use crate::blend::BlendMode;
use crate::blood;
use crate::blood_host::{refusable, Lists};
use crate::psd_container::Container;
use crate::psd_feature_markers::FeatureMarkers;
use crate::psd_import_report::{self as report, RecordFacts, Walk};
use crate::psd_import_rules::{self as rules, Asked, Fate, ImportKind, OpenRefusal, Storage};
use crate::psd_layer_pixels::{Extent, LayerPixels};
use crate::psd_raster_masks::MaskBudget;
use crate::psd_record_notes::{Note, ReportLines};
use crate::style::LayerStyle;

const KINDS: [ImportKind; 6] = [
    ImportKind::Byte,
    ImportKind::Deep,
    ImportKind::Float,
    ImportKind::Cmyk,
    ImportKind::Gray,
    ImportKind::Lab,
];

// --------------------------------------------------------------- the rules --

/// The place of the file's kind.
pub fn kind(file: &[u8]) -> Result<usize, String> {
    Ok(ImportKind::of(&Container::read(file)?) as usize)
}

/// Whether a record of such facts is omitted, a canvas raster, and dropped by an open of `kind`.
pub fn fate(facts: u32, kind: usize) -> [bool; 3] {
    let fate = Fate::of(facts, KINDS[kind]);
    [fate.omitted(), fate.canvas_raster(), fate.dropped()]
}

pub fn map_psd_blend(number: i32) -> BlendMode {
    crate::psd::map_psd_blend(number)
}

pub fn typed_blend(mode: BlendMode, group: bool) -> Option<BlendMode> {
    crate::psd_import16::typed_blend(mode, group)
}

pub fn gray_refusal(mode: BlendMode, float: bool) -> Option<String> {
    crate::gray_document::blend_refusal(mode, float)
}

pub fn lab_refusal(mode: BlendMode) -> Option<String> {
    crate::lab_document::blend_refusal(mode)
}

/// A mode as the Layers menu names it.
pub fn mode_name(mode: BlendMode) -> &'static str {
    crate::cmyk_document::mode_name(mode)
}

pub fn copied(style: &LayerStyle, lab: bool) -> LayerStyle {
    rules::copied(style, lab)
}

/// A folder: its id, the one it is in or 0, its locks and where its contents begin.
pub type PlainFolder = (u32, u32, u32, usize);

fn folders(of: &[PlainFolder]) -> Vec<crate::psd::Folder> {
    let folder = |&(id, parent, locks, start): &PlainFolder| {
        crate::psd::Folder::new(id, parent, locks, start)
    };
    of.iter().map(folder).collect()
}

/// The stack's entries: a layer's place or a folder's id, its depth and the locks of the folders dissolved around it.
pub fn steps(parents: &[u32], of: &[PlainFolder]) -> Vec<(Result<usize, u32>, u16, u32)> {
    let step = |(node, depth, locks)| match node {
        crate::psd::Node::Layer(index) => (Ok(index), depth, locks),
        crate::psd::Node::Group(id) => (Err(id), depth, locks),
    };
    let steps = crate::psd::steps_of(parents, &folders(of)).into_iter();
    steps.map(step).collect()
}

// --------------------------------------------------------------- the plans --

/// A record as a plan counts it: its rectangle, whether a PSB's, omitted or the canvas, and its channels' largest bytes.
pub type Counted = ([i32; 4], [bool; 3], usize);

/// A canvas; a file's bytes, its metadata's, its folders, its bytes a sample, its spot planes' and its fills'; and whether it has a fill.
pub type Plan = ((u32, u32), [u64; 6], bool);

/// The plan of a layered open of an RGBA16, an RGBA32 or a CMYKA16 document.
pub fn layered_plan(
    (canvas, sizes, fills): Plan,
    layers: &[Counted],
    masks: MaskBudget,
    storage: usize,
) -> Result<(u64, u64), String> {
    let extent = |(bounds, [large, omitted, canvas], encoded): &Counted| {
        // Never read: the longest channel is counted alone.
        let bytes = vec![0; *encoded];
        let channels = vec![crate::psd_layer_pixels::Channel {
            kind: 0,
            bytes: &bytes,
        }];
        let layer = LayerPixels {
            bounds: *bounds,
            channels,
            large: *large,
        };
        Extent::of(&layer, *omitted, *canvas)
    };
    let extents: Vec<Extent> = layers.iter().map(extent).collect();
    let [source_bytes, metadata_bytes, groups, sample_bytes, spot_bytes, fill_bytes] = sizes;
    let of = Asked {
        width: canvas.0,
        height: canvas.1,
        source_bytes,
        metadata_bytes,
        groups,
        sample_bytes,
        spot_bytes,
        fill_bytes,
        fills: u32::from(fills),
        unused: 0,
    };
    let storage = [Storage::Rgba16, Storage::Rgba32, Storage::Cmyka16][storage];
    rules::plan_of(of, &extents, masks, storage)
}

pub fn composite_plan(canvas: (u32, u32), source_bytes: usize, float: bool) -> (u64, u64) {
    rules::composite_plan(canvas.0, canvas.1, source_bytes, float)
}

// -------------------------------------------------------------- the planes --

pub fn decode32(raw: &LayerPixels<'_>, gray: bool) -> Result<Vec<[f32; 4]>, String> {
    if gray {
        crate::psd_import_gray32::decode_gray32(raw)
    } else {
        crate::psd_import_float::decode32(raw)
    }
}

pub fn decode_lab(raw: &LayerPixels<'_>, sample_bytes: usize) -> Result<Vec<[u16; 4]>, String> {
    crate::psd_import_lab::decode_lab(raw, sample_bytes)
}

pub fn composite32(file: &[u8]) -> Result<Vec<[f32; 4]>, String> {
    crate::psd_import_float::composite32(&Container::read(file)?)
}

pub fn lab_admission(file: &[u8]) -> Result<(), String> {
    crate::psd_import_lab::lab_admission(&Container::read(file)?)
}

pub fn lab_composite(file: &[u8]) -> Result<Vec<[u16; 4]>, String> {
    crate::psd_import_lab::lab_composite(&Container::read(file)?)
}

pub fn merged_alpha_translucent(file: &[u8]) -> Result<bool, String> {
    crate::psd_import_cmyk::merged_alpha_translucent(&Container::read(file)?)
}

pub fn below_full8(pixels: &[[u8; 4]]) -> bool {
    let mut below = false;
    blood::import_below_full8(pixels, &mut below);
    below
}

pub fn below_full16(pixels: &[[u16; 4]]) -> bool {
    let mut below = false;
    blood::import_below_full16(pixels, &mut below);
    below
}

pub fn below_full32(pixels: &[[f32; 4]]) -> bool {
    let mut below = false;
    blood::import_below_full32(pixels, &mut below);
    below
}

pub fn widened(pixels: &[[u8; 4]]) -> Vec<[u16; 4]> {
    let mut out = vec![[7; 4]; pixels.len()];
    blood::import_widened(pixels, &mut out);
    out
}

// ----------------------------------------------------------- the sentences --

/// The import precision, the layered note, the composite's, and the general limits.
pub fn words(kind: usize, duotone: bool) -> Vec<String> {
    let words = rules::import_words(KINDS[kind], duotone);
    let mut out = vec![words.precision, words.layered_note, words.composite_note];
    out.extend(words.limitations);
    out
}

pub fn duotone_worded(text: &str) -> String {
    rules::duotone_worded(text.into())
}

/// Every refusal of an open, in their places' order.
pub fn refusals(path: &str, detail: &str) -> Vec<String> {
    [
        OpenRefusal::Reason,
        OpenRefusal::Inspect,
        OpenRefusal::Composite,
        OpenRefusal::NoPixels,
        OpenRefusal::Structure,
        OpenRefusal::Mode,
        OpenRefusal::Deep,
        OpenRefusal::Float,
        OpenRefusal::Gray,
        OpenRefusal::NotDeep,
        OpenRefusal::NotFloat,
        OpenRefusal::NotGray,
        OpenRefusal::Working,
    ]
    .map(|refusal| refusal.of(path, detail))
    .into()
}

pub fn unsupported(path: &str, color: u32, depth: u32) -> Result<(), String> {
    refusable(|refusal| blood::import_unsupported(path.as_bytes(), color, depth, refusal)).map(drop)
}

pub fn float_fill(label: &str, kind: &str) -> String {
    Lists::text(|context| blood::import_float_fill(label.as_bytes(), kind.as_bytes(), context))
}

pub fn unused_profile(name: &str) -> String {
    Lists::text(|context| blood::import_unused_profile(name.as_bytes(), context))
}

pub fn duotone_inks(name: &str) -> String {
    Lists::text(|context| blood::import_duotone_inks(name.as_bytes(), context))
}

// -------------------------------------------------------------- the report --

/// Lines with their records' numbers: the losses and the observations.
pub type Lines = [Vec<(u64, String)>; 2];

/// What a record's blocks disclose: its header's flags, whether it is a raster, and its blocks.
#[derive(Clone, Debug, Default)]
pub struct Marks {
    pub flags: u8,
    pub raster: bool,
    pub blocks: Vec<([u8; 4], Vec<u8>)>,
}

impl Marks {
    fn live(&self) -> FeatureMarkers {
        let mut out = FeatureMarkers::default();
        for (key, body) in &self.blocks {
            out.block(key, body);
        }
        out.flags(self.flags, self.raster);
        out
    }
}

/// A layer record or a folder as the report's walk has it.
#[derive(Clone, Debug)]
pub struct PlainRecord {
    pub bounds: [i32; 4],
    pub marks: Marks,
    /// Its carried adjustment's kind, and why the document cannot hold it.
    pub carried: Option<(&'static str, Option<String>)>,
    /// Its declined body's key and kind, and why.
    pub declined: Option<([u8; 4], &'static str, String)>,
    pub fill: Option<PlainNote>,
    /// Its style as the document keeps it, or why it does not.
    pub style: Result<PlainNote, String>,
    pub mask: PlainNote,
    /// A layer's PSD key by its number, a folder's as its mode's value.
    pub blend: i32,
    pub scene: bool,
}

fn told(walk: &mut Walk, group: bool, of: &PlainRecord) -> RecordFacts {
    let features = of.marks.live();
    let [top, left, bottom, right] = of.bounds;
    let set = |on: bool, fact: u32| if on { fact } else { 0 };
    let facts = if group {
        set(of.scene, report::SCENE)
    } else {
        set(top == bottom && left == right, rules::EMPTY)
            | set(features.adjustment_key().is_some(), rules::KEY)
            | set(of.carried.is_some(), rules::CARRIED)
            | set(of.fill.is_some(), rules::FILL)
    };
    let mut out = Walk::record(facts, of.blend, features);
    out.bounds = of.bounds;
    if let Some((kind, refusal)) = &of.carried {
        out.facts |= set(refusal.is_some(), rules::REFUSED);
        out.adjustment = walk.texts(&[kind, refusal.as_deref().unwrap_or("")]);
    } else if let Some((key, kind, reason)) = &of.declined {
        out.facts |= report::DECLINED
            | set(crate::psd_fill_layer::is_key(*key), report::FILL_KEY)
            | set(*key == crate::psd_fill_layer::KEY, report::PATTERN_KEY);
        out.adjustment = walk.texts(&[kind, reason]);
    }
    let note = |walk: &mut Walk, note: &PlainNote| {
        let mut at = None;
        super::probe_psd_records::noted(note, &mut |note: Note<'_>| {
            at = Some(walk.note(group, &note));
        });
        at
    };
    if let Some(at) = of.fill.as_ref().and_then(|fill| note(walk, fill)) {
        out.fill = at;
    }
    match &of.style {
        Ok(style) => {
            if let Some(at) = note(walk, style) {
                out.style = at;
            }
        }
        Err(reason) => {
            out.style = walk.texts(&[reason]);
            out.facts |= report::STYLE_REFUSED;
        }
    }
    if let Some(at) = note(walk, &of.mask) {
        out.mask = at;
    }
    out
}

/// What the report says of a file's records, and then of its dividers and its deep folders.
pub fn record_lines(
    file: &[u8],
    layers: &[PlainRecord],
    groups: &[PlainRecord],
    relabelled: Option<(&str, &str)>,
    dividers: &Marks,
    deep: &[PlainFolder],
) -> Result<Lines, String> {
    let (mut walk, mut lines) = (Walk::default(), ReportLines::default());
    for layer in layers {
        let of = told(&mut walk, false, layer);
        walk.layers.push(of);
    }
    for group in groups {
        let of = told(&mut walk, true, group);
        walk.groups.push(of);
    }
    walk.say(&Container::read(file)?, relabelled, &mut lines);
    let dividers = [dividers.live()];
    lines.hear(|losses, observations| {
        blood::import_last_lines(&dividers, &folders(deep), losses, observations)
    });
    Ok(lines.numbered())
}

/// What it says of the file itself: whether its composite is translucent, a Duotone's, untagged, its profile named, and plain.
pub fn file_lines(
    file: &[u8],
    flags: [bool; 5],
    texts: [&str; 2],
) -> Result<(Vec<String>, Vec<String>), String> {
    let bits = [
        report::TRANSLUCENT,
        report::DUOTONE,
        report::UNTAGGED,
        report::NAMED,
        report::PLAIN,
    ];
    let flags = flags.iter().zip(bits);
    let flags = flags.fold(0, |all, (&on, bit)| if on { all | bit } else { all });
    Ok(report::file_lines(&Container::read(file)?, flags, texts))
}
