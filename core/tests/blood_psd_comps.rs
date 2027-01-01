//! A PSD's layer comps in `blood/` against the Rust they replaced (`common/psd_comps_oracle.rs`): the comps an import keeps, every entry of
//! them and every sentence of the report in its order, over whole files of every capture flag, missing and repeated ids, chains of every
//! key and style, and names and comments of every length; each cap from both sides, the payload's among them; spoilt at random; and every
//! record's settings written, byte for byte, and read back.

use doctored_core::blood::probe_psd::BlendMode;
use doctored_core::blood::probe_psd_records::{self as live, Layered};
use doctored_core::doc_comps::{CompAppearance, CompCaptures, LayerComp, LayerCompEntry};
use doctored_core::style::{GlobalLight, LayerStyle};

use crate::psd_comp_records_replaced_oracle::{self as records, FileComp, Setting};
use crate::psd_comps_oracle::{self as comps, Records};
use crate::psd_container_oracle::Container;
use crate::psd_descriptor_oracle::{self, Descriptor, Item};
use crate::psd_group_records_oracle::{Record as Framed, Walk};
use crate::psd_layer_effects_oracle::{self as effects, FxColours, RecordStyle, StyleBody};
use crate::psd_patterns_oracle::PatternTable;
use crate::psd_record_inputs::{even, resource, File, Record};
use crate::psd_style_inputs::{self as styles, Reads};
use crate::random_bits::Random;
use crate::tiff_inputs::spoil;

// ------------------------------------------------------------- what is read --

/// What the oracles make of a file's comps: the report's sentences, and the comps installed.
fn wanted(bytes: &[u8]) -> Result<(Vec<String>, Vec<LayerComp>), String> {
    let container = Container::read(bytes)?;
    let canvas = (container.width, container.height);
    let info = container.layer_info()?;
    let (sample_bytes, large) = (container.sample_bytes(), container.kind.large());
    let walk = Walk::read(info, sample_bytes, (canvas, 0), large, container.color)?;
    let patterns = PatternTable::default();
    let colours = match container.color {
        4 => FxColours::Cmyk,
        9 => FxColours::Lab,
        _ => FxColours::Rgb(None),
    };
    let chain = |r: &Framed<'_>| {
        r.group.shmd.and_then(|shmd| {
            records::chain(shmd, |lefx, fill| {
                effects::comp_style(lefx, fill, colours, &patterns).map(|s| s.map(|s| s.to_json()))
            })
            .transpose()
        })
    };
    let style = |r: &Framed<'_>| {
        effects::decode(
            RecordStyle {
                effects: r.effects_block,
                fill: r.fill_block,
                ranges: r.ranges,
                stacked: r.stacked_block,
                knockout: r.knockout_block,
                interior: r.interior_block,
                reference: r.reference_block,
                top_left: (r.pixels.bounds[1], r.pixels.bounds[0]),
                patterns: &patterns,
            },
            colours,
        )
    };
    let of = |list: &[Framed<'_>]| -> (Vec<comps::CompChain>, Vec<StyleBody>) {
        list.iter().map(|r| (chain(r), style(r))).unzip()
    };
    let ((layer_comps, layer_styles), (group_comps, group_styles)) =
        (of(&walk.layers), of(&walk.groups));
    let read = Records {
        layer_comps,
        group_comps,
        layer_styles,
        group_styles,
        layer_shmd: walk.layers.iter().map(|r| r.group.shmd).collect(),
        group_shmd: walk.groups.iter().map(|r| r.group.shmd).collect(),
    };
    Ok((
        comps::report_losses(&container, &read),
        comps::imported(&container, &read),
    ))
}

#[derive(Default)]
struct Met {
    kept: usize,
    entries: usize,
    styled: usize,
    refused: usize,
    said: std::collections::BTreeMap<String, usize>,
}

impl Met {
    fn same(&mut self, bytes: &[u8], what: impl FnOnce() -> String) -> (Vec<String>, usize) {
        let (got, want) = (live::comps(bytes), wanted(bytes));
        assert_eq!(got, want, "{}", what());
        let Ok((said, comps)) = got else {
            self.refused += 1;
            return (Vec::new(), 0);
        };
        for text in &said {
            let words: String = text.chars().filter(|c| !c.is_ascii_digit()).collect();
            let from = words.rfind('”').unwrap_or(0);
            *self.said.entry(words[from..].to_string()).or_default() += 1;
        }
        self.kept += comps.len();
        for entry in comps.iter().flat_map(|c| &c.entries) {
            self.entries += 1;
            let style = entry.appearance.as_ref().and_then(|a| a.style.as_ref());
            self.styled += usize::from(style.is_some());
        }
        (said, comps.len())
    }

    fn holds(&self, least: usize, words: &[&str]) {
        for words in words {
            let met = self.said.iter().filter(|(said, _)| said.contains(words));
            let count: usize = met.map(|(_, n)| n).sum();
            assert!(count >= least, "{words}: {:#?}", self.said);
        }
    }
}

const MODES: [BlendMode; 28] = [
    BlendMode::Normal,
    BlendMode::Multiply,
    BlendMode::Screen,
    BlendMode::Overlay,
    BlendMode::SoftLight,
    BlendMode::HardLight,
    BlendMode::Darken,
    BlendMode::Lighten,
    BlendMode::Difference,
    BlendMode::Exclusion,
    BlendMode::ColorDodge,
    BlendMode::ColorBurn,
    BlendMode::Addition,
    BlendMode::Subtract,
    BlendMode::Dissolve,
    BlendMode::LinearBurn,
    BlendMode::DarkerColor,
    BlendMode::LighterColor,
    BlendMode::VividLight,
    BlendMode::LinearLight,
    BlendMode::PinLight,
    BlendMode::HardMix,
    BlendMode::Divide,
    BlendMode::Hue,
    BlendMode::Saturation,
    BlendMode::Color,
    BlendMode::Luminosity,
    BlendMode::PassThrough,
];

fn text(random: &mut Random) -> String {
    match random.below(14) {
        0 => String::new(),
        1 => " \u{2003}\t".into(),
        2 => "x".repeat([127, 128, 129, 1023, 1024, 1025][random.below(6)]),
        // A character across the cut, and white space before it.
        3 => "é".repeat([63, 64, 65, 512, 513][random.below(5)]) + "a",
        4 => format!("a{}", "🎨".repeat([31, 32, 255, 256][random.below(4)])),
        5 => format!("{} tail", "y".repeat(127)),
        6 => format!("  Comp {} ", random.below(3)),
        _ => format!("Comp {}", random.below(6)),
    }
}

fn setting(random: &mut Random, color: usize) -> Setting {
    let some = |random: &mut Random| random.below(3) > 0;
    let number =
        |random: &mut Random| [0.0, -0.0, 50.0, 100.0, 33.3, 250.0, -5.0, 1e300][random.below(8)];
    Setting {
        comps: (0..random.below(4))
            .map(|_| random.below(7) as i32 - 1)
            .collect(),
        enabled: random.below(2) == 0,
        offset: some(random).then(|| {
            let value = |random: &mut Random| [0.0, -0.0, 4.0, f64::NAN, 2.5][random.below(5)];
            (value(random), value(random))
        }),
        blend: some(random).then(|| (number(random), number(random), MODES[random.below(28)])),
        effects: some(random).then(|| match random.below(4) {
            0 => Vec::new(),
            1 => vec![(b"DrSh".to_vec(), Item::Long(1))],
            _ => Reads::new(random.next(), [0, 90][random.below(2)], color).effects(),
        }),
    }
}

/// A `shmd` of random settings, some with a key the chain does not read, or none at all.
fn shmd(random: &mut Random, color: usize) -> Vec<u8> {
    let settings: Vec<Setting> = (0..random.below(5))
        .map(|_| setting(random, color))
        .collect();
    let mut body = records::write_shmd(random.below(9) as i32, (0.0, 0.0), settings);
    match random.below(9) {
        0 => spoil(random, &mut body),
        1 | 2 => {
            let tree = psd_descriptor_oracle::read(&body[20..]);
            if let Ok(mut tree) = tree {
                if let Some((_, Item::List(list))) = tree.items.last_mut() {
                    if let Some(Item::Object(setting)) = list.first_mut() {
                        setting.items.push((b"other".to_vec(), Item::Long(3)));
                    }
                }
                body = crate::psd_comp_records_oracle::framed(psd_descriptor_oracle::write(&tree));
            }
        }
        3 => body = vec![0, 0, 0, 0],
        _ => {}
    }
    even(body)
}

fn file(random: &mut Random, comps: &[FileComp]) -> (File, Vec<Record>) {
    let color = [3, 3, 4, 9][random.below(4)];
    let mode = [0, 0, 0, 0, 2, 0, 0, 0, 0, 4][usize::from(color)];
    let file = File {
        large: random.below(4) == 0,
        canvas: (4, 4),
        depth: [8, 16][random.below(2)],
        color,
        channels: if color == 4 { 4 } else { 3 },
        merged: false,
        resources: resource(1065, b"", &records::write_comps(comps)),
        composite: vec![0, 0],
    };
    let mut list = Vec::new();
    let grouped = random.below(2) == 0;
    if grouped {
        list.push(Record::named("</Layer group>").divider(3));
    }
    for _ in 0..random.below(4) {
        let mut r = Record::named("L");
        if random.below(5) != 0 {
            r = r.with(b"shmd", shmd(random, mode));
        }
        if random.below(4) == 0 {
            r = r.with(
                b"lfx2",
                styles::framed(Reads::new(random.next(), 0, mode).effects()),
            );
        }
        if random.below(5) == 0 {
            r = r.with(b"knko", vec![1, 0, 0, 0]);
        }
        if random.below(5) == 0 {
            r.ranges = [0, 0, 255, 255].repeat(10);
            r.ranges[0] = 9;
            r.ranges[1] = 20;
        }
        list.push(r);
    }
    if grouped {
        list.push(
            Record::named("G")
                .divider(1)
                .with(b"shmd", shmd(random, mode)),
        );
    }
    (file, list)
}

fn file_comp(random: &mut Random) -> FileComp {
    FileComp {
        name: text(random),
        comment: if random.below(2) == 0 {
            String::new()
        } else {
            text(random)
        },
        id: match random.below(12) {
            0 => i32::MIN,
            1 => i32::MAX,
            _ => random.below(7) as i32 - 1,
        },
        captured: [0, 1, 2, 3, 4, 5, 6, 7, 7, 7, 8, -1][random.below(12)],
    }
}

#[test]
fn a_files_comps_are_kept_and_reported_the_same() {
    let (mut random, mut met) = (Random(41321), Met::default());
    for round in 0..24_000 {
        let list: Vec<FileComp> = (0..random.below(7))
            .map(|_| file_comp(&mut random))
            .collect();
        let (mut file, records) = file(&mut random, &list);
        match random.below(30) {
            0 => file.resources.clear(),
            1 => {
                // Two of them are none.
                let twice = file.resources.clone();
                file.resources.extend(twice);
            }
            2 => {
                let at = random.below(file.resources.len());
                file.resources[at] ^= 1 << random.below(8);
            }
            _ => {}
        }
        met.same(&file.of(&records), || format!("round {round}"));
    }
    assert!(
        met.kept > 25_000 && met.entries > 8_000 && met.styled > 2_000,
        "{} {} {}",
        met.kept,
        met.entries,
        met.styled
    );
    met.holds(
        30,
        &[
            "records nothing",
            "no name is not imported",
            "has a name longer",
            "comp names are unique",
            "has a comment longer",
            "could not be read: ",
            "layer record carries layer comp settings",
            "layer records carry layer comp settings",
            "layer; Doctored does not import the positions",
            "layers; Doctored does not import the positions",
            "records a layer style that could not be read",
            "records settings beyond",
        ],
    );
}

/// `rounds` of files: a comp list cut at every length in the first `cut` of them, and then spoilt, and so the whole file.
fn spoilt(seed: u64, rounds: usize, cut: usize) {
    let (mut random, mut met) = (Random(seed), Met::default());
    for round in 0..rounds {
        let list: Vec<FileComp> = (0..1 + random.below(4))
            .map(|_| file_comp(&mut random))
            .collect();
        let (mut file, records) = file(&mut random, &list);
        let body = records::write_comps(&list);
        if round < cut {
            for end in 0..body.len() {
                file.resources = resource(1065, b"", &body[..end]);
                met.same(&file.of(&records), || format!("round {round} cut at {end}"));
            }
        }
        for k in 0..60 {
            let mut spoilt = body.clone();
            spoil(&mut random, &mut spoilt);
            file.resources = resource(1065, b"", &spoilt);
            met.same(&file.of(&records), || format!("round {round}, spoilt {k}"));
        }
        file.resources = resource(1065, b"", &body);
        let whole = file.of(&records);
        for k in 0..60 {
            let mut spoilt = whole.clone();
            spoil(&mut random, &mut spoilt);
            met.same(&spoilt, || format!("round {round}, whole, spoilt {k}"));
        }
    }
    assert!(
        met.kept > 7_000 && met.refused > 3_500,
        "{} {}",
        met.kept,
        met.refused
    );
}

#[test]
fn a_files_comps_cut_anywhere_or_spoilt_are_kept_the_same() {
    spoilt(41322, 300, 25);
}

// As many again four times, so that they run beside each other.

#[test]
fn spoilt_comps_are_kept_the_same_2() {
    spoilt(41324, 300, 0);
}

#[test]
fn spoilt_comps_are_kept_the_same_3() {
    spoilt(41325, 300, 0);
}

#[test]
fn spoilt_comps_are_kept_the_same_4() {
    spoilt(41326, 300, 0);
}

#[test]
fn spoilt_comps_are_kept_the_same_5() {
    spoilt(41327, 300, 0);
}

fn named(id: i32, comment: &str) -> FileComp {
    FileComp {
        name: format!("C{id}"),
        comment: comment.into(),
        id,
        captured: 7,
    }
}

fn plain(resources: Vec<u8>) -> File {
    File {
        large: false,
        canvas: (4, 4),
        depth: 8,
        color: 3,
        channels: 3,
        merged: false,
        resources,
        composite: vec![0, 0],
    }
}

#[test]
fn each_cap_of_the_comps_is_met_the_same_from_both_sides() {
    let mut met = Met::default();
    for (count, kept, said) in [(63, 63, 0), (64, 64, 0), (65, 64, 1), (70, 64, 6)] {
        let list: Vec<FileComp> = (1..=count).map(|id| named(id, "")).collect();
        let file = plain(resource(1065, b"", &records::write_comps(&list)));
        let (losses, comps) = met.same(&file.of(&[]), || format!("{count} comps"));
        assert_eq!((comps, losses.len()), (kept, said));
    }
    // The payload's 8 MiB: 64 comps of a thousand records' settings, each with a style of so many bytes, and of one more or less.
    let style = |blur: usize| {
        let shadow = |i: usize| {
            Item::Object(Descriptor {
                class: b"DrSh".to_vec(),
                items: vec![
                    (b"enab".to_vec(), Item::Bool(true)),
                    (
                        b"blur".to_vec(),
                        Item::Unit(*b"#Pxl", [1.0, 1.5, 12.5][(i + blur) % 3]),
                    ),
                ],
            })
        };
        vec![(
            b"dropShadowMulti".to_vec(),
            Item::List((0..10).map(shadow).collect()),
        )]
    };
    let mut narrowed = 0;
    for records_of in [60, 70, 80, 90, 100, 110, 120] {
        for captured in [7, 4, 5, 3] {
            let list: Vec<FileComp> = (1..=8)
                .map(|id| FileComp {
                    captured,
                    ..named(id, "c")
                })
                .collect();
            let record = |i: usize| {
                let setting = Setting {
                    comps: (1..=8).collect(),
                    enabled: true,
                    offset: None,
                    blend: Some((50.0, 75.0, BlendMode::Normal)),
                    effects: Some(style(i)),
                };
                let body = records::write_shmd(1, (0.0, 0.0), vec![setting]);
                let r = Record::named("L").with(b"shmd", even(body));
                // A knockout of the record's own adds its allowance.
                if i.is_multiple_of(2) {
                    r.with(b"knko", vec![2, 0, 0, 0])
                } else {
                    r
                }
            };
            let records: Vec<Record> = (0..records_of * 8).map(record).collect();
            let file = plain(resource(1065, b"", &records::write_comps(&list)));
            narrowed += met
                .same(&file.of(&records), || format!("{records_of} {captured}"))
                .0
                .len();
        }
    }
    assert!(narrowed > 20, "{narrowed}");
    met.holds(
        3,
        &[
            "is imported without the appearance",
            "is not imported: the file's",
        ],
    );
}

// ---------------------------------------------------------- what is written --

fn style(random: &mut Random) -> Option<String> {
    match random.below(5) {
        0 => None,
        1 => Some("not a style".into()),
        _ => Some(styles::style(random).to_json()),
    }
}

fn entry(random: &mut Random) -> LayerCompEntry {
    LayerCompEntry {
        layer_id: 1 + random.below(5) as u64,
        layer_name: "L".into(),
        visible: [None, Some(false), Some(true)][random.below(3)],
        offset: (random.below(3) != 0).then(|| {
            let far = [0, -7, 40, i32::MAX, i32::MIN];
            (far[random.below(5)], far[random.below(5)])
        }),
        appearance: (random.below(3) != 0).then(|| CompAppearance {
            opacity: random.unit(),
            blend: [0, 1, 5, 27, 28, 9999, u32::MAX][random.below(7)],
            style: style(random),
        }),
    }
}

fn owner(random: &mut Random, id: u64) -> Option<Layered> {
    (random.below(6) != 0).then(|| Layered {
        id,
        visible: random.below(2) == 0,
        offset: (
            [0, 3, i32::MIN][random.below(3)],
            [0, -9, i32::MAX][random.below(3)],
        ),
        pixel: random.below(3) != 0,
        opacity: random.unit(),
        blend: MODES[random.below(28)],
        style: style(random),
        baked: random.below(4) == 0,
        stamped: random.below(5) == 0,
    })
}

#[test]
fn every_records_settings_are_written_byte_for_byte_and_read_back() {
    let mut random = Random(41323);
    let (mut written, mut read) = (0, 0);
    for round in 0..14_000 {
        let comps: Vec<LayerComp> = (0..random.below(5))
            .map(|_| LayerComp {
                name: text(&mut random),
                comment: text(&mut random),
                captures: CompCaptures {
                    visibility: random.below(2) == 0,
                    position: random.below(2) == 0,
                    appearance: random.below(2) == 0,
                },
                entries: (0..random.below(6)).map(|_| entry(&mut random)).collect(),
            })
            .collect();
        let owners: Vec<Option<Layered>> = (1..=random.below(5) as u64)
            .map(|id| owner(&mut random, id))
            .collect();
        let light = GlobalLight {
            angle: random.unit() * 360.0 - 180.0,
            altitude: random.unit() * 90.0,
        };
        let (got, body) = live::stamped(&owners, &comps, light, FxColours::Rgb(None));
        let mut want = vec![Vec::new(); owners.len()];
        comps::stamp_records(&mut want, &owners, &comps, &|style: &LayerStyle| {
            effects::effect_items(style, Some(light), FxColours::Rgb(None)).ok()
        });
        assert_eq!(got, want, "round {round}: {owners:?} {comps:?}");
        assert_eq!(body, comps::resource(&comps), "round {round}");
        if let Some(body) = body {
            assert_eq!(records::read_comps(&body).unwrap().len(), comps.len());
        }
        for (_, body) in got.iter().flatten().filter(|(key, _)| key == b"shmd") {
            written += 1;
            read += usize::from(records::chain(body, |_, _| ()).is_ok());
        }
    }
    assert!(written > 15_000 && read > 15_000, "{written} {read}");
}
