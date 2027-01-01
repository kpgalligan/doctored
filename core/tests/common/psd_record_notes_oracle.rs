//! `core/src/psd_record_notes.rs`' sentences, labels and bullets as they were before Blood took them (`blood/psd_record_notes.blood`), over plain
//! parts: the parity tests' oracle.

use std::collections::HashMap;

use doctored_core::blood::probe_psd_records::{knockout_clause, Named, PlainNote};
use doctored_core::style::{Knockout, LayerStyle};

use crate::psd_layer_effects_oracle::{channel_list, effect_title};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Record {
    Layer(usize),
    Group(u32),
}

impl From<Named> for Record {
    fn from(named: Named) -> Self {
        match named {
            Named::Layer(i) => Record::Layer(i),
            Named::Group(id) => Record::Group(id),
        }
    }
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

#[derive(Default)]
pub struct ReportLines {
    losses: Vec<Line>,
    observations: Vec<Line>,
}

impl ReportLines {
    /// A loss about `record`.
    pub fn loss(&mut self, record: Record, predicate: String) {
        self.losses.push(Line::Record(record, predicate));
    }

    /// An observation about `record`.
    pub fn observation(&mut self, record: Record, predicate: String) {
        self.observations.push(Line::Record(record, predicate));
    }

    /// A loss about the file, one bullet of its own.
    pub fn file_loss(&mut self, sentence: String) {
        self.losses.push(Line::File(sentence));
    }

    /// An observation about the file, one bullet of its own.
    pub fn file_observation(&mut self, sentence: String) {
        self.observations.push(Line::File(sentence));
    }

    /// Every line with its record's number: none's for the file's own, an even one for a layer, an odd one for a folder.
    pub fn numbered(self) -> [Vec<(u64, String)>; 2] {
        [self.losses, self.observations].map(|lines| {
            let numbered = |line| match line {
                Line::File(sentence) => (0, sentence),
                Line::Record(Record::Layer(index), text) => (2 * index as u64 + 2, text),
                Line::Record(Record::Group(id), text) => (2 * u64::from(id) + 1, text),
            };
            lines.into_iter().map(numbered).collect()
        })
    }

    /// The names are the layers', top-first, and the folders', by id from 1.
    pub fn finish(self, layers: &[&str], groups: &[&str]) -> (Vec<String>, Vec<String>) {
        let labels = Labels::new(layers, groups);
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
    fn new(layers: &[&str], groups: &[&str]) -> Self {
        Self {
            layers: numbered(layers, |name| format!("\u{201c}{name}\u{201d}")),
            groups: (1..)
                .zip(numbered(groups, |name| {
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

pub fn label(layers: &[&str], groups: &[&str], record: Record) -> String {
    Labels::new(layers, groups).get(record)
}

/// What a kind of record is called: its key's.
fn kind_of(key: [u8; 4]) -> &'static str {
    match &key {
        b"PtFl" => "Pattern Fill",
        b"SoCo" => "Solid Color Fill",
        _ => "Gradient Fill",
    }
}

/// The appearance and omission ending shared by every omitted adjustment.
const OMITTED_ADJUSTMENT: &str = "layered import omits it and its mask, so the layers beneath it appear without that adjustment. The stored composite keeps the saved appearance.";

/// The sentence opening a vector mask Doctored does not keep as a path.
const VECTOR_MASK: &str = "has a vector mask Doctored does not keep as a path (it starts from all pixels, holds a subpath of one anchor or an operation Doctored does not know, or the document's paths reach their anchor cap)";

/// Words ONE record's notes, in order, into the report's two lists.
pub fn word(record: Record, notes: &[PlainNote], lines: &mut ReportLines) {
    for note in notes {
        match note {
            PlainNote::Style(carried, effects, kept) => style(record, carried, effects, *kept, lines),
            PlainNote::StyleDeclined(reason) => declined(record, reason, lines),
            PlainNote::StyleRefused(document, reason) => lines.loss(
                record,
                format!(
                    "has Photoshop layer effects that {document} cannot carry ({reason}); they are discarded."
                ),
            ),
            PlainNote::Adjustment(kind) => lines.observation(
                record,
                format!(
                    "is a Photoshop {} adjustment layer; layered import carries it as a Doctored adjustment layer with its mask, opacity, blend mode and clipping. Its parameters are mapped onto Doctored's own arithmetic, so its appearance can differ from Photoshop's.",
                    kind
                ),
            ),
            PlainNote::AdjustmentRefused(kind, document, reason) => lines.loss(
                record,
                format!(
                    "is a Photoshop {kind} adjustment layer that {document} cannot hold ({reason}); {OMITTED_ADJUSTMENT}"
                ),
            ),
            PlainNote::AdjustmentDeclined(kind, reason) => lines.loss(
                record,
                format!(
                    "is a Photoshop {kind} adjustment layer with no pixels whose {reason}; {OMITTED_ADJUSTMENT}"
                ),
            ),
            PlainNote::UnknownRecord => lines.loss(
                record,
                format!(
                    "is a Photoshop adjustment or fill layer of a kind Doctored does not import, with no pixels; {OMITTED_ADJUSTMENT}"
                ),
            ),
            PlainNote::Fill(kind, form, wide, losses) => {
                carried_fill(record, (*kind, *form, *wide, losses), lines)
            }
            PlainNote::FillDeclined(key, reason) => {
                // A Pattern Fill is declined in any form; the others only
                // when pixel-less, since one with pixels imports as a raster.
                let form = if key == b"PtFl" {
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
            PlainNote::FillRefused(kind, document) => lines.loss(
                record,
                format!(
                    "is a Photoshop {kind} layer; {document}'s layered import omits fill layers and their masks. The stored composite keeps the saved appearance."
                ),
            ),
            PlainNote::MaskAbsent
            | PlainNote::MaskFromPath
            | PlainNote::MaskDropped(_)
            | PlainNote::Mask(..) => mask(record, note, lines),
        }
    }
}

/// A carried or declined layer style. The marker sentences are unchanged and
/// still carry whatever this style did not (`FeatureMarkers::carry_style`).
fn style(
    record: Record,
    style: &LayerStyle,
    effects: &[&str],
    [fill, ranges, knockout, interior]: [bool; 4],
    lines: &mut ReportLines,
) {
    let mut what = effects
        .iter()
        .map(|name| effect_title(name))
        .collect::<Vec<_>>()
        .join(", ");
    if fill {
        if !what.is_empty() {
            what.push_str(", ");
        }
        what.push_str(&format!("fill opacity {:.0} %", style.fill_opacity * 100.0));
    }
    // The two blending-options keys, named in the same clause list
    // and before Blend If, which stays the sentence's last clause.
    if let Some(clause) = knockout_clause(
        if knockout {
            style.knockout
        } else {
            Knockout::None
        },
        interior,
    ) {
        if !what.is_empty() {
            what.push_str(", ");
        }
        what.push_str(&clause);
    }
    if let Some(blend_if) = style.blend_if.filter(|_| ranges) {
        if !what.is_empty() {
            what.push_str(" and ");
        }
        let channels: Vec<_> = blend_if.ranges().map(|r| r.channel).collect();
        what.push_str(&format!("Blend If ranges on {}", channel_list(&channels)));
    }
    lines.observation(record, format!("has Photoshop layer effects ({what}); layered import carries them as a Doctored layer style. Effect parameters are mapped onto Doctored's own renderer and settings it does not model (the glows' technique) are ignored, so its appearance can differ from Photoshop's."));
}

fn declined(record: Record, reason: &str, lines: &mut ReportLines) {
    lines.loss(
        record,
        format!("has Photoshop layer effects whose {reason}; layered import discards them without applying them."),
    );
}

/// The form a carried fill's record arrived in (`psd_fill_layer::Form`), and
/// what layered import does with its stored pixels.
fn form_clause(form: usize) -> &'static str {
    match form {
        0 => " with no pixels",
        1 => " with its own pixels marked as a preview, which layered import discards and re-renders across the canvas from the fill's settings",
        _ => " with its own pixels not marked as a preview, which layered import discards and re-renders across the canvas from the fill's settings",
    }
}

/// A carried Pattern, Solid Color or Gradient Fill: its observation, and one
/// loss per gradient setting the fill cannot hold
/// (`psd_gradient_fill::GradientCarry::losses`).
fn carried_fill(
    record: Record,
    (fill, form, wide, losses): (usize, usize, bool, &[String]),
    lines: &mut ReportLines,
) {
    let kind = [
        "Pattern Fill",
        "Gradient Fill",
        "Solid Color Fill",
        "Solid Color Fill",
    ][fill];
    let form = form_clause(form);
    lines.observation(record, match fill {
        0 => format!(
            "is a Photoshop {kind} layer{form}; layered import carries it as a Doctored pattern fill layer with its tile, Scale, Angle, Link with layer, phase, mask, opacity, blend mode and clipping."
        ),
        1 => format!(
            "is a Photoshop {kind} layer{form}; layered import carries it as a Doctored gradient fill layer with its stops, style, angle, scale, reverse, mask, opacity, blend mode and clipping.{}",
            if wide {
                " Its stop colours are kept as wide colours."
            } else {
                ""
            }
        ),
        2 => format!(
            "is a Photoshop {kind} layer{form}; layered import carries it as a Doctored solid color fill layer with its colour, mask, opacity, blend mode and clipping.{}",
            if wide {
                " Its colour lies outside sRGB and is kept as a wide colour."
            } else {
                ""
            }
        ),
        _ => format!(
            "is a Photoshop {kind} layer{form}; layered import carries it as a Doctored solid color fill layer with its colour, mask, opacity, blend mode and clipping."
        ),
    });
    if fill == 1 {
        for fragment in losses {
            lines.loss(record, format!("is a Photoshop {kind} layer whose {fragment}; layered import carries the fill without it, so its appearance can differ from Photoshop's."));
        }
    }
}

/// The record's mask: nothing when it has none, a loss when it is dropped or
/// drawn from a path, else what an ordinary mask keeps.
fn mask(record: Record, body: &PlainNote, lines: &mut ReportLines) {
    match body {
        PlainNote::MaskFromPath => lines.loss(
            record,
            format!("{VECTOR_MASK}; it is imported as a raster mask drawn from its path."),
        ),
        PlainNote::MaskDropped(reason) => lines.loss(
            record,
            format!(
                "has a {} or advanced mask metadata; layered import drops it: {reason}.",
                record.mask_kind()
            ),
        ),
        PlainNote::Mask(rendered, relative) => {
            if *rendered {
                lines.loss(
                    record,
                    format!(
                        "{VECTOR_MASK}; the mask the file rendered from it is imported as a raster mask."
                    ),
                );
            }
            let kept = if *relative {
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
        _ => {}
    }
}
