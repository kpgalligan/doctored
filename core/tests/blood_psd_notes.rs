//! The PSD import report's sentences in `blood/` against the Rust they replaced (`common/psd_record_notes_oracle.rs`): every note of every
//! record, the labels of records that share a name, and the bullets their sentences join; and the Background record's decision and shape.

use doctored_core::blood::probe_psd_records::{self as live, Blocks, Named, PlainNote};
use doctored_core::style::Knockout;

use crate::psd_group_records_oracle::Walk;
use crate::psd_locks_oracle::background_body;
use crate::psd_record_inputs::{info, some_bytes, Record};
use crate::psd_record_notes_oracle::{self as notes, ReportLines};
use crate::psd_style_inputs as styles;
use crate::random_bits::Random;

const TYPES: [&str; 10] = [
    "drop_shadow",
    "inner_shadow",
    "outer_glow",
    "inner_glow",
    "bevel_emboss",
    "satin",
    "color_overlay",
    "gradient_overlay",
    "stroke",
    "pattern_overlay",
];

fn text(random: &mut Random) -> String {
    const TEXTS: [&str; 7] = [
        "",
        "a",
        "a 16-bit document",
        "é漢🎨",
        "$x ${y}",
        "a “b” c",
        "{z}\n",
    ];
    TEXTS[random.below(7)].into()
}

fn note(random: &mut Random) -> PlainNote {
    match random.below(14) {
        0 | 1 => {
            let mut style = styles::style(random);
            let fills = [0.0, 0.005, 0.015, 0.025, 0.5, 0.995, 1.0, 1.0 / 3.0];
            style.fill_opacity = if random.below(2) == 0 {
                fills[random.below(8)]
            } else {
                random.unit()
            };
            style.knockout = [Knockout::None, Knockout::Shallow, Knockout::Deep][random.below(3)];
            if random.below(2) == 0 {
                style.blend_if = Some(styles::blend_if(random, 8));
            }
            let names = (0..random.below(4))
                .map(|_| TYPES[random.below(10)])
                .collect();
            PlainNote::Style(style, names, std::array::from_fn(|_| random.below(2) == 0))
        }
        2 => PlainNote::StyleDeclined(text(random)),
        3 => PlainNote::StyleRefused(text(random), text(random)),
        4 => PlainNote::Adjustment(["Curves", "Hue/Saturation"][random.below(2)]),
        5 => PlainNote::AdjustmentRefused(text(random), text(random), text(random)),
        6 => PlainNote::AdjustmentDeclined(text(random), text(random)),
        7 => PlainNote::UnknownRecord,
        8 => {
            let losses = (0..random.below(3)).map(|_| text(random)).collect();
            PlainNote::Fill(
                random.below(4),
                random.below(3),
                random.below(2) == 0,
                losses,
            )
        }
        9 => PlainNote::FillDeclined(*[b"PtFl", b"SoCo", b"GdFl"][random.below(3)], text(random)),
        10 => PlainNote::FillRefused(text(random), text(random)),
        11 => [PlainNote::MaskAbsent, PlainNote::MaskFromPath][random.below(2)].clone(),
        12 => PlainNote::MaskDropped("mask outside default is not 0 or 255"),
        _ => PlainNote::Mask(random.below(2) == 0, random.below(2) == 0),
    }
}

/// A report of so many layers and folders, their names few and so often shared.
fn records(random: &mut Random) -> (Vec<u8>, Vec<String>, Vec<String>) {
    const NAMES: [&str; 6] = ["", "a", "ab", "é漢", "Layer", "“a” (1 of 2)"];
    let (layers, groups) = (random.below(9), random.below(5));
    let mut list = vec![Record::named("").divider(3); groups];
    let mut named = |list: &mut Vec<Record>, count: usize, folder: bool| {
        let mut names = Vec::new();
        for _ in 0..count {
            let name = NAMES[random.below(6)];
            let units: Vec<u16> = name.encode_utf16().collect();
            let mut body = (units.len() as u32).to_be_bytes().to_vec();
            body.extend(units.iter().flat_map(|u| u.to_be_bytes()));
            let r = Record::named("x").with(b"luni", body);
            list.push(if folder { r.divider(1) } else { r });
            names.insert(0, name.to_string());
        }
        names
    };
    let layer_names = named(&mut list, layers, false);
    let group_names = named(&mut list, groups, true);
    let bytes = info(&list, false).bytes;
    let view = Walk::read(&bytes, 1, ((9, 9), 0), false, 3)
        .unwrap()
        .metadata_psd();
    (view, layer_names, group_names)
}

#[test]
fn every_note_is_worded_and_every_bullet_joined_the_same() {
    let mut random = Random(41341);
    let (mut said, mut joined) = (0, 0);
    for round in 0..30_000 {
        let (view, layers, groups) = records(&mut random);
        let layer_names: Vec<&str> = layers.iter().map(String::as_str).collect();
        let group_names: Vec<&str> = groups.iter().map(String::as_str).collect();
        let record = |random: &mut Random| match random.below(3) {
            0 => None,
            // One record past the last is known by no name.
            1 => Some(Named::Group(1 + random.below(groups.len() + 1) as u32)),
            _ => Some(Named::Layer(random.below(layers.len() + 1))),
        };
        let lines: Vec<(Option<Named>, Vec<PlainNote>, String)> = (0..random.below(12))
            .map(|_| {
                let notes = (0..random.below(4)).map(|_| note(&mut random)).collect();
                (record(&mut random), notes, text(&mut random))
            })
            .collect();
        let mut want = ReportLines::default();
        for (record, list, sentence) in &lines {
            match record {
                None if list.is_empty() => want.file_loss(sentence.clone()),
                None => want.file_observation(sentence.clone()),
                Some(record) => notes::word((*record).into(), list, &mut want),
            }
        }
        let want = want.finish(&layer_names, &group_names);
        let got = live::report(&view, &lines).unwrap();
        assert_eq!(got, want, "round {round}: {lines:?}");
        said += got.0.len() + got.1.len();
        joined += got
            .0
            .iter()
            .chain(&got.1)
            .filter(|b| b.contains(" It "))
            .count();
        for record in [
            Named::Layer(0),
            Named::Group(1),
            Named::Layer(3),
            Named::Group(3),
        ] {
            let want = notes::label(&layer_names, &group_names, record.into());
            assert_eq!(live::label(&view, record).unwrap(), want);
        }
    }
    assert!(said > 100_000 && joined > 20_000, "{said} {joined}");
}

/// Every fill opacity a byte holds and ten thousand more, as a note rounds them.
#[test]
fn a_fill_opacity_is_rounded_the_same_in_words() {
    let mut random = Random(41342);
    let (view, ..) = records(&mut random);
    let bytes = (0..=255u8).map(|v| f32::from(v) / 255.0);
    let halves = (0..=200u8).map(|v| f32::from(v) / 200.0);
    let any: Vec<f32> = (0..10_000).map(|_| random.unit()).collect();
    for fill in bytes.chain(halves).chain(any) {
        let mut style = styles::style(&mut Random(1));
        style.fill_opacity = fill;
        let note = PlainNote::Style(style, Vec::new(), [true, false, false, false]);
        let lines = [(Some(Named::Layer(0)), vec![note], String::new())];
        let (_, said) = live::report(&view, &lines).unwrap();
        let want = format!("fill opacity {:.0} %", fill * 100.0);
        assert!(said[0].contains(&want), "{fill}: {said:?}");
    }
}

// ---------------------------------------------------------- the Background --

/// `core/src/psd_background.rs`' decision before Blood took it (`blood/psd_background.blood`).
fn decide(qualifies: bool, role: usize, reached: bool, writable: bool) -> usize {
    if !qualifies || role == 2 {
        return 0;
    }
    let wanted = role == 1 || reached;
    match (wanted && writable, reached) {
        (true, _) => 1,
        (false, true) => 2,
        (false, false) => 0,
    }
}

/// And its record's blocks.
fn shaped(channels: &[i16], mut blocks: Blocks, locks: u32) -> (Vec<i16>, u8, Blocks) {
    let lspf = (*b"lspf", background_body(locks).to_vec());
    match blocks.iter().position(|(key, _)| key == b"lspf") {
        Some(at) => blocks[at] = lspf,
        None => {
            let at = blocks
                .iter()
                .position(|(key, _)| key == b"lclr")
                .unwrap_or(blocks.len());
            blocks.insert(at, lspf);
        }
    }
    blocks.insert(0, (*b"lnsr", b"bgnd".to_vec()));
    let channels = channels.iter().copied().filter(|id| *id != -1).collect();
    (channels, 1, blocks)
}

#[test]
fn the_background_is_decided_and_shaped_the_same() {
    for choice in 0..24 {
        let (qualifies, reached, writable) = (choice & 1 != 0, choice & 2 != 0, choice & 4 != 0);
        let got = live::background_decide(qualifies, choice / 8, reached, writable);
        assert_eq!(
            got,
            decide(qualifies, choice / 8, reached, writable),
            "{choice}"
        );
    }
    let mut random = Random(41343);
    const KEYS: [&[u8; 4]; 5] = [b"lspf", b"lclr", b"luni", b"lyid", b"lfx2"];
    for _ in 0..5_000 {
        let blocks: Blocks = (0..random.below(6))
            .map(|_| (*KEYS[random.below(5)], some_bytes(&mut random, 4)))
            .collect();
        let channels = [-1, 0, 1, 2, -2];
        let channels = &channels[random.below(2)..random.below(4) + 2];
        let locks = random.below(16) as u32;
        let got = live::background_shape(channels, blocks.clone(), locks);
        assert_eq!(got, shaped(channels, blocks, locks));
    }
}
