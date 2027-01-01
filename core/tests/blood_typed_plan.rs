//! The typed native file's capacity plan in Blood (`blood/precision_native_plan.blood`, with the counting of its planes in
//! `precision_native.blood`) against the Rust it replaced (`common/typed_plan_oracle.rs`): every sum over generated geometries, each
//! cap from both sides, and what is said past it.

use std::collections::BTreeMap;

use doctored_core::blood::probe_typed::{self as live, Headed, Planes};

use crate::drdc_inputs::{any, one_in};
use crate::random_bits::Random;
use crate::typed_plan_oracle as oracle;

const GIB: u64 = 1 << 30;
const NONE: u64 = u64::MAX;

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
        let said = got.map_or_else(|why| why, |_| "planned".into());
        *self.0.entry(said).or_default() += 1;
    }
    fn of(&self, start: &str) -> usize {
        let said = self.0.iter().filter(|(why, _)| why.starts_with(start));
        said.map(|(_, n)| n).sum()
    }
}

/// A side, or both, of a plane: small, a camera's, or at a limit.
fn size(random: &mut Random) -> (u32, u32) {
    let side = |r: &mut Random| 1 + r.below(300) as u32;
    match random.below(120) {
        0 => (0, side(random)),
        1 => (10_000, 10_000),
        2 => (10_000, 10_001),
        3 => (100_000_000, 1),
        4 => (100_000_001, 1),
        5 => (u32::MAX, u32::MAX),
        6..26 => (
            1000 + random.below(9001) as u32,
            1000 + random.below(9001) as u32,
        ),
        // An 8-bit plane on either side of the decoder's 512 MiB would be past the pixels' limit too.
        26 => (65_536, 1525),
        27..50 => (6000, 4000),
        _ => (side(random), side(random)),
    }
}

fn sizes(random: &mut Random, most: usize) -> Vec<(u32, u32)> {
    let n = random.below(most + 1);
    // Mostly of one size, as a document's are.
    let one = size(random);
    (0..n)
        .map(|_| if one_in(random, 4) { size(random) } else { one })
        .collect()
}

fn planes(random: &mut Random) -> Planes {
    let most = any(random, &[1, 2, 5, 9, 90]);
    let depth = |r: &mut Random| any(r, &[8, 16, 32]);
    Planes {
        canvas: size(random),
        rasters: sizes(random, most),
        originals: sizes(random, most.min(5))
            .into_iter()
            .map(|size| (size, if one_in(random, 90) { 0 } else { depth(random) }))
            .collect(),
        masks: sizes(random, most.min(7)),
        channels: any(random, &[0, 0, 0, 1, 1, 3, 9, 10, 256]),
    }
}

/// A number of bytes: a document's, or one that a sum of 64 bits or a cap meets.
fn bytes(random: &mut Random) -> u64 {
    match random.below(12) {
        0 => NONE - random.below(3) as u64,
        1 => NONE / 2 - random.below(9) as u64,
        2 => random.next(),
        3 => 8 * GIB - random.below(5000) as u64,
        4 => random.next() % (9 * GIB),
        _ => random.below(1 << 22) as u64,
    }
}

const LIMITS: [u64; 9] = [
    2 * GIB,
    2 * GIB,
    8 * GIB,
    8 * GIB,
    1,
    GIB + GIB / 2,
    (GIB as f64 * 2.65) as u64,
    64 * GIB,
    u64::MAX,
];

#[test]
fn a_plan_has_the_same_figures_and_the_same_refusals() {
    let mut random = Random(4190);
    let mut heard = Heard::default();
    for round in 0..3_000_000 {
        let planes = planes(&mut random);
        let beside = if !one_in(&mut random, 4) {
            [random.below(1 << 20) as u64, 0, 3144, 0]
        } else {
            std::array::from_fn(|_| bytes(&mut random))
        };
        let form = [[false, false], [true, false], [false, true], [false, false]][round % 4];
        let limit = any(&mut random, &LIMITS);
        heard.same(
            live::finish_plan(&planes, beside, form, limit),
            oracle::plan(&planes, beside, form, limit),
            &(planes, beside, form, limit),
        );
    }
    assert!(heard.of("planned") > 400_000, "{:?}", heard.0);
    for bits in [16, 32] {
        let reopen = format!("At {bits} bits the result needs more than the ");
        assert!(heard.of(&reopen) > 20_000, "{:?}", heard.0);
        let save = format!("At {bits} bits the result is too large to save");
        assert!(heard.of(&save) > 100_000, "{:?}", heard.0);
    }
    // The limit as it is said: whole, or to one decimal, and a tie to even.
    for said in [
        "the 2 GB",
        "the 8 GB",
        "the 1.5 GB",
        "the 2.6 GB",
        "the 0.0 GB",
    ] {
        assert!(heard.0.keys().any(|why| why.contains(said)), "{said}");
    }
}

#[test]
fn a_limit_is_said_the_same() {
    let mut random = Random(4191);
    let planes = Planes {
        canvas: (1, 1),
        rasters: vec![(10_000, 10_000); 8],
        originals: vec![],
        masks: vec![],
        channels: 0,
    };
    for round in 0..200_000 {
        let limit = match round % 4 {
            // Ties of one decimal, and those beside them.
            0 => GIB / 20 * (random.below(40) as u64) + random.below(3) as u64,
            1 => GIB * (1 + random.below(5) as u64),
            _ => random.next() % (6 * GIB),
        };
        let limit = limit.max(1);
        let got = live::finish_plan(&planes, [0; 4], [false; 2], limit);
        assert_eq!(
            got,
            oracle::plan(&planes, [0; 4], [false; 2], limit),
            "{limit}"
        );
        assert!(got.is_err());
    }
}

/// The planes or the bytes that just fit, and one more, for every figure a plan is held to.
#[test]
fn a_plan_is_refused_at_the_same_byte() {
    let none = Planes {
        canvas: (10_000, 10_000),
        rasters: vec![],
        originals: vec![],
        masks: vec![],
        channels: 0,
    };
    let edge = |at: &dyn Fn(u64) -> (Planes, [u64; 4], [bool; 2], u64), from: u64, to: u64| {
        // The last that is planned, by halves.
        let fits = |n: u64| {
            let (planes, beside, form, limit) = at(n);
            let got = live::finish_plan(&planes, beside, form, limit);
            assert_eq!(got, oracle::plan(&planes, beside, form, limit), "{n}");
            got.is_ok()
        };
        let (mut low, mut high) = (from, to);
        assert!(fits(low) && !fits(high));
        while high - low > 1 {
            let middle = low + (high - low) / 2;
            if fits(middle) {
                low = middle;
            } else {
                high = middle;
            }
        }
        low
    };
    let huge = u64::MAX;
    let forms = [[false, false], [true, false], [false, true]];
    for form in forms {
        // The header, against the file's cap and against the limit.
        let at = |n: u64| (none.clone(), [n, 0, 0, 0], form, huge);
        assert_eq!(edge(&at, 0, 9 * GIB), 8 * GIB);
        edge(&|n| (none.clone(), [n, 0, 0, 0], form, 2 * GIB), 0, 2 * GIB);
        // The preparation, the profile and the WARP originals.
        edge(&|n| (none.clone(), [0, n, 0, 0], form, 2 * GIB), 0, 2 * GIB);
        edge(&|n| (none.clone(), [0, 0, n, 0], form, 2 * GIB), 0, 2 * GIB);
        let at = |n: u64| (none.clone(), [0, 0, 0, n], form, huge);
        assert_eq!(edge(&at, 0, 9 * GIB), 8 * GIB);
        // The limit itself.
        let planes = Planes {
            rasters: vec![(6000, 4000); 3],
            ..none.clone()
        };
        let refused = |n: u64| (planes.clone(), [999, 5, 77, 0], form, huge - n);
        edge(&refused, 0, huge - 1);
    }
    // Planes of a pixel's row each until their sum is the cap.
    type Put = fn(&mut Planes, (u32, u32));
    let kinds: [(Put, [bool; 2], u64); 6] = [
        (|p, s| p.rasters.push(s), [false, false], 8),
        (|p, s| p.rasters.push(s), [true, false], 16),
        (|p, s| p.rasters.push(s), [false, true], 10),
        (|p, s| p.originals.push((s, 8)), [false, false], 4),
        (|p, s| p.originals.push((s, 32)), [false, false], 16),
        (|p, s| p.masks.push(s), [false, false], 2),
    ];
    for (put, form, each) in kinds {
        let at = |pixels: u64| {
            let mut planes = none.clone();
            let mut left = pixels;
            while left > 0 {
                let n = left.min(100_000_000);
                put(&mut planes, (n as u32, 1));
                left -= n;
            }
            (planes, [0; 4], form, huge)
        };
        let most = edge(&at, 1, 9 * GIB / each);
        assert!(most <= 8 * GIB / each, "{most}");
    }
    // Channels of the largest canvas: nine, and a tenth.
    let at = |n: u64| {
        let planes = Planes {
            channels: n as usize,
            ..none.clone()
        };
        (planes, [0; 4], [false; 2], huge)
    };
    assert_eq!(edge(&at, 0, 256), 9);
}

#[test]
fn a_plane_is_counted_the_same() {
    let mut random = Random(4192);
    let mut heard = Heard::default();
    for round in 0..400_000 {
        let (kind, size) = (round % 4, size(&mut random));
        let pixels = u64::from(size.0).wrapping_mul(u64::from(size.1));
        let each = [8, 2, 16, 10][round as usize % 4];
        let total = match random.below(4) {
            // What leaves room for the plane, and a byte less.
            0 => (8 * GIB).saturating_sub(pixels.wrapping_mul(each)) + random.below(2) as u64,
            1 => NONE
                .wrapping_sub(pixels.wrapping_mul(each))
                .wrapping_add(random.below(2) as u64),
            _ => bytes(&mut random),
        };
        let (got, after) = live::capacity(kind, size, total);
        let (want, due) = oracle::capacity(kind, size, total);
        assert_eq!(after, due, "{kind} {size:?} {total}");
        heard.same(got, want, &(kind, size, total));
    }
    for why in [
        "planned",
        "precision prototype dimensions exceed the supported pixel limit",
        "high-depth native pixel sum overflow",
        "typed native scalar byte overflow",
        "float native raster byte overflow",
        "CMYK native raster byte overflow",
        "high-depth native serialized pixels exceed the shared byte limit",
        "high-depth native serialized pixels exceed the shared byte limit; remove layers or reduce dimensions",
    ] {
        assert!(heard.0.get(why).is_some_and(|&n| n > 1000), "{why} {:?}", heard.0);
    }
}

#[test]
fn a_reopens_scratch_is_the_same() {
    let mut random = Random(4193);
    let mut heard = Heard::default();
    for round in 0..600_000 {
        let held = std::array::from_fn(|_| bytes(&mut random));
        let pixels = match random.below(3) {
            0 => NONE / [9, 25][random.below(2)] + random.below(3) as u64,
            _ => bytes(&mut random),
        };
        let form = [[false, false], [true, false], [false, true], [true, true]][round % 4];
        heard.same(
            live::reopen_scratch(held, form[0], pixels, form[1]),
            oracle::reopen_scratch(held[0], held[1], held[2], held[3], form[0], pixels, form[1]),
            &(held, pixels, form),
        );
    }
    assert!(heard.of("planned") > 100_000, "{:?}", heard.0);
    assert!(heard.of("typed native reopen scratch overflow") > 100_000);
}

/// A document's counts, each now and then none, one or many.
fn headed(random: &mut Random) -> Headed {
    let count = |r: &mut Random| any(r, &[0, 0, 1, 2, 7, 1024]);
    let length = |r: &mut Random| any(r, &[0, 1, 255, 3144, 65_536, 16 << 20, 1 << 40]);
    let absent = |r: &mut Random| if one_in(r, 2) { NONE } else { length(r) };
    let lengths = |r: &mut Random, most: usize| -> Vec<usize> {
        (0..r.below(most + 1))
            .map(|_| any(r, &[0, 3, 70_000, 1 << 24]))
            .collect()
    };
    let mut counts = std::array::from_fn(|_| count(random));
    // `guides` and the mode's are `NONE` where there is no table, and the bytes are lengths.
    counts[0] = if one_in(random, 2) {
        NONE
    } else {
        count(random)
    };
    for at in [10, 11, 12, 21, 23, 24, 25, 26] {
        counts[at] = length(random);
    }
    for at in [13, 14, 18] {
        counts[at] = absent(random);
    }
    counts[27] = match random.below(9) {
        0 => NONE - random.below(1000) as u64,
        1 => NONE / 2,
        _ => length(random),
    };
    let channels = any(random, &[0, 0, 1, 5, 256]);
    let light = any(
        random,
        &[[120.0, 30.0], [120.0, 30.5], [-0.0, 0.0], [f32::NAN, 30.0]],
    );
    let node = |r: &mut Random| [r.below(4) as u64, length(r), length(r)];
    Headed {
        form: std::array::from_fn(|_| one_in(random, 2)),
        version: any(random, &[13, 15, 17, 19, 20, 22, 24]),
        light,
        records: count(random),
        counts,
        nodes: (0..random.below(9)).map(|_| node(random)).collect(),
        names: (0..channels).map(|_| random.below(65_537)).collect(),
        provenances: (0..channels).map(|_| random.below(32_769)).collect(),
        packets: lengths(random, 3),
        styles: lengths(random, 4),
        descriptions: lengths(random, 4),
        inks: lengths(random, 4),
        masks: any(random, &[0, 1, 3, 1024]),
        channels,
    }
}

#[test]
fn a_header_is_counted_the_same() {
    let mut random = Random(4194);
    let mut heard = Heard::default();
    for _ in 0..400_000 {
        let headed = headed(&mut random);
        heard.same(live::header(&headed), oracle::header(&headed), &headed);
    }
    assert!(
        heard.of("WARP native header capacity overflow") > 1000,
        "{:?}",
        heard.0
    );
    // Each count by itself, so that none hides behind another.
    let plain = || {
        let mut counts = [0; 29];
        for at in [0, 13, 14, 18] {
            counts[at] = NONE;
        }
        Headed {
            counts,
            light: [120.0, 30.0],
            version: 13,
            ..Headed::default()
        }
    };
    let least = live::header(&plain()).unwrap();
    assert_eq!(least, oracle::header(&plain()).unwrap());
    for at in 0..29 {
        for value in [1, 2, 1000] {
            let mut headed = plain();
            headed.counts[at] = value;
            let got = live::header(&headed).unwrap();
            assert_eq!(got, oracle::header(&headed).unwrap(), "{at}");
            // An overprint counts only with an ink, an Indexed plane with its palette, a refusal's bytes with its count.
            assert!(got > least || [15, 17, 21].contains(&at), "{at}");
        }
    }
}

#[test]
fn a_documents_counts_an_addition_and_a_conversion_are_refused_the_same() {
    let mut random = Random(4195);
    let mut heard = Heard::default();
    for _ in 0..100_000 {
        let canvas = <[u32; 2]>::from(size(&mut random));
        let count = |r: &mut Random| any(r, &[0, 1, 255, 256, 257, 1023, 1024, 1025, 1 << 33]);
        let [rasters, masks, channels] = std::array::from_fn(|_| count(&mut random));
        heard.same(
            live::counts_fit(canvas, rasters, masks, channels),
            oracle::counts_fit(canvas, rasters, masks, channels),
            &(canvas, rasters, masks, channels),
        );
        let name = random.below(65_537);
        heard.same(
            live::addition(rasters, name),
            oracle::addition(rasters, name),
            &rasters,
        );
        let length =
            |r: &mut Random| any(r, &[0, 1, 3144, (16 << 20) - 1, 16 << 20, (16 << 20) + 1]);
        let packets: Vec<_> = (0..random.below(4)).map(|_| length(&mut random)).collect();
        let profile = length(&mut random);
        heard.same(
            live::flattened(profile, &packets),
            oracle::flattened(profile, &packets),
            &(profile, packets),
        );
    }
    for why in [
        "typed native mask/channel count exceeds its limit",
        "precision prototype dimensions exceed the supported pixel limit",
        "too many high-depth document records",
        "high-depth profile exceeds the native byte limit",
        "high-depth metadata packet exceeds the native limit",
    ] {
        assert!(heard.of(why) > 1000, "{why} {:?}", heard.0);
    }
}
