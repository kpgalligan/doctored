//! A PSD's pattern table and its fill layer records in `blood/` against the Rust they replaced (`common/psd_patterns_oracle.rs`,
//! `psd_gradient_fill_oracle.rs`, `psd_fill_layer_oracle.rs`): every record's pixels, raw and packed, at either depth, cut anywhere and
//! spoilt; each pattern's id and record; every `PtFl`, `SoCo` and `GdFl`, both ways; and the planes cut from a raster.

use doctored_core::blood::probe_psd_styles::{self as live, FxColours, Gradient, Table, Written};
use doctored_core::style::{GradientStyle, LayerStyle, PatternTile};
use doctored_core::TileSamples;

use crate::blood_psd_styles::{blocks, fixtures};
use crate::psd_descriptor_oracle::{self as descriptor, Descriptor, Item};
use crate::psd_fill_layer_oracle as fills;
use crate::psd_pattern_fill_oracle as pattern_fill;
use crate::psd_patterns_oracle::{self as oracle, PatternTable};
use crate::psd_style_inputs::{self as inputs, Items, Reads, Spaces};
use crate::random_bits::Random;
use crate::tiff_inputs::spoil;

// --------------------------------------------------------------- the table --

/// The entries of a body each way; answers how many tiles were read and how many were not.
fn same_table(body: &[u8]) -> [usize; 2] {
    let (got, want) = (
        live::read_tables(&[body]).entries(),
        oracle::read_table(body).entries,
    );
    assert!(got == want, "{}", unlike(&got, &want));
    let read = got.iter().filter(|(_, _, tile)| tile.is_ok()).count();
    [read, got.len() - read]
}

type Entry = (String, String, Result<PatternTile, String>);

fn unlike(got: &[Entry], want: &[Entry]) -> String {
    let names = |entries: &[Entry]| -> Vec<String> {
        entries
            .iter()
            .map(|(id, name, tile)| format!("{id} {name} {:?}", tile.as_ref().err()))
            .collect()
    };
    format!("{:?}\n{:?}", names(got), names(want))
}

/// `row` packed: runs, literals, and a control that says nothing.
fn packed(random: &mut Random, row: &[u8]) -> Vec<u8> {
    let (mut out, mut at) = (Vec::new(), 0);
    while at < row.len() {
        if random.below(6) == 0 {
            out.push(128);
        }
        let run = row[at..].iter().take_while(|&&v| v == row[at]).count();
        if run > 1 {
            let run = run.min(1 + random.below(128));
            out.extend([(257 - run.max(2)) as u8, row[at]]);
            at += run.max(2);
        } else {
            let count = (1 + random.below(20)).min(row.len() - at);
            out.push(count as u8 - 1);
            out.extend(&row[at..at + count]);
            at += count;
        }
    }
    out
}

/// One array: its depth and its compression, its samples any, or the stored images of 8-bit codes.
fn array(random: &mut Random, width: usize, height: usize, deep: bool, on_grid: bool) -> Vec<u8> {
    let sample = 1 + usize::from(deep);
    let flat = random.below(2) == 0;
    let rows: Vec<Vec<u8>> = (0..height)
        .map(|_| {
            let mut row = Vec::new();
            for _ in 0..width {
                let code = if flat { 200 } else { random.next() as u8 };
                if !deep {
                    row.push(code);
                } else if on_grid {
                    row.extend((((u32::from(code) * 32768 + 127) / 255) as u16).to_be_bytes());
                } else {
                    row.extend((random.next() as u16).to_be_bytes());
                }
            }
            row
        })
        .collect();
    let depth = 8 * sample as u32;
    let mut out = depth.to_be_bytes().to_vec();
    for v in [0, 0, height as u32, width as u32] {
        out.extend(v.to_be_bytes());
    }
    out.extend((depth as u16).to_be_bytes());
    if random.below(2) == 0 {
        out.push(0);
        out.extend(rows.concat());
    } else {
        out.push(1);
        let rows: Vec<Vec<u8>> = rows.iter().map(|row| packed(random, row)).collect();
        for row in &rows {
            out.extend((row.len() as u16).to_be_bytes());
        }
        out.extend(rows.concat());
    }
    // Photoshop may pad an array.
    out.extend(vec![0; random.below(3)]);
    out
}

/// A record of any mode this reads, its arrays at either depth, written, empty or absent.
fn record(random: &mut Random) -> Vec<u8> {
    let gray = random.below(3) == 0;
    let (width, height) = (1 + random.below(9), 1 + random.below(7));
    let (deep, on_grid) = (random.below(2) == 0, random.below(2) == 0);
    let mut out = [0, 0, 0, 1, 0, 0, 0, if gray { 1 } else { 3 }].to_vec();
    out.extend((height as u16).to_be_bytes());
    out.extend((width as u16).to_be_bytes());
    let name: Vec<u16> = ["Tile", "", "Плитка \u{1F9F1}", "a\0b"][random.below(4)]
        .encode_utf16()
        .chain((random.below(4) != 0).then_some(0))
        .chain((random.below(9) == 0).then_some(0xD800))
        .collect();
    out.extend((name.len() as u32).to_be_bytes());
    out.extend(name.iter().flat_map(|u| u.to_be_bytes()));
    let id = [&b"1234-5678"[..], b"", b"\xFF\x80id"][random.below(3)];
    out.push(id.len() as u8);
    out.extend(id);
    let channels = [3u32, 24, 1, 0][random.below(4)];
    let mut list = Vec::new();
    for v in [0, 0, height as u32, width as u32, channels] {
        list.extend(v.to_be_bytes());
    }
    let planes = if gray { 1 } else { 3 } + random.below(3);
    let mut left = planes;
    for _ in 0..channels.min(64) + 2 {
        if left == 0 || random.below(8) == 0 {
            list.extend([0; 4]);
            continue;
        }
        if random.below(12) == 0 {
            list.extend([0, 0, 0, 1, 0, 0, 0, 0]);
            continue;
        }
        left -= 1;
        // The planes of a record may differ in depth.
        let deep = deep != (random.below(8) == 0);
        let body = array(random, width, height, deep, on_grid);
        list.extend(1u32.to_be_bytes());
        list.extend((body.len() as u32).to_be_bytes());
        list.extend(body);
    }
    out.extend(3u32.to_be_bytes());
    out.extend((list.len() as u32).to_be_bytes());
    out.extend(list);
    out
}

fn body(random: &mut Random, count: usize) -> Vec<u8> {
    let mut out = Vec::new();
    for _ in 0..count {
        let record = record(random);
        out.extend((record.len() as u32).to_be_bytes());
        out.extend(record);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    out
}

#[test]
fn a_pattern_table_reads_the_same_whole_cut_and_spoilt() {
    let mut random = Random(41211);
    let (mut whole, mut spoiled) = ([0; 2], [0; 2]);
    let tally = |met: &mut [usize; 2], found: [usize; 2]| {
        met[0] += found[0];
        met[1] += found[1];
    };
    for round in 0..4_000 {
        let count = random.below(4);
        let body = body(&mut random, count);
        tally(&mut whole, same_table(&body));
        if round < 60 {
            for end in 0..body.len() {
                tally(&mut spoiled, same_table(&body[..end]));
            }
            for at in 0..body.len() {
                for value in [0, 255, body[at] ^ 1, random.next() as u8] {
                    let mut bytes = body.clone();
                    bytes[at] = value;
                    tally(&mut spoiled, same_table(&bytes));
                }
            }
        }
        for _ in 0..30 {
            let mut bytes = body.clone();
            spoil(&mut random, &mut bytes);
            tally(&mut spoiled, same_table(&bytes));
        }
    }
    assert!(whole[0] > 2_000 && whole[1] > 500, "{whole:?}");
    assert!(spoiled.iter().all(|&n| n > 50_000), "{spoiled:?}");
}

#[test]
fn a_tables_limits_are_the_same_from_both_sides() {
    // A side of 512 is read, one of 513 is not, nor one of 0.
    let mut random = Random(41212);
    for (width, height) in [
        (512, 1),
        (513, 1),
        (1, 512),
        (1, 513),
        (512, 512),
        (0, 4),
        (4, 0),
    ] {
        let mut record = [0, 0, 0, 1, 0, 0, 0, 1].to_vec();
        record.extend((height as u16).to_be_bytes());
        record.extend((width as u16).to_be_bytes());
        record.extend([0; 5]);
        let array = array(&mut random, width, height, true, false);
        record.extend([0; 8]);
        for v in [0, 0, height as u32, width as u32, 1, 1, array.len() as u32] {
            record.extend(v.to_be_bytes());
        }
        record.extend(array);
        let mut body = (record.len() as u32).to_be_bytes().to_vec();
        body.extend(record);
        let read = usize::from(width.max(height) <= 512 && width * height > 0);
        assert_eq!(same_table(&body), [read, 1 - read], "{width} × {height}");
    }
    // 4,096 records are read, and no more.
    let mut one = [0; 20].to_vec();
    one.splice(0..0, [0, 0, 0, 20]);
    for count in [4095, 4096, 4097] {
        assert_eq!(same_table(&one.repeat(count)), [0, count.min(4096)]);
    }
    // Every stored 16-bit sample, as a byte and as a code.
    for from in (0..=u32::from(u16::MAX)).step_by(512) {
        let mut record = [0, 0, 0, 1, 0, 0, 0, 1, 0, 1, 2, 0].to_vec();
        record.extend([0; 5]);
        record.extend([0; 8]);
        for v in [0u32, 0, 1, 512, 1, 1, 23 + 1024, 16, 0, 0, 1, 512] {
            record.extend(v.to_be_bytes());
        }
        record.extend([0, 16, 0]);
        record.extend((from..from + 512).flat_map(|v| (v as u16).to_be_bytes()));
        let mut body = (record.len() as u32).to_be_bytes().to_vec();
        body.extend(record);
        assert_eq!(same_table(&body), [1, 0], "{from}");
    }
}

#[test]
fn every_pattern_is_named_and_written_the_same() {
    let mut random = Random(41213);
    let mut deep = 0;
    for round in 0..5_000 {
        let styles: Vec<LayerStyle> = (0..random.below(3))
            .map(|_| inputs::style(&mut random))
            .collect();
        let held: Vec<_> = (0..random.below(3))
            .map(|_| inputs::pattern_fill(&mut random))
            .collect();
        let (styles, held): (Vec<_>, Vec<_>) = (styles.iter().collect(), held.iter().collect());
        for fill in &held {
            let pattern = &fill.pattern;
            assert_eq!(
                live::pattern_id(pattern),
                oracle::pattern_id(pattern),
                "{round}"
            );
        }
        assert_eq!(
            live::tail_bytes(&styles, &held),
            oracle::tail_bytes_with(styles.iter().copied(), &held),
            "{round}"
        );
        for sixteen in [false, true] {
            let got = live::tail_blocks(&styles, &held, sixteen);
            let want = oracle::tail_blocks_with(styles.iter().copied(), &held, sixteen);
            assert!(got == want, "{round} {sixteen}");
            let tail = live::encode_tail(&got);
            assert_eq!(tail, oracle::encode_tail(&want), "{round}");
            assert!(tail.len() as u64 <= live::tail_bytes(&styles, &held).max(tail.len() as u64));
            for (_, body) in got {
                let read = live::read_tables(&[&body]).entries();
                assert!(read.iter().all(|(_, _, tile)| tile.is_ok()), "{round}");
                let kept = |tile: &PatternTile| {
                    matches!(tile.samples.as_deref(), Some(TileSamples::Rgb16(_)))
                };
                deep += read.iter().filter(|e| e.2.as_ref().is_ok_and(kept)).count();
                same_table(&body);
            }
        }
    }
    // Bodies of every length over their padding.
    for length in 0..9 {
        let tail = [(*b"Patt", vec![7; length]), (*b"Pat2", vec![9; 2 * length])];
        assert_eq!(
            live::encode_tail(&tail),
            oracle::encode_tail(&tail),
            "{length}"
        );
    }
    assert!(deep > 2_000, "{deep}");
}

// --------------------------------------------------------- the fill records --

const KEYS: [[u8; 4]; 3] = [*b"PtFl", *b"SoCo", *b"GdFl"];

struct Tables {
    live: Table,
    oracle: PatternTable,
}

fn tables(bodies: &[Vec<u8>]) -> Tables {
    let parts: Vec<&[u8]> = bodies.iter().map(Vec::as_slice).collect();
    let mut all = PatternTable::default();
    for body in bodies {
        all.entries.extend(oracle::read_table(body).entries);
    }
    Tables {
        live: live::read_tables(&parts),
        oracle: all,
    }
}

/// A record each way; whether it is carried.
fn same_fill(key: [u8; 4], body: &[u8], tables: &Tables, colours: FxColours<'_>) -> bool {
    let got = live::fill_decode(key, body, &tables.live, colours);
    let want = fills::decode(key, body, &tables.oracle, colours);
    // Its `Debug` has every bit of a number, a zero's sign included.
    assert_eq!(
        format!("{got:?}"),
        format!("{want:?}"),
        "{}",
        String::from_utf8_lossy(&key)
    );
    got.is_ok()
}

fn fill_items(reads: &mut Reads, key: [u8; 4]) -> Items {
    let mut items = Vec::new();
    match &key {
        b"PtFl" => reads.put_pattern(&mut items, b"Algn"),
        b"SoCo" => reads.put_colour(&mut items, b"Clr "),
        _ => {
            let methods: [&[u8]; 4] = [b"Gcls", b"Gcls", b"Perc", b"linear "];
            reads.put_id(&mut items, b"gradientsInterpolationMethod", &methods);
            reads.put_gradient(&mut items);
        }
    }
    items
}

fn written(items: Items) -> Vec<u8> {
    descriptor::write(&Descriptor {
        class: b"null".to_vec(),
        items,
    })
}

#[test]
fn fill_records_read_the_same_whole_cut_and_spoilt() {
    let (spaces, tables) = (Spaces::new(false), tables(&inputs::table()));
    let mut random = Random(41214);
    let mut met = [[0; 2]; 3];
    for round in 0..18_000 {
        // An RGB file's record or a CMYK one's, 8-bit or 16-bit: a gray's, a Lab's and a 32-bit one's are `Rgb`'s too.
        let mode = [0, 2, 1][round % 3];
        let mut reads = Reads::new(random.next(), [0, 120, 15][round / 3 % 3], mode);
        for (k, key) in KEYS.into_iter().enumerate() {
            let body = written(fill_items(&mut reads, key));
            let colours = spaces.colours(&mut random, mode);
            met[k][usize::from(same_fill(key, &body, &tables, colours))] += 1;
            for _ in 0..5 {
                let mut bytes = body.clone();
                spoil(&mut random, &mut bytes);
                met[k][usize::from(same_fill(key, &bytes, &tables, colours))] += 1;
            }
            if round < 9 {
                for end in 0..body.len() {
                    same_fill(key, &body[..end], &tables, colours);
                }
                for at in 0..body.len() {
                    for value in [0, 255, body[at] ^ 1, body[at] ^ 0x20, random.next() as u8] {
                        let mut bytes = body.clone();
                        bytes[at] = value;
                        same_fill(key, &bytes, &tables, colours);
                    }
                }
            }
        }
    }
    assert!(met.iter().flatten().all(|&n| n > 10_000), "{met:?}");
    // A gray and a Lab file's solids decline, by the name of what they are not.
    let body = written(vec![(b"Clr ".to_vec(), Item::Long(0))]);
    for mode in [0, 2, 3, 4] {
        assert!(!same_fill(
            KEYS[1],
            &body,
            &tables,
            spaces.colours(&mut random, mode)
        ));
    }
}

#[test]
fn the_fixtures_fill_records_and_patterns_read_the_same() {
    let spaces = Spaces::new(false);
    let mut random = Random(41215);
    let (mut records, mut carried, mut tiles) = (0, 0, 0);
    for (_, file) in fixtures() {
        let mut held = Vec::new();
        for key in [b"Patt", b"Pat2", b"Pat3"] {
            for body in blocks(&file, key) {
                tiles += same_table(body)[0];
                held.push(body.to_vec());
            }
        }
        // A library's section, past its head.
        if file.get(2..6) == Some(b"8BSL") {
            let length = u32::from_be_bytes(file[8..12].try_into().unwrap()) as usize;
            tiles += same_table(&file[12..12 + length])[0];
        }
        let tables = tables(&held);
        for key in KEYS {
            for body in blocks(&file, &key) {
                records += 1;
                for mode in [0, 1, 2] {
                    let colours = spaces.colours(&mut random, mode);
                    carried += usize::from(same_fill(key, body, &tables, colours));
                    for _ in 0..60 {
                        let mut bytes = body.to_vec();
                        spoil(&mut random, &mut bytes);
                        same_fill(key, &bytes, &tables, colours);
                    }
                }
            }
        }
    }
    assert!(
        records > 20 && carried > 40 && tiles > 10,
        "{records} {carried} {tiles}"
    );
}

#[test]
fn fill_records_are_written_byte_for_byte_and_read_back() {
    let (into, out) = (Spaces::new(true), Spaces::new(false));
    let mut random = Random(41216);
    let mut carried = [0; 3];
    for round in 0..9_000 {
        let mode = [0, 1, 2, 5][round % 4];
        let colours = into.colours(&mut random, mode);
        let gradient = || {
            let mut random = Random(41216 + round as u64);
            let mut fill = inputs::gradient(&mut random);
            if random.below(6) != 0 && fill.style == GradientStyle::ShapeBurst {
                fill.style = GradientStyle::Linear;
            }
            let count = fill.stops.len();
            let mut wide = || {
                let row: [f32; 3] = random.components();
                row.map(|v| if v.is_finite() { v } else { 0.3 })
            };
            let linear = (round % 3 == 0).then(|| (0..count).map(|_| wide()).collect());
            let mut ink = || [0.1, 0.25, 1.0, random.unit()];
            let inks = (mode == 2).then(|| (0..count).map(|_| ink()).collect());
            Gradient {
                fill,
                linear,
                inks,
                losses: Vec::new(),
            }
        };
        let number = |random: &mut Random| f64::from(random.unit());
        let pattern = inputs::pattern_fill(&mut random);
        let color = [
            number(&mut random),
            number(&mut random),
            number(&mut random),
        ];
        let linear = (random.below(2) == 0).then(|| [1.2, -0.1, random.unit()]);
        let ink = [number(&mut random), 0.0, 1.0, number(&mut random)];
        let made = |kind: usize| match kind {
            0 => Written::Pattern(pattern.clone()),
            1 if mode == 2 => Written::SolidInk(ink),
            1 => Written::Solid(color, linear),
            _ => Written::Gradient(gradient()),
        };
        let none: [&LayerStyle; 0] = [];
        let tail = live::tail_blocks(&none, &[&pattern], true);
        let tables = tables(&[tail[0].1.clone()]);
        for (k, count) in carried.iter_mut().enumerate() {
            let (key, body) = live::fill_encode(made(k), colours);
            assert_eq!(
                (key, body.clone()),
                fills::encode(&made(k), colours),
                "{round} {k}"
            );
            assert_eq!(key, KEYS[k]);
            let colours = out.colours(&mut random, if mode == 5 { 0 } else { mode });
            *count += usize::from(same_fill(key, &body, &tables, colours));
        }
    }
    assert!(carried.iter().all(|&n| n > 5_000), "{carried:?}");
}

// --------------------------------------------- the planes and the rectangle --

#[test]
fn a_records_planes_and_rectangle_are_the_same() {
    let mut random = Random(41217);
    const SIDES: [i32; 9] = [0, 1, 7, -3, 20, 50, -40, i32::MAX, i32::MIN];
    for _ in 0..30_000 {
        let size = (random.below(12) as u32, random.below(9) as u32);
        let count = (size.0 * size.1) as usize;
        let offset = (random.below(30) as i32 - 15, random.below(30) as i32 - 15);
        let offset = match random.below(20) {
            0 => (i32::MAX, i32::MIN),
            _ => offset,
        };
        let (top, left) = (random.below(20) as i32 - 9, random.below(20) as i32 - 9);
        let rect = [
            top,
            left,
            top + random.below(14) as i32 - 2,
            left + random.below(14) as i32 - 2,
        ];
        let at = (size, offset, rect);
        // At times fewer samples than the size says.
        let count = count - random.below(3).min(count);
        let samples: Vec<[u16; 5]> = (0..count)
            .map(|_| std::array::from_fn(|_| random.next() as u16))
            .collect();
        let four: Vec<[u16; 4]> = samples.iter().map(|s| [s[0], s[1], s[2], s[3]]).collect();
        let bytes: Vec<[u8; 4]> = four.iter().map(|s| s.map(|v| v as u8)).collect();
        let floats: Vec<[f32; 4]> = four.iter().map(|s| s.map(f32::from)).collect();
        macro_rules! hold {
            ($live:ident, $samples:expr, $clear:expr) => {
                let want = fills::planes($samples.iter().copied(), size, offset, rect, $clear);
                assert_eq!(live::$live(&$samples, at, $clear), want, "{at:?}");
            };
        }
        hold!(planes8, bytes, 9u8);
        hold!(planes16, four, 0u16);
        hold!(planes_ink, samples, 7u16);
        hold!(planes32, floats, 0.5f32);
        let side = |random: &mut Random| SIDES[random.below(SIDES.len())];
        let bounds = std::array::from_fn(|_| side(&mut random));
        let outside = [0, 0, 1, 255][random.below(4)];
        let mask = (bounds, outside, random.below(4) != 0);
        let canvas = [0, 1, 30, i32::MAX as u32, u32::MAX];
        let canvas = (canvas[random.below(5)], canvas[random.below(5)]);
        for mask in [None, Some(mask)] {
            let want = fills::record_rect(canvas, mask);
            assert_eq!(live::record_rect(canvas, mask), want, "{canvas:?} {mask:?}");
        }
    }
}

#[test]
fn a_records_reference_point_is_the_same() {
    let mut random = Random(41218);
    let mut written = 0;
    for _ in 0..20_000 {
        let style = inputs::style(&mut random);
        let mut point = || match random.below(4) {
            0 => (0, 0),
            1 => (i32::MIN, i32::MAX),
            _ => (random.below(99) as i32 - 50, random.below(99) as i32 - 50),
        };
        let (offset, reference) = (point(), point());
        for style in [None, Some(&style)] {
            let got = live::record_reference(style, offset, reference);
            assert_eq!(
                got,
                pattern_fill::record_reference(style, offset, reference)
            );
            written += usize::from(got.is_some());
        }
        assert_eq!(
            live::reference_block(reference),
            fills::reference_block(reference)
        );
        let body: Vec<u8> = (0..random.below(20)).map(|_| random.next() as u8).collect();
        let bits = |p: Option<(f64, f64)>| p.map(|(x, y)| (x.to_bits(), y.to_bits()));
        assert_eq!(
            bits(live::reference_of(&body)),
            bits(pattern_fill::reference_of(&body))
        );
    }
    assert!(written > 15_000, "{written}");
}
