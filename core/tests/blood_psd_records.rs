//! A PSD's rows, layer comp items, path records and saved-channel resources in `blood/` against the Rust they replaced
//! (`common/psd_*_oracle.rs`): every answer and every refusal's words, over whole bodies, bodies cut at every length and
//! spoilt ones, and the bytes written.

use doctored_core::blood::probe_records as live;
use doctored_core::path_geometry::{Anchor, FillRule, PathShape, Subpath, SubpathOp};

use crate::psd_comp_records_oracle as comps;
use crate::psd_framing_oracle as framing;
use crate::psd_path_records_oracle as paths;
use crate::psd_spot_records_oracle as spots;
use crate::random_bits::Random;
use crate::tiff_inputs::spoil;

fn bytes(random: &mut Random, len: usize) -> Vec<u8> {
    (0..len).map(|_| random.next() as u8).collect()
}

/// `body` cut at every length, then whole in `rounds` spoilt ways.
fn each_way(
    random: &mut Random,
    body: &[u8],
    rounds: usize,
    mut same: impl FnMut(&mut Random, &[u8]),
) {
    for end in 0..=body.len() {
        same(random, &body[..end]);
    }
    for _ in 0..rounds {
        let mut bytes = body.to_vec();
        spoil(random, &mut bytes);
        same(random, &bytes);
    }
}

// ------------------------------------------------------------------- rows --

fn same_rows(plane: &[u8], rows: usize, large: bool) -> bool {
    let got = live::rle_rows(plane, rows, large);
    let want = framing::rle_rows(plane, rows, large);
    assert_eq!(got, want, "{rows} rows, large {large}, of {}", plane.len());
    got.is_ok()
}

#[test]
fn the_row_table_reads_the_same() {
    let mut random = Random(3701);
    let mut whole = 0;
    for round in 0..4000 {
        let large = round % 2 == 0;
        let rows = match round % 100 {
            0 => 1023 + random.below(3),
            1 => 2048,
            _ => random.below(12),
        };
        let (mut table, mut data) = (Vec::new(), Vec::new());
        for _ in 0..rows {
            let len = random.below(9);
            if large {
                table.extend((len as u32).to_be_bytes());
            } else {
                table.extend((len as u16).to_be_bytes());
            }
            data.extend(bytes(&mut random, len));
        }
        table.extend(data);
        whole += usize::from(same_rows(&table, rows, large));
        let spoilings = if rows > 100 { 3 } else { 60 };
        if rows <= 12 {
            each_way(&mut random, &table, spoilings, |random, plane| {
                let rows = (rows + random.below(3)).saturating_sub(random.below(2));
                whole += usize::from(same_rows(plane, rows, large));
            });
        } else {
            table.push(0);
            same_rows(&table, rows, large);
            table.truncate(table.len() - 2 - random.below(4));
            same_rows(&table, rows, large);
        }
    }
    assert!(whole > 4000, "{whole}");
    for rows in [
        usize::MAX,
        usize::MAX / 2,
        usize::MAX / 2 + 1,
        usize::MAX / 4,
        usize::MAX / 4 + 1,
    ] {
        for large in [false, true] {
            assert!(!same_rows(&[0; 9], rows, large));
        }
    }
}

fn same_packbits(bytes: &[u8], width: usize) -> bool {
    let got = live::unpack_packbits(bytes, width);
    assert_eq!(
        got,
        framing::unpack_packbits(bytes, width),
        "{bytes:?} as {width}"
    );
    assert_eq!(
        live::validate_packbits(bytes, width),
        framing::validate_packbits(bytes, width),
        "{bytes:?} as {width}"
    );
    got.is_ok()
}

#[test]
fn packbits_reads_the_same() {
    // Every control byte and what follows it, at each width about its own.
    for control in 0..=255u8 {
        let count = usize::from(control.wrapping_neg()) + 1;
        for follow in 0..=130 {
            let mut row = vec![control];
            row.extend((0..follow).map(|i| i as u8 ^ 0x5A));
            let literal = usize::from(control) + 1;
            for width in [0, 1, literal - 1, literal, literal + 1, count, count + 1] {
                same_packbits(&row[..], width);
            }
        }
    }
    let mut random = Random(3702);
    let mut whole = 0;
    for _ in 0..300_000 {
        let (mut row, mut width) = (Vec::new(), 0);
        for _ in 0..random.below(6) {
            match random.below(5) {
                0 => row.push(128),
                1 | 2 => {
                    let most = if random.below(9) == 0 { 128 } else { 6 };
                    let n = 1 + random.below(most);
                    row.push((n - 1) as u8);
                    row.extend(bytes(&mut random, n));
                    width += n;
                }
                _ => {
                    let most = if random.below(9) == 0 { 127 } else { 6 };
                    let n = 2 + random.below(most);
                    row.extend([(257 - n) as u8, random.next() as u8]);
                    width += n;
                }
            }
        }
        if random.below(4) == 0 {
            spoil(&mut random, &mut row);
        }
        let width = [width, width, width + 1, width.saturating_sub(1)][random.below(4)];
        whole += usize::from(same_packbits(&row, width));
    }
    assert!(whole > 80_000, "{whole}");
}

// ------------------------------------------------------------ layer comps --

fn item(signature: &[u8; 4], key: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = signature.to_vec();
    out.extend(key);
    out.extend([1, 0, 0, 0]);
    out.extend((data.len() as u32).to_be_bytes());
    out.extend(data);
    out
}

fn shmd(count: u32, items: &[Vec<u8>]) -> Vec<u8> {
    let mut out = count.to_be_bytes().to_vec();
    out.extend(items.concat());
    out
}

fn same_cmls(body: &[u8]) -> bool {
    let got = live::cmls(body);
    assert_eq!(got, comps::cmls(body), "{body:?}");
    got.is_ok_and(|data| data.is_some())
}

#[test]
fn a_records_comp_item_is_found_and_framed_the_same() {
    let mut random = Random(3703);
    let mut found = 0;
    for _ in 0..1500 {
        let items: Vec<_> = (0..random.below(5))
            .map(|_| {
                let key = [b"cmls", b"cust", b"mlst", b"CMLS"][random.below(4)];
                let len = random.below(20);
                item(b"8BIM", key, &bytes(&mut random, len))
            })
            .collect();
        let count = (items.len() + random.below(3)).saturating_sub(random.below(2));
        let body = shmd(count as u32, &items);
        each_way(&mut random, &body, 200, |_, body| {
            found += usize::from(same_cmls(body));
        });
    }
    assert!(found > 10_000, "{found}");
    // The walk's bound, from both sides, and the most a count holds.
    for before in [4094, 4095, 4096, 4097] {
        let mut items = vec![item(b"8BIM", b"cust", &[]); before];
        items.push(item(b"8BIM", b"cmls", &[7]));
        for count in [before as u32 + 1, before as u32, 4096, u32::MAX] {
            let got = same_cmls(&shmd(count, &items));
            assert_eq!(got, before < 4096 && count as usize > before);
        }
    }
    for len in 0..300 {
        let data = bytes(&mut random, len);
        assert_eq!(live::framed(&data), comps::framed(data.clone()));
    }
}

// ------------------------------------------------------------------ paths --

/// A shape by its numbers' bits, and the rest of it.
type Bits = (Vec<(bool, Vec<([u64; 6], bool)>)>, String);

fn shape_bits(shape: &PathShape) -> Bits {
    let anchor = |a: &Anchor| {
        let [p, i, o] = [a.point, a.handle_in, a.handle_out].map(|p| p.map(f64::to_bits));
        ([p[0], p[1], i[0], i[1], o[0], o[1]], a.smooth)
    };
    let subpaths = shape.subpaths.iter();
    (
        subpaths
            .map(|s| (s.closed, s.anchors.iter().map(anchor).collect()))
            .collect(),
        format!("{:?} {:?}", shape.fill_rule, shape.ops),
    )
}

type PathBits = Result<(Bits, bool, bool, Vec<i16>), String>;

fn got_path(path: Result<live::Path, String>) -> PathBits {
    path.map(|(shape, inverted, unheld, words)| (shape_bits(&shape), inverted, unheld, words))
}

fn want_path(path: Result<paths::Decoded, String>) -> PathBits {
    path.map(|d| (shape_bits(&d.shape), d.inverted, d.unheld, d.operations))
}

const CANVASES: [(u32, u32); 6] = [
    (640, 480),
    (1, 1),
    (300_000, 299_999),
    (0, 7),
    (u32::MAX, 3),
    (4093, 2731),
];

fn same_path(body: &[u8], canvas: (u32, u32)) -> bool {
    let got = got_path(live::path_decode(body, canvas));
    assert_eq!(
        got,
        want_path(paths::decode(body, canvas)),
        "{canvas:?}: {body:?}"
    );
    got.is_ok()
}

/// The records of a few subpaths, each with its count of knots or near it.
fn records(random: &mut Random) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let mut record = |selector: u16, body: &[u8]| {
        out.extend(selector.to_be_bytes());
        out.extend(body);
        out.extend(std::iter::repeat_n(0, 24 - body.len()));
    };
    record(6, &[]);
    if random.below(3) > 0 {
        record(8, &[0, random.below(3) as u8]);
    }
    let one_word = random.below(4);
    for _ in 0..random.below(5) {
        let knots = random.below(4);
        let closed = random.below(2) == 0;
        let word = match (one_word, random.below(20)) {
            (_, 0) => random.next() as u16,
            (0, _) => 0,
            (1, _) => 1,
            _ => random.below(4) as u16,
        };
        let mut length = (knots as u16).to_be_bytes().to_vec();
        length.extend(word.to_be_bytes());
        length.extend([0, 1]);
        record(if closed { 0 } else { 3 }, &length);
        for _ in 0..knots {
            let selector = [[4, 5], [1, 2]][usize::from(closed)][random.below(2)];
            let knot: Vec<u8> = (0..6)
                .flat_map(|_| {
                    let v = match random.below(5) {
                        0 => [i32::MIN, i32::MAX, 0, -1, 1][random.below(5)],
                        1 => random.next() as i32,
                        _ => random.next() as i32 >> 7,
                    };
                    v.to_be_bytes()
                })
                .collect();
            record(selector, &knot);
        }
        if random.below(12) == 0 {
            record(random.below(11) as u16, &[]);
        }
    }
    out
}

#[test]
fn path_records_read_the_same() {
    let mut random = Random(3704);
    let mut whole = 0;
    for round in 0..3000 {
        let body = records(&mut random);
        whole += usize::from(same_path(&body, CANVASES[round % CANVASES.len()]));
        for _ in 0..100 {
            let mut bytes = body.clone();
            if random.below(2) == 0 {
                // A record's selector, count or word, where most of the refusals are.
                let at = random.below(bytes.len() / 26) * 26 + 2 * random.below(3);
                let v = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 65535][random.below(11)] as u16;
                bytes[at..at + 2].copy_from_slice(&v.to_be_bytes());
            } else {
                spoil(&mut random, &mut bytes);
            }
            let canvas = CANVASES[random.below(CANVASES.len())];
            whole += usize::from(same_path(&bytes, canvas));
        }
        if round < 60 {
            for end in 0..body.len() {
                same_path(&body[..end], (640, 480));
            }
        }
        // The same records behind a vector mask's header.
        let mut mask = [0u8, 0, 0, 3, 0, 0, 0, random.below(8) as u8].to_vec();
        mask.extend(&body);
        each_way(
            &mut random,
            &mask[..mask.len().min(60)],
            20,
            |random, body| {
                let canvas = CANVASES[random.below(CANVASES.len())];
                let got = live::vmsk_decode(body, canvas).map(|(p, f)| (got_path(Ok(p)), f));
                let want = paths::decode_vmsk(body, canvas).map(|(p, f)| (want_path(Ok(p)), f));
                assert_eq!(got, want, "{canvas:?}: {body:?}");
            },
        );
    }
    assert!(whole > 100_000, "{whole}");
}

const OPS: [SubpathOp; 4] = [
    SubpathOp::Unite,
    SubpathOp::Subtract,
    SubpathOp::Intersect,
    SubpathOp::Exclude,
];

fn shape(random: &mut Random, canvas: (u32, u32), wild: usize) -> PathShape {
    let coordinate = |random: &mut Random, side: u32| -> f64 {
        let side = f64::from(side);
        if random.below(1000) < wild {
            let edges = [
                128.0,
                -128.0,
                128.0f64.next_down(),
                -(128.0f64.next_down()),
                127.999_999_97,
                f64::NAN,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::MAX,
            ];
            return edges[random.below(edges.len())] * side;
        }
        match random.below(8) {
            0 => 0.0,
            1 => -0.0,
            // Halfway between two fractions.
            2 => (random.below(1 << 25) as f64 + 0.5) / 16_777_216.0 * side,
            3 => -(random.below(1 << 25) as f64 + 0.5) / 16_777_216.0 * side,
            _ => (f64::from(random.unit()) * 3.0 - 1.0) * side,
        }
    };
    let point = |random: &mut Random| [coordinate(random, canvas.0), coordinate(random, canvas.1)];
    let subpaths: Vec<Subpath> = (0..random.below(5))
        .map(|_| Subpath {
            anchors: (0..random.below(5))
                .map(|_| Anchor {
                    point: point(random),
                    handle_in: point(random),
                    handle_out: point(random),
                    smooth: random.below(2) == 0,
                })
                .collect(),
            closed: random.below(2) == 0,
        })
        .collect();
    let one = OPS[random.below(4)];
    let held = (subpaths.len() + random.below(2)).saturating_sub(random.below(2));
    let mut ops = vec![one; held];
    for op in &mut ops {
        if random.below(3) == 0 && random.below(2) == 0 {
            *op = OPS[random.below(4)];
        }
    }
    PathShape {
        ops: (random.below(2) == 0).then_some(ops),
        subpaths,
        fill_rule: [FillRule::NonZero, FillRule::NonZero, FillRule::EvenOdd][random.below(3)],
    }
}

#[test]
fn path_records_are_written_the_same() {
    let mut random = Random(3705);
    let (mut written, mut back, mut uniform) = (0, 0, 0);
    for round in 0..200_000 {
        let canvas = CANVASES[random.below(CANVASES.len())];
        let shape = shape(&mut random, canvas, [0, 0, 10][round % 3]);
        let inverted = random.below(2) == 0;
        let got = live::path_encode(&shape, canvas, inverted);
        let want = paths::encode(&shape, canvas, inverted);
        assert_eq!(got, want, "{canvas:?}: {shape:?}");
        let flags = random.next() as u32;
        assert_eq!(
            live::vmsk_encode(&shape, canvas, flags),
            paths::encode_vmsk(&shape, canvas, flags)
        );
        let one = live::uniform_ops(&shape);
        assert_eq!(one, paths::uniform_ops(&shape), "{:?}", shape.ops);
        uniform += usize::from(one.is_some());
        if let Ok(records) = got {
            written += 1;
            back += usize::from(same_path(&records, canvas));
        }
    }
    assert!(
        written > 60_000 && back == written && uniform > 5000,
        "{written} {back} {uniform}"
    );
    // The most anchors a length record counts, and one more, before and after a coordinate out of range.
    let corner = Anchor::corner([3.0, 4.0]);
    for count in [65_535, 65_536] {
        for bad in [false, true] {
            let mut first = vec![corner; 2];
            if bad {
                first[1].point[0] = f64::NAN;
            }
            let long = vec![corner; count];
            let closed = true;
            let subpaths = [first, long].map(|anchors| Subpath { anchors, closed });
            let shape = PathShape {
                subpaths: subpaths.into(),
                ..PathShape::default()
            };
            let got = live::path_encode(&shape, (9, 9), false);
            assert_eq!(got, paths::encode(&shape, (9, 9), false), "{count}");
            assert_eq!(got.is_ok(), count == 65_535 && !bad);
        }
    }
}

#[test]
fn the_clipping_path_reads_and_writes_the_same() {
    let mut random = Random(3706);
    for len in 0..300 {
        let mut body = bytes(&mut random, len);
        for name in [0, 1, len.saturating_sub(2), len.saturating_sub(1), len, 255] {
            if let Some(first) = body.first_mut() {
                *first = name as u8;
            }
            assert_eq!(live::clipping_decode(&body), paths::decode_clipping(&body));
        }
        let name = bytes(&mut random, len);
        for tail in [0, 1, 3, 4, 6, 9] {
            let tail = bytes(&mut random, tail);
            let got = live::clipping_encode(&name, &tail);
            assert_eq!(got, paths::encode_clipping(&name, &tail));
            assert_eq!(got.is_some(), len <= 255);
        }
    }
    let flatness = |tail: &[u8]| {
        let got = live::clipping_flatness(tail);
        assert_eq!(
            got.to_bits(),
            paths::clipping_flatness(tail).to_bits(),
            "{tail:?}"
        );
        got
    };
    let set = |tail: &[u8], value: f64| {
        let got = live::clipping_with_flatness(tail, value);
        let want = paths::clipping_tail_with_flatness(tail, value);
        assert_eq!(got, want, "{value} in {tail:?}");
        got.is_ok()
    };
    // Every word an edit may set and more, read, and handed back.
    for word in (0..7_000_000).step_by(3).chain([i32::MAX, -1, i32::MIN]) {
        let mut tail = word.to_be_bytes().to_vec();
        tail.extend([0, 1]);
        let read = flatness(&tail);
        if word % 7 == 0 {
            assert!(set(&tail, read));
        }
    }
    let edges = [
        0.0,
        -0.0,
        0.2,
        0.2f64.next_down(),
        0.2f64.next_up(),
        100.0,
        100.0f64.next_up(),
        100.000_001,
        1.0e-9,
        -1.0e-9,
        -1.0,
        32767.0,
        32768.0,
        -32768.0,
        1.0e300,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ];
    let mut allowed = 0;
    for round in 0..200_000 {
        let len = random.below(9);
        let mut tail = bytes(&mut random, len);
        match random.below(4) {
            0 => tail.iter_mut().for_each(|b| *b = 0),
            1 => tail = vec![0, 0, 0, 0, 0, 1],
            2 if len >= 4 => tail[0] = 0,
            _ => {}
        }
        assert_eq!(live::clipping_kept(&tail), paths::kept_clipping_tail(&tail));
        flatness(&tail);
        let value = match round % 3 {
            0 => edges[random.below(edges.len())],
            1 => flatness(&tail) + [0.0, 1.0e-6, -1.0e-6, 1.0e-5][random.below(4)],
            _ => f64::from(random.unit()) * 110.0 - 5.0,
        };
        allowed += usize::from(set(&tail, value));
    }
    assert!(allowed > 80_000 && allowed < 190_000, "{allowed}");
}

// --------------------------------------------------------- saved channels --

/// The four names of a saved channel's lists' bodies: Pascal, Unicode and DisplayInfo.
fn lists(random: &mut Random, count: usize) -> [Vec<u8>; 3] {
    let (mut pascal, mut unicode, mut display) = (Vec::new(), Vec::new(), vec![0, 0, 0, 1]);
    for _ in 0..count {
        let len = random.below(6);
        pascal.push(len as u8);
        pascal.extend(bytes(random, len));
        let units: Vec<u16> = (0..random.below(6))
            .map(|_| [0, 0x41, 0xE9, 0xD83D, 0xDE00, 0xFFFF, random.next() as u16][random.below(7)])
            .collect();
        unicode.extend((units.len() as u32).to_be_bytes());
        unicode.extend(units.iter().flat_map(|u| u.to_be_bytes()));
        display.extend(bytes(random, 13));
    }
    [pascal, unicode, display]
}

#[test]
fn saved_channels_read_the_same() {
    let mut random = Random(3707);
    let (mut whole, mut led) = (0, 0);
    let mut same = |random: &mut Random, given: [Option<&[u8]>; 3], listed: usize| {
        let count = [
            listed,
            listed,
            listed.wrapping_sub(1),
            listed + 1,
            random.below(4),
        ][random.below(5)];
        let count = if count == usize::MAX { 0 } else { count };
        for merged in [false, true] {
            let [pascal, unicode, display] = given;
            let got = live::read_saved(pascal, unicode, display, count, merged);
            let plain = |s: spots::SavedChannel| {
                let d = s.display;
                (s.name, d.color_space, d.color, d.opacity, d.kind)
            };
            let want = spots::read_saved(pascal, unicode, display, count, merged);
            let want = want.map(|saved| saved.into_iter().map(plain).collect::<Vec<_>>());
            assert_eq!(got, want, "{count}, merged {merged}: {given:?}");
            whole += usize::from(got.is_ok());
            led += usize::from(got.is_ok() && count + 1 == listed);
        }
    };
    for _ in 0..3000 {
        let count = random.below(5);
        let bodies = lists(&mut random, count);
        let [pascal, unicode, display] = &bodies;
        for absent in 0..8 {
            let held = |i: usize| (absent & (1 << i) == 0).then_some(&bodies[i][..]);
            same(&mut random, [held(0), held(1), held(2)], count);
        }
        each_way(&mut random, pascal, 30, |random, body| {
            same(random, [Some(body), None, Some(display)], count);
        });
        each_way(&mut random, unicode, 40, |random, body| {
            same(random, [None, Some(body), Some(display)], count);
        });
        each_way(&mut random, display, 30, |random, body| {
            same(random, [None, Some(unicode), Some(body)], count);
        });
    }
    assert!(whole > 50_000 && led > 5000, "{whole} {led}");
}

#[test]
fn a_spot_ink_reads_the_same() {
    let lab = |space: u16, color: [u16; 4], opacity: u16| {
        let got = live::spot_lab(space, color, opacity);
        let record = spots::DisplayInfo {
            color_space: space,
            color,
            opacity,
            kind: 2,
        };
        let bits = |ink: Option<([f64; 3], u8)>| ink.map(|(lab, s)| (lab.map(f64::to_bits), s));
        assert_eq!(bits(got), bits(spots::spot_lab(&record)), "{record:?}");
    };
    for word in 0..=u16::MAX {
        lab(7, [word, word.wrapping_mul(3), !word, word], word % 103);
        lab(word, [1, 2, 3, 4], 50);
        lab(7, [1, 2, 3, 4], word);
    }
}

#[test]
fn saved_channels_are_written_the_same() {
    let mut random = Random(3708);
    let pieces = ["", "a", "é", "漢", "😀", "\0", "Spot ", "ß\u{301}"];
    let numbers = [
        0.0,
        -0.0,
        100.0,
        327.67,
        327.675,
        327.68,
        -327.68,
        -327.685,
        1.0e9,
        -1.0e9,
        0.005,
        -0.005,
        0.015,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ];
    for round in 0..40_000 {
        let names: Vec<String> = (0..random.below(5))
            .map(|_| {
                let most = if round % 20 == 0 { 300 } else { 6 };
                (0..random.below(most))
                    .map(|_| pieces[random.below(pieces.len())])
                    .collect()
            })
            .collect();
        let number = |random: &mut Random| match random.below(3) {
            0 => numbers[random.below(numbers.len())],
            // Halfway between two words.
            1 => (random.below(20_000) as f64 - 10_000.0 + 0.5) / 100.0,
            _ => f64::from(random.unit()) * 260.0 - 130.0,
        };
        let inks: Vec<(&str, [f64; 3], u8)> = names
            .iter()
            .map(|name| {
                let lab = std::array::from_fn(|_| number(&mut random));
                (name.as_str(), lab, random.next() as u8)
            })
            .collect();
        for led in [false, true] {
            let got = live::spot_resources(&inks, led);
            assert_eq!(got, spots::encode_resources(&inks, led), "{led}: {inks:?}");
        }
    }
}

#[test]
fn the_polarity_turns_every_sample_the_same() {
    let mut run: Vec<u8> = (0..=255).collect();
    let want: Vec<u8> = (0..=255).map(|v| spots::stored(v, 255) as u8).collect();
    live::stored_run(&mut run, false);
    assert_eq!(run, want);
    let words: Vec<u16> = (0..=u16::MAX).collect();
    let turned: Vec<u16> = words.iter().map(|&v| spots::stored(v, 65535)).collect();
    let laid = |words: &[u16]| {
        words
            .iter()
            .flat_map(|v| v.to_be_bytes())
            .collect::<Vec<_>>()
    };
    let mut run = laid(&words);
    run.push(9);
    live::stored_run(&mut run, true);
    assert_eq!(run.pop(), Some(9), "a last odd byte is no sample");
    assert_eq!(run, laid(&turned));
    assert_eq!(live::stored_words(&words, false), laid(&turned));
    let narrowed = |&v: &u16| ((u32::from(v) + 128) / 257) as u8;
    let want: Vec<u8> = turned.iter().map(narrowed).collect();
    assert_eq!(live::stored_words(&words, true), want);
}
