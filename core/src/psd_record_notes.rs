//! The PSD import report's per-record sentences, worded and named in ONE
//! place for every importer. `psd_import_report` tells Blood each record's notes ([`tell`]), and every line of the record walk, and of the
//! per-depth and per-mode lines beside it, goes into one [`ReportLines`].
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
//! Each sentence, a label's number and each line's bullet are `blood/psd_record_notes.blood`'s, and which notes a record has
//! `blood/psd_import_report.blood`'s. The bullets are put together here, where the
//! names are, so that no second copy of them is held, and the record codes are `serde_json`'s.

use std::cell::RefCell;

use serde_json::{json, Map, Value};

use crate::blood;
use crate::blood_host::{Hosted, Lists, TakeLists};
use crate::psd_adjustment::{AdjustmentBody, Carried};
use crate::psd_descriptor::Told;
use crate::psd_fill_layer::{kind_of, CarriedFill, FillKind};
use crate::psd_group_records::GroupRecords;
use crate::psd_layer_effects::{channel_list, effect_title, knockout_clause, StyleBody};
use crate::psd_layer_records::Psd;
use crate::psd_raster_masks::MaskRecord;

/// The record a sentence is about: a layer record by its walk index
/// (`psd.layers()`, top-first, from 0), or a folder by its id (from 1,
/// top-first).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Record {
    Layer(usize),
    Group(u32),
}

impl Record {
    /// Its number among the lines' (`psd_record_notes.bullets`), which is not 0: that is a file's own sentence.
    pub(crate) fn number(self) -> u64 {
        match self {
            Record::Layer(index) => 2 * index as u64 + 2,
            Record::Group(id) => 2 * u64::from(id) + 1,
        }
    }

    /// The record of such a number.
    fn numbered(number: u64) -> Option<Self> {
        match number {
            FILE => None,
            layer if layer % 2 == 0 => Some(Record::Layer((layer / 2 - 1) as usize)),
            group => Some(Record::Group((group / 2) as u32)),
        }
    }

    fn is_group(self) -> bool {
        matches!(self, Record::Group(_))
    }
}

/// One line of a report list: a file's own sentence, its `record` [`FILE`], or a record's predicate
/// (the words after its name) with the record's number.
struct Line {
    record: u64,
    text: String,
}

/// The number of a file's own sentence (`psd_record_notes.FILE`).
const FILE: u64 = 0;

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
    /// Takes what `kernel` says to its two contexts, losses and observations: a line at a time, with its record's number as its one
    /// count. A list of them in Blood would be held beside this one.
    pub(crate) fn hear(&mut self, kernel: impl FnOnce(u64, u64) -> i32) {
        let lists = [&mut self.losses, &mut self.observations].map(RefCell::new);
        let takes = lists.each_ref().map(|list| {
            move |given: Lists| {
                list.borrow_mut().push(Line {
                    record: given.counts.first().map_or(FILE, |&record| record as u64),
                    text: String::from_utf8(given.bytes).unwrap_or_default(),
                });
            }
        });
        let hosts = takes.each_ref().map(|take| Hosted::<TakeLists>::new(take));
        let answer = kernel(hosts[0].context(), hosts[1].context());
        for host in hosts {
            // Taking a line refuses nothing; a panic of it goes on here.
            let _ = host.settle(answer);
        }
    }

    /// A loss about the file, one bullet of its own.
    pub(crate) fn file_loss(&mut self, text: String) {
        self.losses.push(Line { record: FILE, text });
    }

    /// An observation about the file, one bullet of its own.
    pub(crate) fn file_observation(&mut self, text: String) {
        self.observations.push(Line { record: FILE, text });
    }

    /// The report's `(losses, observations)`: each record's predicates in one
    /// list become one bullet at the place of its first, `{label} {p1} It
    /// {p2}…`, and each file sentence one bullet, in order.
    pub(crate) fn finish(self, psd: &Psd) -> (Vec<String>, Vec<String>) {
        let labels = Labels::new(psd);
        (labels.join(self.losses), labels.join(self.observations))
    }

    /// Every line with its record's number, for the tests.
    pub(crate) fn numbered(self) -> [Vec<(u64, String)>; 2] {
        let lines = |lines: Vec<Line>| lines.into_iter().map(|l| (l.record, l.text)).collect();
        [lines(self.losses), lines(self.observations)]
    }

    /// The lists of a file's own sentences alone.
    pub(crate) fn sentences(self) -> (Vec<String>, Vec<String>) {
        let texts = |lines: Vec<Line>| lines.into_iter().map(|line| line.text).collect();
        (texts(self.losses), texts(self.observations))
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
            layers: numbered(&layers, false),
            groups: ids.into_iter().zip(numbered(&groups, true)).collect(),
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
        let records: Vec<u64> = lines.iter().map(|line| line.record).collect();
        let mut places = vec![0; lines.len()];
        blood::record_bullets(&records, &mut places);
        let mut out: Vec<String> = Vec::with_capacity(lines.len());
        for (Line { record, text }, place) in lines.into_iter().zip(places) {
            match Record::numbered(record) {
                None => out.push(text),
                Some(_) if place < out.len() => {
                    let bullet = &mut out[place];
                    bullet.push_str(" It ");
                    bullet.push_str(&text);
                }
                Some(record) => out.push(format!("{} {text}", self.get(record))),
            }
        }
        out
    }
}

/// How a name is shared by records of its kind, as Blood counts them (`psd_record_notes.Shared`).
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Shared {
    place: u64,
    total: u64,
}

/// The labels of `names` (one kind of record, top-first), a name that
/// another record of the kind shares followed by `(n of m from the top)`.
fn numbered(names: &[&str], group: bool) -> Vec<String> {
    let mut shared = vec![Shared::default(); names.len()];
    {
        let bytes = names.concat();
        let end = |end: &mut usize, name: &&str| {
            *end += name.len();
            Some(*end)
        };
        let ends: Vec<usize> = names.iter().scan(0, end).collect();
        blood::record_names(bytes.as_bytes(), &ends, &mut shared);
    }
    let label = |(name, shared): (&&str, &Shared)| {
        let shared = std::slice::from_ref(shared);
        Lists::text(|context| blood::record_label(name.as_bytes(), group, shared, context))
    };
    names.iter().zip(&shared).map(label).collect()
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

/// Words ONE record's notes, in order, into the report's two lists: what the tests ask of each note. The report's own walk is Blood's.
pub(crate) fn word(record: Record, notes: &[Note<'_>], lines: &mut ReportLines) {
    for note in notes {
        let mut told = Told::default();
        if tell(&mut told, record.is_group(), note) {
            let number = record.number();
            lines.hear(|losses, observations| {
                blood::record_note(&told.bytes, &told.words, number, losses, observations)
            });
        }
    }
}

/// Tells a note as `psd_record_notes.hear_note` hears it, after what was told before, or answers false for one with nothing to say.
/// `group` is whether its record is a folder.
pub(crate) fn tell(told: &mut Told, group: bool, note: &Note<'_>) -> bool {
    let Some(more) = telling(group, note) else {
        return false;
    };
    told.append(more);
    true
}

fn telling(group: bool, note: &Note<'_>) -> Option<Told> {
    let mut told = Told::default();
    let texts = |which: u64, texts: &[&str]| {
        let mut told = Told::default();
        told.words.push(which);
        for text in texts {
            told.piece(text.as_bytes());
        }
        told
    };
    Some(match note {
        Note::Style(StyleBody::Absent) | Note::Mask(MaskRecord::Absent) => return None,
        Note::Style(StyleBody::Carried(carried)) => {
            told.words.extend([0, carried.effects.len() as u64]);
            for name in &carried.effects {
                told.piece(effect_title(name).as_bytes());
            }
            told.flag(carried.fill);
            if carried.fill {
                told.number(f64::from(carried.style.fill_opacity * 100.0));
            }
            let knockout = if carried.knockout {
                carried.style.knockout
            } else {
                crate::style::Knockout::None
            };
            let blend_if = carried.style.blend_if.filter(|_| carried.ranges);
            let channels = blend_if.map(|blend_if| {
                channel_list(&blend_if.ranges().map(|r| r.channel).collect::<Vec<_>>())
            });
            for clause in [knockout_clause(knockout, carried.interior), channels] {
                told.flag(clause.is_some());
                if let Some(clause) = clause {
                    told.piece(clause.as_bytes());
                }
            }
            told
        }
        Note::Style(StyleBody::Declined { reason }) => texts(1, &[reason]),
        Note::StyleRefused { document, reason } => texts(2, &[document, reason]),
        Note::Adjustment(carried) => texts(3, &[carried.kind]),
        Note::AdjustmentRefused {
            kind,
            document,
            reason,
        } => texts(4, &[kind, document, reason]),
        Note::AdjustmentDeclined { kind, reason } => texts(5, &[kind, reason]),
        Note::UnknownRecord => texts(6, &[]),
        Note::Fill(fill) => {
            told.words.push(7);
            told.piece(fill.kind_name().as_bytes());
            told.words.push(fill.form as u64);
            let (carried, wide, losses): (u64, bool, &[String]) = match &fill.kind {
                FillKind::Pattern { .. } => (0, false, &[]),
                FillKind::Gradient(carry) => (1, carry.linear.is_some(), &carry.losses),
                FillKind::Solid { linear, .. } => (2, linear.is_some(), &[]),
                FillKind::SolidInk { .. } => (3, false, &[]),
            };
            told.words.push(carried);
            told.flag(wide);
            told.words.push(losses.len() as u64);
            for fragment in losses {
                told.piece(fragment.as_bytes());
            }
            told
        }
        Note::FillDeclined { key, reason } => {
            let mut told = texts(8, &[kind_of(*key), reason]);
            told.flag(*key == crate::psd_fill_layer::KEY);
            told
        }
        Note::FillRefused { kind, document } => texts(9, &[kind, document]),
        Note::Mask(MaskRecord::FromPath) => texts(10, &[]),
        Note::Mask(MaskRecord::Dropped(reason)) => {
            let mut told = texts(11, &[reason]);
            told.flag(group);
            told
        }
        Note::Mask(MaskRecord::Ordinary(mask)) => {
            told.words.push(12);
            told.flag(group);
            told.flag(mask.rendered());
            told.flag(mask.position_relative());
            told
        }
    })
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
