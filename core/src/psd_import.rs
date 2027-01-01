//! PSD import preflight and explicit layered/stored-composite choices, for
//! all three layered containers: the report's `"format"` is the container's
//! own name (`PSD`, `PSB` or `TIFF`). A little-endian layered TIFF is
//! reported from its big-endian form
//! (`tiff_layers_order::big_endian_form`) under its own fingerprint. A
//! layered TIFF has no stored composite
//! here — `Container::composite` refuses it by name, so the report gives
//! `stored_composite_available: false` and mode 1 returns that sentence.
//! Reports separate parser-observed losses from general importer limitations;
//! the bounded folder-record walk adds verified group properties and losses.
//! Each record's sentences are worded by `psd_record_notes` in plain words,
//! every line of the walk and the importers goes into one
//! `psd_record_notes::ReportLines`, which names each record as the Layers
//! panel does and gives it one bullet per list, and the record codes the
//! sentences no longer name are the report's `record_codes`.
//! The saved-composite transparency note is added only when the decoded
//! merged alpha holds a sample below full.
//!
//! The byte importer and flat open still refuse 16-bit and name the typed path,
//! and refuse 32-bit naming the float path. A 32-bit RGB file reports
//! `import_precision` `"rgba32"`: its profile must pass
//! `psd_import_float::profile_refusal`, its stored composite is
//! `psd_import_float::composite32`, a carried Gradient or Pattern fill refuses
//! the layered choice (`psd_import_float::layered_refusal`), a carried
//! adjustment the float rules refuse (`psd_import_float::adjustment_refusal`)
//! gets the omission loss, and its other float losses and observation come
//! from `psd_import_report`.
//!
//! A CMYK file (colour mode 4, #1 phase 3) runs through the SAME record walk
//! with its own admission (`Container::cmyk_layered_admission`), profile
//! policy (`cmyk_io::psd_policy`), stored composite (`cmyk_admission` then
//! `cmyk_composite`), general limitations and report lines
//! (`psd_import_cmyk`); the RGB-only pieces — the layer-style sentences, the
//! 16-bit typed losses and the sRGB and white-matte observations — are
//! skipped for it. Every mode's report names the comps it narrows
//! (`psd_comps::report_losses`).
//!
//! A Grayscale file (colour mode 1) at 8, 16 or 32 bits (#1 phases 3a and
//! 3c) reports `import_precision` `"gray"`: the same walk through `parse_with`
//! with a decode-only Gray policy (`psd_import_gray::gray_policy` under Dot
//! Gain 20 %, since the report takes no working Gray; an unusable profile is
//! the common refusal), its own general limitations and report lines
//! (`psd_import_gray`, given the policy's twin at 32 bits for the float
//! rules), and the RGB layer-style and typed-loss lines skipped. A carried
//! adjustment the Gray table refuses, and every fill, gets the omission loss.
//! A 32-bit gray file's stored composite is `psd_import_float::composite32`.
//!
//! A Lab file (colour mode 9) at 8 or 16 bits (#1 Lab phase 3a) reports
//! `import_precision` `"lab"`: the same walk through `parse_with` with no
//! profile (a Lab file's embedded profile, when present, is unused and
//! named), its own admission (`psd_import_lab::lab_admission`, in place of
//! `support_refusal`, which refuses Lab), stored composite
//! (`psd_import_lab::lab_composite`), `layered_plan_bytes`, general
//! limitations and report lines (`psd_import_lab`), and the RGB layer-style
//! and typed-loss lines skipped. A carried adjustment the Lab table refuses,
//! and every fill, gets the omission loss; `"profile"` is null.
//!
//! A Duotone file (colour mode 8) at 8 or 16 bits (#1 Duotone phase 1b)
//! reports as the Gray file it stores (`Container::duotone_gray`,
//! `import_precision` `"gray"`) under its own name: `"color_mode"`
//! `"Duotone"`, its own first limitation first among the
//! general limitations, and every sentence that names a Grayscale document or
//! layer reworded (`psd_import_rules::duotone_worded`), whether or not its
//! specification reads. A readable one adds a first observation naming the
//! inks and `"duotone"` the normalized options; a specification
//! `duotone_ado` cannot read refuses both choices.
//!
//! The lines are told and heard through `psd_import_report`, and what a report of each mode always says is `psd_import_rules::import_words`';
//! both are worded in Blood. Here are the order of the admissions, the profiles and the report's JSON.

use std::hash::{Hash, Hasher};

use serde_json::{json, Value};

use crate::authored_color::AuthoredColors;
use crate::blood;
use crate::blood_host::Lists;
use crate::doc::DrDocument;
use crate::job_control::JobContext;
use crate::psd_container::Container;
use crate::psd_group_records::GroupRecords;
use crate::psd_import_report::{self as said, Importer};
use crate::psd_import_rules::{duotone_worded, import_words, ImportKind, OpenRefusal};
use crate::psd_layer_records::Psd;
use crate::psd_record_notes::ReportLines;

pub(crate) fn parse<'a>(
    bytes: &[u8],
    container: &Container<'a>,
) -> Result<(Psd, GroupRecords<'a>), String> {
    parse_with(bytes, container, None)
}

/// [`parse`], with a gray file's policy (#1 phase 3a): `Some` decodes its
/// layer styles' `Grsc` colours through that Gray profile
/// (`FxColours::Gray`, `GroupRecords::read`); `None` keeps every other read.
pub(crate) fn parse_with<'a>(
    bytes: &[u8],
    container: &Container<'a>,
    gray: Option<&crate::gray_document::GrayPolicy>,
) -> Result<(Psd, GroupRecords<'a>), String> {
    // The ONE colour conversion a carried layer style takes on the way in: a
    // style colour is authored sRGB, so the file's DOCUMENT numbers convert
    // back (`authored_color`). `None` for an sRGB file and for a LUT profile
    // that cannot convert both ways, whose numbers stay as stored — and for a
    // CMYK file, whose profile `Container::profile` does not read and whose
    // import carries no effect colour (#1 phase 3), and for a gray file,
    // whose Gray profile `Container::profile` does not read either (#1
    // phase 3a; its colours cross through `gray`), and for a Lab file, whose
    // document is the Lab twin and whose colours are `LbCl` (#1 Lab 3a).
    let profile = if matches!(container.color, 1 | 4 | 9) {
        None
    } else {
        container.profile()?
    };
    // A 32-bit file's linear twin of a built-in crosses its colours as that
    // built-in's OWN twin: the open relabels the document as
    // the built-in without converting a sample
    // (`psd_import_float::document_profile`), so its colour numbers take the
    // same relabel. Photoshop's recomputed twin sits up to 12/65536 off the
    // built-in's, and converting through it moved `fill_style32.psd`'s
    // `SoCo` 40.0000014 to 39.9997 on a re-save.
    let profile = match profile {
        Some(file) if container.depth == 32 => {
            let document = crate::psd_import_float::document_profile(std::sync::Arc::clone(&file));
            if std::sync::Arc::ptr_eq(&file, &document) {
                Some(file)
            } else {
                crate::icc::IccProfile::parse(&crate::icc_builtin::linear_twin(&document))
                    .map(std::sync::Arc::new)
                    .or(Some(file))
            }
        }
        other => other,
    };
    let colors = profile.as_deref().and_then(AuthoredColors::out_of_document);
    // The reverse, for a colour this crate DECODES as sRGB and must hand to
    // the document: today only the `phfl` Lab photo-filter colour.
    let to_document = profile.as_deref().and_then(AuthoredColors::into_document);
    // A CMYK file's (#1): an sRGB colour Photoshop wrote where the record
    // means ink (a `phfl` in RGB or Lab) goes through the file's own CMYK
    // profile, relative colorimetric with BPC (`cmyk_io::psd_policy`).
    let policy = if container.color == 4 {
        let depth = if container.depth == 16 {
            crate::cmyk_document::CmykDepth::Sixteen
        } else {
            crate::cmyk_document::CmykDepth::Eight
        };
        crate::cmyk_io::psd_policy(container, depth)
            .ok()
            .map(|(p, _)| p)
    } else {
        None
    };
    let leg = policy.as_ref().and_then(|policy| {
        crate::cmyk_color::RgbToCmyk::new(
            crate::icc::IccProfile::srgb(),
            &policy.profile,
            crate::cmyk_color::ConversionOptions::default(),
        )
        .ok()
    });
    let to_ink = |rgb: [u8; 3]| -> Option<[f32; 4]> {
        let ink = leg.as_ref()?.evaluate(rgb.map(|v| f64::from(v) / 255.0));
        Some(ink.map(|v| v as f32))
    };
    // The file's pattern table, which a Pattern Overlay's `Ptrn` resolves
    // through (`psd_patterns`): every `Patt`/`Pat2`/`Pat3` tail block's
    // records, in that order.
    let mut patterns = crate::psd_patterns::PatternTable::default();
    for key in [*b"Patt", *b"Pat2", *b"Pat3"] {
        if let Some(body) = container.tail_block(key) {
            patterns.extend(crate::psd_patterns::read_table(body));
        }
    }
    // Why a carried RGB `SoCo` cannot render in this file's profile,
    // decided once so the report and the byte walk agree; `None` on CMYK.
    let solid_refusal = crate::psd_fill_layer::solid_refusal(profile.as_deref());
    let records = GroupRecords::read(
        container.layer_info()?,
        container.sample_bytes(),
        crate::psd_paths::MaskRoom::of(container),
        container.kind.large(),
        container.color,
        colors.as_ref(),
        to_document.as_ref(),
        Some(&to_ink),
        &patterns,
        solid_refusal.as_deref(),
        gray,
    )?;
    records.admit(container, bytes.len(), profile.as_deref())?;
    let metadata = records.metadata_psd();
    let psd = Psd::from_bytes(&metadata)?;
    records.verify(&psd)?;
    Ok((psd, records))
}

/// Whether any pixel's alpha is below full: a saved composite's merged alpha
/// holds a translucent sample. An incomparable (NaN) float counts as below.
fn below_full<P>(pixels: &[P], scan: fn(&[P], &mut bool) -> i32) -> bool {
    let mut below = false;
    scan(pixels, &mut below);
    below
}

pub(crate) fn fingerprint(bytes: &[u8]) -> String {
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hash);
    format!("{:016x}", hash.finish())
}

pub(crate) fn report(original: &[u8], path: &str) -> Result<Value, String> {
    // A little-endian layered TIFF is read as its big-endian form
    // (`tiff_layers_order::big_endian_form`); the fingerprint stays the
    // file's own. A block that walk does not read is this report's error, so
    // the file opens flat.
    let converted = crate::tiff_layers_order::big_endian_form(original)
        .map_err(|e| OpenRefusal::Reason.of(path, &e))?;
    let bytes = converted.as_deref().unwrap_or(original);
    let read = Container::read(bytes).map_err(|e| OpenRefusal::Reason.of(path, &e))?;
    // A Bitmap file (colour mode 0, #1 Bitmap phase 1c) has its own report
    // (`bitmap_psd`): one 1-bit composite, no layers.
    // Neither walks a record, so neither has a record code.
    if read.color == 0 {
        let mut out = crate::bitmap_psd::import_report(&read, bytes, path)?;
        out["record_codes"] = json!([]);
        return Ok(out);
    }
    // An Indexed Color file (colour mode 2, #1) has its own report
    // (`indexed_psd`): one index plane and its table, no layered choice.
    if read.color == 2 {
        let mut out = crate::indexed_psd::import_report(&read, bytes, path)?;
        out["record_codes"] = json!([]);
        return Ok(out);
    }
    // A Duotone file (#1 Duotone phase 1b) reports as the Gray file it
    // stores (`Container::duotone_gray`), with its inks beside it.
    let duotone = read
        .duotone_gray()
        .is_some()
        .then(|| crate::duotone_files::container_inks(&read));
    let container = read.duotone_gray().unwrap_or(read);
    // A CMYK file (#1 phase 3) takes its own admission and profile policy
    // in place of `support_refusal` and `profile`, which are RGB/gray only.
    let kind = ImportKind::of(&container);
    let cmyk = kind == ImportKind::Cmyk;
    // A Grayscale file at 8, 16 or 32 bits (#1 phases 3a and 3c) opens as
    // a Gray document: its policy decodes its records, and its profile is not
    // `Container::profile`'s.
    let gray = kind == ImportKind::Gray;
    // A Lab file at 8 or 16 bits (#1 Lab phase 3a) opens as a Lab document:
    // its own admission, no profile, its own composite and lines.
    let lab = kind == ImportKind::Lab;
    // An RGB file at 32 bits opens as a float document, and an RGB or gray
    // file at 16 as a typed one; any other file at those depths is refused by
    // `support_refusal` and must not report a precision it cannot open as.
    let float = kind == ImportKind::Float;
    let duotone_refusal = duotone
        .as_ref()
        .and_then(|inks| inks.as_ref().err().cloned());
    let unsupported = if let Some(reason) = duotone_refusal {
        Some(reason)
    } else if cmyk {
        container.cmyk_layered_admission().err()
    } else if lab {
        crate::psd_import_lab::lab_admission(&container).err()
    } else {
        container.support_refusal()
    };
    let profile = if cmyk || gray || lab {
        Ok(None)
    } else {
        container.profile()
    };
    let gray_policy = gray.then(|| {
        crate::psd_import_gray::gray_policy(
            &container,
            crate::gray_working::GrayWorkingSpace::DotGain20,
        )
    });
    let policy = cmyk.then(|| {
        let depth = if container.depth == 16 {
            crate::cmyk_document::CmykDepth::Sixteen
        } else {
            crate::cmyk_document::CmykDepth::Eight
        };
        crate::cmyk_io::psd_policy(&container, depth)
    });
    // The float rules' profile of a 32-bit gray file: its policy's twin.
    let gray_twin = gray_policy
        .as_ref()
        .and_then(|p| p.as_ref().ok())
        .filter(|_| container.depth == 32)
        .map(|(p, _)| p.twin().clone());
    let gray_float = gray_twin.as_ref();
    let resolution = container.resolution();
    let color_refusal = match (&policy, &gray_policy) {
        (Some(policy), _) => policy.as_ref().err().cloned(),
        (None, Some(policy)) => policy.as_ref().err().cloned(),
        (None, None) => profile.as_ref().err().cloned().or_else(|| {
            // A float document's profile rule, on both choices.
            float
                .then(|| {
                    profile
                        .as_ref()
                        .ok()
                        .and_then(|p| crate::psd_import_float::profile_refusal(p.as_deref()))
                })
                .flatten()
        }),
    };
    let resolution_refusal = resolution.as_ref().err().cloned();
    let common_refusal = unsupported
        .or(color_refusal.clone())
        .or(resolution_refusal.clone());
    let parsed = if common_refusal.is_none() {
        Some(parse_with(
            bytes,
            &container,
            gray_policy
                .as_ref()
                .and_then(|p| p.as_ref().ok())
                .map(|(p, _)| p),
        ))
    } else {
        None
    };
    // Only availability and translucency are reported here, so the composite
    // is decoded at the file's own depth, its merged alpha read (`Ok(true)`
    // when a sample is below full) and the samples discarded; a 16-bit
    // file's preview is `composite16`, a CMYK file's `cmyk_composite` behind
    // its own admission (a TIFF has none here), whose merged alpha
    // `merged_alpha_translucent` reads once its samples are freed.
    let composite: Option<Result<bool, String>> = if cmyk {
        Some(
            container
                .cmyk_admission()
                .and_then(|()| match &color_refusal {
                    Some(refusal) => Err(refusal.clone()),
                    None => Ok(()),
                })
                .and_then(|()| match &resolution_refusal {
                    Some(refusal) => Err(refusal.clone()),
                    None => Ok(()),
                })
                .and_then(|()| container.cmyk_composite())
                .map(|samples| {
                    drop(samples);
                    crate::psd_import_cmyk::merged_alpha_translucent(&container).unwrap_or(true)
                }),
        )
    } else if lab {
        common_refusal.is_none().then(|| {
            crate::psd_import_lab::lab_composite(&container)
                .map(|pixels| below_full(&pixels, blood::import_below_full16))
        })
    } else if common_refusal.is_none() {
        Some(if container.depth == 16 {
            container
                .composite16()
                .map(|pixels| below_full(&pixels, blood::import_below_full16))
        } else if container.depth == 32 {
            // A 32-bit RGB or gray file (#1 phase 3c).
            crate::psd_import_float::composite32(&container)
                .map(|pixels| below_full(&pixels, blood::import_below_full32))
        } else {
            container.composite().map(|image| {
                let pixels = image.as_flat_samples().samples.as_chunks().0;
                below_full(pixels, blood::import_below_full8)
            })
        })
    } else {
        None
    };
    let translucent_composite = matches!(composite, Some(Ok(true)));
    let mut observations = Vec::<String>::new();
    let mut losses = Vec::<String>::new();
    let mut layered_plan_bytes = None;
    let mut layer_count = None;
    let mut group_count = None;
    let mut float_refusal = None;
    if let Some(Ok((psd, records))) = parsed.as_ref() {
        layer_count = Some(psd.layers().len());
        group_count = Some(psd.groups().len());
        // Every line of the walk and the importers' lines, named and joined
        // per record by `finish` (`psd_record_notes`).
        let mut lines = ReportLines::default();
        // A 32-bit file's document profile, for the float rules' adjustment
        // refusal: the file's profile (or sRGB) as the open relabels it.
        let file = profile.as_ref().ok().and_then(Clone::clone);
        let file = file.unwrap_or_else(crate::icc::IccProfile::srgb);
        let document =
            float.then(|| crate::psd_import_float::document_profile(std::sync::Arc::clone(&file)));
        let importer = Importer {
            kind,
            float: document.as_ref().or(gray_float),
        };
        let relabelled = document
            .as_ref()
            .filter(|document| !std::sync::Arc::ptr_eq(&file, document))
            .map(|document| (file.name(), document.name()));
        importer
            .walk(psd, records, &container)
            .say(&container, relabelled, &mut lines);
        layered_plan_bytes = match kind {
            ImportKind::Cmyk => {
                crate::psd_import_cmyk::layered_plan(&container, records, bytes.len()).ok()
            }
            ImportKind::Lab => {
                crate::psd_import_lab::layered_plan(&container, records, bytes.len()).ok()
            }
            _ => None,
        }
        .map(|(retained, scratch)| retained.saturating_add(scratch));
        if float {
            float_refusal = crate::psd_import_float::layered_refusal(psd, records);
        }
        // Layer comps (resource 1065 and each record's `cmls`), which every
        // layered open imports (`psd_comps`).
        for loss in crate::psd_comps::report_losses(&container, records) {
            lines.file_loss(loss);
        }
        let folders = crate::psd::folders(psd, records);
        lines.hear(|losses, observations| {
            let dividers = [records.divider_features];
            blood::import_last_lines(&dividers, &folders, losses, observations)
        });
        (losses, observations) = lines.finish(psd);
    }
    let flag = |on: bool, flag: u32| if on { flag } else { 0 };
    let mut flags = flag(translucent_composite, said::TRANSLUCENT);
    let mut texts = [String::new(), String::new()];
    match (&policy, &gray_policy) {
        (Some(policy), _) => {
            let sentence = policy
                .as_ref()
                .ok()
                .and_then(|(_, sentence)| sentence.clone());
            texts = [
                sentence.unwrap_or_default(),
                crate::cmyk_io::MERGED_ALPHA.into(),
            ];
        }
        (None, Some(policy)) => {
            let policy = policy.as_ref().ok();
            let untagged = policy.is_some_and(|(_, sentence)| sentence.is_some());
            let names = crate::psd_import_gray::relabelled(&container, policy);
            flags |= flag(duotone.is_some(), said::DUOTONE) | flag(untagged, said::UNTAGGED);
            if let Some((file, built_in)) = names {
                flags |= said::NAMED;
                texts = [file, built_in];
            }
        }
        (None, None) if lab => {
            if let Some(name) = crate::psd_import_lab::unused_profile(&container) {
                flags |= said::NAMED;
                texts[0] = name;
            }
        }
        (None, None) => flags |= flag(matches!(profile, Ok(None)), said::PLAIN),
    }
    let (file_losses, file_observations) =
        said::file_lines(&container, flags, texts.each_ref().map(String::as_str));
    losses.extend(file_losses);
    observations.extend(file_observations);
    // Resources 1025 and 2000–2997: every importer carries the paths on both
    // choices (`psd_paths`), so their sentences are the file's too.
    losses.extend(crate::psd_paths::file_paths(&container).1);
    let mut layer_error = common_refusal
        .clone()
        .or_else(|| parsed.as_ref().and_then(|p| p.as_ref().err().cloned()))
        .or(float_refusal);
    let composite_error = if cmyk {
        composite.as_ref().and_then(|p| p.as_ref().err().cloned())
    } else {
        common_refusal.or_else(|| composite.as_ref().and_then(|p| p.as_ref().err().cloned()))
    };
    // Nothing at all would be retained — an empty layer section, or a file
    // whose every record is an omitted adjustment/fill layer — so the layered
    // choice IS the stored composite and takes its availability.
    let retains_nothing = match parsed.as_ref() {
        Some(Ok((psd, records))) if gray => {
            crate::psd_import_gray::imports_nothing(psd, records, gray_float)
        }
        Some(Ok((psd, records))) if lab => crate::psd_import_lab::imports_nothing(psd, records),
        Some(Ok((_, records))) => records.retains_nothing(),
        _ => false,
    };
    if layer_error.is_none() && retains_nothing {
        layer_error = composite_error.clone();
    }
    let profile_name = match (&policy, &gray_policy) {
        (Some(policy), _) => policy.as_ref().ok().map(|(p, _)| p.name().to_string()),
        // An untagged gray file names no profile: the working Gray is the
        // open's.
        (None, Some(policy)) => policy
            .as_ref()
            .ok()
            .filter(|(_, untagged)| untagged.is_none())
            .map(|(p, _)| p.name().to_string()),
        (None, None) => profile.ok().flatten().map(|p| p.name().to_string()),
    };
    // The record codes the sentences no longer carry (`psd_record_notes`).
    let record_codes = match parsed.as_ref() {
        Some(Ok((psd, records))) => crate::psd_record_notes::record_codes(psd, records),
        _ => json!([]),
    };
    let words = import_words(kind, duotone.is_some());
    let color_mode = match duotone {
        // A Duotone file's report names the Duotone document it opens as,
        // whether or not its specification reads: its own first limitation,
        // and every Gray sentence reworded (`duotone_worded`).
        Some(_) => {
            for list in [&mut losses, &mut observations] {
                for text in list {
                    *text = duotone_worded(std::mem::take(text));
                }
            }
            layer_error = layer_error.map(duotone_worded);
            "Duotone".to_string()
        }
        None => container.color_name(),
    };
    let composite_error = match duotone {
        Some(_) => composite_error.map(duotone_worded),
        None => composite_error,
    };
    // Only a readable specification names its inks; an unreadable one
    // refuses both choices.
    let inks = duotone.as_ref().and_then(|inks| inks.as_ref().ok());
    if let Some(inks) = inks {
        let name = inks.type_name();
        let sentence = Lists::text(|context| blood::import_duotone_inks(name.as_bytes(), context));
        observations.insert(0, sentence);
    }
    let mut out = json!({
        "format": container.kind.name(), "path": path, "source_fingerprint": fingerprint(original), "width": container.width, "height": container.height,
        "depth": container.depth, "color_mode": color_mode,
        "import_precision": words.precision,
        "layer_count": layer_count, "group_count": group_count,
        "layered_available": layer_error.is_none(), "layered_refusal": layer_error,
        "layered_note": words.layered_note,
        "stored_composite_available": composite_error.is_none(), "stored_composite_refusal": composite_error,
        "stored_composite_note": words.composite_note,
        "verified_losses": losses, "observations": observations, "record_codes": record_codes,
        "general_limitations": words.limitations,
        "profile": profile_name,
        "resolution": resolution.ok().flatten().map(|r| json!({"x": r.x, "y": r.y})),
        "metadata_captured": false,
        "requires_explicit_choice": true
    });
    if cmyk || lab {
        // The layered open's plan (`psd_import_cmyk::layered_plan`,
        // `psd_import_lab::layered_plan`): what the host admits Import
        // Layers against.
        out["layered_plan_bytes"] = json!(layered_plan_bytes);
    }
    if let Some(inks) = inks {
        out["duotone"] = inks.to_json();
    }
    Ok(out)
}

/// 0 imports the supported layer subset; 1 opens only the saved composite.
/// A layered decode error is never replaced with a composite implicitly.
/// `job` is checked before the parse, per imported record and before the
/// composite decode; a cancel answers exactly `operation cancelled`.
pub(crate) fn open(
    bytes: &[u8],
    path: &str,
    mode: i32,
    job: JobContext<'_>,
) -> Result<DrDocument, String> {
    crate::cancel_io::settle(job, open_checked(bytes, path, mode, job))
}

fn open_checked(
    bytes: &[u8],
    path: &str,
    mode: i32,
    job: JobContext<'_>,
) -> Result<DrDocument, String> {
    job.check()?;
    let container = Container::read(bytes).map_err(|e| OpenRefusal::Reason.of(path, &e))?;
    if let Some(reason) = container.support_refusal() {
        return Err(OpenRefusal::Reason.of(path, &reason));
    }
    if container.depth == 16 {
        // Never a silent depth conversion: the typed importer owns this file.
        return Err(OpenRefusal::Deep.of(path, ""));
    }
    if container.depth == 32 {
        // …and the float importer owns this one.
        return Err(OpenRefusal::Float.of(path, ""));
    }
    container
        .profile()
        .map_err(|e| OpenRefusal::Reason.of(path, &e))?;
    let composite = || {
        job.check()?;
        container
            .composite()
            .map_err(|e| OpenRefusal::Reason.of(path, &e))
    };
    let doc = match mode {
        0 => {
            let (psd, records) =
                parse(bytes, &container).map_err(|e| OpenRefusal::Inspect.of(path, &e))?;
            job.check()?;
            if records.retains_nothing() {
                DrDocument::from_pixels(composite()?)
            } else {
                crate::psd::import_layers(&psd, &records, &container, path, job)?
            }
        }
        1 => DrDocument::from_pixels(composite()?),
        _ => return Err(OpenRefusal::Mode.of(path, "")),
    };
    job.check()?;
    container
        .tag(doc)
        .map_err(|e| OpenRefusal::Reason.of(path, &e))
}
