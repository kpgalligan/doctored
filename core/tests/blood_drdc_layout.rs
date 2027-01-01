//! The byte native file as it is laid out in Blood (`blood/drdc.blood`, `doc_guide.blood`), its save plan (`drdc_save_plan.blood`) and
//! what frames its larger tables (`{generated,path,warp}_native.blood`, `gen_variations.blood`), against the Rust they replaced
//! (`common/{drdc,drdc_save_plan,native_framing}_oracle.rs`).

use std::collections::BTreeMap;
use std::sync::Arc;

use doctored_core::blood::probe_drdc::{
    self as live, GeneratedVariations, LayerFacts, Planned, Variation,
};

use crate::drdc_oracle as oracle;
use crate::drdc_save_plan_oracle as plan_oracle;
use crate::native_framing_oracle as framing;
use crate::random_bits::{Random, EDGES};

fn below(random: &mut Random, n: usize) -> usize {
    (random.next() % n as u64) as usize
}

fn one_in(random: &mut Random, n: usize) -> bool {
    below(random, n) == 0
}

/// An f32 of any bits, or one a clamp or a sign meets.
fn float(random: &mut Random) -> f32 {
    match below(random, 3) {
        0 => f32::from_bits(random.next() as u32),
        1 => EDGES[below(random, EDGES.len())],
        _ => below(random, 1000) as f32 / 999.0,
    }
}

fn double(random: &mut Random, near: f64) -> f64 {
    let edges = [0.0, -0.0, f64::NAN, f64::INFINITY, -f64::INFINITY, 1e304];
    match below(random, 8) {
        0 => f64::from_bits(random.next()),
        1 => edges[below(random, 6)],
        2 => near,
        3 => near + [0.000_049, 0.000_05, 0.000_051, -0.000_05][below(random, 4)],
        4 => -(below(random, 100) as f64) / 7.0,
        _ => near * (random.next() % 100_001) as f64 / 100_000.0,
    }
}

/// A name of characters of each length in bytes, about `n` bytes of them.
fn name(random: &mut Random, n: usize) -> String {
    let mut name = String::new();
    while name.len() < n {
        name.push(['a', '\0', 'é', '層', '🖌', '\u{301}'][below(random, 6)]);
    }
    name
}

/// What either side answers, kept so a test sees that it heard each refusal.
#[derive(Default)]
struct Heard(BTreeMap<String, usize>);

impl Heard {
    fn same<T: PartialEq + std::fmt::Debug>(
        &mut self,
        got: Result<T, String>,
        want: Result<T, String>,
        case: &dyn std::fmt::Debug,
    ) {
        assert_eq!(got, want, "{case:?}");
        if let Err(why) = got {
            // The numbers in a sentence are no part of what it says.
            let why = why.replace(|c: char| c.is_ascii_digit(), "");
            *self.0.entry(why).or_default() += 1;
        }
    }
}

const WORDS: [u32; 38] = [
    28, 38, 41, 43, 49, 51, 53, 56, 59, 61, 63, 71, 72, 74, 79, 89, 90, 91, 92, 93, 94, 95, 96, 97,
    98, 99, 100, 101, 102, 103, 104, 105, 111, 112, 113, 114, 115, 116,
];

#[test]
fn a_files_words_stand_in_the_same_order() {
    let mut random = Random(4710);
    let same = |carried: &[u32], random: &mut Random| {
        let size = [random.next() as u32, random.next() as u32];
        let light = [float(random), float(random)];
        let (version, layers) = (random.next() as u32, below(random, 1025));
        let got = live::head(carried, version, size, layers, light).unwrap();
        assert_eq!(got, oracle::head(carried, version, size, layers, light));
        assert_eq!(got.len(), 32 + 4 * carried.len(), "{carried:?}");
    };
    same(&[], &mut random);
    same(&WORDS, &mut random);
    for a in WORDS {
        same(&[a], &mut random);
        for b in WORDS {
            if a != b {
                same(&[a, b], &mut random);
            }
        }
    }
    for _ in 0..20_000 {
        // Any of them, told in any order.
        let mut carried: Vec<u32> = WORDS
            .into_iter()
            .filter(|_| one_in(&mut random, 3))
            .collect();
        for i in (1..carried.len()).rev() {
            carried.swap(i, below(&mut random, i + 1));
        }
        same(&carried, &mut random);
    }
}

fn facts(random: &mut Random) -> LayerFacts {
    let side = |r: &mut Random| [1, 7, 65_535, 65_536, 65_537, r.next() as u32][below(r, 6)];
    let place = |r: &mut Random| [0, -1, i32::MIN, i32::MAX, r.next() as i32][below(r, 5)];
    LayerFacts {
        offset: (place(random), place(random)),
        opacity: float(random),
        blend: below(random, 29) as u32,
        flags: std::array::from_fn(|_| one_in(random, 2)),
        locks: random.next() as u32,
        link: random.next() as u32,
        depth: random.next() as u16,
        mask: (side(random), side(random)),
        mask_offset: (place(random), place(random)),
        density: float(random),
        feather: float(random),
    }
}

fn slot(random: &mut Random, cap: usize) -> Option<usize> {
    let lengths = [0, 1, cap - 1, cap, cap + 1, u32::MAX as usize, 1 << 40];
    (!one_in(random, 3)).then(|| match below(random, 2) {
        0 => lengths[below(random, 7)],
        _ => below(random, cap),
    })
}

const MIB16: usize = 16 << 20;

#[test]
fn a_layers_record_is_laid_out_the_same() {
    let mut random = Random(4711);
    let mut heard = Heard::default();
    for round in 0..200_000 {
        let layer = facts(&mut random);
        let name = match round % 500 {
            // The cut of a long name: at the cap, and inside each character that may stand on it.
            0 => {
                let n = 65_530 + below(&mut random, 12);
                name(&mut random, n)
            }
            _ => {
                let n = below(&mut random, 30);
                name(&mut random, n)
            }
        };
        let (meta, style) = (slot(&mut random, MIB16), slot(&mut random, MIB16));
        let got = live::layer(&layer, &name, meta, style).unwrap();
        let want = oracle::layer(&layer, &name, meta, style);
        let case = (&layer, name.len(), meta, style);
        assert_eq!(got.0, want.0, "{case:?}");
        heard.same(got.1, want.1, &case);
        heard.same(got.2, want.2, &case);
        heard.same(got.3, want.3, &case);
        assert_eq!(got.4, want.4, "{case:?}");
    }
    assert!(
        heard.0.len() == 3 && heard.0.values().all(|&n| n > 5000),
        "{:?}",
        heard.0
    );
}

#[test]
fn a_long_name_is_cut_at_the_same_character() {
    let layer = facts(&mut Random(4712));
    for lead in 65_520..65_540 {
        for c in ['a', 'é', '層', '🖌'] {
            let name = format!("{}{c}{c}{c}tail", "x".repeat(lead));
            let got = live::layer(&layer, &name, None, None).unwrap().0;
            assert_eq!(
                got,
                oracle::layer(&layer, &name, None, None).0,
                "{lead} {c}"
            );
        }
    }
}

#[test]
fn groups_ask_for_the_same_canvas() {
    let mut random = Random(4713);
    let mut counted = 0;
    for _ in 0..100_000 {
        let layers: Vec<_> = (0..below(&mut random, 6))
            .map(|_| {
                let mut layer = facts(&mut random);
                // Mostly a pass-through group with one reason at most to be counted.
                if !one_in(&mut random, 4) {
                    layer.blend = 27;
                    layer.opacity = [1.0, 0.999_999_94, f32::NAN, 2.0][below(&mut random, 4)];
                    layer.flags = [true, false, false, false, true, true, true, false];
                    layer.flags[below(&mut random, 8)] ^= true;
                }
                layer
            })
            .collect();
        let size = [1, 30_000, u32::MAX][below(&mut random, 3)];
        let (width, height) = (size, [size, 3][below(&mut random, 2)]);
        let got = live::group_pixels(&layers, width, height);
        assert_eq!(
            got,
            oracle::group_pixels(&layers, width, height),
            "{layers:?}"
        );
        counted += usize::from(got != 0);
    }
    assert!((20_000..80_000).contains(&counted), "{counted}");
}

#[test]
fn channels_and_the_tail_are_laid_out_the_same() {
    let mut random = Random(4714);
    let mut heard = Heard::default();
    for round in 0..200_000 {
        let canvas = [
            1 + below(&mut random, 40) as u32,
            1 + below(&mut random, 40) as u32,
        ];
        let mut plane = canvas;
        if one_in(&mut random, 5) {
            plane[below(&mut random, 2)] += 1;
        }
        let n = if round % 1000 == 0 { 65_530 } else { 0 } + below(&mut random, 20);
        let name = name(&mut random, n);
        let (color, opacity) = (random.next().to_le_bytes(), float(&mut random));
        let (color, selected) = ([color[0], color[1], color[2]], one_in(&mut random, 2));
        heard.same(
            live::channel(&name, color, opacity, selected, plane, canvas),
            oracle::channel(&name, color, opacity, selected, plane, canvas),
            &(opacity, plane, canvas),
        );
        let ppi = [
            float(&mut random) * [1.0, 300.0, 40_000.0][below(&mut random, 3)],
            [1.0, 0.999_99, 30_000.0, 30_000.004, 72.000_05][below(&mut random, 5)],
        ];
        let packets = std::array::from_fn(|_| match below(&mut random, 4) {
            0 => slot(&mut random, MIB16),
            _ => Some(below(&mut random, MIB16)),
        });
        let case = (ppi, packets);
        heard.same(live::tail(ppi, packets), oracle::tail(ppi, packets), &case);
    }
    for count in [0, 1, 9, 10, 255, 256, 257, 100_000] {
        for canvas in [
            [1, 1],
            [10_000, 10_000],
            [30_000, 3_000],
            [3_750, 937],
            [3_750, 938],
        ] {
            let got = live::channel_list(count, canvas);
            heard.same(got, oracle::channel_list(count, canvas), &(count, canvas));
        }
    }
    assert_eq!(heard.0.len(), 7, "{:?}", heard.0);
}

#[test]
fn guides_are_laid_out_the_same() {
    let mut random = Random(4715);
    let mut heard = Heard::default();
    for round in 0..100_000 {
        let canvas = [
            [1, 640, 30_000, u32::MAX][below(&mut random, 4)],
            1 + random.next() as u32 / 2,
        ];
        let extent = |r: &mut Random| f64::from(canvas[below(r, 2)]);
        let most = if round % 500 == 0 { 1030 } else { 6 };
        let count = most - below(&mut random, 7).min(most);
        let orientations: Vec<u8> = (0..count).map(|_| below(&mut random, 2) as u8).collect();
        let position = |r: &mut Random| {
            let near = extent(r);
            double(r, near)
        };
        let long = count > 100;
        let positions: Vec<f64> = (0..count)
            // A long list keeps all of its guides, so that some are at the cap and some past it.
            .map(|i| {
                if long {
                    i as f64
                } else {
                    position(&mut random)
                }
            })
            .collect();
        let origin = [position(&mut random), position(&mut random)];
        heard.same(
            live::guides(origin, &orientations, &positions, canvas),
            oracle::guides(origin, &orientations, &positions, canvas),
            &(origin, &positions, canvas),
        );
        for &v in &positions {
            let extent = extent(&mut random);
            let (got, want) = (
                live::sane_position(v, extent),
                oracle::sane_position(v, extent),
            );
            assert_eq!(
                got.map(f64::to_bits),
                want.map(f64::to_bits),
                "{v:?} {extent}"
            );
        }
        let (got, want) = (
            live::sane_origin(origin.into(), canvas[0], canvas[1]),
            oracle::sane_origin(origin.into(), canvas[0], canvas[1]),
        );
        assert_eq!(
            [got.0, got.1].map(f64::to_bits),
            [want.0, want.1].map(f64::to_bits)
        );
    }
    let past = heard.0.get("too many guides (max )").copied();
    assert!((50..195).contains(&past.unwrap_or(0)), "{:?}", heard.0);
}

// ---------------------------------------------------------------- the save plan --

/// Bytes a document may have, and now and then so many that a sum overflows. `u64::MAX` itself is no length: it stands for a slot
/// that is absent.
fn bytes(random: &mut Random, huge: usize) -> u64 {
    match below(random, 12) {
        0 if below(random, huge) == 0 => (u64::MAX - 1) >> below(random, 5),
        1 => 0,
        2 => 65_535 + random.next() % 3,
        _ => random.next() % 1_000_000,
    }
}

fn planned(random: &mut Random) -> Planned {
    let huge = [4, 1_000_000][below(random, 2)];
    let side = |r: &mut Random| match below(r, 40) {
        0 if below(r, huge) == 0 => u32::MAX,
        1 => 1,
        _ => 1 + below(r, 9000) as u32,
    };
    let size = |r: &mut Random| (side(r), side(r));
    let maybe = |r: &mut Random| (one_in(r, 2)).then(|| bytes(r, huge));
    Planned {
        layers: (0..1 + below(random, 5))
            .map(|_| {
                let (size, name) = (size(random), bytes(random, usize::MAX));
                (size, name, std::array::from_fn(|_| maybe(random)))
            })
            .collect(),
        channels: (0..below(random, 3))
            .map(|_| below(random, 70_000))
            .collect(),
        packets: (0..below(random, 4))
            .map(|_| below(random, MIB16))
            .collect(),
        masters: (0..below(random, 4))
            .map(|_| {
                (
                    size(random),
                    [8, 16, 32, 8, 16, 12][below(random, 60).min(59) % 6],
                )
            })
            .collect(),
        canvas: size(random),
        counts: std::array::from_fn(|i| match i {
            // The guides and the words.
            1 | 13 => random.next() % 1100,
            // The comps' JSON is in memory, where no length is past `isize::MAX`.
            4 => bytes(random, huge).min(isize::MAX as u64),
            _ => bytes(random, huge),
        }),
    }
}

#[test]
fn a_save_is_planned_the_same() {
    let mut random = Random(4716);
    let mut heard = Heard::default();
    let mut planned_well = 0;
    for _ in 0..300_000 {
        let p = planned(&mut random);
        let made = live::save_plan(&p);
        planned_well += usize::from(made.is_ok());
        heard.same(made, plan_oracle::save_plan(&p), &p);
    }
    assert!(planned_well > 100_000, "{planned_well}");
    assert!(
        heard.0["native save plan overflow"] > 10_000,
        "{:?}",
        heard.0
    );
    assert!(heard.0.len() >= 3, "{:?}", heard.0);
    for width in [0, 1, 255, 65_535, u32::MAX] {
        for height in [0, 1, 4096, u32::MAX] {
            for channels in [0, 1, 4, u32::MAX] {
                heard.same(
                    live::byte_png_bound((width, height), channels),
                    plan_oracle::byte_png_bound((width, height), channels),
                    &(width, height, channels),
                );
            }
        }
    }
}

#[test]
fn a_save_plan_overflows_at_the_same_byte() {
    // One number at a time takes the sum to the last byte there is, and one past it.
    let base = Planned {
        layers: vec![((3, 2), 5, [Some(1), Some(1), Some(1)])],
        channels: vec![4],
        packets: vec![3],
        masters: vec![((2, 2), 8)],
        canvas: (3, 2),
        counts: [1; 14],
    };
    for i in 0..17 {
        let with = |n: u64| {
            let mut p = base.clone();
            match i {
                0..14 => p.counts[i] = n,
                _ => p.layers[0].2[i - 14] = Some(n),
            }
            let made = live::save_plan(&p);
            assert_eq!(made, plan_oracle::save_plan(&p), "{i} {n}");
            made.is_ok()
        };
        // The comps' JSON is in memory, where no length is past `isize::MAX`; it is counted twice.
        let most = if i == 4 {
            isize::MAX as u64
        } else {
            u64::MAX - 1
        };
        let (mut good, mut bad) = (1, most);
        assert!(with(good) && !with(bad), "{i}");
        while bad - good > 1 {
            let half = good + (bad - good) / 2;
            if with(half) {
                good = half;
            } else {
                bad = half;
            }
        }
    }
}

// --------------------------------------------------------------- the larger tables --

#[test]
fn variations_are_written_the_same() {
    let mut random = Random(4717);
    let mut heard = Heard::default();
    for round in 0..20_000 {
        let n = |r: &mut Random| r.next() as u32;
        let entries: Vec<_> = (0..below(&mut random, 4))
            .map(|i| {
                let count = [1, 2, 3, 24, 25, 0][below(&mut random, 200).min(100) % 6];
                let items: Vec<_> = (0..count)
                    .map(|_| {
                        let long = [65_536, 65_537][below(&mut random, 2)];
                        let tag = if round % 400 == 0 {
                            long
                        } else {
                            below(&mut random, 40)
                        };
                        let png = (0..below(&mut random, 90)).map(|_| n(&mut random) as u8);
                        Variation {
                            png: png.collect::<Vec<_>>().into(),
                            size: (n(&mut random), n(&mut random)),
                            tag: "t".repeat(tag).into(),
                        }
                    })
                    .collect();
                let past = usize::from(one_in(&mut random, 20));
                let selected = below(&mut random, count + past + 1);
                let table = GeneratedVariations {
                    raster: (n(&mut random), n(&mut random)),
                    rect: std::array::from_fn(|_| n(&mut random)),
                    crop: std::array::from_fn(|_| n(&mut random)),
                    native: (n(&mut random), n(&mut random)),
                    ink: one_in(&mut random, 2),
                    selected: selected.min(count.saturating_sub(below(&mut random, 9).min(1))),
                    items: Arc::new(items),
                };
                (i * 3, Arc::new(table))
            })
            .collect();
        let (got, size) = live::variations(&entries);
        assert_eq!(size, framing::encoded_len(&entries));
        if let Ok(bytes) = &got {
            assert_eq!(bytes.len() as u64, size);
        }
        heard.same(got, framing::encode(&entries), &round);
    }
    assert_eq!(heard.0.len(), 2, "{:?}", heard.0);
    // The caps, by lengths no test can hold.
    const MIB: u64 = 1 << 20;
    for lengths in [
        vec![80 * MIB],
        vec![80 * MIB + 1],
        vec![80 * MIB, 80 * MIB, 80 * MIB, 16 * MIB],
        vec![80 * MIB, 80 * MIB, 80 * MIB, 16 * MIB + 1],
        vec![u64::MAX, u64::MAX],
        vec![1; 24],
        vec![1; 25],
    ] {
        for tag in [0, 65_536, 65_537] {
            for selected in [0, 1, 24] {
                for total in [0, u64::MAX - 1] {
                    let pictures: Vec<_> = lengths.iter().map(|&png| [tag, png]).collect();
                    let got = live::variation_check(&pictures, selected, total);
                    let want = framing::variation_check(&pictures, selected, total);
                    assert_eq!(got.1, want.1, "{pictures:?}");
                    heard.same(got.0, want.0, &(pictures, selected));
                }
            }
        }
    }
    for total in [0, 1 << 30, (1 << 30) + 1, u64::MAX] {
        heard.same(
            live::variation_document(total),
            framing::check_document(total),
            &total,
        );
    }
    assert_eq!(heard.0.len(), 5, "{:?}", heard.0);
}

#[test]
fn paths_are_framed_the_same() {
    let mut random = Random(4718);
    let mut heard = Heard::default();
    let side = |r: &mut Random| [0, 1, 300, 10_000, 10_001, u32::MAX][below(r, 6)];
    for round in 0..200_000 {
        let size = [side(&mut random), side(&mut random)];
        assert_eq!(
            live::path_plane_fits(size[0], size[1]),
            framing::path_plane_fits(size[0], size[1])
        );
        let count = |r: &mut Random| [0, 1, r.next() % 100_000][below(r, 3)];
        let mut outline: [u64; 7] = std::array::from_fn(|_| count(&mut random));
        outline[5] = random.next() % 2;
        outline[6] = random.next() % 2;
        let planes: Vec<[u32; 2]> = (0..below(&mut random, 3))
            .map(|_| std::array::from_fn(|_| side(&mut random).min(10_001)))
            .collect();
        let sample_bytes = below(&mut random, 3) as u64;
        assert_eq!(
            live::path_sizes(outline, &planes, sample_bytes),
            framing::path_sizes(outline, &planes, sample_bytes),
            "{outline:?} {planes:?} {sample_bytes}"
        );
        let text = vec![b'{'; below(&mut random, 50)];
        heard.same(
            live::path_head(&text, &planes, sample_bytes),
            framing::path_head(&text, &planes, sample_bytes),
            &round,
        );
        let size = size.map(|v| v.min(10_001));
        let whole = u64::from(size[0]) * u64::from(size[1]) * sample_bytes;
        let held = [whole, whole, whole + 1, whole.saturating_sub(1)][below(&mut random, 4)];
        let sample = [sample_bytes, sample_bytes, 1, 2][below(&mut random, 4)];
        heard.same(
            live::path_plane(size, sample_bytes, held, sample),
            framing::path_plane(size, sample_bytes, held, sample),
            &(size, sample_bytes, held, sample),
        );
    }
    for over in [0, 1] {
        let text = vec![b' '; MIB16 + over];
        let (got, want) = (
            live::path_head(&text, &[], 1),
            framing::path_head(&text, &[], 1),
        );
        heard.same(got, want, &over);
    }
    assert_eq!(heard.0.len(), 2, "{:?}", heard.0);
}

#[test]
fn warps_are_framed_the_same() {
    let mut random = Random(4719);
    let mut heard = Heard::default();
    for round in 0..200_000 {
        // Planes of up to 2^62 pixels, which no image is, so that each of the three sums overflows.
        let huge = round % 2 == 0;
        let side = |r: &mut Random| match huge {
            true => [1 << 31, 1 << 30, 1 << 29, 3][below(r, 4)],
            false => 1 + below(r, 9000) as u32,
        };
        let sample_bytes = 1 + below(&mut random, 2) as u64;
        let entries: Vec<_> = (0..below(&mut random, 7))
            .map(|_| {
                let lattice = (
                    2 + below(&mut random, 15) as u32,
                    2 + below(&mut random, 15) as u32,
                );
                let half = |v: u32| if huge { v / 2 } else { v };
                let plane =
                    |r: &mut Random| (!one_in(r, 3)).then(|| (half(side(r)), half(side(r))));
                (lattice, plane(&mut random), plane(&mut random))
            })
            .collect();
        heard.same(
            live::warp_capacity(&entries, sample_bytes),
            framing::warp_capacity(&entries, sample_bytes),
            &(&entries, sample_bytes),
        );
        if round % 8 != 0 {
            continue;
        }
        let lattice = [
            2 + below(&mut random, 15) as u32,
            2 + below(&mut random, 15) as u32,
        ];
        let displacements: Vec<[f64; 2]> = (0..lattice[0] * lattice[1])
            .map(|_| std::array::from_fn(|_| f64::from_bits(random.next())))
            .collect();
        let form = std::array::from_fn(|_| one_in(&mut random, 2));
        let (count, layer) = (below(&mut random, 3), below(&mut random, 1024));
        let outside = random.next() as u8;
        let plane = (!one_in(&mut random, 3)).then(|| {
            let at = (random.next() as i32, random.next() as i32);
            (
                at,
                (
                    below(&mut random, 9000) as u32,
                    below(&mut random, 9000) as u32,
                ),
            )
        });
        let bytes = [1, 2, 4, 8][below(&mut random, 4)];
        let got = live::warp_entry(
            count,
            layer,
            form,
            outside,
            lattice,
            &displacements,
            plane,
            bytes,
        );
        let want = framing::warp_entry(
            count,
            layer,
            form,
            outside,
            lattice,
            &displacements,
            plane,
            bytes,
        );
        assert_eq!(got, Ok(want));
    }
    // Two masks of 2^64 - 1 bytes, the most the originals may be, and of one more; the table is larger than they are.
    const ALL: u32 = u32::MAX;
    for (second, want) in [
        ((2, ALL), "WARP encoded capacity overflow"),
        ((14_329, 599_479), "WARP original capacity overflow"),
    ] {
        let entries = [(ALL, ALL), second].map(|mask| ((2, 2), None, Some(mask)));
        let got = live::warp_capacity(&entries, 1);
        assert_eq!(got, Err(want.into()));
        heard.same(got, framing::warp_capacity(&entries, 1), &second);
    }
}
