//! A measured subpath, Warp Text's envelope and the outline maps in `blood/path_along.blood`,
//! `blood/outline_envelope.blood` and `blood/outline_map.blood` against the Rust they replaced
//! (`common/<module>_oracle.rs`), bit for bit in binary64: the measured points and lengths, every frame, every mapped
//! point, the bounds and the mapped outlines, with the refusals.

use doctored_core::blood::probe_paths as live;
use doctored_core::outline_envelope::Envelope;
use doctored_core::outline_map::{map_outline, OutlineMap};
use doctored_core::path_along::Along;

use crate::outline_envelope_oracle as envelope_oracle;
use crate::outline_map_oracle as map_oracle;
use crate::path_along_oracle as along_oracle;
use crate::path_geometry_oracle as shape_oracle;
use crate::path_inputs::{
    coordinate, number_bits, outline, point, point_bits, shape, unit, Reach, EDGES,
};
use crate::random_bits::{bits64, Random};

const STYLES: [&str; 9] = [
    "arch", "upper", "lower", "bulge", "squeeze", "inflate", "flag", "rise", "arc",
];

/// A shape's subpath measured on both sides, or the refusal both give.
fn both_along(
    random: &mut Random,
    reach: Reach,
    refused: &mut u32,
) -> Option<(Along, along_oracle::Along, String)> {
    let shape = shape(random, 300.0, reach, 3, true);
    let subpath = random.below(shape.subpaths.len() + 1);
    let reversed = random.below(2) == 0;
    let case = format!("{subpath} {reversed} {shape:?}");
    let got = Along::new(&shape, subpath, reversed);
    let want = along_oracle::Along::new(&shape_oracle::PathShape::from(&shape), subpath, reversed);
    match (got, want) {
        (Ok(got), Ok(want)) => {
            let (points, lengths) = live::measured(&got);
            assert_eq!(point_bits(points), point_bits(&want.points), "{case}");
            assert_eq!(number_bits(lengths), number_bits(&want.lengths), "{case}");
            assert_eq!(got.length().to_bits(), want.length().to_bits(), "{case}");
            Some((got, want, case))
        }
        (got, want) => {
            assert_eq!(got.err(), want.err(), "{case}");
            *refused += 1;
            None
        }
    }
}

#[test]
fn a_measured_subpath_and_its_frames_match() {
    let mut random = Random(1420);
    let (mut refused, mut framed, mut none) = (0, 0, 0);
    for case in 0..8_000 {
        let reach = match case % 400 {
            0 => Reach::Any,
            1..=60 => Reach::Wall,
            _ => Reach::Canvas,
        };
        let Some((got, want, case)) = both_along(&mut random, reach, &mut refused) else {
            continue;
        };
        let length = want.length();
        let distances: Vec<f64> = (0..40)
            .map(|k| match k {
                0..=21 => EDGES[k],
                22 => length,
                23 => -length,
                24 => length * 2.0,
                25 => f64::from_bits(length.to_bits() + 1),
                // A vertex's own distance starts the next chord.
                26..=30 => want.lengths[random.below(want.lengths.len())],
                31 | 32 => -length * 1e-17,
                _ => (unit(&mut random) * 1.6 - 0.3) * length,
            })
            .collect();
        let bits = |f: &along_oracle::Frame| (bits64(f.point), bits64(f.tangent));
        let frames = got.frames(&distances);
        let extended = live::frames_extended(&got, &distances);
        for ((&d, f), e) in distances.iter().zip(&frames).zip(&extended) {
            let wanted = want.frame(d);
            framed += u32::from(wanted.is_some());
            none += u32::from(wanted.is_none());
            let nan = along_oracle::Frame {
                point: [f64::NAN; 2],
                tangent: [f64::NAN; 2],
            };
            let f = (bits64(f.point), bits64(f.tangent));
            assert_eq!(f, bits(&wanted.unwrap_or(nan)), "{case}: at {d}");
            let e = (bits64(e.point), bits64(e.tangent));
            assert_eq!(e, bits(&want.frame_extended(d)), "{case}: extended at {d}");
        }
    }
    let seen = format!("{refused} {framed} {none}");
    assert!(
        refused > 1_000 && framed > 80_000 && none > 20_000,
        "{seen}"
    );
}

/// An envelope on both sides, or the refusal both give: a box about a line of text, now and then one of any size.
fn both_envelopes(
    random: &mut Random,
    style: &str,
) -> Result<(Envelope, envelope_oracle::Envelope, [f64; 4]), String> {
    let far = random.below(12) == 0;
    let reach = if far { Reach::Any } else { Reach::Canvas };
    let mut rect = [0.0; 4].map(|_| coordinate(random, 200.0, reach));
    if !far {
        rect[2] = rect[2].abs() + 0.001;
        rect[3] = rect[3].abs() + 0.001;
    }
    let mut amount = || match random.below(12) {
        0 => 0.0,
        1 => -0.0,
        2 => 1.0,
        3 => -1.0,
        4 => 9e-7,
        5 => -1e-6,
        6 => EDGES[random.below(EDGES.len())],
        _ => unit(random) * 2.0 - 1.0,
    };
    let (b, h, v) = (amount(), amount(), amount());
    let got = Envelope::new(style, rect, b, h, v);
    let want = envelope_oracle::Envelope::new(style, rect, b, h, v);
    match (got, want) {
        (Ok(got), Ok(want)) => Ok((got, want, rect)),
        (got, want) => {
            let why = want.map(|_| ()).unwrap_err();
            assert_eq!(got.map(|_| ()).unwrap_err(), why);
            Err(why)
        }
    }
}

#[test]
fn an_envelopes_points_and_bounds_match() {
    let mut random = Random(1421);
    let (mut refused, mut bounded, mut unbounded) = (0, 0, 0);
    for case in 0..60_000 {
        let style = STYLES[case % 9];
        let Ok((got, want, rect)) = both_envelopes(&mut random, style) else {
            refused += 1;
            continue;
        };
        let case = format!("case {case}: {style} {want:?}");
        let mut points: Vec<[f64; 2]> = (0..24)
            .map(|k| {
                let mut share = || match random.below(8) {
                    0 => 0.0,
                    1 => 1.0,
                    2 => 0.5,
                    _ => unit(&mut random) * 2.0 - 0.5,
                };
                match k {
                    0 => point(&mut random, 1e4, Reach::Any),
                    _ => [rect[0] + share() * rect[2], rect[1] + share() * rect[3]],
                }
            })
            .collect();
        points.push([rect[0], rect[1]]);
        let image = live::envelope_points(&got, &points);
        for (&p, &q) in points.iter().zip(&image) {
            assert_eq!(bits64(q), bits64(want.point(p)), "{case}: at {p:?}");
        }
        for k in 0..3 {
            let area = match k {
                0 => rect,
                1 => [0.0; 4].map(|_| coordinate(&mut random, 200.0, Reach::Any)),
                _ => {
                    let [x, y] = points[random.below(points.len())];
                    let (w, h) = (unit(&mut random) * rect[2], unit(&mut random) * rect[3]);
                    [x, y, w, if random.below(6) == 0 { 0.0 } else { h }]
                }
            };
            let (got, want) = (got.bounds(area), want.bounds(area));
            match &want {
                Ok(_) => bounded += 1,
                Err(_) => unbounded += 1,
            }
            assert_eq!(got.map(bits64), want.map(bits64), "{case}: over {area:?}");
        }
    }
    let seen = format!("{refused} {bounded} {unbounded}");
    assert!(
        refused > 5_000 && bounded > 50_000 && unbounded > 10_000,
        "{seen}"
    );
}

type Mapped = Result<(Vec<u8>, Vec<[u64; 2]>), String>;

fn mapped(answer: Result<(Vec<u8>, Vec<[f64; 2]>), String>) -> Mapped {
    answer.map(|(verbs, points)| (verbs, point_bits(&points)))
}

#[test]
fn a_mapped_outline_matches() {
    let mut random = Random(1422);
    let (mut points, mut refused, mut unmeasured) = (0, 0, 0);
    let mut same = |got: Mapped, want: Mapped, case: &str| {
        assert!(
            got == want,
            "{case}: {:?} for {:?}",
            got.as_ref().err(),
            want.as_ref().err()
        );
        match want {
            Ok((_, mapped)) => points += mapped.len(),
            Err(_) => refused += 1,
        }
    };
    for case in 0..6_000 {
        let reach = if case % 20 == 0 {
            Reach::Any
        } else {
            Reach::Canvas
        };
        let (commands, source) = outline(&mut random, 200.0, reach);
        let tolerance = match random.below(12) {
            0 => EDGES[random.below(EDGES.len())],
            1 => 1e-9,
            _ => 0.02 + unit(&mut random),
        };
        let case = format!("case {case}: {commands:?} {source:?} {tolerance}");
        if random.below(2) == 0 {
            let reach = if random.below(20) == 0 {
                Reach::Wall
            } else {
                Reach::Canvas
            };
            let Some((got, want, shape)) = both_along(&mut random, reach, &mut unmeasured) else {
                continue;
            };
            let mut offset = || match random.below(10) {
                0 => 1e308,
                1 => 0.0,
                _ => unit(&mut random) * 80.0 - 20.0,
            };
            let (start, baseline, shift) = (offset(), offset(), offset());
            let got = OutlineMap::Along {
                along: &got,
                start,
                baseline,
                shift,
            };
            let want = map_oracle::OutlineMap::Along {
                along: &want,
                start,
                baseline,
                shift,
            };
            same(
                mapped(map_outline(&commands, &source, &got, tolerance)),
                mapped(map_oracle::map_outline(
                    &commands, &source, &want, tolerance,
                )),
                &format!("{case}: along {shape} from {start} {baseline} {shift}"),
            );
        } else {
            let style = STYLES[random.below(9)];
            let Ok((got, want, _)) = both_envelopes(&mut random, style) else {
                continue;
            };
            let case = format!("{case}: {want:?}");
            let got = OutlineMap::Envelope(&got);
            let want = map_oracle::OutlineMap::Envelope(&want);
            same(
                mapped(map_outline(&commands, &source, &got, tolerance)),
                mapped(map_oracle::map_outline(
                    &commands, &source, &want, tolerance,
                )),
                &case,
            );
        }
    }
    // More points than an outline may hold, out and then in.
    let rect = [0.0, 0.0, 1e6, 1e6];
    let got = Envelope::new("inflate", rect, 1.0, 1.0, -1.0).unwrap();
    let want = envelope_oracle::Envelope::new("inflate", rect, 1.0, 1.0, -1.0).unwrap();
    let (got, want) = (
        OutlineMap::Envelope(&got),
        map_oracle::OutlineMap::Envelope(&want),
    );
    let (mut commands, mut source) = (vec![0], vec![[0.0, 0.0]]);
    for k in 0..400 {
        commands.push(3);
        let y = f64::from(k) * 2_500.0;
        source.extend([[9e5, y], [-2e5, y + 1e3], [1e6, y + 2e3]]);
    }
    let long = map_oracle::map_outline(&commands, &source, &want, 1e-6);
    assert!(long
        .as_ref()
        .is_err_and(|w| w.contains("use a larger tolerance")));
    same(
        mapped(map_outline(&commands, &source, &got, 1e-6)),
        mapped(long),
        "long",
    );
    let commands = vec![4; 262_145];
    let long = map_oracle::map_outline(&commands, &[], &want, 1.0);
    same(
        mapped(map_outline(&commands, &[], &got, 1.0)),
        mapped(long),
        "too many verbs",
    );
    let seen = format!("{points} {refused} {unmeasured}");
    assert!(points > 300_000 && refused > 500, "{seen}");
}
