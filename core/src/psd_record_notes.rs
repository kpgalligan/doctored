//! The PSD import report's per-record sentences, worded and named in ONE
//! place for every importer: `psd_import::report`'s record walk and the
//! per-depth and per-mode lines beside it (`psd_import16::typed_losses`,
//! `psd_import_float::float_report_lines`, `psd_import_gray::gray_report_lines`,
//! `psd_import_lab::lab_report_lines`, `psd_import_cmyk::cmyk_report_lines`).
//! A caller hands in one record's notes together ([`word`]), in the order the
//! report lists them, and every line goes into one [`ReportLines`].
//!
//! A record is named as the Layers panel shows it ([`label`]): a layer by its
//! name in quotes, a folder as The group and its name, and a number, counted
//! from 1 in the panel's top-first order, only when another record of the
//! same kind has that name. A record's sentences in one list become ONE
//! bullet ([`ReportLines::finish`]) at the place of its first, each later one
//! joined as It and its predicate; a file's own sentences stay one bullet
//! each.
//!
//! The sentences name what a person sees: an effect by its title (Drop
//! Shadow, `psd_layer_effects::effect_title`), an adjustment or fill by its
//! kind (Curves, Solid Color Fill), a fill's stored pixels by whether the file
//! marks them a preview, and a mask by what it keeps. No sentence holds a
//! record code; the codes are the report's `record_codes` field
//! ([`record_codes`]), which `inspect_psd` hands an agent. Photoshop is named
//! only as the file's origin and as the appearance a mapped construct can
//! differ from.
//!
//! [`MERGED_TRANSPARENCY`] is the RGB, Gray and Lab reports' saved-composite
//! note, worded here once; each report adds it only when the decoded merged
//! alpha holds a sample below full.

use std::collections::HashMap;

use serde_json::{json, Map, Value};

use crate::psd_adjustment::{AdjustmentBody, Carried};
use crate::psd_fill_layer::{kind_of, CarriedFill, FillKind, Form};
use crate::psd_group_records::GroupRecords;
use crate::psd_layer_effects::{channel_list, effect_title, knockout_clause, StyleBody};
use crate::psd_layer_records::Psd;
use crate::psd_raster_masks::MaskRecord;

/// The saved-composite note of an RGB, Gray or Lab file whose merged alpha
/// holds a sample below full.
pub(crate) const MERGED_TRANSPARENCY: &str = "Saved-composite transparency is decoded from a preview stored against white; faint transparent colors may have less detail than editable layers.";

/// The record a sentence is about: a layer record by its walk index
/// (`psd.layers()`, top-first, from 0), or a folder by its id (from 1,
/// top-first).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Record {
    Layer(usize),
    Group(u32),
}

impl Record {
    /// What moving the record is called.
    fn noun(self) -> &'static str {
        match self {
            Record::Layer(_) => "layer",
            Record::Group(_) => "group",
        }
    }

    /// What a dropped mask is called on this record.
    fn mask_kind(self) -> &'static str {
        match self {
            Record::Layer(_) => "raster mask channel",
            Record::Group(_) => "raster mask record/channel",
        }
    }
}

/// One line of a report list: a file's own sentence, or a record's predicate
/// (the words after its name).
enum Line {
    File(String),
    Record(Record, String),
}

/// The report's two lists as the importers fill them, before
/// [`ReportLines::finish`] names each record and joins its predicates. A
/// predicate starts with a lowercase verb ("is", "has", "keeps") and ends
/// with a full stop.
#[derive(Default)]
pub(crate) struct ReportLines {
    losses: Vec<Line>,
    observations: Vec<Line>,
}

impl ReportLines {
    /// A loss about `record`.
    pub(crate) fn loss(&mut self, record: Record, predicate: String) {
        self.losses.push(Line::Record(record, predicate));
    }

    /// An observation about `record`.
    pub(crate) fn observation(&mut self, record: Record, predicate: String) {
        self.observations.push(Line::Record(record, predicate));
    }

    /// A loss about the file, one bullet of its own.
    pub(crate) fn file_loss(&mut self, sentence: String) {
        self.losses.push(Line::File(sentence));
    }

    /// An observation about the file, one bullet of its own.
    pub(crate) fn file_observation(&mut self, sentence: String) {
        self.observations.push(Line::File(sentence));
    }

    /// The report's `(losses, observations)`: each record's predicates in one
    /// list become one bullet at the place of its first, `{label} {p1} It
    /// {p2}…`, and each file sentence one bullet, in order.
    pub(crate) fn finish(self, psd: &Psd) -> (Vec<String>, Vec<String>) {
        let labels = Labels::new(psd);
        (labels.join(self.losses), labels.join(self.observations))
    }
}

/// Every record's label, made from one count of the names.
struct Labels {
    layers: Vec<String>,
    /// By ascending folder id.
    groups: Vec<(u32, String)>,
}

impl Labels {
    fn new(psd: &Psd) -> Self {
        let layers: Vec<&str> = psd.layers().iter().map(|layer| layer.name()).collect();
        let mut ids: Vec<u32> = psd.groups().keys().copied().collect();
        ids.sort_unstable();
        let groups: Vec<&str> = ids.iter().map(|id| psd.groups()[id].name()).collect();
        Self {
            layers: numbered(&layers, |name| format!("\u{201c}{name}\u{201d}")),
            groups: ids
                .into_iter()
                .zip(numbered(&groups, |name| {
                    format!("The group \u{201c}{name}\u{201d}")
                }))
                .collect(),
        }
    }

    fn get(&self, record: Record) -> String {
        let found = match record {
            Record::Layer(index) => self.layers.get(index),
            Record::Group(id) => self
                .groups
                .binary_search_by_key(&id, |(group, _)| *group)
                .ok()
                .map(|at| &self.groups[at].1),
        };
        found.cloned().unwrap_or_else(|| "\u{201c}\u{201d}".into())
    }

    fn join(&self, lines: Vec<Line>) -> Vec<String> {
        let mut out = Vec::with_capacity(lines.len());
        let mut at: HashMap<Record, usize> = HashMap::new();
        for line in lines {
            match line {
                Line::File(sentence) => out.push(sentence),
                Line::Record(record, predicate) => match at.get(&record) {
                    Some(&index) => {
                        let bullet: &mut String = &mut out[index];
                        bullet.push_str(" It ");
                        bullet.push_str(&predicate);
                    }
                    None => {
                        at.insert(record, out.len());
                        out.push(format!("{} {predicate}", self.get(record)));
                    }
                },
            }
        }
        out
    }
}

/// `names` (one kind of record, top-first) quoted by `quote`, a name that
/// another record of the kind shares followed by `(n of m from the top)`.
fn numbered(names: &[&str], quote: impl Fn(&str) -> String) -> Vec<String> {
    let mut totals: HashMap<&str, usize> = HashMap::new();
    for name in names {
        *totals.entry(name).or_default() += 1;
    }
    let mut seen: HashMap<&str, usize> = HashMap::new();
    names
        .iter()
        .map(|name| {
            let label = quote(name);
            let total = totals[name];
            if total < 2 {
                return label;
            }
            let n = seen.entry(name).or_default();
            *n += 1;
            format!("{label} ({n} of {total} from the top)")
        })
        .collect()
}

/// The name `record` is given in the report (module doc), for a sentence
/// outside the two lists (`psd_import_float::layered_refusal`).
pub(crate) fn label(psd: &Psd, record: Record) -> String {
    Labels::new(psd).get(record)
}

/// One thing the report says about a record.
pub(crate) enum Note<'a> {
    /// The record's layer style as the walk read it: carried, declined or
    /// absent.
    Style(&'a StyleBody),
    /// A carried style the document cannot hold (`document` is "a 16-bit
    /// document" and the like), discarded.
    StyleRefused { document: &'a str, reason: &'a str },
    /// A carried adjustment record.
    Adjustment(&'a Carried),
    /// A carried adjustment record the document cannot hold, omitted.
    AdjustmentRefused {
        kind: &'a str,
        document: &'a str,
        reason: &'a str,
    },
    /// An adjustment record whose body cannot be carried; `reason` reads after
    /// "whose".
    AdjustmentDeclined { kind: &'a str, reason: &'a str },
    /// A pixel-less adjustment or fill record of a kind no importer carries.
    UnknownRecord,
    /// A carried fill record.
    Fill(&'a CarriedFill),
    /// A fill record whose body cannot be carried; `reason` reads after
    /// "whose".
    FillDeclined { key: [u8; 4], reason: &'a str },
    /// A carried fill record a document's layered import omits.
    FillRefused { kind: &'a str, document: &'a str },
    /// The record's mask as the walk read it.
    Mask(MaskRecord<'a>),
}

/// The appearance and omission ending shared by every omitted adjustment.
const OMITTED_ADJUSTMENT: &str = "layered import omits it and its mask, so the layers beneath it appear without that adjustment. The stored composite keeps the saved appearance.";

/// The sentence opening a vector mask Doctored does not keep as a path.
const VECTOR_MASK: &str = "has a vector mask Doctored does not keep as a path (it starts from all pixels, holds a subpath of one anchor or an operation Doctored does not know, or the document's paths reach their anchor cap)";

/// Words ONE record's notes, in order, into the report's two lists.
pub(crate) fn word(record: Record, notes: &[Note<'_>], lines: &mut ReportLines) {
    for note in notes {
        match note {
            Note::Style(body) => style(record, body, lines),
            Note::StyleRefused { document, reason } => lines.loss(
                record,
                format!(
                    "has Photoshop layer effects that {document} cannot carry ({reason}); they are discarded."
                ),
            ),
            Note::Adjustment(carried) => lines.observation(
                record,
                format!(
                    "is a Photoshop {} adjustment layer; layered import carries it as a Doctored adjustment layer with its mask, opacity, blend mode and clipping. Its parameters are mapped onto Doctored's own arithmetic, so its appearance can differ from Photoshop's.",
                    carried.kind
                ),
            ),
            Note::AdjustmentRefused {
                kind,
                document,
                reason,
            } => lines.loss(
                record,
                format!(
                    "is a Photoshop {kind} adjustment layer that {document} cannot hold ({reason}); {OMITTED_ADJUSTMENT}"
                ),
            ),
            Note::AdjustmentDeclined { kind, reason } => lines.loss(
                record,
                format!(
                    "is a Photoshop {kind} adjustment layer with no pixels whose {reason}; {OMITTED_ADJUSTMENT}"
                ),
            ),
            Note::UnknownRecord => lines.loss(
                record,
                format!(
                    "is a Photoshop adjustment or fill layer of a kind Doctored does not import, with no pixels; {OMITTED_ADJUSTMENT}"
                ),
            ),
            Note::Fill(fill) => carried_fill(record, fill, lines),
            Note::FillDeclined { key, reason } => {
                // A Pattern Fill is declined in any form; the others only
                // when pixel-less, since one with pixels imports as a raster.
                let form = if *key == crate::psd_fill_layer::KEY {
                    ""
                } else {
                    " with no pixels"
                };
                lines.loss(
                    record,
                    format!(
                        "is a Photoshop {} layer{form} whose {reason}; layered import omits it and its mask. The stored composite keeps the saved appearance.",
                        kind_of(*key)
                    ),
                );
            }
            Note::FillRefused { kind, document } => lines.loss(
                record,
                format!(
                    "is a Photoshop {kind} layer; {document}'s layered import omits fill layers and their masks. The stored composite keeps the saved appearance."
                ),
            ),
            Note::Mask(mask) => self::mask(record, *mask, lines),
        }
    }
}

/// A carried or declined layer style. The marker sentences are unchanged and
/// still carry whatever this style did not (`FeatureMarkers::carry_style`).
fn style(record: Record, body: &StyleBody, lines: &mut ReportLines) {
    match body {
        StyleBody::Absent => {}
        StyleBody::Carried(carried) => {
            let mut what = carried
                .effects
                .iter()
                .map(|name| effect_title(name))
                .collect::<Vec<_>>()
                .join(", ");
            if carried.fill {
                if !what.is_empty() {
                    what.push_str(", ");
                }
                what.push_str(&format!(
                    "fill opacity {:.0} %",
                    carried.style.fill_opacity * 100.0
                ));
            }
            // The two blending-options keys, named in the same clause list
            // and before Blend If, which stays the sentence's last clause.
            if let Some(clause) = knockout_clause(
                if carried.knockout {
                    carried.style.knockout
                } else {
                    crate::style::Knockout::None
                },
                carried.interior,
            ) {
                if !what.is_empty() {
                    what.push_str(", ");
                }
                what.push_str(&clause);
            }
            if let Some(blend_if) = carried.style.blend_if.filter(|_| carried.ranges) {
                if !what.is_empty() {
                    what.push_str(" and ");
                }
                let channels: Vec<_> = blend_if.ranges().map(|r| r.channel).collect();
                what.push_str(&format!("Blend If ranges on {}", channel_list(&channels)));
            }
            lines.observation(record, format!("has Photoshop layer effects ({what}); layered import carries them as a Doctored layer style. Effect parameters are mapped onto Doctored's own renderer and settings it does not model (the glows' technique) are ignored, so its appearance can differ from Photoshop's."));
        }
        StyleBody::Declined { reason } => lines.loss(
            record,
            format!(
                "has Photoshop layer effects whose {reason}; layered import discards them without applying them."
            ),
        ),
    }
}

/// The form a carried fill's record arrived in (`psd_fill_layer::Form`), and
/// what layered import does with its stored pixels.
fn form_clause(form: Form) -> &'static str {
    match form {
        Form::PixelLess => " with no pixels",
        Form::Irrelevant => " with its own pixels marked as a preview, which layered import discards and re-renders across the canvas from the fill's settings",
        Form::Unflagged => " with its own pixels not marked as a preview, which layered import discards and re-renders across the canvas from the fill's settings",
    }
}

/// A carried Pattern, Solid Color or Gradient Fill: its observation, and one
/// loss per gradient setting the fill cannot hold
/// (`psd_gradient_fill::GradientCarry::losses`).
fn carried_fill(record: Record, fill: &CarriedFill, lines: &mut ReportLines) {
    let kind = fill.kind_name();
    let form = form_clause(fill.form);
    lines.observation(record, match &fill.kind {
        FillKind::Pattern { .. } => format!(
            "is a Photoshop {kind} layer{form}; layered import carries it as a Doctored pattern fill layer with its tile, Scale, Angle, Link with layer, phase, mask, opacity, blend mode and clipping."
        ),
        FillKind::Gradient(carry) => format!(
            "is a Photoshop {kind} layer{form}; layered import carries it as a Doctored gradient fill layer with its stops, style, angle, scale, reverse, mask, opacity, blend mode and clipping.{}",
            if carry.linear.is_some() {
                " Its stop colours are kept as wide colours."
            } else {
                ""
            }
        ),
        FillKind::Solid { linear, .. } => format!(
            "is a Photoshop {kind} layer{form}; layered import carries it as a Doctored solid color fill layer with its colour, mask, opacity, blend mode and clipping.{}",
            if linear.is_some() {
                " Its colour lies outside sRGB and is kept as a wide colour."
            } else {
                ""
            }
        ),
        FillKind::SolidInk { .. } => format!(
            "is a Photoshop {kind} layer{form}; layered import carries it as a Doctored solid color fill layer with its colour, mask, opacity, blend mode and clipping."
        ),
    });
    if let FillKind::Gradient(carry) = &fill.kind {
        for fragment in &carry.losses {
            lines.loss(record, format!("is a Photoshop {kind} layer whose {fragment}; layered import carries the fill without it, so its appearance can differ from Photoshop's."));
        }
    }
}

/// The record's mask: nothing when it has none, a loss when it is dropped or
/// drawn from a path, else what an ordinary mask keeps.
fn mask(record: Record, body: MaskRecord<'_>, lines: &mut ReportLines) {
    match body {
        MaskRecord::Absent => {}
        MaskRecord::FromPath => lines.loss(
            record,
            format!("{VECTOR_MASK}; it is imported as a raster mask drawn from its path."),
        ),
        MaskRecord::Dropped(reason) => lines.loss(
            record,
            format!(
                "has a {} or advanced mask metadata; layered import drops it: {reason}.",
                record.mask_kind()
            ),
        ),
        MaskRecord::Ordinary(mask) => {
            if mask.rendered() {
                lines.loss(
                    record,
                    format!(
                        "{VECTOR_MASK}; the mask the file rendered from it is imported as a raster mask."
                    ),
                );
            }
            let kept = if mask.position_relative() {
                "keeps its mask at the position the file stores, with its enabled state and the value outside its edges; the file's flag marking that position as relative to the layer is not applied."
            } else {
                "keeps its mask, with its position, enabled state and the value outside its edges."
            };
            lines.observation(
                record,
                format!(
                    "{kept} The mask comes in unlinked, so moving the {} does not move it.",
                    record.noun()
                ),
            );
        }
    }
}

/// The report's `record_codes`: one object per record that has a code, layers
/// in walk order then groups in id order — `{"layer": <walk index>, "name",
/// "key", "op", "effects"}` or `{"group": <id>, "name", "effects"}`. `key` is
/// the carried adjustment's, else the carried fill's, else the declined
/// body's, else the record's first adjustment or fill key
/// (`FeatureMarkers::adjustment_key`); `op` is a carried adjustment's Doctored
/// op; `effects` a carried style's effect names. Absent fields are omitted.
pub(crate) fn record_codes(psd: &Psd, records: &GroupRecords<'_>) -> Value {
    let key_text = |key: [u8; 4]| String::from_utf8_lossy(&key).trim().to_string();
    let effects = |body: Option<&StyleBody>| match body {
        Some(StyleBody::Carried(carried)) if !carried.effects.is_empty() => {
            Some(json!(carried.effects))
        }
        _ => None,
    };
    let mut out = Vec::new();
    for (index, layer) in psd.layers().iter().enumerate() {
        let carried = records.carried(index);
        let key = carried
            .map(|c| c.key)
            .or_else(|| records.fill(index).map(CarriedFill::key))
            .or_else(|| match records.adjustments.get(index) {
                Some(AdjustmentBody::Declined { key, .. }) => Some(*key),
                _ => None,
            })
            .or_else(|| {
                records
                    .layer_features
                    .get(index)
                    .and_then(|features| features.adjustment_key())
            });
        let mut entry = Map::new();
        if let Some(key) = key {
            entry.insert("key".into(), json!(key_text(key)));
        }
        if let Some(carried) = carried {
            entry.insert("op".into(), json!(carried.op()));
        }
        if let Some(effects) = effects(records.layer_styles.get(index)) {
            entry.insert("effects".into(), effects);
        }
        if !entry.is_empty() {
            entry.insert("layer".into(), json!(index));
            entry.insert("name".into(), json!(layer.name()));
            out.push(Value::Object(entry));
        }
    }
    for index in 0..records.groups.len() {
        let id = index as u32 + 1;
        if let Some(effects) = effects(records.group_styles.get(index)) {
            let name = psd.groups().get(&id).map_or("", |group| group.name());
            out.push(json!({"group": id, "name": name, "effects": effects}));
        }
    }
    Value::Array(out)
}
