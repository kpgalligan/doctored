//! What the import report said of a file's records and of the file, as `core/src/psd_import.rs`, `core/src/psd_import16.rs` and
//! `core/src/psd_import_{float,gray,lab,cmyk}.rs` worded it before Blood took it (`blood/psd_import_report.blood`), over plain parts: the parity
//! tests' oracle. A record's own sentences are `psd_record_notes_oracle`'s.

use doctored_core::blood::probe_psd::BlendMode;
use doctored_core::blood::probe_psd_import::{Marks, PlainFolder, PlainRecord};
use doctored_core::blood::probe_psd_records::PlainNote;

use crate::psd_container_oracle::Container;
use crate::psd_feature_markers_oracle::FeatureMarkers;
use crate::psd_import_oracle::{
    admitted_blend, dissolved, gray_refuses, lab_refusal, map_psd_blend, typed_blend,
};
use crate::psd_import_words_oracle::MERGED_TRANSPARENCY;
use crate::psd_record_notes_oracle::{word, Record, ReportLines};

const FILL_KEYS: [&[u8; 4]; 3] = [b"PtFl", b"SoCo", b"GdFl"];

pub fn marks(of: &Marks) -> FeatureMarkers {
    let mut out = FeatureMarkers::default();
    for (key, body) in &of.blocks {
        out.block(key, body);
    }
    out.flags(of.flags, of.raster);
    out
}

fn is_empty(of: &PlainRecord) -> bool {
    let [top, left, bottom, right] = of.bounds;
    right == left && bottom == top
}

/// `GroupRecords::omitted`.
fn omitted(of: &PlainRecord) -> bool {
    is_empty(of)
        && marks(&of.marks).adjustment_key().is_some()
        && of.carried.is_none()
        && of.fill.is_none()
}

fn refusal(of: &PlainRecord) -> Option<&String> {
    of.carried
        .as_ref()
        .and_then(|(_, refusal)| refusal.as_ref())
}

/// What the gray and the Lab open dropped.
fn dropped(of: &PlainRecord) -> bool {
    omitted(of) || of.fill.is_some() || refusal(of).is_some()
}

fn fill_kind(of: &PlainNote) -> &'static str {
    let PlainNote::Fill(kind, ..) = of else {
        unreachable!("a fill's note");
    };
    [
        "Pattern Fill",
        "Gradient Fill",
        "Solid Color Fill",
        "Solid Color Fill",
    ][*kind]
}

/// Every line of the records' walk, then of the dividers and the deep folders. `relabelled` is a 32-bit RGB file's profile and the
/// built-in it is the twin of.
pub fn record_lines(
    container: &Container<'_>,
    layers: &[PlainRecord],
    groups: &[PlainRecord],
    relabelled: Option<(&str, &str)>,
    dividers: &Marks,
    deep: &[PlainFolder],
    title: fn(BlendMode) -> &'static str,
) -> ReportLines {
    let mut lines = ReportLines::default();
    let gray = container.color == 1 && matches!(container.depth, 8 | 16 | 32);
    let lab = container.color == 9 && matches!(container.depth, 8 | 16);
    let styled = container.color == 3 && container.depth == 8;
    let style = |of: &PlainRecord| of.style.clone().unwrap_or(PlainNote::MaskAbsent);
    for (index, of) in layers.iter().enumerate() {
        let record = Record::Layer(index);
        if let Some((kind, refusal)) = &of.carried {
            let refusal = if gray {
                refusal
                    .clone()
                    .map(|reason| ("a Grayscale document", reason))
            } else if lab {
                refusal
                    .clone()
                    .map(|reason| ("a Lab Color document", reason))
            } else {
                refusal
                    .clone()
                    .map(|reason| ("a 32-bit float document", reason))
            };
            if let Some((document, reason)) = refusal {
                let note = PlainNote::AdjustmentRefused((*kind).into(), document.into(), reason);
                word(record, &[note], &mut lines);
                continue;
            }
            let mut notes = vec![PlainNote::Adjustment(kind)];
            if styled {
                notes.push(style(of));
            }
            notes.push(of.mask.clone());
            word(record, &notes, &mut lines);
            continue;
        }
        if let Some(fill) = &of.fill {
            let refused = if gray {
                Some("a Grayscale document")
            } else if lab {
                Some("a Lab Color document")
            } else {
                None
            };
            if let Some(document) = refused {
                let note = PlainNote::FillRefused(fill_kind(fill).into(), document.into());
                word(record, &[note], &mut lines);
                continue;
            }
            let mut notes = vec![fill.clone()];
            if styled {
                notes.push(style(of));
            }
            notes.push(of.mask.clone());
            word(record, &notes, &mut lines);
            continue;
        }
        if omitted(of) {
            let note = match &of.declined {
                Some((key, _, reason)) if FILL_KEYS.contains(&key) => {
                    PlainNote::FillDeclined(*key, reason.clone())
                }
                Some((_, kind, reason)) => {
                    PlainNote::AdjustmentDeclined((*kind).into(), reason.clone())
                }
                _ => PlainNote::UnknownRecord,
            };
            word(record, &[note], &mut lines);
            continue;
        }
        let mut notes = Vec::new();
        if styled {
            notes.push(style(of));
        }
        notes.push(of.mask.clone());
        word(record, &notes, &mut lines);
        if is_empty(of) {
            lines.observation(
                record,
                "has no pixels; layered import creates it as an empty canvas-sized layer.".into(),
            );
            continue;
        }
        let [top, left, bottom, right] = of.bounds;
        if left < 0
            || top < 0
            || i64::from(right) > i64::from(container.width)
            || i64::from(bottom) > i64::from(container.height)
        {
            lines.observation(record, "extends outside the canvas; layered import retains its complete raster rectangle and signed offset.".into());
        }
    }
    if !groups.is_empty() {
        lines.file_observation(format!("{} layer groups detected. Folder opacity, visibility, open/closed state and recognized blend keys are retained within the supported nesting limit; unsupported group options can still change appearance.", groups.len()));
        for (index, group) in groups.iter().enumerate() {
            let record = Record::Group(index as u32 + 1);
            let mut notes = Vec::new();
            if styled {
                notes.push(style(group));
            }
            notes.push(group.mask.clone());
            word(record, &notes, &mut lines);
            if group.scene {
                lines.loss(
                    record,
                    "has a nonstandard scene subtype; layered import retains only the ordinary folder."
                        .into(),
                );
            }
        }
    }
    let nothing = groups.is_empty()
        && layers.iter().all(|of| {
            if gray || lab {
                dropped(of)
            } else {
                omitted(of)
            }
        });
    if nothing && !layers.is_empty() {
        lines.file_observation("Every layer record is an adjustment or fill layer with no pixels; Import Layers opens the stored composite as a single layer.".into());
    }
    mode_lines(container, layers, groups, relabelled, title, &mut lines);
    let records = (layers.iter().enumerate())
        .map(|(index, of)| (Record::Layer(index), of))
        .chain((1..).zip(groups).map(|(id, of)| (Record::Group(id), of)));
    for (record, of) in records {
        let (marker_losses, marker_observations) = marks(&of.marks).predicates();
        for predicate in marker_losses {
            lines.loss(record, predicate);
        }
        for predicate in marker_observations {
            lines.observation(record, predicate);
        }
    }
    let (divider_losses, divider_observations) = marks(dividers).predicates();
    for predicate in divider_losses {
        lines.file_loss(format!("PSD bounding-divider metadata {predicate}"));
    }
    for predicate in divider_observations {
        lines.file_observation(format!("PSD bounding-divider metadata {predicate}"));
    }
    let of = |&(id, parent, _, start): &PlainFolder| (id, ((parent > 0).then_some(parent), start));
    let mut dissolved_any = false;
    for id in dissolved(&deep.iter().map(of).collect()) {
        if !dissolved_any {
            dissolved_any = true;
            lines.file_loss(
                "Groups deeper than 10 levels are present; those extra folder rows are dissolved."
                    .into(),
            );
        }
        if deep.iter().any(|folder| folder.0 == id && folder.2 != 0) {
            lines.loss(Record::Group(id), "is locked and lies beyond the 10-level nesting limit; its folder row is dissolved and its locks are added to each layer it held.".into());
        }
    }
    lines
}

/// The per-mode lines: `cmyk_report_lines`, `gray_report_lines`, `lab_report_lines`, `typed_losses` and `float_report_lines`.
fn mode_lines(
    container: &Container<'_>,
    layers: &[PlainRecord],
    groups: &[PlainRecord],
    relabelled: Option<(&str, &str)>,
    title: fn(BlendMode) -> &'static str,
    lines: &mut ReportLines,
) {
    let deep = container.depth == 32;
    let layer_blend = |of: &PlainRecord| map_psd_blend(of.blend);
    let group_blend = |of: &PlainRecord| BlendMode::from_c(of.blend).unwrap();
    let style = |of: &PlainRecord, record: Record, document: &str, lines: &mut ReportLines| {
        let note = match &of.style {
            Ok(note) => note.clone(),
            Err(reason) => PlainNote::StyleRefused(document.into(), reason.clone()),
        };
        word(record, &[note], lines);
    };
    let groups = || (1..).zip(groups).map(|(id, of)| (Record::Group(id), of));
    let layers = || {
        layers
            .iter()
            .enumerate()
            .map(|(i, of)| (Record::Layer(i), of))
    };
    match (container.color, container.depth) {
        (4, _) => {
            for (record, of) in layers().filter(|(_, of)| !omitted(of)).chain(groups()) {
                style(of, record, "", lines);
            }
        }
        (1 | 9, _) => {
            let document = match (container.color, deep) {
                (9, _) => "a Lab Color document",
                (_, true) => "a 32-bit Grayscale document",
                _ => "a Grayscale document",
            };
            let kept = || layers().filter(|(_, of)| !dropped(of));
            for (record, of) in kept().chain(groups()) {
                style(of, record, document, lines);
            }
            let layered = kept().map(|(record, of)| (record, typed_blend(layer_blend(of), false)));
            let folders = groups().map(|(record, of)| (record, typed_blend(group_blend(of), true)));
            for (record, blend) in layered.chain(folders) {
                let blend = blend.unwrap_or(BlendMode::Normal);
                if container.color == 9 {
                    if let Some(reason) = lab_refusal(blend, title) {
                        lines.loss(
                            record,
                            format!(
                                "has the blend key {blend:?} ({reason}); it is imported as Normal."
                            ),
                        );
                    }
                } else if gray_refuses(blend, deep) {
                    lines.loss(
                        record,
                        format!("has the blend key {blend:?}, which {document} does not offer; it is imported as Normal."),
                    );
                }
            }
        }
        (_, 16) => {
            for (record, of) in layers().filter(|(_, of)| !omitted(of)).chain(groups()) {
                style(of, record, "a 16-bit document", lines);
            }
            for (record, of) in layers().filter(|(_, of)| !omitted(of)) {
                let blend = layer_blend(of);
                if typed_blend(blend, false).is_none() {
                    lines.loss(record, format!("has the blend key {blend:?}, which a 16-bit document cannot represent; it is imported as Normal."));
                }
            }
            for (record, of) in groups() {
                if typed_blend(group_blend(of), true).is_none() {
                    lines.loss(record, format!("has the blend key {:?}, which a 16-bit document cannot represent; it is imported as Normal.", group_blend(of)));
                }
            }
            lines.file_observation(
                "This file opens as a 16-bit document, including through Import Layers.".into(),
            );
        }
        (_, 32) => {
            const DOCUMENT: &str = "a 32-bit float document";
            let builds = |of: &PlainRecord| !omitted(of) && refusal(of).is_none();
            for (record, of) in layers().filter(|(_, of)| builds(of)) {
                style(of, record, DOCUMENT, lines);
                let blend = layer_blend(of);
                let kept = typed_blend(blend, false)
                    .filter(|mode| admitted_blend(*mode))
                    .unwrap_or(BlendMode::Normal);
                if kept != blend {
                    lines.loss(record, format!("has the blend key {blend:?}, which {DOCUMENT} cannot represent; it is imported as Normal."));
                }
            }
            for (record, of) in groups() {
                style(of, record, DOCUMENT, lines);
                let typed = typed_blend(group_blend(of), true);
                if !typed.is_some_and(|mode| mode == BlendMode::PassThrough || admitted_blend(mode))
                {
                    lines.loss(record, format!("has the blend key {:?}, which {DOCUMENT} cannot represent; it is imported as Normal.", group_blend(of)));
                }
            }
            lines.file_observation(
                "This file opens as a 32-bit float document, including through Import Layers."
                    .into(),
            );
            if let Some((file, builtin)) = relabelled {
                lines.file_observation(twin(file, builtin));
            }
        }
        _ => {}
    }
}

fn twin(file: &str, builtin: &str) -> String {
    format!("The embedded profile “{file}” is the linear (gamma 1.0) twin of {builtin} that a 32-bit PSD carries; the document takes {builtin}, and its float samples are unchanged.")
}

/// The sentences of the saved channels, as `psd_spot` answers them: how many are not kept, their losses and the kept ones' observation.
pub type Spots = (usize, Vec<String>, Option<String>);

/// The file's own lines: `cmyk_file_lines`, `gray_file_lines`, `lab_file_lines` and the RGB ones. `flags` and `texts` are the probe's.
pub fn file_lines(
    container: &Container<'_>,
    [translucent, duotone, untagged, named, plain]: [bool; 5],
    [first, second]: [&str; 2],
    (extra, spot_losses, spot_observation): Spots,
) -> (Vec<String>, Vec<String>) {
    let (mut losses, mut observations) = (Vec::new(), Vec::new());
    let samplers = container.color_samplers();
    let additional = |extra: usize| {
        format!("{extra} additional saved channels detected in the header; neither import choice retains them as editable channels.")
    };
    match (container.color, container.depth) {
        (4, _) => {
            observations.push("This file opens as a CMYK document, keeping its own ink and embedded CMYK profile, with either choice.".into());
            if !first.is_empty() {
                observations.push(first.into());
            }
            if translucent {
                observations.push(second.into());
            }
            if extra > 0 {
                losses.push(format!("{extra} additional saved channels (spot or alpha) detected in the header; the CMYK composite does not retain them."));
            }
            losses.extend(spot_losses);
            observations.extend(spot_observation);
            if let Ok(samplers) = samplers {
                let n = samplers.kept.len();
                if n > 0 {
                    losses.push(format!(
                        "{n} colour samplers are not imported into a CMYK document."
                    ));
                }
                losses.extend(
                    samplers
                        .losses
                        .into_iter()
                        .filter(|line| line.ends_with("not imported.")),
                );
            }
            return (losses, observations);
        }
        (9, 8 | 16) => {
            observations.push("This file opens as a Lab Color document, keeping its own L*a*b* values and declared depth, with either choice.".into());
            if named {
                observations.push(unused_profile(first));
            }
            if translucent {
                observations.push(MERGED_TRANSPARENCY.into());
            }
            let extra = container
                .channels
                .saturating_sub(3 + u16::from(container.merged_alpha));
            if extra > 0 {
                losses.push(additional(extra.into()));
            }
        }
        (1, 8 | 16 | 32) => {
            if named {
                if !duotone {
                    observations.push("This file opens as a Grayscale document, keeping its own gray values and declared depth, with either choice.".into());
                }
                observations.push(twin(first, second));
            } else if !duotone {
                observations.push("This file opens as a Grayscale document, keeping its own gray values, declared depth and embedded Gray profile, with either choice.".into());
            }
            if untagged {
                observations.push("The file has no usable embedded Gray profile; the working Gray (Color Settings) is assigned as it is opened.".into());
            }
            if translucent {
                observations.push(MERGED_TRANSPARENCY.into());
            }
            if extra > 0 {
                losses.push(additional(extra));
            }
            losses.extend(spot_losses);
            observations.extend(spot_observation);
        }
        _ => {
            if translucent {
                observations.push(MERGED_TRANSPARENCY.into());
            }
            if extra > 0 && matches!(container.color, 1 | 3) {
                losses.push(additional(extra));
            }
            losses.extend(spot_losses);
            observations.extend(spot_observation);
            if plain {
                observations.push("No embedded ICC profile was found; imported RGB values are explicitly assumed to be sRGB.".into());
            }
        }
    }
    if let Ok(samplers) = samplers {
        losses.extend(samplers.losses);
        observations.extend(samplers.observations);
    }
    (losses, observations)
}

pub fn unused_profile(name: &str) -> String {
    format!("The file's embedded profile \u{201c}{name}\u{201d} is not used: a Lab Color document's L*a*b* values are CIE D50 by definition.")
}
