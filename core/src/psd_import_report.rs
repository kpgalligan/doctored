//! What the import report says of a file's records, told to Blood and heard from it (`psd_import::report`). Each record is one
//! [`RecordFacts`] over one buffer of notes: what the walk found it to be, its mask, its fill, and its style as the document the file opens
//! as keeps it, or why that document cannot. Whether a document holds a style or an adjustment is asked here, of the importers' own
//! predicates, which read a `LayerStyle` and build the adjustment's layer; which sentences follow, their words and their order are
//! `blood/psd_import_report.blood`'s.

use std::sync::Arc;

use crate::blood;
use crate::icc::IccProfile;
use crate::psd_adjustment::AdjustmentBody;
use crate::psd_container::Container;
use crate::psd_descriptor::Told;
use crate::psd_feature_markers::FeatureMarkers;
use crate::psd_group_records::GroupRecords;
use crate::psd_import_rules::{self as rules, Fate, ImportKind};
use crate::psd_layer_effects::StyleBody;
use crate::psd_layer_records::Psd;
use crate::psd_record_notes::{tell, Note, ReportLines};

/// Where a note begins in what is told.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct At {
    word: u64,
    byte: u64,
}

const NOWHERE: At = At {
    word: u64::MAX,
    byte: 0,
};

/// One record as `psd_import_report.RecordFacts` has it, which says what each is.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RecordFacts {
    pub(crate) bounds: [i32; 4],
    pub(crate) features: FeatureMarkers,
    pub(crate) adjustment: At,
    pub(crate) fill: At,
    pub(crate) style: At,
    pub(crate) mask: At,
    pub(crate) facts: u32,
    pub(crate) blend: i32,
}

// `RecordFacts::facts` beside `psd_import_rules`' own.
pub(crate) const DECLINED: u32 = 32;
pub(crate) const FILL_KEY: u32 = 64;
pub(crate) const PATTERN_KEY: u32 = 128;
pub(crate) const STYLE_REFUSED: u32 = 256;
pub(crate) const SCENE: u32 = 512;

/// A style body as a document keeps it: as the walk read it, or after the document's copy rule.
enum Kept<'a> {
    As(&'a StyleBody),
    Made(Box<StyleBody>),
}

/// A walk as it is told.
#[derive(Default)]
pub(crate) struct Walk {
    pub(crate) told: Told,
    pub(crate) layers: Vec<RecordFacts>,
    pub(crate) groups: Vec<RecordFacts>,
}

impl Walk {
    fn here(&self) -> At {
        At {
            word: self.told.words.len() as u64,
            byte: self.told.bytes.len() as u64,
        }
    }

    pub(crate) fn note(&mut self, group: bool, note: &Note<'_>) -> At {
        let at = self.here();
        if tell(&mut self.told, group, note) {
            at
        } else {
            NOWHERE
        }
    }

    pub(crate) fn texts(&mut self, texts: &[&str]) -> At {
        let at = self.here();
        for text in texts {
            self.told.piece(text.as_bytes());
        }
        at
    }

    /// A record of so many facts with nothing told yet.
    pub(crate) fn record(facts: u32, blend: i32, features: FeatureMarkers) -> RecordFacts {
        RecordFacts {
            bounds: [0; 4],
            features,
            adjustment: NOWHERE,
            fill: NOWHERE,
            style: NOWHERE,
            mask: NOWHERE,
            facts,
            blend,
        }
    }

    /// Tells `of`'s style, or why its document refuses it.
    fn style(&mut self, group: bool, of: &mut RecordFacts, kept: Result<Kept<'_>, String>) {
        match kept {
            Ok(Kept::As(body)) => of.style = self.note(group, &Note::Style(body)),
            Ok(Kept::Made(body)) => of.style = self.note(group, &Note::Style(&body)),
            Err(reason) => {
                of.style = self.texts(&[&reason]);
                of.facts |= STYLE_REFUSED;
            }
        }
    }

    /// Words the walk into `lines`; `relabelled` is `psd_import_report.Walk.say_all`'s.
    pub(crate) fn say(
        &self,
        container: &Container<'_>,
        relabelled: Option<(&str, &str)>,
        lines: &mut ReportLines,
    ) {
        let (names, split) = relabelled.map_or_else(Default::default, |(file, built_in)| {
            ([file, built_in].concat(), file.len())
        });
        lines.hear(|losses, observations| {
            blood::import_record_lines(
                &container.head(),
                &self.layers,
                &self.groups,
                &self.told.bytes,
                &self.told.words,
                names.as_bytes(),
                split,
                losses,
                observations,
            )
        });
    }
}

/// What the document an open makes asks its importer's predicates with.
pub(crate) struct Importer<'a> {
    pub kind: ImportKind,
    /// A 32-bit file's document profile, the file's (or sRGB) as the open relabels it, or a 32-bit gray file's twin: the float rules'.
    pub float: Option<&'a Arc<IccProfile>>,
}

impl Importer<'_> {
    /// Why the document cannot hold a carried adjustment as a layer.
    fn adjustment_refusal(
        &self,
        layer: &crate::psd_layer_records::PsdLayer,
        carried: &crate::psd_adjustment::Carried,
    ) -> Option<String> {
        match (self.kind, self.float) {
            (ImportKind::Gray, float) => {
                crate::psd_import_gray::adjustment_refusal(layer, carried, float)
            }
            (ImportKind::Lab, _) => crate::psd_import_lab::adjustment_refusal(carried),
            (ImportKind::Float, Some(profile)) => {
                crate::psd_import_float::adjustment_refusal(layer, carried, profile)
            }
            _ => None,
        }
    }

    /// The body a record is built with, or why the document cannot hold the one it has.
    fn style<'b>(&self, body: &'b StyleBody, plane: (u32, u32)) -> Result<Kept<'b>, String> {
        let refused = |refusal: Option<String>| refusal.map_or(Ok(Kept::As(body)), Err);
        let made = |body: StyleBody| Kept::Made(Box::new(body));
        match self.kind {
            ImportKind::Byte | ImportKind::Cmyk => Ok(Kept::As(body)),
            ImportKind::Deep => refused(crate::psd_import16::style_refusal(body, plane)),
            ImportKind::Float => refused(crate::psd_import_float::style_refusal(body, plane)),
            ImportKind::Gray => {
                crate::psd_import_gray::kept_body(body, plane, self.float.is_some()).map(made)
            }
            ImportKind::Lab => crate::psd_import_lab::kept_body(body, plane).map(made),
        }
    }

    /// Tells every record of the walk.
    pub(crate) fn walk(
        &self,
        psd: &Psd,
        records: &GroupRecords<'_>,
        container: &Container<'_>,
    ) -> Walk {
        let canvas = (container.width, container.height);
        let mut walk = Walk::default();
        for (index, layer) in psd.layers().iter().enumerate() {
            let features = records.layer_features[index];
            let mut of = Walk::record(records.facts(index), layer.blend_mode(), features);
            of.bounds = records.layers[index].bounds;
            if let Some(carried) = records.carried(index) {
                let refusal = self.adjustment_refusal(layer, carried);
                if refusal.is_some() {
                    of.facts |= rules::REFUSED;
                }
                of.adjustment = walk.texts(&[carried.kind, refusal.as_deref().unwrap_or("")]);
            } else if let AdjustmentBody::Declined { key, kind, reason } =
                &records.adjustments[index]
            {
                of.facts |= DECLINED;
                let mut kind = *kind;
                if crate::psd_fill_layer::is_key(*key) {
                    of.facts |= FILL_KEY;
                    kind = crate::psd_fill_layer::kind_of(*key);
                }
                if *key == crate::psd_fill_layer::KEY {
                    of.facts |= PATTERN_KEY;
                }
                of.adjustment = walk.texts(&[kind, reason]);
            }
            if let Some(fill) = records.fill(index) {
                of.fill = walk.note(false, &Note::Fill(fill));
            }
            if !Fate::of(of.facts, self.kind).dropped() {
                let plane = crate::psd_import16::record_plane(records, index, canvas);
                let kept = self.style(&records.layer_styles[index], plane);
                walk.style(false, &mut of, kept);
                of.mask = walk.note(false, &Note::Mask(records.masks[index]));
            }
            walk.layers.push(of);
        }
        for (group, style) in records.groups.iter().zip(&records.group_styles) {
            let scene = if group.scene { SCENE } else { 0 };
            let mut of = Walk::record(scene, group.blend.to_c(), group.features);
            let kept = self.style(style, canvas);
            walk.style(true, &mut of, kept);
            of.mask = walk.note(true, &Note::Mask(group.mask));
            walk.groups.push(of);
        }
        walk
    }
}

// What the file is, as `psd_import_report.file_lines` takes it.
pub(crate) const TRANSLUCENT: u32 = 1;
pub(crate) const DUOTONE: u32 = 2;
pub(crate) const UNTAGGED: u32 = 4;
pub(crate) const NAMED: u32 = 8;
pub(crate) const PLAIN: u32 = 16;

/// The report's sentences about the file, `(losses, observations)`: its open's own, its profile's (`texts`), its merged alpha's,
/// its saved channels' and its colour samplers'.
pub(crate) fn file_lines(
    container: &Container<'_>,
    flags: u32,
    texts: [&str; 2],
) -> (Vec<String>, Vec<String>) {
    let (head, mut lines) = (container.head(), ReportLines::default());
    // A Lab file's saved channels are counted from its header.
    let spots =
        (ImportKind::of(container) != ImportKind::Lab).then(|| container.report_spot_records());
    let extra = spots.as_ref().map_or(0, |spots| spots.alpha as u64);
    let (said, split) = (texts.concat(), texts[0].len());
    lines.hear(|losses, observations| {
        blood::import_file_lines(
            &head,
            flags,
            extra,
            said.as_bytes(),
            split,
            losses,
            observations,
        )
    });
    if let Some(spots) = spots {
        if let Some(observation) = spots.observation() {
            lines.file_observation(observation);
        }
        spots
            .losses
            .into_iter()
            .for_each(|loss| lines.file_loss(loss));
    }
    lines.hear(|losses, observations| {
        blood::import_last_file_lines(&head, flags, container.resources, losses, observations)
    });
    lines.sentences()
}
