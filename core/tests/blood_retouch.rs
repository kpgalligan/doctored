//! The retouch kernels in `blood/retouch_*.blood` against the Rust they replaced
//! (`common/<module>_oracle.rs`), bit for bit: values, checkpoints, reports and cancels.
//! `blood_brush.rs` has the brush's own and the coverage they share.

use doctored_core::blood::probe::brush as live;

use crate::blood_brush::{dabs, request};
use crate::job_oracle::{controlled, same_job, Job, JobContext};
use crate::random_bits::{bit, bit64, bits, Random, EDGES};
use crate::{
    retouch_brush_oracle, retouch_coverage_oracle, retouch_encoding_oracle, retouch_smudge_oracle,
};

/// Samples a float document stores, codes, edges and raw bits.
fn stored(random: &mut Random) -> f32 {
    match random.below(6) {
        0 => f32::from_bits(random.next() as u32),
        1 => (random.unit() * 2.0 - 1.0) * 65504.0,
        2 => (random.unit() * 2.0 - 1.0) * 65535.0,
        _ => random.component(),
    }
}

fn pixels(random: &mut Random, count: usize) -> Vec<[f32; 4]> {
    (0..count)
        .map(|_| std::array::from_fn(|_| stored(random)))
        .collect()
}

#[test]
fn the_working_code_matches_both_ways() {
    let mut random = Random(120);
    // Every value of a 16-bit float, every u16 code, then any f32.
    let halves = (0..=65535u16).map(|b| half::f16::from_bits(b).to_f32());
    let codes = (0..=65535u32).flat_map(|c| [c as f32, c as f32 / 65535.0]);
    let drawn = (0..600_000).map(|_| stored(&mut random));
    for v in halves.chain(codes).chain(EDGES).chain(drawn) {
        assert_eq!(
            bit(live::encode(v)),
            bit(retouch_encoding_oracle::encode(v)),
            "{v:?}"
        );
        assert_eq!(
            bit(live::decode(v)),
            bit(retouch_encoding_oracle::decode(v)),
            "{v:?} back"
        );
    }
}

#[test]
fn a_plane_encodes_and_only_its_changes_decode() {
    let mut random = Random(121);
    for _ in 0..400 {
        let count = random.below(300);
        let plane = pixels(&mut random, count);
        let got = live::encode_plane(&plane).expect("memory");
        let want = retouch_encoding_oracle::encode_plane(&plane).expect("memory");
        for (got, want) in got.iter().zip(&want) {
            assert_eq!(bits(*got), bits(*want));
        }
        let mut work = want;
        for p in &mut work {
            if random.below(2) == 0 {
                p[random.below(4)] = stored(&mut random);
            }
        }
        let (mut got, mut want) = (plane.clone(), plane.clone());
        live::decode_changed(&work, &mut got);
        retouch_encoding_oracle::decode_changed(&work, &mut want);
        for (i, (got, want)) in got.iter().zip(&want).enumerate() {
            // A sample left alone keeps its bits, a NaN's too.
            let same = |c: usize| got[c].to_bits() == want[c].to_bits();
            let both_nan = |c: usize| got[c].is_nan() && want[c].is_nan();
            assert!((0..4).all(|c| same(c) || both_nan(c)), "{got:?} {want:?}");
            assert_eq!(got[3].to_bits(), plane[i][3].to_bits());
        }
    }
}

/// Coverage codes with clear stretches.
fn coverage(random: &mut Random, count: usize) -> Vec<u16> {
    let clear = random.below(5);
    (0..count)
        .map(|_| match random.below(5) {
            n if n < clear => 0,
            4 => 65535,
            _ => random.next() as u16,
        })
        .collect()
}

#[test]
fn a_coverage_plane_reads_the_same() {
    let mut random = Random(122);
    for _ in 0..8_000 {
        let canvas = (1 + random.below(30) as u32, 1 + random.below(30) as u32);
        let (x, y) = (
            random.below(canvas.0 as usize) as u32,
            random.below(canvas.1 as usize) as u32,
        );
        let w = 1 + random.below((canvas.0 - x) as usize) as u32;
        let h = 1 + random.below((canvas.1 - y) as usize) as u32;
        let (rect, area) = ((x, y, w, h), (w * h) as usize);
        let input = coverage(&mut random, 2 * area);
        let (samples, chosen) = input.split_at(area);
        let got = live::CoveragePlane::new(samples, rect, canvas).expect("fits");
        let want =
            retouch_coverage_oracle::CoveragePlane::new(samples, rect, canvas).expect("fits");
        let case = format!("{rect:?} of {canvas:?}");
        assert_eq!(got.bbox(), want.bbox(), "{case}");
        for i in 0..(canvas.0 * canvas.1) as usize + 3 {
            assert_eq!(got.at(i), want.at(i), "{case} at {i}");
        }
        let selected = random.below(2) == 0;
        let input = if selected { &input[..] } else { samples };
        let brush = live::BrushCoverage::new(input, rect, canvas, selected).expect("fits");
        let brush_want = retouch_coverage_oracle::BrushCoverage::new(input, rect, canvas, selected)
            .expect("fits");
        for _ in 0..30 {
            let place = |random: &mut Random| match random.below(20) {
                0 => i64::MIN,
                1 => i64::MAX,
                _ => random.below(40) as i64 - 5,
            };
            let (px, py) = (place(&mut random), place(&mut random));
            assert_eq!(got.get(px, py), want.get(px, py), "{case} ({px}, {py})");
            assert_eq!(
                bit64(brush.at(px, py)),
                bit64(brush_want.at(px, py)),
                "{case} ({px}, {py})"
            );
        }
        for _ in 0..4 {
            let layer = (1 + random.below(30) as u32, 1 + random.below(30) as u32);
            let mut place = || match random.below(12) {
                0 => i32::MIN,
                1 => i32::MAX,
                _ => random.below(60) as i32 - 30,
            };
            let offset = (place(), place());
            assert_eq!(
                brush.layer_rect(layer, offset),
                brush_want.layer_rect(layer, offset),
                "{case}: a {layer:?} layer at {offset:?}"
            );
            let mut edge = || random.below(50) as i64 - 10;
            let frame = (edge(), edge(), edge(), edge());
            assert_eq!(got.crop(frame), want.crop(frame), "{case} {frame:?}");
        }

        let chosen_got = live::CoveragePlane::new(chosen, rect, canvas).expect("fits");
        let chosen_want =
            retouch_coverage_oracle::CoveragePlane::new(chosen, rect, canvas).expect("fits");
        let Some(bbox) = got.bbox() else { continue };
        let job = Job::default();
        let context = JobContext::new(&job);
        let expected = retouch_coverage_oracle::selection_domain(want, chosen_want, bbox, context);
        let (answer, control) = controlled(0, |control| {
            live::selection_domain(got, chosen_got, bbox, control)
        });
        assert_eq!(answer, expected, "{case}");
        same_job(&control, &job, &case);
    }
}

#[test]
fn a_large_selection_domain_polls_and_stops_the_same() {
    let mut random = Random(123);
    let (rect, canvas) = ((3, 2, 210, 190), (260, 200));
    let input = coverage(&mut random, 2 * 210 * 190);
    let (stroke, chosen) = input.split_at(210 * 190);
    for cancel in 0..=11 {
        let job = Job::refusing(cancel);
        let plane = |s| retouch_coverage_oracle::CoveragePlane::new(s, rect, canvas).expect("fits");
        let expected = retouch_coverage_oracle::selection_domain(
            plane(stroke),
            plane(chosen),
            rect,
            JobContext::new(&job),
        );
        let (answer, control) = controlled(cancel, |control| {
            let plane = |s| live::CoveragePlane::new(s, rect, canvas).expect("fits");
            live::selection_domain(plane(stroke), plane(chosen), rect, control)
        });
        assert_eq!(answer, expected, "cancel {cancel}");
        same_job(&control, &job, &format!("cancel {cancel}"));
    }
}

const KINDS: [retouch_brush_oracle::RetouchBrushKind; 4] = [
    retouch_brush_oracle::RetouchBrushKind::Blur,
    retouch_brush_oracle::RetouchBrushKind::Sharpen,
    retouch_brush_oracle::RetouchBrushKind::Saturate,
    retouch_brush_oracle::RetouchBrushKind::Desaturate,
];

/// Every pixel's target on both sides, cancelled at checkpoint `cancel` (0: never); the
/// checkpoints it polled.
fn targets(seed: u64, round: usize, cancel: u64) -> u64 {
    let mut random = Random(seed);
    let kind = round % 4;
    let extended = round / 4 % 2 == 1;
    let (w, h) = if round % 24 < 4 {
        (130, 70)
    } else {
        (1 + random.below(40) as u32, 1 + random.below(30) as u32)
    };
    let pivot = random.component();
    let code = random.below(4) as i32;
    let vibrancy = match code {
        0 => retouch_brush_oracle::Vibrancy::Off,
        1 => retouch_brush_oracle::Vibrancy::Encoded,
        2 => retouch_brush_oracle::Vibrancy::Gray(pivot),
        _ => retouch_brush_oracle::Vibrancy::Lab(pivot),
    };
    // Ordinary pixels, or any a file can hold; whole clear stretches take the pixel's own colour.
    let wild = round.is_multiple_of(3);
    let clear = random.below(3) == 0;
    let mut plane: Vec<[f32; 4]> = (0..w * h)
        .map(|_| {
            let p: [f32; 4] = random.components();
            if wild {
                p
            } else {
                let unit = p.map(|v| {
                    if v.is_finite() {
                        v.clamp(0.0, 1.0)
                    } else {
                        0.5
                    }
                });
                [unit[0], unit[1], unit[2], if clear { 0.0 } else { unit[3] }]
            }
        })
        .collect();
    if clear {
        plane[0][3] = 1.0;
    }
    let read = |x: i64, y: i64| {
        let x = x.clamp(0, i64::from(w) - 1) as usize;
        let y = y.clamp(0, i64::from(h) - 1) as usize;
        plane[y * w as usize + x]
    };
    let case = format!(
        "{:?} {vibrancy:?} {extended} on {w}x{h}, round {round}",
        KINDS[kind]
    );
    let job = Job::refusing(cancel);
    let context = JobContext::new(&job);
    let expected =
        retouch_brush_oracle::targets_in(KINDS[kind], vibrancy, (w, h), extended, read, context);
    let (answer, control) = controlled(cancel, |control| {
        live::targets(kind as u8, (code, pivot), (w, h), extended, read, control)
    });
    same_job(&control, &job, &case);
    assert_eq!(answer.as_ref().err(), expected.as_ref().err(), "{case}");
    if let (Ok(got), Ok(want)) = (answer, expected) {
        assert_eq!(got.len(), want.len());
        for (i, (got, want)) in got.iter().zip(&want).enumerate() {
            assert_eq!(bits(*got), bits(*want), "{case} at {i}");
        }
    }
    job.seen.get()
}

#[test]
fn every_brush_target_matches_at_both_ranges() {
    for round in 0..1_200 {
        targets(4_000 + round, round as usize, 0);
    }
}

#[test]
fn a_cancelled_target_stops_at_the_same_checkpoint() {
    for round in 0..160 {
        let polled = targets(6_000 + round, round as usize, 0);
        let at = 1 + Random(round).next() % polled;
        targets(6_000 + round, round as usize, at);
    }
}

#[test]
fn the_mixes_match() {
    let mut random = Random(124);
    for _ in 0..600_000 {
        let (layer, target): ([f32; 4], [f32; 4]) = (random.components(), random.components());
        let amount = random.component();
        let colour = [target[0], target[1], target[2]];
        assert_eq!(
            bits(live::mix(layer, colour, amount)),
            bits(retouch_brush_oracle::mix(layer, colour, amount)),
            "{layer:?} to {colour:?} by {amount:?}"
        );
        for frozen in [false, true] {
            assert_eq!(
                bits(live::mix_over(layer, target, amount, frozen)),
                bits(retouch_brush_oracle::mix_over(
                    layer, target, amount, frozen
                )),
                "{layer:?} to {target:?} by {amount:?}, frozen {frozen}"
            );
        }
    }
}

/// One smudge on both sides, cancelled at checkpoint `cancel` (0: never); the checkpoints it polled.
fn smudge(seed: u64, round: usize, cancel: u64) -> u64 {
    let mut random = Random(seed);
    let (got, want, text) = request(&mut random, false);
    let plane = (20 + random.below(40) as u32, 20 + random.below(40) as u32);
    let count = random.below(6);
    let list = dabs(&mut random, plane, count);
    // A far dab would walk for as long as the work cap allows, which the caller asks first.
    let list: Vec<f64> = list
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|d| d[0].abs() < 1.0e6)
        .flatten()
        .copied()
        .collect();
    let (x0, y0) = (random.below(15), random.below(15));
    let rect = [
        x0,
        y0,
        x0 + 1 + random.below(plane.0 as usize - x0),
        y0 + 1 + random.below(plane.1 as usize - y0),
    ];
    let count = (rect[2] - rect[0]) * (rect[3] - rect[1]);
    let field: Vec<[f32; 4]> = (0..count)
        .map(|_| {
            if round.is_multiple_of(5) {
                random.components()
            } else {
                std::array::from_fn(|_| random.unit())
            }
        })
        .collect();
    let strength = [1.0, 0.0, f64::from(random.unit())][random.below(3)];
    let canvas = (1 + random.below(60) as u32, 1 + random.below(60) as u32);
    let offset = (random.below(40) as i32 - 20, random.below(40) as i32 - 20);
    let wide = coverage(&mut random, (canvas.0 * canvas.1) as usize);
    let bytes: Vec<u8> = wide.iter().map(|v| (v >> 8) as u8).collect();
    let depth = random.below(3);
    let weight = |x: usize, y: usize| -> f64 {
        let (cx, cy) = (
            x as i64 + i64::from(offset.0),
            y as i64 + i64::from(offset.1),
        );
        if depth == 2 {
            return 1.0;
        }
        if cx < 0 || cy < 0 || cx >= i64::from(canvas.0) || cy >= i64::from(canvas.1) {
            return 0.0;
        }
        let at = cy as usize * canvas.0 as usize + cx as usize;
        if depth == 0 {
            f64::from(bytes[at]) / 255.0
        } else {
            f64::from(wide[at]) / 65535.0
        }
    };
    let selection = live::Selection {
        samples: match depth {
            0 => live::Samples::Bytes(&bytes),
            1 => live::Samples::Wide(&wide),
            _ => live::Samples::Wide(&[]),
        },
        offset,
        canvas,
    };
    let case = format!(
        "round {round}, cancel {cancel}: {text} {list:?} at {strength:?} over {rect:?}, selection \
         {depth} {offset:?} {canvas:?}"
    );
    assert_eq!(
        live::smudge_work(&got, plane, &list),
        retouch_smudge_oracle::smudge_work(&want, plane, &list),
        "{case}"
    );
    let area = field.len() as u64;
    assert_eq!(
        live::smudge_stage_pixels(area, &list),
        retouch_smudge_oracle::smudge_stage_pixels(area, &list),
        "{case}"
    );
    let job = Job::refusing(cancel);
    let mut expected = field.clone();
    let context = JobContext::new(&job);
    let wanted =
        retouch_smudge_oracle::smudge(&mut expected, rect, &want, &list, strength, weight, context);
    let mut moved = field;
    let (answer, control) = controlled(cancel, |control| {
        live::smudge(&mut moved, rect, &got, &list, strength, &selection, control)
    });
    assert_eq!(answer, wanted, "{case}");
    same_job(&control, &job, &case);
    // A cancelled walk leaves the field as far as it had come.
    for (i, (got, want)) in moved.iter().zip(&expected).enumerate() {
        assert_eq!(bits(*got), bits(*want), "{case} at {i}");
    }
    job.seen.get()
}

#[test]
fn a_smudge_drags_the_same() {
    for round in 0..1_500 {
        smudge(8_000 + round, round as usize, 0);
    }
}

#[test]
fn a_cancelled_smudge_stops_at_the_same_checkpoint() {
    for round in 0..200 {
        let polled = smudge(10_000 + round, round as usize, 0);
        if polled > 0 {
            let at = 1 + Random(round).next() % polled;
            smudge(10_000 + round, round as usize, at);
        }
    }
}

#[test]
fn a_smudge_too_long_is_refused_the_same() {
    let mut random = Random(125);
    for _ in 0..60 {
        let (got, want, text) = request(&mut random, false);
        let far = 10f64.powi(random.below(9) as i32);
        let list = [
            0.0,
            0.0,
            40.0,
            1.0,
            far,
            far / 3.0,
            90.0,
            0.5,
            5.0,
            5.0,
            1.0,
            1.0,
        ];
        assert_eq!(
            live::smudge_work(&got, (300, 200), &list),
            retouch_smudge_oracle::smudge_work(&want, (300, 200), &list),
            "{text} to {far:?}"
        );
    }
}
