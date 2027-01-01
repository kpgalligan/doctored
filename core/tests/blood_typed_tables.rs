//! The typed native file's own tables in Blood (`blood/precision_{clip,group_open,lock,light,guide,blend,blend_if,style}_native.blood`,
//! `precision_channel_metadata.blood`, and the tables of its modes, `{artwork,cmyk,gray,lab,duotone,indexed,bitmap,float}_native.blood`
//! with `native_modes.blood`) against the Rust they replaced (`common/typed_tables_oracle.rs`): what each is written as, whole, stopped
//! and past a bound, and what each is read as, from memory and from files.

use std::collections::BTreeMap;

use doctored_core::blood::probe_native::{Input, Read};
use doctored_core::blood::probe_typed::{self as live, Asked, Table};
use doctored_core::job_control::DrJobControl;
use doctored_core::style::LayerStyle;
use serde_json::json;

use crate::drdc_inputs::{any, one_in};
use crate::job_oracle::controlled;
use crate::random_bits::{Random, EDGES};
use crate::typed_tables_oracle as oracle;

const KINDS: usize = 17;
const FULL: [u8; 4] = [0, 0, 255, 255];
const WORDS: [u32; 7] = [26, 27, 30, 31, 33, 34, 37];

/// A record's index: mostly the next after `last`, now and then any.
fn index(random: &mut Random, last: &mut usize) -> usize {
    *last = match random.below(24) {
        0 => random.below(12),
        1 => *last,
        2 => u32::MAX as usize - random.below(2),
        _ => *last + 1 + random.below(3) / 2,
    };
    // A document has at most 1,024 records.
    *last = (*last).min(u32::MAX as usize);
    *last
}

/// An f32's bits: any, or one a check or a sign meets.
fn float(random: &mut Random) -> u32 {
    match random.below(3) {
        0 => random.next() as u32,
        1 => any(random, &EDGES).to_bits(),
        _ => (random.below(1000) as f32 / 7.0).to_bits(),
    }
}

fn double(random: &mut Random, most: f64) -> u64 {
    let edges = [0.0, -0.0, f64::NAN, f64::INFINITY, -f64::INFINITY, 5e-324];
    match random.below(6) {
        0 => random.next(),
        1 => any(random, &edges).to_bits(),
        2 => most.to_bits(),
        _ => (most * random.below(100_001) as f64 / 100_000.0).to_bits(),
    }
}

/// Text of characters of each length in bytes.
fn text(random: &mut Random, most: usize) -> String {
    let n = random.below(most + 1);
    (0..n)
        .map(|_| any(random, &['a', '"', 'é', '層', '🖌', ' ']))
        .collect()
}

fn bytes(random: &mut Random, n: usize) -> Vec<u8> {
    (0..n).map(|_| random.next() as u8).collect()
}

fn ramp(random: &mut Random) -> [u8; 4] {
    let mut ramp = [random.next(), random.next(), random.next(), random.next()].map(|v| v as u8);
    if !one_in(random, 40) {
        ramp.sort_unstable();
    }
    if one_in(random, 4) {
        FULL
    } else {
        ramp
    }
}

/// A record's ranges, mostly ones an edit leaves: in order of their channels, none of them the identity.
fn ranges(random: &mut Random) -> Vec<[u8; 9]> {
    let odd = one_in(random, 30);
    let mut channels: Vec<u8> = (0..8).filter(|_| one_in(random, 4)).collect();
    if channels.is_empty() || one_in(random, 2) {
        channels = vec![random.below(8) as u8];
    }
    if odd {
        channels.reverse();
    }
    let range = |&channel: &u8| {
        let (this, mut under) = (ramp(random), ramp(random));
        if this == FULL && under == FULL && !odd {
            under = [0, 1, 255, 255];
        }
        let [a, b, c, d] = this;
        let [e, f, g, h] = under;
        [channel, a, b, c, d, e, f, g, h]
    };
    channels.iter().map(range).collect()
}

/// A style's canonical JSON of each shape an entry may have, and some it may not.
fn style(random: &mut Random) -> (usize, String, bool) {
    let tile = json!({"name": "W", "width": 1, "height": 1, "rgba": "BwcHBw=="});
    let mut wide = tile.clone();
    wide["native"] = json!({"kind": "rgb16", "data": "AQACAAMA//8="});
    let pattern = |tile: &serde_json::Value| {
        json!({"effects": [{"type": "pattern_overlay", "pattern": tile}]}).to_string()
    };
    let opacity = random.below(1000) as f64 / 1000.0;
    let json = match random.below(6) {
        0 => pattern(&tile),
        1 => pattern(&wide),
        2 => json!({"effects": [{"type": "drop_shadow", "size": random.below(99), "opacity": opacity}]}).to_string(),
        3 => json!({"fill_opacity": opacity, "effects": [{"type": "stroke", "size": 1 + random.below(9)}]}).to_string(),
        _ => json!({"fill_opacity": opacity}).to_string(),
    };
    let style = LayerStyle::from_json(&json).expect("a style");
    (0, style.to_json(), live::holds_samples(&style))
}

fn provenance(random: &mut Random) -> String {
    let (format, bits) = any(
        random,
        &[
            ("one_component8", 8),
            ("float16", 16),
            ("depth_float32", 32),
            ("other", 8),
        ],
    );
    let mapping = if format.starts_with("depth") {
        "finite_scene_range_near_white"
    } else {
        "identity_unorm"
    };
    let bits = if one_in(random, 20) { 9 } else { bits };
    let value = json!({"version": 1, "kind": "camera_auxiliary", "name": text(random, 9),
        "source_format": format, "source_bits": bits, "source_width": random.below(400), "source_height": 3,
        "precision_basis": "decoded_auxiliary_buffer", "encoded_precision": "not_inspected",
        "exif_orientation": random.below(10), "orientation_applied": true, "coverage_mapping": mapping,
        "alignment": "oriented_full_image_bilinear"});
    let text = value.to_string();
    if one_in(random, 20) {
        text + &" ".repeat(32 * 1024 - 200 + random.below(400))
    } else {
        text
    }
}

fn settings(random: &mut Random) -> live::Settings {
    let opacity = if one_in(random, 12) {
        float(random)
    } else {
        (random.below(256) as f32 / 255.0).to_bits()
    };
    let color = [random.next() as u8, 0, 255];
    let text = one_in(random, 3).then(|| provenance(random));
    (color, opacity, one_in(random, 2), text)
}

fn lab(random: &mut Random) -> [u64; 3] {
    if one_in(random, 40) {
        return std::array::from_fn(|_| double(random, 200.0));
    }
    [
        any(random, &[0.0, 53.25, 100.0, 1e-310_f64]).to_bits(),
        any(random, &[-128.0, 0.1 + 0.2, 127.0, -0.0_f64]).to_bits(),
        any(random, &[-1.5, 127.0_f64]).to_bits(),
    ]
}

fn duotone(random: &mut Random) -> live::Duotone {
    let count = 1 + random.below(4);
    let slot = |random: &mut Random, i: usize| {
        let set = i == 0 || i == 12 || one_in(random, 3);
        let value = if one_in(random, 200) {
            double(random, 100.0)
        } else {
            (random.below(1001) as f64 / 10.0).to_bits()
        };
        set.then_some(value)
    };
    let ink = |random: &mut Random| {
        let name = if one_in(random, 10) {
            "層".repeat(60 + random.below(6))
        } else {
            format!("i{}", text(random, 12))
        };
        (name, lab(random), std::array::from_fn(|i| slot(random, i)))
    };
    let inks = (0..count).map(|_| ink(random)).collect();
    let combinations = (1 << count) - 1 - count;
    let overprints = (0..combinations).map(|_| one_in(random, 2).then(|| lab(random)));
    (inks, overprints.collect())
}

/// A table of kind `which`, mostly one a file may have.
fn table(random: &mut Random, which: usize) -> Table {
    let n = any(random, &[0, 1, 2, 3, 7]);
    let mut last = random.below(2);
    let mut at = |random: &mut Random| index(random, &mut last);
    match which {
        0 => Table::Clipped((0..n).map(|_| at(random)).collect()),
        1 => Table::Closed((0..n).map(|_| at(random)).collect()),
        2 => {
            let locks = |r: &mut Random| if one_in(r, 40) { 8 } else { r.below(8) as u32 };
            Table::Locks(
                (0..n)
                    .map(|_| (locks(random), random.next() as u32))
                    .collect(),
            )
        }
        3 => Table::Light(match random.below(3) {
            0 => [120.0_f32.to_bits(), 30.0_f32.to_bits()],
            1 => [120.0_f32.to_bits(), float(random)],
            _ => [float(random), float(random)],
        }),
        4 => {
            let n = any(random, &[n, n, n, n, 1023, 1024, 1025]);
            let guide = |r: &mut Random| (r.below(2) as u8, double(r, 40.0));
            let guides = (0..n).map(|_| guide(random)).collect();
            let origin = [double(random, 40.0), double(random, 30.0)];
            Table::Guides((!one_in(random, 9)).then_some((origin, guides)))
        }
        5 => {
            let most = any(random, &[3, 10, 15, 23, 28]);
            let mode = |r: &mut Random| {
                if one_in(r, 3) {
                    0
                } else {
                    r.below(most) as u32
                }
            };
            Table::Modes((0..n).map(|_| (mode(random), one_in(random, 9))).collect())
        }
        6 => {
            let n = n.min(3);
            Table::BlendIf((0..n).map(|_| (at(random), ranges(random))).collect())
        }
        7 => {
            let n = n.min(3);
            let styles = (0..n).map(|_| {
                let (_, json, samples) = style(random);
                (at(random), json, samples)
            });
            let mut styles: Vec<_> = styles.collect();
            if one_in(random, 400) && n > 0 {
                // Only its length is looked at.
                let cap: usize = if styles[0].2 { 16 << 20 } else { 2 << 20 };
                styles[0].1 = " ".repeat(any(random, &[0, cap, cap + 1]));
            }
            Table::Styles(styles)
        }
        8 => Table::Channels((0..n).map(|_| settings(random)).collect()),
        9 => {
            let kind =
                |r: &mut Random| any(r, &["text", "shape", "fill", "generated", "text", "other"]);
            let describe = |r: &mut Random| {
                json!({"type": kind(r), "version": 1 + r.below(2), "text": text(r, 40)}).to_string()
            };
            Table::Artwork((0..n).map(|_| (at(random), describe(random))).collect())
        }
        10 => Table::Cmyk(any(random, &[8, 16]), {
            let n = random.below(300);
            bytes(random, n)
        }),
        11 => Table::Gray(any(random, &[8, 16, 32]), {
            let n = random.below(300);
            bytes(random, n)
        }),
        12 => Table::Lab(any(random, &[8, 16])),
        13 => Table::Duotone(duotone(random)),
        14 => {
            let colors = any(random, &[2, 3, 255, 256]);
            let size = [1 + random.below(9) as u32, 1 + random.below(9) as u32];
            let palette = (0..colors)
                .map(|i| [i as u8, random.next() as u8, 7])
                .collect();
            let transparent = one_in(random, 2).then(|| random.below(colors) as u8);
            let pixels = size[0] * size[1];
            let indices = (0..pixels).map(|_| random.below(colors) as u8).collect();
            Table::Indexed(palette, transparent, size, indices)
        }
        15 => {
            let size = [1 + random.below(20) as u32, 1 + random.below(5) as u32];
            let (line, pad) = (size[0].div_ceil(8) as usize, size[0] % 8);
            let mut packed = bytes(random, line * size[1] as usize);
            if pad != 0 {
                for row in packed.chunks_mut(line) {
                    row[line - 1] &= !(0xFF >> pad);
                }
            }
            Table::Bitmap(size, packed)
        }
        _ => {
            let white = any(random, &[1.0, 65504.0, 4.0, 1.5_f32]);
            let clip = one_in(random, 2);
            Table::Float(
                u32::from(!clip),
                if clip { 4.0_f32 } else { white }.to_bits(),
            )
        }
    }
}

#[derive(Default)]
struct Heard(BTreeMap<String, usize>);

impl Heard {
    fn note<T>(&mut self, made: &Result<T, String>) {
        if let Err(why) = made {
            *self.0.entry(why.clone()).or_default() += 1;
        }
    }
    fn each(&self, sentences: &[&str], least: usize) {
        for why in sentences {
            let heard: usize = (self.0.iter())
                .filter(|(said, _)| said.starts_with(why))
                .map(|(_, n)| n)
                .sum();
            assert!(heard >= least, "{why}: {heard} of {:?}", self.0);
        }
    }
}

/// A table written both ways after `before` bytes: the answer, the bytes and the checkpoints.
fn written(table: &Table, before: usize, bound: u64, cancel: u64) -> (Result<(), String>, Vec<u8>) {
    let (mut got, mut want) = (vec![9; before], vec![9; before]);
    let run = |control: &DrJobControl| live::write_table(table, &mut got, bound, control);
    let (made, control) = controlled(cancel, run);
    let run = |control: &DrJobControl| oracle::write(table, &mut want, bound, control);
    let (due, job) = controlled(cancel, run);
    assert_eq!(made, due, "{table:?} {before} {bound} {cancel}");
    assert!(got == want, "{table:?} {before} {bound} {cancel}");
    assert_eq!(control.checkpoints(), job.checkpoints(), "{table:?}");
    (made, got)
}

/// Whether the crate makes the table's mode of what it holds, without which there is no writing it.
fn is_held(table: &Table) -> bool {
    !matches!(table, Table::Duotone(made) if live::duotone(made).is_err())
}

#[test]
fn typed_tables_are_written_the_same() {
    let mut random = Random(4180);
    let mut heard = Heard::default();
    let mut words = BTreeMap::<u32, usize>::new();
    for round in 0..340_000 {
        let table = table(&mut random, round % KINDS);
        if !is_held(&table) {
            continue;
        }
        if let Table::Modes(modes) = &table {
            let claimed = live::claimed(modes);
            assert_eq!(claimed, oracle::claimed(modes), "{modes:?}");
            *words
                .entry(claimed.map_or(0, |(word, _)| word))
                .or_default() += 1;
        }
        let (made, bytes) = written(&table, round % 5, u64::MAX, 0);
        heard.note(&made);
        if made.is_ok() && round % 7 == 0 && bytes.len() < 20_000 {
            // The bound a field meets, and the one before it.
            for back in [0, 1, 5, 9] {
                let bound = (bytes.len() as u64).saturating_sub(back);
                heard.note(&written(&table, round % 5, bound, 0).0);
            }
        }
        if round % 680 < KINDS {
            let control = DrJobControl::default();
            let _ = live::write_table(&table, &mut Vec::new(), u64::MAX, &control);
            for stop in 1..=control.checkpoints().min(40) {
                heard.note(&written(&table, 0, u64::MAX, stop).0);
            }
        }
    }
    assert_eq!(
        words.keys().copied().collect::<Vec<_>>(),
        [&[0], &WORDS[..]].concat(),
        "{words:?}"
    );
    heard.each(
        &[
            "invalid native group open table",
            "native layer lock flags exceed the known bits",
            "noncanonical native blend-if entry",
            "channel overlay opacity must be finite and within0...1",
            "invalid auxiliary coverage precision or alignment contract",
            "artwork description requires text, shape, fill or generated",
            "high-depth native encoding exceeds its admitted size",
            "operation cancelled",
        ],
        20,
    );
    heard.each(
        &[
            "too many guides (max 1024)",
            "native layer style body exceeds its byte limit",
        ],
        2,
    );
}

/// What a file that may hold `table` is asked with: now and then too few records for it, or not the word it needs.
fn asked(random: &mut Random, which: usize, table: &Table) -> Asked {
    let odd = one_in(random, 12);
    let records = match table {
        Table::Locks(entries) if !odd => entries.len(),
        Table::Channels(entries) if !odd => entries.len(),
        _ => any(random, &[12, 12, 12, 30, 3, 1, 0]),
    };
    let word = match table {
        Table::Modes(modes) => oracle::claimed(modes).map_or(26, |(word, _)| word),
        _ => 26,
    };
    let needs = match table {
        Table::BlendIf(entries) => entries.iter().any(|(_, ranges)| ranges.len() > 1),
        Table::Styles(entries) => entries.iter().any(|(_, _, samples)| *samples),
        _ => false,
    };
    Asked {
        which,
        records,
        canvas: any(random, &[[40, 30], [1, 1], [u32::MAX, 7]]),
        version: if odd { any(random, &WORDS) } else { word },
        claimed: needs != odd,
        cap: any(random, &[64 * 1024, 64 * 1024, 16 << 20, 60]),
    }
}

/// Reads `bytes` both ways from memory, and compares the checkpoints.
fn read(bytes: &[u8], asked: &Asked, cancel: u64) -> Read<Table> {
    let run = |control: &DrJobControl| live::read_table(Input::Bytes(bytes), asked, control);
    let (got, control) = controlled(cancel, run);
    let run = |control: &DrJobControl| oracle::read(Input::Bytes(bytes), asked, control);
    let (want, job) = controlled(cancel, run);
    // A style's JSON may hold anything, so a failure shows its start alone.
    let shown = &bytes[..bytes.len().min(900)];
    assert!(
        got == want,
        "{asked:?} {} {got:?} {want:?}",
        shown.escape_ascii()
    );
    assert_eq!(control.checkpoints(), job.checkpoints(), "{asked:?}");
    got.0
}

/// The table as the oracle writes it, and bytes after it that its reader leaves.
fn stored(random: &mut Random, which: usize) -> (Vec<u8>, Asked) {
    loop {
        let table = table(random, which);
        let (mut bytes, job) = (Vec::new(), DrJobControl::default());
        // What a writer refuses is no file, so another is tried; a file with a huge one is not spoilt again and again.
        let made = oracle::write(&table, &mut bytes, u64::MAX, &job);
        if made.is_ok() && !bytes.is_empty() && bytes.len() < 100_000 {
            let asked = asked(random, which, &table);
            bytes.extend(vec![0xEE; random.below(3)]);
            return (bytes, asked);
        }
    }
}

/// Spoils a byte, a number or a double, mostly of the table's first numbers.
fn spoil(random: &mut Random, bytes: &mut [u8]) {
    let near = if one_in(random, 2) {
        bytes.len().min(40)
    } else {
        bytes.len()
    };
    let at = random.below(near);
    let edges = [100.0_f64, 127.0, -128.0, f64::NAN, f64::INFINITY, -1e-9];
    let whole: &[u8] = match random.below(7) {
        0 => &[random.next() as u8],
        1 => &[bytes[at] ^ 1 << random.below(8)],
        2 => &[any(random, &[0, 1, 2, 3, 8, 16, 32])],
        3 | 4 => {
            let words = [
                0,
                1,
                2,
                3,
                7,
                8,
                11,
                12,
                13,
                27,
                28,
                1024,
                1025,
                65_536,
                65_537,
                32_768,
                32_769,
                1 << 24,
                (1 << 24) + 1,
                2 << 20,
                (2 << 20) + 1,
                100_000_001,
                1 << 31,
                u32::MAX,
            ];
            &any(random, &words).to_le_bytes()
        }
        // A range's two ramps, which follow its channel.
        5 => &[FULL, FULL].concat(),
        _ => &any(random, &edges).to_le_bytes(),
    };
    let at = if whole.len() == 8 { at / 4 * 4 } else { at };
    for (slot, &byte) in bytes[at..].iter_mut().zip(whole) {
        *slot = byte;
    }
}

/// Every refusal of a typed table but those of the file under it and those its JSON is given.
const REFUSALS: [&str; 46] = [
    "unexpected end of file",
    "unsupported native clipping schema",
    "invalid native clipping count",
    "invalid native clipping reference order or index",
    "unsupported native group open schema",
    "invalid native group open table",
    "unsupported native layer lock schema",
    "invalid native layer lock count",
    "unsupported native global light schema",
    "unsupported native guide schema",
    "invalid native guide count",
    "unsupported native guide orientation",
    "unsupported native layer blend schema",
    "invalid native layer blend count",
    "unsupported native layer blend mode",
    "invalid native layer blend reference order or index",
    "unsupported native blend-if schema: native multichannel blend if requires DRDC 101",
    "unsupported native blend-if schema",
    "invalid native blend-if count",
    "invalid native blend-if reference order or index",
    "invalid native blend-if range count",
    "unsupported native blend-if channel",
    "invalid native blend-if ramp order",
    "invalid native blend-if channel order",
    "invalid native blend-if identity entry",
    "noncanonical native blend-if schema",
    "unsupported native layer style schema",
    "invalid native layer style count",
    "invalid native layer style reference order or index",
    "invalid native layer style body length",
    "native layer style body is not UTF-8",
    "native channel metadata count differs from channel records",
    "invalid native channel overlay flag",
    "native channel provenance exceeds32KiB",
    "native channel provenance is not UTF-8",
    "missing typed artwork description table",
    "typed artwork description count exceeds layer count",
    "invalid typed artwork description reference or size",
    "typed artwork description is not UTF-8",
    "unsupported native CMYK schema",
    "invalid native CMYK depth",
    "native CMYK profile exceeds its byte limit",
    "unsupported native Gray schema",
    "invalid native Gray depth",
    "native Gray profile exceeds its byte limit",
    "unsupported native Lab schema",
];
const MORE: [&str; 21] = [
    "invalid native Lab depth",
    "unsupported native Duotone schema",
    "native Duotone ink count must be 1 to 4",
    "native Duotone ink name is not UTF-8",
    "native Duotone flag must be 0 or 1",
    "native Duotone overprint count does not match its inks",
    "native Duotone document: ",
    "unsupported native Indexed Color schema",
    "native Indexed Color palette must hold 2 to 256 colours",
    "native Indexed Color transparent index is outside the palette",
    "native Indexed Color document: ",
    "precision prototype dimensions exceed the supported pixel limit",
    "unsupported native Bitmap schema",
    "native Bitmap document: ",
    "unsupported native float schema",
    "unsupported native tone map operator",
    "invalid native tone map white point",
    "invalid native layer style body: ",
    "invalid auxiliary channel provenance: ",
    "channel overlay opacity must be finite and within0...1",
    "operation cancelled",
];

#[test]
fn typed_tables_are_read_the_same() {
    let mut random = Random(4181);
    let mut heard = Heard::default();
    let mut whole = [0; KINDS];
    for round in 0..204_000 {
        let which = round % KINDS;
        let (bytes, asked) = stored(&mut random, which);
        let made = read(&bytes, &asked, 0);
        whole[which] += usize::from(made.is_ok());
        heard.note(&made);
        for _ in 0..12 {
            let mut bytes = bytes.clone();
            for _ in 0..1 + random.below(2) {
                spoil(&mut random, &mut bytes);
            }
            heard.note(&read(&bytes, &asked, 0));
        }
        if round % 680 < KINDS {
            for stop in 1..=4 {
                let control = DrJobControl::default();
                let _ = oracle::read(Input::Bytes(&bytes), &asked, &control);
                if stop <= control.checkpoints() {
                    heard.note(&read(&bytes, &asked, stop));
                }
            }
        }
    }
    assert!(whole.iter().all(|&n| n > 900), "{whole:?}");
    heard.each(&REFUSALS, 20);
    heard.each(&MORE, 20);
}

#[test]
fn a_typed_table_cut_at_every_length_and_spoilt_at_every_byte_is_refused_the_same() {
    let mut random = Random(4182);
    let (mut cuts, mut spoilt) = (0, 0);
    for round in 0..1700 {
        let (bytes, asked) = stored(&mut random, round % KINDS);
        if bytes.len() > 900 {
            continue;
        }
        for end in 0..=bytes.len() {
            let _ = read(&bytes[..end], &asked, 0);
            cuts += 1;
        }
        if round < 17 * 20 {
            for at in 0..bytes.len() {
                for value in [0, 1, 2, 0x7F, 0xFF, bytes[at] ^ 0x20] {
                    let mut bytes = bytes.clone();
                    bytes[at] = value;
                    let _ = read(&bytes, &asked, 0);
                    spoilt += 1;
                }
            }
        }
    }
    assert!(cuts > 100_000 && spoilt > 100_000, "{cuts} {spoilt}");
}

#[test]
fn typed_tables_of_a_file_are_read_the_same() {
    let mut random = Random(4183);
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("a table");
    let path = path.to_str().unwrap();
    let mut refused = 0;
    for round in 0..3400 {
        let (mut bytes, asked) = stored(&mut random, round % KINDS);
        if round % 3 == 2 {
            spoil(&mut random, &mut bytes);
        }
        std::fs::write(path, &bytes).unwrap();
        let same = |input: Input<'_>| {
            let control = DrJobControl::default();
            let got = live::read_table(input, &asked, &control);
            assert_eq!(got, oracle::read(input, &asked, &control), "{asked:?}");
            got.0
        };
        let (cut, limit) = (None, u64::MAX);
        let made = same(Input::Typed { path, limit, cut });
        assert_eq!(made, read(&bytes, &asked, 0));
        // A take is refused past the limit: what the reader holds beside its window, and one byte less.
        if let Ok((_, after)) = made {
            let fixed = after.held + 1024 * 1024;
            for limit in [fixed, fixed - 1] {
                let made = same(Input::Typed { path, limit, cut });
                refused += usize::from(made.is_err());
            }
        }
    }
    assert!(refused > 500, "{refused}");
}

/// A style's body at the two caps an entry has, with and without the word that raises it, and one that is past the cap of what it
/// holds.
#[test]
fn a_style_is_read_up_to_the_cap_of_what_it_holds() {
    // Zeros as base64, `n` bytes of them.
    let zeros = |n: usize| {
        let pad = (3 - n % 3) % 3;
        "A".repeat((n + pad) / 3 * 4 - pad) + &"=".repeat(pad)
    };
    let tile = |native: bool| {
        let side = 512;
        let mut tile =
            json!({"name": "T", "width": side, "height": side, "rgba": zeros(side * side * 4)});
        if native {
            tile["native"] = json!({"kind": "rgb16", "data": zeros(side * side * 8)});
        }
        tile
    };
    let overlay = |native| json!({"type": "pattern_overlay", "pattern": tile(native)});
    let stroke =
        json!({"type": "stroke", "fill_type": "pattern", "pattern_fill": {"pattern": tile(false)}});
    let mut heard = Heard::default();
    for (effects, samples) in [
        (vec![overlay(false)], false),
        (vec![stroke, overlay(false)], false),
        (vec![overlay(true)], true),
    ] {
        let style = LayerStyle::from_json(&json!({ "effects": effects }).to_string()).unwrap();
        assert_eq!(live::holds_samples(&style), samples);
        let json = style.to_json();
        let mut bytes = Vec::new();
        for part in [&b"LSTY"[..], &[1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]] {
            bytes.extend_from_slice(part);
        }
        bytes.extend_from_slice(&(json.len() as u32).to_le_bytes());
        bytes.extend_from_slice(json.as_bytes());
        for claimed in [false, true] {
            let asked = Asked {
                which: 7,
                records: 1,
                canvas: [1, 1],
                version: 26,
                claimed,
                cap: 0,
            };
            heard.note(&read(&bytes, &asked, 0));
        }
        heard.note(&written(&Table::Styles(vec![(0, json, samples)]), 0, u64::MAX, 0).0);
    }
    // The second without its word and with it; the third without.
    assert_eq!(heard.0["invalid native layer style body length"], 3);
    assert_eq!(heard.0["native layer style body exceeds its byte limit"], 1);
}

/// A profile at its cap and one byte past it, and a description at each of its caps.
#[test]
fn profiles_and_descriptions_are_read_up_to_their_caps() {
    let mut heard = Heard::default();
    for (which, tag) in [(10, b"CMYK"), (11, b"GRAY")] {
        for over in [0, 1] {
            let length = (16_usize << 20) + over;
            let mut bytes = tag.to_vec();
            bytes.extend_from_slice(&[1, 0, 0, 0, 16]);
            bytes.extend_from_slice(&(length as u32).to_le_bytes());
            bytes.resize(13 + length, 7);
            let asked = Asked {
                which,
                records: 1,
                canvas: [1, 1],
                version: 26,
                claimed: false,
                cap: 0,
            };
            heard.note(&read(&bytes, &asked, 0));
        }
    }
    for cap in [64 << 10, 16 << 20] {
        for over in [0, 1] {
            let mut bytes = b"ADSC\x01\0\0\0\0\0\0\0".to_vec();
            bytes.extend_from_slice(&((cap + over) as u32).to_le_bytes());
            bytes.resize(bytes.len() + cap + over, b' ');
            let asked = Asked {
                which: 9,
                records: 1,
                canvas: [1, 1],
                version: 26,
                claimed: false,
                cap,
            };
            heard.note(&read(&bytes, &asked, 0));
        }
    }
    let said: Vec<_> = heard.0.iter().map(|(why, n)| (why.as_str(), *n)).collect();
    assert_eq!(
        said,
        [
            ("invalid typed artwork description reference or size", 2),
            ("native CMYK profile exceeds its byte limit", 1),
            ("native Gray profile exceeds its byte limit", 1),
        ]
    );
}

/// Each mode's checks, every set of those that failed: the first is what is said.
#[test]
fn a_modes_document_is_refused_for_its_first_fault() {
    let modes: [(u32, &[&str]); 5] = [
        (
            106,
            &[
                "native Gray depth does not match the document's storage",
                "native Gray document profile is not its Gray profile's twin",
            ],
        ),
        (
            107,
            &[
                "native Lab document storage must be 16-bit",
                "native Lab document profile is not the Lab twin",
            ],
        ),
        (
            108,
            &[
                "native Indexed Color document storage must be 16-bit",
                "native Indexed Color document plane does not match the canvas",
                "native Indexed Color document must hold one raster layer",
                "native Indexed Color document profile is not an RGB profile",
                "native Indexed Color document pixels are not its palette's",
            ],
        ),
        (
            109,
            &["native Duotone document storage must be 8 or 16 bits"],
        ),
        (
            110,
            &[
                "native Bitmap document storage must be 16-bit",
                "native Bitmap document must be 8-bit Grayscale",
                "native Bitmap document holds no alpha channel",
                "native Bitmap document plane does not match the canvas",
                "native Bitmap document must hold one raster layer",
                "native Bitmap document pixels are not its plane's",
            ],
        ),
    ];
    for (word, sentences) in modes {
        for bits in 0..1_u32 << sentences.len() {
            let failed: Vec<_> = (0..sentences.len()).map(|i| bits >> i & 1 == 1).collect();
            let first = failed
                .iter()
                .position(|&f| f)
                .map(|i| sentences[i].to_string());
            assert_eq!(live::mode_check(word, &failed), first.map_or(Ok(()), Err));
        }
    }
}

#[test]
fn a_cmyk_document_takes_the_highest_rung_it_needs() {
    for bits in 0..64_u32 {
        let needs = std::array::from_fn(|i| bits >> i & 1 == 1);
        let first = needs.iter().position(|&need| need);
        assert_eq!(live::cmyk_version(needs), 88 - first.unwrap_or(6) as u32);
    }
}
