//! What every layered open of a PSD, PSB or layered TIFF and its report ask alike: which document the file opens as, what becomes of a
//! record there, the blend mode and the Blend If it keeps, what the open is admitted at, and the sentences it refuses with. Each mode's
//! rules are its importer's module doc (`psd_import`, `psd_import16`, `psd_import_{float,gray,lab,cmyk}`); they are decided in
//! `blood/psd_import_{rules,plans,words}.blood`.

use crate::blood;
use crate::blood_host::{refusable, Lists};
use crate::psd_adjustment::Carried;
use crate::psd_container::Container;
use crate::psd_group_records::GroupRecords;
use crate::psd_raster_masks::MaskBudget;
use crate::style::{BlendIf, BlendIfChannel, BlendIfRange, LayerStyle};

/// Which document a file opens as, by its code in `psd_import_rules.Kind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ImportKind {
    /// An 8-bit RGB one, and whatever no open takes.
    Byte = 0,
    /// A 16-bit RGB one.
    Deep = 1,
    /// A 32-bit RGB one.
    Float = 2,
    Cmyk = 3,
    /// A Grayscale one at 8, 16 or 32 bits; a Duotone file is read as the Gray file it stores.
    Gray = 4,
    Lab = 5,
}

impl ImportKind {
    pub(crate) fn of(container: &Container<'_>) -> Self {
        let mut kind = 0;
        blood::import_kind(&container.head(), &mut kind);
        match kind {
            1 => Self::Deep,
            2 => Self::Float,
            3 => Self::Cmyk,
            4 => Self::Gray,
            5 => Self::Lab,
            _ => Self::Byte,
        }
    }
}

// --------------------------------------------------------------- a record --

/// What the walk found a record to be (`psd_import_rules`' bits).
pub(crate) const EMPTY: u32 = 1;
pub(crate) const KEY: u32 = 2;
pub(crate) const CARRIED: u32 = 4;
pub(crate) const FILL: u32 = 8;
pub(crate) const REFUSED: u32 = 16;

/// What becomes of a record of so many `facts` in an open of `kind`.
pub(crate) struct Fate(u32);

impl Fate {
    pub(crate) fn of(facts: u32, kind: ImportKind) -> Self {
        let mut fate = 0;
        blood::import_fate(facts, kind as u32, &mut fate);
        Self(fate)
    }

    /// `GroupRecords::omitted`.
    pub(crate) fn omitted(&self) -> bool {
        self.0 & 1 != 0
    }

    /// The record is retained and imports as a canvas-sized raster at the origin.
    pub(crate) fn canvas_raster(&self) -> bool {
        self.0 & 2 != 0
    }

    /// The open of this kind does not import the record.
    pub(crate) fn dropped(&self) -> bool {
        self.0 & 4 != 0
    }
}

/// True when the open of `kind` does not import record `index`; `refused` is whether its document cannot hold a carried adjustment.
pub(crate) fn dropped(
    records: &GroupRecords<'_>,
    index: usize,
    kind: ImportKind,
    refused: impl FnOnce(&Carried) -> bool,
) -> bool {
    let refused = records.carried(index).is_some_and(refused);
    let refusal = if refused { REFUSED } else { 0 };
    Fate::of(records.facts(index) | refusal, kind).dropped()
}

/// `style` after a Gray or a Lab document's Blend If copy rule (the module docs of `psd_import_gray` and `psd_import_lab`).
pub(crate) fn copied(style: &LayerStyle, lab: bool) -> LayerStyle {
    let Some(blend_if) = style.blend_if else {
        return style.clone();
    };
    let (ranges, count) = crate::style_blend_if::ranges(&blend_if);
    let mut channels = vec![0; count];
    blood::import_blend_if(&ranges[..count], lab, &mut channels);
    let on = |(range, &channel): (BlendIfRange, &u32)| match channel {
        kept if kept == range.channel as u32 => Some(range),
        // A Grayscale file's own slot is the Gray range.
        0 => Some(BlendIfRange {
            channel: BlendIfChannel::Gray,
            ..range
        }),
        _ => None,
    };
    let kept: Vec<_> = blend_if.ranges().zip(&channels).filter_map(on).collect();
    let mut out = style.clone();
    out.blend_if = match kept.split_first() {
        Some((first, rest)) => BlendIf::from_ranges(*first, rest).ok(),
        None => None,
    };
    out
}

// --------------------------------------------------------------- the plans --

/// What a plan is asked of (`psd_import_plans.Asked`).
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Asked {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) source_bytes: u64,
    pub(crate) metadata_bytes: u64,
    pub(crate) groups: u64,
    pub(crate) sample_bytes: u64,
    pub(crate) spot_bytes: u64,
    pub(crate) fill_bytes: u64,
    pub(crate) fills: u32,
    pub(crate) unused: u32,
}

/// How a layered open stores its document: RGBA16 (16-bit RGB, Grayscale and Lab), RGBA32 or CMYKA16.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Storage {
    Rgba16 = 0,
    Rgba32 = 1,
    Cmyka16 = 2,
}

/// The stored composite's plan, `(retained, scratch)`, of an RGBA16 document, or of a 32-bit one (`float`).
pub(crate) fn composite_plan(
    width: u32,
    height: u32,
    source_bytes: usize,
    float: bool,
) -> (u64, u64) {
    let of = Asked {
        width,
        height,
        source_bytes: source_bytes as u64,
        ..Asked::default()
    };
    let mut out = [0; 2];
    blood::import_composite_plan(&[of], float, &mut out);
    (out[0], out[1])
}

/// A layered open's plan, `(retained, scratch)`, before a single plane is allocated: the masks are counted first. `spot_bytes`,
/// `fill_bytes` and whether any record carries a fill, `fills`, are `Asked`'s.
pub(crate) fn layered_plan(
    container: &Container<'_>,
    records: &GroupRecords<'_>,
    source_bytes: usize,
    storage: Storage,
    spot_bytes: u64,
    (fill_bytes, fills): (u64, bool),
) -> Result<(u64, u64), String> {
    let masks = records.mask_budget(container)?;
    let of = Asked {
        width: container.width,
        height: container.height,
        source_bytes: source_bytes as u64,
        metadata_bytes: records.metadata_byte_count() as u64,
        groups: records.groups.len() as u64,
        sample_bytes: container.sample_bytes(),
        spot_bytes,
        fill_bytes,
        fills: u32::from(fills),
        unused: 0,
    };
    plan_of(of, &records.extents(), masks, storage)
}

/// [`layered_plan`] of what it asks.
pub(crate) fn plan_of(
    of: Asked,
    layers: &[crate::psd_layer_pixels::Extent],
    masks: MaskBudget,
    storage: Storage,
) -> Result<(u64, u64), String> {
    let mut out = [0; 2];
    refusable(|refusal| {
        blood::import_layered_plan(&[of], layers, &[masks], storage as u32, &mut out, refusal)
    })?;
    Ok((out[0], out[1]))
}

// ----------------------------------------------------------- the sentences --

/// Why an open is not made, by its place in `psd_import_words.refusal`; what each `detail` is stands beside it.
#[derive(Clone, Copy, Debug)]
pub(crate) enum OpenRefusal {
    /// The reason.
    Reason = 0,
    /// The reason the records do not parse.
    Inspect = 1,
    /// The reason a layer does not build.
    Composite = 2,
    NoPixels = 3,
    Structure = 4,
    Mode = 5,
    Deep = 6,
    Float = 7,
    Gray = 8,
    /// The file's depth.
    NotDeep = 9,
    NotFloat = 10,
    /// The colour mode's name.
    NotGray = 11,
    /// The name that is no Gray working space.
    Working = 12,
}

impl OpenRefusal {
    pub(crate) fn of(self, path: &str, detail: &str) -> String {
        let (path, detail) = (path.as_bytes(), detail.as_bytes());
        Lists::text(|context| blood::import_refusal(self as u32, path, detail, context))
    }
}

/// What a report of `kind` says whatever the file holds.
pub(crate) struct ImportWords {
    /// The report's `import_precision`.
    pub precision: String,
    pub layered_note: String,
    pub composite_note: String,
    pub limitations: Vec<String>,
}

pub(crate) fn import_words(kind: ImportKind, duotone: bool) -> ImportWords {
    let words = Lists::taken(|context| blood::import_words(kind as u32, duotone, context));
    // Taking lists refuses nothing.
    let mut texts = words
        .map_or_else(|_| Vec::new(), |(_, lists)| lists.texts())
        .into_iter();
    let mut next = || texts.next().unwrap_or_default();
    ImportWords {
        precision: next(),
        layered_note: next(),
        composite_note: next(),
        limitations: texts.collect(),
    }
}

/// `text` as a Duotone file's report says it: the document and its layer
/// named by their own mode, nothing else changed. The host's twin for errors
/// and refusals is `DuotoneDocument.reworded`.
pub(crate) fn duotone_worded(text: String) -> String {
    // What is reworded begins so; most sentences are kept as they are.
    if !text.contains("Grayscale ") {
        return text;
    }
    Lists::text(|context| blood::import_duotone_worded(text.as_bytes(), context))
}
