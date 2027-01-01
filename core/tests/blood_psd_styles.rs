//! A PSD's layer effects and blending options in `blood/` against the Rust they replaced (`common/psd_layer_effects_oracle.rs`,
//! `psd_layer_effects_fx_oracle.rs`, `psd_contour_oracle.rs`, `psd_pattern_fill_oracle.rs`): every effect, blend, unit, contour, gradient
//! and pattern in every colour mode, whole, odd, cut at every length and with every byte spoilt; every style written, byte for byte, and
//! read back; and every effects body of the fixtures.

use doctored_core::blood::probe_psd as trees;
use doctored_core::blood::probe_psd_records::{stamped, Layered};
use doctored_core::blood::probe_psd_styles::{self as live, FxColours, Record, Table};
use doctored_core::doc_comps::{CompAppearance, CompCaptures, LayerComp, LayerCompEntry};
use doctored_core::style::{GlobalLight, LayerStyle};

use crate::psd_comp_records_replaced_oracle as comps;
use crate::psd_comps_oracle::stamp_records;
use crate::psd_descriptor_oracle::{self, Descriptor, Item};
use crate::psd_layer_effects_oracle::{self as oracle, RecordStyle, StyleBody};
use crate::psd_patterns_oracle::{read_table, PatternTable};
use crate::psd_style_inputs::{self as inputs, framed, Reads, Spaces};
use crate::random_bits::Random;
use crate::tiff_inputs::spoil;

/// The same pattern table each way.
struct Tables {
    live: Table,
    oracle: PatternTable,
}

fn tables(bodies: &[Vec<u8>]) -> Tables {
    let parts: Vec<&[u8]> = bodies.iter().map(Vec::as_slice).collect();
    let mut oracle = PatternTable::default();
    for body in bodies {
        oracle.entries.extend(read_table(body).entries);
    }
    Tables {
        live: live::read_tables(&parts),
        oracle,
    }
}

/// What a record carries, in words: a style's numbers as its `Debug` has them, every bit of them.
fn shown(style: &LayerStyle, effects: &[&str], kept: [bool; 4]) -> String {
    format!("{effects:?} {kept:?} {} {style:?}", style.to_json())
}

/// A record's style each way; answers 0 for none, 1 for a carried one and 2 for a declined one.
fn same(record: Record<'_>, tables: &Tables, colours: FxColours<'_>, note: &str) -> usize {
    let got = live::decode(record, &tables.live, colours)
        .map(|carried| carried.map(|(style, effects, kept)| shown(&style, &effects, kept)));
    let want = match oracle::decode(
        RecordStyle {
            effects: record.effects,
            fill: record.fill,
            ranges: record.ranges,
            stacked: record.stacked,
            knockout: record.knockout,
            interior: record.interior,
            reference: record.reference,
            top_left: record.top_left,
            patterns: &tables.oracle,
        },
        colours,
    ) {
        StyleBody::Absent => Ok(None),
        StyleBody::Carried(c) => {
            let kept = [c.fill, c.ranges, c.knockout, c.interior];
            Ok(Some(shown(&c.style, &c.effects, kept)))
        }
        StyleBody::Declined { reason } => Err(reason),
    };
    assert_eq!(got, want, "{note}");
    match got {
        Ok(None) => 0,
        Ok(Some(_)) => 1,
        Err(_) => 2,
    }
}

fn with_effects(body: &[u8]) -> Record<'_> {
    Record {
        effects: Some(body),
        ..Record::default()
    }
}

/// An `fxrp` body: none, a short one, or a point anywhere.
fn reference(random: &mut Random) -> Option<Vec<u8>> {
    const FAR: [f64; 8] = [
        0.0,
        -7.5,
        3.499,
        f64::NAN,
        f64::INFINITY,
        -1e300,
        9.3e18,
        4.3e9,
    ];
    let mut body = Vec::new();
    for _ in 0..2 {
        body.extend(FAR[random.below(FAR.len())].to_be_bytes());
    }
    match random.below(4) {
        0 => None,
        1 => Some(body[..random.below(17)].to_vec()),
        _ => Some(body),
    }
}

#[test]
fn records_read_the_same_style_whatever_they_hold() {
    let (spaces, tables) = (Spaces::new(false), tables(&inputs::table()));
    let mut random = Random(41201);
    let mut met = [[0; 3]; 3];
    for round in 0..36_000 {
        let odd = [0, 90, 12][round % 3];
        let mut reads = Reads::new(random.next(), odd, inputs::mode_of(round));
        let effects = framed(reads.effects());
        let stacked = (random.below(4) == 0).then(|| framed(reads.effects()));
        // A body of one byte and three zeros, or of any four, or cut.
        let mut word = |values: &[u8]| {
            let mut body = vec![values[random.below(values.len())], 0, 0, 0];
            match random.below(12) {
                0 => body[1 + random.below(3)] = 1,
                1 => body.truncate(random.below(4)),
                2 => body.push(0),
                _ => {}
            }
            (random.below(3) == 0).then_some(body)
        };
        let fill = word(&[0, 1, 127, 128, 254, 255]);
        let knockout = word(&[0, 1, 2, 3, 255]);
        let interior = word(&[0, 1, 2]);
        let mut ranges = [0, 0, 255, 255].repeat([0, 10, 10, 12][random.below(4)]);
        for _ in 0..random.below(4) {
            if !ranges.is_empty() {
                let at = random.below(ranges.len());
                ranges[at] = random.next() as u8;
            }
        }
        if random.below(20) == 0 {
            ranges.pop();
        }
        let point = reference(&mut random);
        let corner = [0, -5, 40, i32::MAX, i32::MIN];
        let record = Record {
            effects: (random.below(8) != 0).then_some(&effects[..]),
            fill: fill.as_deref(),
            ranges: &ranges,
            stacked: stacked.as_deref(),
            knockout: knockout.as_deref(),
            interior: interior.as_deref(),
            reference: point.as_deref(),
            top_left: (corner[random.below(5)], corner[random.below(5)]),
        };
        let colours = spaces.colours(&mut random, inputs::mode_of(round));
        met[round % 3][same(record, &tables, colours, &format!("round {round}"))] += 1;
    }
    // Well-formed records are carried, slightly odd ones either, and very odd ones mostly declined.
    assert!(
        met[0][1] > 5_000 && met[1][1] > 1_500 && met[1][2] > 3_000,
        "{met:?}"
    );
    assert!(met[2][1] > 200 && met[2][2] > 7_000, "{met:?}");
}

/// Every effect alone, so that each one's keys are met whole and odd.
#[test]
fn every_effect_reads_the_same_alone() {
    let (spaces, tables) = (Spaces::new(false), tables(&inputs::table()));
    let mut random = Random(41202);
    const KEYS: [&[u8]; 10] = [
        b"DrSh",
        b"IrSh",
        b"OrGl",
        b"IrGl",
        b"ebbl",
        b"ChFX",
        b"SoFi",
        b"GrFl",
        b"FrFX",
        b"patternFill",
    ];
    for key in KEYS {
        let mut met = [0; 3];
        for round in 0..9_000 {
            let mut reads = Reads::new(
                random.next(),
                [0, 150, 25][round % 3],
                inputs::mode_of(round / 3),
            );
            let body = framed(vec![(key.to_vec(), reads.effect(key))]);
            let point = reference(&mut random);
            let record = Record {
                reference: point.as_deref(),
                ..with_effects(&body)
            };
            let colours = spaces.colours(&mut random, inputs::mode_of(round / 3));
            met[same(record, &tables, colours, &format!("{round}"))] += 1;
        }
        let key = String::from_utf8_lossy(key);
        assert!(met[1] > 2_000 && met[2] > 400, "{key} {met:?}");
    }
}

#[test]
fn a_record_reads_the_same_cut_anywhere_and_with_any_byte_spoilt() {
    let (spaces, tables) = (Spaces::new(false), tables(&inputs::table()));
    let mut random = Random(41203);
    let (mut met, mut bytes) = ([0; 3], 0);
    const KEYS: [&[u8]; 6] = [b"DrSh", b"OrGl", b"ebbl", b"GrFl", b"FrFX", b"patternFill"];
    for round in 0..18 {
        let key = KEYS[round % KEYS.len()];
        // One that reads whole.
        let (body, mode) = loop {
            let mut reads = Reads::new(random.next(), 0, inputs::mode_of(random.below(16)));
            let body = framed(vec![(key.to_vec(), reads.effect(key))]);
            let colours = spaces.colours(&mut random, reads.mode);
            if body.len() < 2600 && same(with_effects(&body), &tables, colours, "") == 1 {
                break (body, reads.mode);
            }
        };
        bytes += body.len();
        let colours = spaces.colours(&mut random, mode);
        for end in 0..body.len() {
            let note = format!("cut at {end}");
            met[same(with_effects(&body[..end]), &tables, colours, &note)] += 1;
        }
        for at in 0..body.len() {
            for value in [0, 255, body[at] ^ 1, body[at] ^ 0x20, random.next() as u8] {
                let mut spoilt = body.clone();
                spoilt[at] = value;
                let note = format!("{at} made {value}");
                met[same(with_effects(&spoilt), &tables, colours, &note)] += 1;
            }
        }
    }
    assert!(
        bytes > 15_000 && met.iter().all(|&n| n > 5_000),
        "{bytes} {met:?}"
    );
}

#[test]
fn spoilt_records_read_the_same() {
    let (spaces, tables) = (Spaces::new(false), tables(&inputs::table()));
    let mut random = Random(41204);
    let mut met = [0; 3];
    for round in 0..9_000 {
        let mut reads = Reads::new(random.next(), 200, inputs::mode_of(round));
        let body = framed(reads.effects());
        for _ in 0..25 {
            let mut spoilt = body.clone();
            spoil(&mut random, &mut spoilt);
            let colours = spaces.colours(&mut random, inputs::mode_of(round));
            met[same(with_effects(&spoilt), &tables, colours, "")] += 1;
        }
    }
    assert!(met.iter().all(|&n| n > 10_000), "{met:?}");
}

// ---------------------------------------------------------------- the comps --

/// A record's comp settings of one entry, at a fill of so many percent and with the style `effects` when there is one.
fn settings(fill: f64, effects: Option<&Descriptor>) -> Vec<u8> {
    let setting = comps::Setting {
        comps: vec![1],
        enabled: true,
        offset: None,
        blend: Some((100.0, fill, trees::BlendMode::Normal)),
        effects: effects.map(|d| d.items.clone()),
    };
    comps::write_shmd(1, (0.0, 0.0), vec![setting])
}

#[test]
fn a_comps_recorded_style_reads_the_same() {
    let (spaces, tables) = (Spaces::new(false), tables(&inputs::table()));
    let mut random = Random(41205);
    let mut met = [0; 3];
    const FILLS: [f64; 9] = [
        100.0,
        100.000_001,
        99.999_9,
        0.0,
        50.0,
        -3.0,
        1e300,
        f64::NAN,
        33.3,
    ];
    for round in 0..12_000 {
        let mut reads = Reads::new(
            random.next(),
            [0, 90, 12][round % 3],
            inputs::mode_of(round),
        );
        let d = Descriptor {
            class: b"null".to_vec(),
            items: reads.effects(),
        };
        let held = random.below(10) != 0;
        let fill = FILLS[random.below(FILLS.len())];
        let colours = spaces.colours(&mut random, inputs::mode_of(round));
        let body = settings(fill, held.then_some(&d));
        let got = live::comp_chain(&body, colours, &tables.live);
        let want = comps::chain(&body, |lefx, fill| {
            oracle::comp_style(lefx, fill, colours, &tables.oracle)
        });
        if !fill.is_finite() {
            // No such fill reaches a style.
            assert_eq!(got.err(), want.err());
            continue;
        }
        let only = "a chain of one state";
        let got = got.unwrap().expect(only).remove(0).style;
        let want = want.unwrap().expect(only).remove(0).style;
        met[match &got {
            Ok(None) => 0,
            Ok(Some(_)) => 1,
            Err(_) => 2,
        }] += 1;
        let text = |style: Result<Option<LayerStyle>, String>| {
            style.map(|style| style.map(|s| format!("{} {s:?}", s.to_json())))
        };
        assert_eq!(text(got), text(want), "round {round}");
    }
    assert!(met.iter().all(|&n| n > 500), "{met:?}");
}

// --------------------------------------------------------------- written --

fn light(random: &mut Random) -> GlobalLight {
    GlobalLight {
        angle: random.unit() * 360.0 - 180.0,
        altitude: random.unit() * 90.0,
    }
}

/// The settings a record of a style gets for a comp that recorded it too: its items where a layer comp holds them.
fn same_setting(style: &LayerStyle, light: GlobalLight, colours: FxColours<'_>, note: &str) {
    let json = Some(style.to_json());
    let owner = Layered {
        id: 1,
        visible: true,
        offset: (0, 0),
        pixel: true,
        opacity: 1.0,
        blend: trees::BlendMode::Normal,
        style: json.clone(),
        baked: false,
        stamped: false,
    };
    let comp = LayerComp {
        name: "C".into(),
        comment: String::new(),
        captures: CompCaptures::default(),
        entries: vec![LayerCompEntry {
            layer_id: 1,
            layer_name: String::new(),
            visible: None,
            offset: None,
            appearance: Some(CompAppearance {
                opacity: 0.5,
                blend: 1,
                style: json,
            }),
        }],
    };
    let (owners, comps) = ([Some(owner)], [comp]);
    let (got, _) = stamped(&owners, &comps, light, colours);
    let mut want = [Vec::new()];
    stamp_records(&mut want, &owners, &comps, &|style| {
        oracle::effect_items(style, Some(light), colours).ok()
    });
    assert_eq!(got[..], want, "{note}");
}

#[test]
fn styles_are_written_byte_for_byte_and_read_back() {
    let (into, out) = (Spaces::new(true), Spaces::new(false));
    let mut random = Random(41206);
    let (mut written, mut stacked, mut refused, mut carried) = (0, 0, 0, 0);
    for round in 0..14_000 {
        let style = inputs::style(&mut random);
        let (light, section) = (light(&mut random), random.below(3) == 0);
        let colours = into.colours(&mut random, inputs::mode_of(round));
        let note = || format!("round {round}: {}", style.to_json());
        assert_eq!(
            live::bake_reason(&style),
            oracle::bake_reason(&style),
            "{}",
            note()
        );
        let got = live::effect_blocks(&style, light, colours, section);
        let want = oracle::effect_blocks(&style, light, colours, section);
        assert_eq!(got, want, "{}", note());
        assert_eq!(
            live::effect_block_bytes(&style, light, colours),
            oracle::effect_block_bytes(&style, light, colours)
        );
        same_setting(&style, light, colours, &note());
        assert_eq!(
            live::knockout_blocks(&style),
            oracle::knockout_blocks(&style)
        );
        for fill in [style.fill_opacity, random.component()] {
            let mode = inputs::mode(&mut random);
            assert_eq!(live::encode_fill(fill), oracle::encode_fill(fill), "{fill}");
            assert_eq!(
                live::encode_fill_for(mode, fill),
                oracle::encode_fill_for(mode, fill),
                "{mode:?} {fill}"
            );
        }
        if let Some(blend_if) = &style.blend_if {
            assert_eq!(
                live::encode_ranges(blend_if),
                oracle::encode_ranges(blend_if)
            );
            for cmyk in [false, true] {
                let got = live::encode_ranges_for(blend_if, cmyk);
                assert_eq!(
                    got,
                    oracle::encode_ranges_for(blend_if, cmyk),
                    "{blend_if:?}"
                );
            }
        }
        let Ok(blocks) = got else {
            refused += 1;
            continue;
        };
        written += 1;
        stacked += usize::from(blocks[0].0 == *b"lmfx");
        // What was written, with its patterns, reads the same each way too.
        let tail = live::tail_blocks(&[&style], &[], round % 2 == 0);
        let tables = tables(&tail.into_iter().map(|(_, body)| body).collect::<Vec<_>>());
        let colours = out.colours(&mut random, inputs::mode_of(round));
        carried += usize::from(same(with_effects(&blocks[0].1), &tables, colours, "") == 1);
    }
    assert!(
        written > 9_000 && stacked > 1_500 && refused > 300,
        "{written} {stacked} {refused}"
    );
    assert!(carried > 5_000, "{carried}");
}

/// The blends, styles, positions and contours one by one, each written and read.
#[test]
fn every_choice_is_written_and_read_the_same() {
    let tables = tables(&[]);
    let mut count = 0;
    let mut hold = |json: serde_json::Value| {
        let style = live::style_from(&serde_json::json!({ "effects": [json.clone()] })).unwrap();
        let colours = FxColours::Rgb(None);
        let got = live::effect_blocks(&style, GlobalLight::default(), colours, false).unwrap();
        let want = oracle::effect_blocks(&style, GlobalLight::default(), colours, false).unwrap();
        assert_eq!(got, want, "{json}");
        let body = &got[0].1;
        assert_eq!(same(with_effects(body), &tables, colours, ""), 1, "{json}");
        let (read, ..) = live::decode(with_effects(body), &tables.live, colours)
            .unwrap()
            .unwrap();
        assert_eq!(read.to_json(), style.to_json(), "{json}");
        count += 1;
    };
    use serde_json::json;
    let names = (0..27).map(|code| {
        let mode = trees::BlendMode::from_c(code).unwrap();
        doctored_core::style::blend_mode_name(mode)
    });
    for blend in names {
        hold(json!({"type": "color_overlay", "blend": blend}));
        hold(json!({"type": "bevel_emboss", "highlight_blend": blend}));
    }
    for style in ["outer_bevel", "inner_bevel", "emboss", "pillow_emboss"] {
        for direction in ["up", "down"] {
            for technique in ["smooth", "chisel_hard", "chisel_soft"] {
                hold(
                    json!({"type": "bevel_emboss", "style": style, "direction": direction,
                            "technique": technique}),
                );
            }
        }
    }
    for position in ["outside", "inside", "center"] {
        hold(json!({"type": "stroke", "position": position}));
    }
    for style in [
        "linear",
        "radial",
        "angle",
        "reflected",
        "diamond",
        "shape_burst",
    ] {
        hold(json!({"type": "stroke", "fill_type": "gradient", "gradient": {"style": style}}));
    }
    for source in ["edge", "center"] {
        hold(json!({"type": "inner_glow", "source": source}));
    }
    for preset in [
        "linear",
        "cone",
        "cone_inverted",
        "gaussian",
        "half_round",
        "ring",
        "ring_double",
        "rolling_slope_descending",
        "rounded_steps",
        "sawtooth_1",
    ] {
        for kind in [
            "drop_shadow",
            "inner_shadow",
            "outer_glow",
            "inner_glow",
            "satin",
        ] {
            let shape = json!({ "preset": preset });
            hold(json!({"type": kind, "contour": shape}));
        }
    }
    assert!(count > 130, "{count}");
}

// ------------------------------------------------------------ the fixtures --

/// Every body of a tagged block under `key` in a file, found by its bytes.
pub fn blocks<'a>(file: &'a [u8], key: &[u8; 4]) -> Vec<&'a [u8]> {
    let mut found = Vec::new();
    for at in 4..file.len().saturating_sub(8) {
        if file[at..at + 4] == *key && matches!(&file[at - 4..at], b"8BIM" | b"8B64") {
            let length = u32::from_be_bytes(file[at + 4..at + 8].try_into().unwrap()) as usize;
            if let Some(body) = file.get(at + 8..at + 8 + length) {
                found.push(body);
            }
        }
    }
    found
}

/// Every fixture that holds Photoshop's layers.
pub fn fixtures() -> Vec<(String, Vec<u8>)> {
    fn walk(folder: &std::path::Path, out: &mut Vec<(String, Vec<u8>)>) {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            let kind = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            if path.is_dir() {
                walk(&path, out);
            } else if matches!(kind, "psd" | "psb" | "tif" | "tiff" | "asl") {
                out.push((path.display().to_string(), std::fs::read(&path).unwrap()));
            }
        }
    }
    let mut out = Vec::new();
    walk(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures"),
        &mut out,
    );
    out.sort();
    out
}

#[test]
fn every_effects_body_of_the_fixtures_reads_the_same_whole_and_spoilt() {
    let spaces = Spaces::new(false);
    let mut random = Random(41207);
    let (mut bodies, mut carried) = (0, 0);
    for (name, file) in fixtures() {
        let held: Vec<Vec<u8>> = [b"Patt", b"Pat2", b"Pat3"]
            .iter()
            .flat_map(|key| blocks(&file, key))
            .map(<[u8]>::to_vec)
            .collect();
        let tables = tables(&held);
        for key in [b"lfx2", b"lfxs", b"lmfx"] {
            for body in blocks(&file, key) {
                bodies += 1;
                for mode in 0..6 {
                    let colours = spaces.colours(&mut random, mode);
                    let met = same(with_effects(body), &tables, colours, &name);
                    carried += usize::from(met == 1);
                }
                for _ in 0..40 {
                    let mut spoilt = body.to_vec();
                    spoil(&mut random, &mut spoilt);
                    let mode = inputs::mode_of(random.below(16));
                    let colours = spaces.colours(&mut random, mode);
                    same(with_effects(&spoilt), &tables, colours, &name);
                }
            }
        }
    }
    assert!(bodies > 50 && carried > 150, "{bodies} {carried}");
}

/// A descriptor none of whose items is an effect says what the codec says of one: a class, a version or a word off.
#[test]
fn a_body_that_is_no_effects_descriptor_is_none() {
    let tables = tables(&[]);
    let body = |class: &[u8], word: u32, version: u8| {
        let d = Descriptor {
            class: class.to_vec(),
            items: vec![(b"masterFXSwitch".to_vec(), Item::Bool(false))],
        };
        let mut out = word.to_be_bytes().to_vec();
        out.extend(psd_descriptor_oracle::write(&d));
        out[7] = version;
        out
    };
    let met = |body: &[u8]| same(with_effects(body), &tables, FxColours::Cmyk, "");
    assert_eq!(met(&body(b"null", 0, 16)), 2);
    assert_eq!(met(&body(b"none", 0, 16)), 0);
    assert_eq!(met(&body(b"null", 1, 16)), 0);
    assert_eq!(met(&body(b"null", 0, 15)), 0);
    assert_eq!(met(&[]), 0);
    assert_eq!(met(&[0; 3]), 0);
}
