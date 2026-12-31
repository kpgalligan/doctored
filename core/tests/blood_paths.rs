//! The path model, its flattening and its edits in `blood/path_geometry.blood`, `blood/path_flatten.blood`,
//! `blood/path_edit.blood` and `blood/style_json.blood` against the Rust they replaced (`common/<module>_oracle.rs`), bit
//! for bit in binary64: what a coordinate is stored as, a shape's outline, box, segments, maps and refusals, its
//! polylines, what lies under a point and how far, and an anchor put in or converted.

use doctored_core::blood::probe_paths as live;
use doctored_core::path_flatten::Polyline;
use doctored_core::path_geometry::{Anchor, PathHit, PathShape, Subpath, SubpathOp};

use crate::path_geometry_oracle::{self as oracle, PathHit as WantHit};
use crate::path_inputs::{
    coordinate, number_bits, point, point_bits, shape, unit, Reach, ShapeBits, EDGES,
};
use crate::random_bits::{bit64, Random};

fn reach(random: &mut Random) -> Reach {
    [Reach::Canvas, Reach::Canvas, Reach::Wall, Reach::Any][random.below(4)]
}

#[test]
fn a_stored_coordinate_matches() {
    let mut random = Random(1400);
    let one = |v: f64| {
        assert_eq!(bit64(live::q4(v)), bit64(oracle::q4_f64(v)), "{v:?}");
        // A shape's own store, and a map's, which puts what is no number at 0 and the rest inside the wall.
        let corner = PathShape {
            subpaths: vec![Subpath {
                anchors: vec![Anchor::corner([v, -v])],
                closed: false,
            }],
            ..PathShape::default()
        };
        let want = oracle::PathShape::from(&corner);
        let mapped = corner.mapped(|x, y| (x, y));
        let want_mapped = want.mapped(|x, y| (x, y));
        assert_eq!(
            ShapeBits::from(&mapped),
            ShapeBits::from(&want_mapped),
            "{v:?}"
        );
        let (got, want) = (corner.validated(), want.validated());
        match (got, want) {
            (Ok(got), Ok(want)) => {
                assert_eq!(ShapeBits::from(&got), ShapeBits::from(&want), "{v:?}")
            }
            (got, want) => assert_eq!(got.err(), want.err(), "{v:?}"),
        }
    };
    for v in EDGES {
        one(v);
    }
    // Halves of a ten-thousandth, where the rounding turns.
    for k in -4000..4000 {
        one(f64::from(k) / 20_000.0);
        one(999_999.9 + f64::from(k) / 20_000.0);
    }
    for _ in 0..200_000 {
        one(coordinate(&mut random, 4000.0, Reach::Wall));
        one(f64::from_bits(random.next()));
    }
}

#[test]
fn a_shapes_outline_box_and_maps_match() {
    let mut random = Random(1401);
    let (mut refused, mut stored, mut lines, mut curves) = (0, 0, 0, 0);
    for case in 0..40_000 {
        let reach = reach(&mut random);
        let mut shape = shape(&mut random, 300.0, reach, 5, true);
        if case % 16 == 0 {
            // An operation list of another length.
            shape.ops = Some(vec![SubpathOp::Subtract; random.below(4)]);
        }
        let want = oracle::PathShape::from(&shape);
        let case = format!("case {case}: {shape:?}");
        assert_eq!(shape.refusal(), want.refusal(), "{case}");
        assert_eq!(shape.anchor_count(), want.anchor_count(), "{case}");
        assert_eq!(live::unbounded(&shape), want.unbounded(), "{case}");
        let counts: Vec<u64> = want
            .subpaths
            .iter()
            .map(|s| s.segment_count() as u64)
            .collect();
        assert_eq!(live::segment_counts(&shape), counts, "{case}: segments");
        let origin = [
            (0.0, 0.0),
            (-0.0, 7.0),
            (f64::from(random.below(900) as u32) - 400.0, -3.0),
        ][random.below(3)];
        let ((verbs, points), wanted) = (shape.commands(origin), want.commands(origin));
        assert_eq!(verbs, wanted.0, "{case}: verbs");
        assert_eq!(point_bits(&points), point_bits(&wanted.1), "{case}: points");
        lines += verbs.iter().filter(|&&v| v == 1).count();
        curves += verbs.iter().filter(|&&v| v == 3).count();
        assert_eq!(
            shape.bounds().map(|b| number_bits(&b)),
            want.bounds().map(|b| number_bits(&b)),
            "{case}: box"
        );
        let mut m = [0.0; 6].map(|_| coordinate(&mut random, 3.0, reach));
        if random.below(4) == 0 {
            m = [0.0, 1.0, -1.0, 0.0, 300.0, -0.0];
        }
        assert_eq!(
            ShapeBits::from(&shape.transformed(m)),
            ShapeBits::from(&want.transformed(m)),
            "{case}: {m:?}"
        );
        let bend = |x: f64, y: f64| {
            let w = m[0] * x + m[3] * y + m[4];
            (x / w, (y * m[1]) / w)
        };
        assert_eq!(
            ShapeBits::from(&shape.mapped(bend)),
            ShapeBits::from(&want.mapped(bend)),
            "{case}: a projective map"
        );
        match (shape.clone().validated(), want.validated()) {
            (Ok(got), Ok(want)) => {
                stored += 1;
                assert_eq!(ShapeBits::from(&got), ShapeBits::from(&want), "{case}");
            }
            (got, want) => {
                refused += 1;
                assert_eq!(got.err(), want.err(), "{case}");
            }
        }
    }
    let seen = format!("{refused} {stored} {lines} {curves}");
    assert!(
        refused > 5_000 && stored > 5_000 && lines > 30_000 && curves > 30_000,
        "{seen}"
    );
}

#[test]
fn a_shapes_caps_are_refused_alike() {
    let one = |subpaths: Vec<Subpath>, ops: Option<Vec<SubpathOp>>| {
        let shape = PathShape {
            subpaths,
            ops,
            ..PathShape::default()
        };
        let want = oracle::PathShape::from(&shape).refusal();
        assert_eq!(shape.refusal(), want);
        want
    };
    let path = |count| Subpath {
        anchors: vec![Anchor::corner([1.0, 2.0]); count],
        closed: true,
    };
    assert!(one(vec![path(1); 4096], None).is_none());
    assert!(one(vec![path(1); 4097], None).is_some_and(|w| w.contains("too many subpaths")));
    assert!(one(vec![path(32_768)], None).is_none());
    assert!(one(vec![path(32_768), path(1)], None).is_some_and(|w| w.contains("too many anchors")));
    let ops = Some(vec![SubpathOp::Unite]);
    assert!(one(vec![path(1); 2], ops).is_some_and(|w| w.contains("do not match")));
    // At the anchors' cap nothing more goes in.
    let full = PathShape {
        subpaths: vec![path(32_768)],
        ..PathShape::default()
    };
    assert!(full.inserting_anchor(0, 1, 0.5).is_none());
    let less = PathShape {
        subpaths: vec![path(32_767)],
        ..PathShape::default()
    };
    assert!(less.inserting_anchor(0, 1, 0.5).is_some());
}

type Lines = Result<Vec<(Vec<[u64; 2]>, bool)>, String>;

fn lines(flat: Result<Vec<Polyline>, String>) -> Lines {
    let line = |(points, closed): &Polyline| (point_bits(points), *closed);
    flat.map(|flat| flat.iter().map(line).collect())
}

#[test]
fn a_flattened_shape_matches() {
    let mut random = Random(1402);
    let (mut points, mut refused) = (0, 0);
    for case in 0..12_000 {
        // A curve through what is no number splits to the depth's end, so few of those.
        let reach = match case % 400 {
            0 => Reach::Any,
            1..=60 => Reach::Wall,
            _ => Reach::Canvas,
        };
        let shape = shape(&mut random, 300.0, reach, 4, true);
        let tolerance = match random.below(8) {
            0 => f64::NAN,
            1 => 0.0,
            2 => -1.0,
            3 => f64::INFINITY,
            4 => 1.0 / 4096.0,
            _ => 0.01 + unit(&mut random) * 2.0,
        };
        let want = lines(oracle::PathShape::from(&shape).flattened(tolerance));
        let got = lines(shape.flattened(tolerance));
        assert!(got == want, "case {case}: {tolerance} {shape:?}");
        match want {
            Ok(lines) => points += lines.iter().map(|l| l.0.len()).sum::<usize>(),
            Err(_) => refused += 1,
        }
    }
    assert!(points > 1_000_000 && refused > 3, "{points} {refused}");
}

fn found(hit: PathHit) -> WantHit {
    match hit {
        PathHit::None => WantHit::None,
        PathHit::Anchor { subpath, index } => WantHit::Anchor { subpath, index },
        PathHit::HandleIn { subpath, index } => WantHit::HandleIn { subpath, index },
        PathHit::HandleOut { subpath, index } => WantHit::HandleOut { subpath, index },
        PathHit::Segment { subpath, index, t } => WantHit::Segment { subpath, index, t },
    }
}

/// A press about the shape: on an anchor or a handle, near an outline, or anywhere.
fn press(random: &mut Random, shape: &oracle::PathShape, reach: Reach) -> [f64; 2] {
    let anchors: Vec<_> = shape.subpaths.iter().flat_map(|s| &s.anchors).collect();
    if anchors.is_empty() || random.below(3) == 0 {
        return point(random, 300.0, reach);
    }
    let a = anchors[random.below(anchors.len())];
    let b = anchors[random.below(anchors.len())];
    let near = (unit(random) - 0.5) * [0.0, 0.0, 6.0][random.below(3)];
    let at = match random.below(4) {
        0 => a.point,
        1 => a.handle_in,
        2 => a.handle_out,
        _ => oracle::lerp(a.point, b.point, unit(random)),
    };
    [at[0] + near, at[1] - near]
}

#[test]
fn what_lies_under_a_point_matches() {
    let mut random = Random(1403);
    let (mut kinds, mut inside, mut outside) = ([0; 5], 0, 0);
    for case in 0..30_000 {
        let reach = match case % 100 {
            0 => Reach::Any,
            1..=20 => Reach::Wall,
            _ => Reach::Canvas,
        };
        let shape = shape(&mut random, 300.0, reach, 4, true);
        let want = oracle::PathShape::from(&shape);
        for _ in 0..4 {
            let at = press(&mut random, &want, reach);
            let tolerance = match random.below(10) {
                0 => 0.0,
                1 => -1.0,
                2 => f64::NAN,
                3 => f64::INFINITY,
                4 => 400.0,
                _ => unit(&mut random) * 12.0,
            };
            let handles = random.below(2) == 0;
            let case = format!("case {case}: {at:?} {tolerance} {handles} {shape:?}");
            let wanted = want.found(at, tolerance, handles);
            let (hit, distance) = live::hit(&shape, at, tolerance, handles);
            let (want_distance, want_hit) = wanted.unwrap_or((0.0, WantHit::None));
            assert_eq!(found(hit), want_hit, "{case}");
            assert_eq!(bit64(distance), bit64(want_distance), "{case}: how far");
            if let (PathHit::Segment { t: got, .. }, WantHit::Segment { t, .. }) = (hit, want_hit) {
                assert_eq!(bit64(got), bit64(t), "{case}: t");
            }
            kinds[match hit {
                PathHit::None => 0,
                PathHit::Anchor { .. } => 1,
                PathHit::HandleIn { .. } => 2,
                PathHit::HandleOut { .. } => 3,
                PathHit::Segment { .. } => 4,
            }] += 1;
        }
        if reach != Reach::Any || case % 1000 == 0 {
            for _ in 0..2 {
                let at = press(&mut random, &want, reach);
                let wanted = want.subpath_at(at);
                assert_eq!(
                    shape.subpath_at(at),
                    wanted,
                    "case {case}: {at:?} {shape:?}"
                );
                if wanted.is_some() {
                    inside += 1;
                } else {
                    outside += 1;
                }
            }
        }
    }
    let seen = format!("{kinds:?} {inside} {outside}");
    assert!(kinds.iter().all(|&k| k > 800), "{seen}");
    assert!(inside > 5_000 && outside > 5_000, "{seen}");
}

#[test]
fn an_anchor_put_in_or_converted_matches() {
    let mut random = Random(1404);
    let (mut added, mut changed, mut kept) = (0, 0, 0);
    for case in 0..60_000 {
        let reach = reach(&mut random);
        let shape = shape(&mut random, 300.0, reach, 3, true);
        let want = oracle::PathShape::from(&shape);
        let (subpath, index) = (random.below(4), random.below(8));
        let t = match random.below(10) {
            0 => EDGES[random.below(EDGES.len())],
            1 => 1.0 - f64::EPSILON / 2.0,
            2 => 0.5,
            _ => unit(&mut random),
        };
        let case = format!("case {case}: {subpath} {index} {t} {shape:?}");
        let bits = |s: Option<PathShape>| s.map(|s| ShapeBits::from(&s));
        let want_bits = |s: Option<oracle::PathShape>| s.map(|s| ShapeBits::from(&s));
        let got = bits(shape.inserting_anchor(subpath, index, t));
        added += u32::from(got.is_some());
        let wanted = want_bits(want.inserting_anchor(subpath, index, t));
        assert_eq!(got, wanted, "{case}: put in");
        for smooth in [false, true] {
            let got = bits(shape.converting_anchor(subpath, index, smooth));
            let wanted = want_bits(want.converting_anchor(subpath, index, smooth));
            if got.is_some() {
                changed += 1;
                // Converted again, it is already that, or a map's rounding moved it.
                let once = shape.converting_anchor(subpath, index, smooth).unwrap();
                let again = bits(once.converting_anchor(subpath, index, smooth));
                let want_once = oracle::PathShape::from(&once);
                let want_again = want_bits(want_once.converting_anchor(subpath, index, smooth));
                assert_eq!(again, want_again, "{case}: converted twice");
                kept += u32::from(again.is_none());
            }
            assert_eq!(got, wanted, "{case}: smooth {smooth}");
        }
    }
    assert!(
        added > 5_000 && changed > 10_000 && kept > 10_000,
        "{added} {changed} {kept}"
    );
}
