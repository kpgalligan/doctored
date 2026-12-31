//! The analytic coverage of an outline in `blood/artwork_coverage.blood`, `blood/artwork_pair_sweep.blood` and
//! `blood/artwork_ops_coverage.blood`, a shape's in `blood/path_geometry.blood`, `blood/landmark_region.blood`,
//! `blood/artwork_window.blood` and `blood/vector_mask_combine.blood` against the Rust they replaced
//! (`common/<module>_oracle.rs`), bit for bit: the samples, and in binary64 what they hide: the flattened edges and
//! their tags, every cluster's breakpoints, every interval's crossings and every row's accumulated areas, with the
//! refusals, the checkpoints, the reports and the cancels.

use doctored_core::blood::probe_paths::{self as live, Outline};
use doctored_core::landmark_region::{band_outline, spline_subpath, LandmarkLoop, LandmarkRegion};
use doctored_core::path_geometry::{PathShape, SubpathOp};

use crate::artwork_coverage_oracle::{self as oracle, logged};
use crate::artwork_ops_coverage_oracle as ops_oracle;
use crate::artwork_window_oracle::{self as window_oracle, Window};
use crate::job_oracle::{Job, JobContext};
use crate::kernel_parity::same_run;
use crate::landmark_region_oracle as landmark_oracle;
use crate::path_geometry_oracle as shape_oracle;
use crate::path_inputs::{
    coordinate, number_bits, operations, outline, point_bits, shape, unit, Reach, ShapeBits,
};
use crate::random_bits::{bits64, Random};
use crate::vector_mask_combine_oracle as words_oracle;

/// The operations as the oracles have them.
fn wanted_ops(ops: &[SubpathOp]) -> Vec<shape_oracle::SubpathOp> {
    ops.iter().map(|&op| op.into()).collect()
}

fn wanted(
    o: &Outline,
    size: (u32, u32),
    even_odd: bool,
    job: JobContext,
) -> Result<Vec<u16>, String> {
    let (commands, points) = (&o.commands, &o.points);
    match &o.ops {
        None => oracle::rasterize(commands, points, size.0, size.1, even_odd, job),
        Some(ops) => {
            let ops = wanted_ops(ops);
            ops_oracle::rasterize_ops(commands, points, &ops, size.0, size.1, even_odd, job)
        }
    }
}

/// The samples and all they hide are the same; answers the samples and how much was hidden.
fn same_scan(o: &Outline, size: (u32, u32), even_odd: bool, case: &str) -> Result<usize, String> {
    let none = Job::default();
    let (want, log) = logged(|| wanted(o, size, even_odd, JobContext::new(&none)));
    let got = live::scan(o, size, even_odd);
    let (got, want) = match (got, want) {
        (Ok(got), Ok(want)) => (got, want),
        (got, want) => {
            assert_eq!(got.err(), want.clone().err(), "{case}");
            return Err(want.unwrap_err());
        }
    };
    let (seen, log) = (number_bits(&got.1), number_bits(&log));
    let apart = seen.iter().zip(&log).position(|(a, b)| a != b);
    assert_eq!(apart, None, "{case}: the scan's numbers");
    assert_eq!(seen.len(), log.len(), "{case}: the scan's length");
    assert!(got.0 == want, "{case}: samples");
    Ok(log.len())
}

/// A shape's or any outline, with operations for its moves, or a number of them that is not theirs.
fn any_outline(random: &mut Random, size: f64, reach: Reach) -> Outline {
    let held = random.below(2) == 0;
    let (commands, points) = if random.below(4) > 0 {
        shape(random, size, reach, 6, false).commands((0.0, 0.0))
    } else {
        outline(random, size, reach)
    };
    let mut moves = commands.iter().filter(|&&c| c == 0).count();
    if random.below(40) == 0 {
        moves += 1;
    }
    let ops = held.then(|| operations(random, moves));
    Outline {
        commands,
        points,
        ops,
    }
}

#[test]
fn a_flattened_outline_matches() {
    let mut random = Random(1410);
    let (mut edges, mut refused) = (0, 0);
    for case in 0..4_000 {
        let reach = [Reach::Canvas, Reach::Canvas, Reach::Wall, Reach::Any][random.below(4)];
        // A far curve is a hundred thousand edges.
        let size = if case % 4 == 0 { 300.0 } else { 12.0 };
        let mut o = any_outline(&mut random, size, reach);
        if reach == Reach::Wall && case % 8 > 0 {
            o.commands.truncate(3);
            o.points.truncate(7);
        }
        let bits = |(edges, tags, moves): live::Edges| {
            let edges: Vec<_> = edges.iter().map(|e| e.map(bits64)).collect();
            (edges, tags, moves)
        };
        for by_subpath in [false, true] {
            let case = format!("case {case}: {by_subpath} {o:?}");
            let whole = same_run(
                &mut random,
                &case,
                |control| live::edges(&o, by_subpath, control).map(bits),
                |job| {
                    let (commands, points) = (&o.commands, &o.points);
                    if by_subpath {
                        oracle::outline_by_subpath(commands, points, job).map(bits)
                    } else {
                        let moves = commands.iter().filter(|&&c| c == 0).count() as u32;
                        let walked = oracle::outline(commands, points, job);
                        walked.map(|(edges, tags)| bits((edges, tags, moves)))
                    }
                },
            );
            match whole {
                Some((found, ..)) => edges += found.len(),
                None => refused += 1,
            }
        }
    }
    assert!(edges > 1_000_000 && refused > 500, "{edges} {refused}");
}

#[test]
fn a_scan_and_what_it_hides_match() {
    let mut random = Random(1411);
    let (mut hidden, mut held, mut refused) = (0, 0, 0);
    for case in 0..12_000 {
        let size = (1 + random.below(40) as u32, 1 + random.below(40) as u32);
        let reach = [Reach::Canvas, Reach::Canvas, Reach::Canvas, Reach::Any][random.below(4)];
        let o = any_outline(&mut random, f64::from(size.0.max(size.1)), reach);
        for even_odd in [false, true] {
            let case = format!("case {case}: {size:?} {even_odd} {o:?}");
            match same_scan(&o, size, even_odd, &case) {
                Ok(count) => {
                    hidden += count;
                    held += u32::from(o.ops.is_some());
                }
                Err(_) => refused += 1,
            }
        }
    }
    let seen = format!("{hidden} {held} {refused}");
    assert!(
        hidden > 20_000_000 && held > 5_000 && refused > 1_000,
        "{seen}"
    );
}

#[test]
fn a_scan_under_a_job_matches() {
    let mut random = Random(1412);
    let mut covered = 0;
    for case in 0..2_500 {
        let size = (1 + random.below(60) as u32, 1 + random.below(60) as u32);
        let o = any_outline(&mut random, f64::from(size.0.max(size.1)), Reach::Canvas);
        let even_odd = random.below(2) == 0;
        let whole = same_run(
            &mut random,
            &format!("case {case}: {size:?} {even_odd} {o:?}"),
            |control| live::rasterize(&o, size, even_odd, control),
            |job| wanted(&o, size, even_odd, job),
        );
        covered += whole.map_or(0, |p| p.iter().filter(|&&v| v > 0 && v < 65535).count());
    }
    assert!(covered > 150_000, "{covered}");
}

/// Adds the closed polygon through `points`.
fn polygon(o: &mut Outline, points: &[[f64; 2]]) {
    o.commands.push(0);
    o.commands.extend(vec![1; points.len() - 1]);
    o.commands.push(4);
    o.points.extend_from_slice(points);
}

#[test]
fn loops_that_start_together_cluster_alike() {
    // A loop with no width in a row is a cluster of its own, or a part of the one that starts at the same x,
    // by the order the sort leaves the two in; clusters are charged, polled and integrated apart. More than twenty
    // loops a row are sorted by more than an insertion sort.
    let mut random = Random(1413);
    for case in 0..1_500 {
        let mut o = Outline::default();
        let count = [6, 24, 40, 90, 200][random.below(5)];
        let columns = 1 + random.below(12);
        for _ in 0..count {
            let x = random.below(columns) as f64 * [1.0, 0.75][random.below(2)];
            let x = if x == 0.0 && random.below(2) == 0 {
                -0.0
            } else {
                x
            };
            let y = random.below(4) as f64 * 0.5;
            let tall = 1.0 + random.below(5) as f64 * 0.5;
            if random.below(2) == 0 {
                polygon(&mut o, &[[x, y], [x, y + tall]]);
            } else {
                let wide = [0.5, 1.0, 2.25][random.below(3)];
                let lean = [0.0, 0.0, 0.5][random.below(3)];
                polygon(
                    &mut o,
                    &[
                        [x, y],
                        [x + wide, y],
                        [x + wide + lean, y + tall],
                        [x + lean, y + tall],
                    ],
                );
            }
        }
        if random.below(4) == 0 {
            o.ops = Some(operations(&mut random, count));
        }
        let (size, even_odd) = ((14, 6), random.below(2) == 0);
        let case = format!("case {case}: {count} loops, {o:?}");
        same_scan(&o, size, even_odd, &case).unwrap();
        same_run(
            &mut random,
            &case,
            |control| live::rasterize(&o, size, even_odd, control),
            |job| wanted(&o, size, even_odd, job),
        );
    }
}

#[test]
fn a_scans_limits_refuse_alike() {
    let mut random = Random(1414);
    let mut refuses = |name: &str, o: &Outline, size: (u32, u32), why: &str| {
        let answer = same_run(
            &mut random,
            name,
            |control| live::rasterize(o, size, false, control),
            |job| wanted(o, size, false, job),
        );
        assert_eq!(answer.is_none(), !why.is_empty(), "{name}");
        let none = Job::default();
        let refusal = wanted(o, size, false, JobContext::new(&none)).err();
        assert!(refusal.unwrap_or_default().contains(why), "{name}");
    };
    // Lines that all cross: the pair stage's charge, with and without a fold.
    let mut fan = Outline::default();
    for k in 0..9_000 {
        let x = f64::from(k) * 0.01;
        polygon(
            &mut fan,
            &[
                [x, -1.0],
                [90.0 - x, 9.0],
                [90.003 - x, 9.0],
                [x + 0.003, -1.0],
            ],
        );
    }
    let mut one = Outline {
        commands: vec![0],
        points: vec![[0.0, -1.0]],
        ops: Some(vec![SubpathOp::Unite]),
    };
    for p in &fan.points[1..] {
        one.commands.push(1);
        one.points.push(*p);
    }
    refuses("a fan", &fan, (90, 8), "work limit");
    refuses("a fan as one subpath", &one, (90, 8), "work limit");
    // Parallel ones, which the inversion sweep passes over.
    let mut hatch = Outline::default();
    for k in 0..6_000 {
        let x = f64::from(k) * 0.02;
        polygon(
            &mut hatch,
            &[[x, -1.0], [x + 0.01, -1.0], [x + 0.51, 9.0], [x + 0.5, 9.0]],
        );
    }
    refuses("a hatch", &hatch, (130, 3), "");
    // Every edge a crossing of every column: the breakpoints' limit.
    let mut flat = Outline::default();
    for k in 0..30 {
        let y = 0.1 + f64::from(k) * 0.02;
        polygon(
            &mut flat,
            &[[-1.0, y], [20_001.0, y + 0.01], [20_001.0, y + 0.011]],
        );
    }
    refuses("breakpoints", &flat, (20_000, 1), "breakpoint limit");
    // A curve a thousandth of the largest coordinate's reach takes too many halvings, many curves too many edges.
    let far = Outline {
        commands: vec![0, 3],
        points: vec![[0.0, 0.0], [9e8, 9e8], [-9e8, 9e8], [5.0, -9e8]],
        ops: None,
    };
    refuses("a far curve", &far, (4, 4), "limit");
    let mut curves = Outline::default();
    curves.commands.push(0);
    curves.points.push([0.0, 0.0]);
    for k in 0..200 {
        let y = f64::from(k % 7);
        curves.commands.push(3);
        curves
            .points
            .extend([[90_000.0, y], [-90_000.0, 90_000.0], [y, 80_000.0 + y]]);
    }
    refuses("many edges", &curves, (4, 4), "edge limit");
    let doubled = Outline {
        commands: vec![0, 3],
        points: vec![[0.0, 0.0], [1e9, 0.0], [-1e9, 1.0], [0.0, 1.0]],
        ops: None,
    };
    refuses("a doubled curve", &doubled, (4, 4), "limit");
    // More subpaths than a fold may hold, as many, and a count that is not the moves'.
    for (moves, held, why) in [
        (4097, 4097, "too many subpaths"),
        (4096, 4096, ""),
        (3, 2, "do not match"),
        (2, 3, "do not match"),
    ] {
        let o = Outline {
            commands: vec![0; moves],
            points: vec![[1.0, 1.0]; moves],
            ops: Some(vec![SubpathOp::Subtract; held]),
        };
        refuses(&format!("{moves} moves"), &o, (3, 3), why);
    }
    let long = Outline {
        commands: vec![4; 262_145],
        ..Outline::default()
    };
    refuses("too long", &long, (3, 3), "finite geometry bounds");
    refuses("no window", &one, (0, 3), "pixel limit");
    refuses("a window too large", &one, (20_000, 20_000), "pixel limit");
}

#[test]
fn a_shapes_coverage_matches() {
    let mut random = Random(1415);
    let (mut soft, mut hard) = (0, 0);
    for case in 0..5_000 {
        let size = (1 + random.below(48) as u32, 1 + random.below(48) as u32);
        let reach = if case % 50 == 0 {
            Reach::Any
        } else {
            Reach::Canvas
        };
        let mut shape = shape(&mut random, 60.0, reach, 5, case % 5 == 0);
        if case % 60 == 1 {
            shape.ops = Some(vec![SubpathOp::Subtract; random.below(3)]);
        }
        let origin = (random.below(60) as i32 - 20, random.below(60) as i32 - 20);
        let anti_alias = random.below(3) > 0;
        let want = shape_oracle::PathShape::from(&shape);
        let whole = same_run(
            &mut random,
            &format!("case {case}: {origin:?} {size:?} {anti_alias} {shape:?}"),
            |control| live::coverage(&shape, origin, size, anti_alias, control),
            |job| want.coverage(origin, size.0, size.1, anti_alias, job),
        );
        let covered = whole.map_or(0, |p| p.iter().filter(|&&v| v > 0).count());
        *(if anti_alias { &mut soft } else { &mut hard }) += covered;
    }
    assert!(soft > 400_000 && hard > 150_000, "{soft} {hard}");
}

/// A loop of up to 24 points: about an ellipse, a run of near and equal points, a line doubling back, or anywhere.
fn landmark_loop(random: &mut Random, size: f64, reach: Reach) -> LandmarkLoop {
    let count = random.below(24);
    let kind = random.below(6);
    let center = [unit(random) * size, unit(random) * size];
    let radii = [unit(random) * size * 0.5, unit(random) * size * 0.3];
    let turn = if random.below(2) == 0 { 1.0 } else { -1.0 };
    let mut points: Vec<[f64; 2]> = Vec::new();
    for k in 0..count {
        let t = turn * std::f64::consts::TAU * k as f64 / count as f64;
        let p = match (kind, points.last()) {
            (0..=2, _) => [
                center[0] + radii[0] * t.cos(),
                center[1] + radii[1] * t.sin(),
            ],
            (3, Some(&last)) => {
                let step = [0.0, 1e-7, 1e-6, 2e-6, 3.0][random.below(5)];
                [last[0] + step, last[1] - step * unit(random)]
            }
            (4, Some(_)) if k >= 2 && random.below(2) == 0 => points[k - 2],
            _ => [
                coordinate(random, size, reach),
                coordinate(random, size, reach),
            ],
        };
        points.push(p);
    }
    if random.below(4) == 0 {
        points.extend(points.first().copied());
    }
    LandmarkLoop {
        points,
        // A band as wide as the wall is hundreds of thousands of edges.
        half_width: (random.below(3) == 0).then(|| match random.below(100) {
            0..=15 => 1e-7,
            16 => 1e6,
            _ => unit(random) * size * 0.2,
        }),
    }
}

#[test]
fn a_landmark_regions_curves_and_coverage_match() {
    let mut random = Random(1416);
    let (mut anchors, mut covered) = (0, 0);
    for case in 0..30_000 {
        let reach = if case % 8 == 0 {
            Reach::Any
        } else {
            Reach::Canvas
        };
        let l = landmark_loop(&mut random, 100.0, reach);
        let h = l.half_width.unwrap_or(2.0);
        let case = format!("case {case}: {l:?}");
        let (got, want) = (
            band_outline(&l.points, h),
            landmark_oracle::band_outline(&l.points, h),
        );
        assert_eq!(point_bits(&got), point_bits(&want), "{case}: a band");
        let of = |s| PathShape {
            subpaths: vec![s],
            ..PathShape::default()
        };
        let got = of(spline_subpath(&l.points));
        let want = shape_oracle::PathShape {
            subpaths: vec![landmark_oracle::spline_subpath(&l.points)],
            ..shape_oracle::PathShape::default()
        };
        assert_eq!(
            ShapeBits::from(&got),
            ShapeBits::from(&want),
            "{case}: a spline"
        );
        anchors += got.anchor_count();
    }
    for case in 0..2_500 {
        let size = (1 + random.below(80) as u32, 1 + random.below(80) as u32);
        // A far spline is hundreds of thousands of edges.
        let reach = if case % 80 == 0 {
            Reach::Wall
        } else {
            Reach::Canvas
        };
        let across = f64::from(size.0.max(size.1));
        let mut list = |most: usize| -> Vec<LandmarkLoop> {
            (0..random.below(most + 1))
                .map(|_| landmark_loop(&mut random, across, reach))
                .collect()
        };
        let regions: Vec<_> = (0..case % 5)
            .map(|_| LandmarkRegion {
                include: list(3),
                exclude: list(2),
                clip: list(2),
            })
            .collect();
        let whole = same_run(
            &mut random,
            &format!("case {case}: {size:?} {regions:?}"),
            |control| live::landmark_coverage(&regions, size, control),
            |job| landmark_oracle::landmark_coverage(&regions, size.0, size.1, job),
        );
        covered += whole.map_or(0, |p| p.iter().filter(|&&v| v > 0).count());
    }
    assert!(
        anchors > 200_000 && covered > 500_000,
        "{anchors} {covered}"
    );
}

#[test]
fn a_coverage_product_matches() {
    // Every code by the ones where the rounding turns, and any pair.
    let codes: Vec<u16> = (0..=u16::MAX).collect();
    let mut random = Random(1417);
    for by in [0, 1, 2, 255, 257, 32766, 32767, 32768, 65533, 65534, 65535] {
        let got = live::product(&codes, &vec![by; codes.len()]);
        for (&a, &got) in codes.iter().zip(&got) {
            assert_eq!(got, landmark_oracle::product(a, by), "{a} by {by}");
        }
    }
    for _ in 0..100 {
        let any = |random: &mut Random| -> Vec<u16> {
            (0..20_000).map(|_| random.next() as u16).collect()
        };
        let (a, b) = (any(&mut random), any(&mut random));
        let want = a
            .iter()
            .zip(&b)
            .map(|(&a, &b)| landmark_oracle::product(a, b));
        assert_eq!(live::product(&a, &b), want.collect::<Vec<_>>());
    }
}

#[test]
fn a_components_window_matches() {
    let mut random = Random(1418);
    let (mut placed, mut refused) = (0, 0);
    for case in 0..200_000 {
        let raster = match random.below(10) {
            0 => (u32::MAX, u32::MAX),
            1 => (0, 5),
            2 => (20_000, 20_000),
            _ => (1 + random.below(30) as u32, 1 + random.below(30) as u32),
        };
        let mut number = |extent: u32| match random.below(12) {
            0 => i64::MIN,
            1 => i64::MAX,
            2 => -1,
            3 => i64::from(extent),
            4 => i64::from(extent) + 1,
            _ => random.below(extent.max(1) as usize) as i64,
        };
        let declared = [
            number(raster.0),
            number(raster.1),
            number(raster.0),
            number(raster.1),
        ];
        let declared = (case % 6 > 0).then_some(declared);
        let per_pixel = [1, 4][case % 2];
        let at: Vec<_> = (0..12)
            .map(|_| (random.below(34), random.below(34)))
            .chain([(usize::MAX, 0), (0, usize::MAX)])
            .collect();
        let want = Window::place(declared, raster, per_pixel).map(|w| {
            let index = |&(x, y): &(usize, usize)| w.at(x, y);
            (w.pixels(), at.iter().map(index).collect::<Vec<_>>())
        });
        placed += u32::from(want.is_ok());
        refused += u32::from(want.is_err());
        let got = live::window(declared, raster, per_pixel, &at);
        assert_eq!(
            got, want,
            "case {case}: {declared:?} {raster:?} {per_pixel}"
        );
    }
    assert!(placed > 20_000 && refused > 30_000, "{placed} {refused}");
    for _ in 0..5_000 {
        let mut side = || 1 + random.below(900) as i64;
        let windows: Vec<_> = (0..side() % 9)
            .map(|_| ([0, 0, side(), side()], side() % 2 == 0))
            .collect();
        let want = windows
            .iter()
            .map(|&(w, rgba)| Window::plane(Some(w), (1000, 1000), rgba).unwrap().unwrap());
        let want = window_oracle::totals(want);
        assert_eq!(live::window_totals(&windows, (1000, 1000)), Ok(want));
    }
}

#[test]
fn every_operation_word_matches() {
    let mut named = 0;
    for word in i16::MIN..=i16::MAX {
        let got = live::op_from_word(word);
        let want = words_oracle::op_from_word(word);
        assert_eq!(got.map(shape_oracle::SubpathOp::from), want, "{word}");
        if let Some(op) = got {
            named += 1;
            assert_eq!(live::word_of(op), words_oracle::word_of(op.into()));
        }
    }
    assert_eq!(named, 4);
}
