//! The PSD import report names each record as the Layers panel shows it and
//! gives one record ONE bullet per list, through `dr_psd_import_report`:
//! a layer is “name”, a folder The group “name”, and only records of the same
//! kind and name are told apart, counted from 1 in the panel's top-first
//! order; a record's sentences in one list join into one bullet.
//!
//! Oracles: Photoshop's own files (`common::psd_photoshop`) and a classic PSD
//! built here from Adobe's tables (`psd_mask_fixture`); the expected words
//! are the report's own sentences, never a golden file.
use crate::common;
use crate::psd_mask_fixture::{block, fixture, Record};
use common::psd_photoshop::{fixture as photoshop, import_report, strings};
use serde_json::Value;
use tempfile::TempDir;

/// The opening `“name”` of a bullet that names a layer, or `None`.
fn quoted(text: &str) -> Option<&str> {
    let rest = text.strip_prefix('\u{201c}')?;
    let end = rest.find('\u{201d}')?;
    Some(&text[..'\u{201c}'.len_utf8() + end + '\u{201d}'.len_utf8()])
}

/// No bullet holds the old numbered label, and no layer name opens two
/// bullets of one list.
fn one_bullet_per_layer(name: &str, report: &Value) {
    for key in ["verified_losses", "observations"] {
        let items = strings(report, key);
        let mut seen = Vec::new();
        for item in &items {
            assert!(!item.contains("(\u{201c}"), "{name} {key}: {item}");
            if let Some(label) = quoted(item) {
                assert!(
                    !seen.contains(&label),
                    "{name} {key}: two {label} bullets: {report}"
                );
                seen.push(label);
            }
        }
    }
}

#[test]
fn photoshops_16_bit_layers_are_named_alone_with_one_bullet_each() {
    // At 16 bits Photoshop wrote the Curves record's mask; at 8 it wrote
    // none, so there the bullet joins the record's metadata sentences.
    for (file, joined) in [
        ("source.psd", " It has unrestricted default Blend If ranges"),
        ("source16.psd", " It keeps its mask"),
    ] {
        let report = import_report(&photoshop("depth16", file));
        one_bullet_per_layer(file, &report);
        let observations = strings(&report, "observations");
        let curves: Vec<_> = observations
            .iter()
            .filter(|o| o.starts_with("\u{201c}Curves\u{201d} "))
            .collect();
        assert_eq!(curves.len(), 1, "{file}: {report}");
        assert!(
            curves[0].starts_with("\u{201c}Curves\u{201d} is a Photoshop Curves adjustment layer;"),
            "{file}: {}",
            curves[0]
        );
        assert!(curves[0].contains(joined), "{file}: {}", curves[0]);
    }
}

#[test]
fn an_adjustment_layers_effects_join_its_bullet() {
    let report = import_report(&photoshop("adjustment_styles", "a6_rgb8.psd"));
    one_bullet_per_layer("a6_rgb8.psd", &report);
    let name = report["record_codes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|code| code["key"] == "nvrt")
        .and_then(|code| code["name"].as_str())
        .unwrap_or_else(|| panic!("no Invert record code: {report}"))
        .to_string();
    let opening = format!("\u{201c}{name}\u{201d} ");
    let bullets: Vec<_> = strings(&report, "observations")
        .into_iter()
        .filter(|o| o.starts_with(&opening))
        .collect();
    assert_eq!(bullets.len(), 1, "{report}");
    assert!(
        bullets[0].contains("is a Photoshop Invert adjustment layer"),
        "{}",
        bullets[0]
    );
    assert!(
        bullets[0].contains("has Photoshop layer effects (Drop Shadow"),
        "{}",
        bullets[0]
    );
}

#[test]
fn equal_names_are_counted_from_the_top_and_a_records_losses_join() {
    let record = |name: &'static str, blocks: Vec<u8>| {
        let mut record = Record::raster([0, 0, 1, 2], &[11, 29, 47, 255, 101, 151, 199, 0], false);
        record.name = name;
        record.blocks = blocks;
        record
    };
    let typed = || block(b"TySh", &[255; 4]);
    let solo = [typed(), block(b"SoLd", &[255; 4])].concat();
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("twins.psd");
    std::fs::write(
        &path,
        fixture(
            &[
                record("Twin", typed()),
                record("Solo", solo),
                record("Twin", typed()),
            ],
            [2, 1],
            false,
        ),
    )
    .unwrap();
    let report = import_report(&path);
    let losses = strings(&report, "verified_losses");
    assert_eq!(losses.len(), 3, "{report}");
    assert!(
        losses[0].starts_with("\u{201c}Twin\u{201d} (1 of 2 from the top) has text/type"),
        "{report}"
    );
    assert!(
        losses[1].starts_with("\u{201c}Solo\u{201d} has text/type"),
        "{report}"
    );
    assert!(
        losses[1].contains(" It has placed/smart-object"),
        "{report}"
    );
    assert!(
        losses[2].starts_with("\u{201c}Twin\u{201d} (2 of 2 from the top) has text/type"),
        "{report}"
    );
}
