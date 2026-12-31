//! Perspective Warp's kernels in `blood/perspective_plane.blood`, `blood/perspective_mesh.blood` and
//! `blood/perspective_warp.blood`, the homography and the affine map they share, Perspective Crop's map, the
//! Background's pad and Trim's scan, against the Rust they replaced (`common/<module>_oracle.rs`), bit for
//! bit: values in binary64, refusals, checkpoints and cancels.

use doctored_core::blood::probe::align;
use doctored_core::blood::probe_warp as live;

use crate::blood_puppet::{landed, same_map, unit, within};
use crate::job_oracle::{Job, JobContext};
use crate::kernel_parity::same_run;
use crate::perspective_mesh_oracle as mesh;
use crate::perspective_plane_oracle as plane;
use crate::perspective_warp_oracle as warp;
use crate::puppet_arap_oracle as arap;
use crate::puppet_mesh_oracle as grid;
use crate::random_bits::{bit64, bits64, Random};
use crate::{crop_background_oracle, doc_perspective_oracle, perspective_crop_oracle};
use crate::{puppet_render_oracle, trim_bounds_oracle};

type Rect = (i64, i64, u32, u32);

/// Numbers where a solve or a check branches, and the ones no request should hold.
const ODD: [f64; 12] = [
    0.0,
    -0.0,
    1.0,
    1e-9,
    1e7,
    -1e7,
    1.000_000_000_000_000_2e7,
    1e300,
    1e-300,
    f64::INFINITY,
    f64::NEG_INFINITY,
    f64::NAN,
];

/// A quad about `at`: a square moved at the corners, sometimes a parallelogram, folded or flat.
fn quad(random: &mut Random, at: [f64; 2], side: f64) -> [f64; 8] {
    let loose = [0.0, 0.05, 0.3, 0.9][random.below(4)] * side;
    let unmoved = [0.0, 0.0, side, 0.0, side, side, 0.0, side];
    let mut q: [f64; 8] = std::array::from_fn(|k| at[k % 2] + unmoved[k] + within(random, loose));
    match random.below(24) {
        0 => q.swap(0, 2),
        1 => (q[4], q[5]) = (q[2], q[3]),
        2 => {
            q[6] = q[0] + q[4] - q[2];
            q[7] = q[1] + q[5] - q[3];
        }
        3 => q[random.below(8)] = ODD[random.below(ODD.len())],
        4 => q = q.map(f64::round),
        _ => {}
    }
    q
}

// ------------------------------------------------- the maps they share --

#[test]
fn a_homography_solves_and_inverts_the_same() {
    let mut random = Random(1101);
    let (mut solved, mut refused, mut turned) = (0, 0, 0);
    for _ in 0..200_000 {
        let at = [within(&mut random, 2000.0), within(&mut random, 2000.0)];
        let side = [1.0, 90.0, 4000.0][random.below(3)];
        let q = quad(&mut random, at, side);
        let mut rect = [
            within(&mut random, 900.0).round(),
            within(&mut random, 900.0),
            1.0 + unit(&mut random) * 900.0,
            1.0 + random.below(900) as f64,
        ];
        match random.below(20) {
            0 => rect = [0.0, 0.0, 1.0, 1.0],
            1 => rect[random.below(4)] = ODD[random.below(ODD.len())],
            2 => rect[2 + random.below(2)] = -4.0,
            _ => {}
        }
        let want =
            doc_perspective_oracle::solve_rect_to_quad((rect[0], rect[1], rect[2], rect[3]), &q);
        let want = want.map(|h| h.0);
        let got = live::homography(rect, &q);
        assert_eq!(got.map(bits64), want.map(bits64), "{rect:?} {q:?}");
        solved += u32::from(want.is_some());
        refused += u32::from(want.is_none());
        let m = want.unwrap_or(std::array::from_fn(|k| q[k % 8]));
        let m = if random.below(3) == 0 {
            m.map(|v| -v)
        } else {
            m
        };
        let want = doc_perspective_oracle::Homography(m);
        let (determinant, inverse) = live::inverse(m);
        assert_eq!(bit64(determinant), bit64(want.determinant()), "{m:?}");
        assert_eq!(
            inverse.map(bits64),
            want.visible_inverse().map(bits64),
            "{m:?}"
        );
        turned += u32::from(want.determinant() < 0.0);
        let size = (random.below(3000) as u32, random.below(3000) as u32);
        assert_eq!(
            bit64(live::quad_mean_scale(q, size)),
            bit64(doc_perspective_oracle::quad_mean_scale(q, size.0, size.1)),
            "{q:?} {size:?}"
        );
    }
    let seen = format!("{solved} {refused} {turned}");
    assert!(
        solved > 100_000 && refused > 20_000 && turned > 30_000,
        "{seen}"
    );
}

#[test]
fn an_affine_map_inverts_the_same() {
    let mut random = Random(1102);
    let mut singular = 0;
    for _ in 0..200_000 {
        let scale = [1e-5, 1.0, 40.0][random.below(3)];
        let mut m: [f64; 6] =
            std::array::from_fn(|k| within(&mut random, if k < 4 { scale } else { 3000.0 }));
        match random.below(12) {
            0 => m[random.below(6)] = ODD[random.below(ODD.len())],
            1 => (m[2], m[3]) = (m[0], m[1]),
            2 => m = m.map(f64::round),
            _ => {}
        }
        let at = [within(&mut random, 9000.0), within(&mut random, 9000.0)];
        let want = doc_perspective_oracle::Affine::from_array(m);
        let (determinant, inverse, moved) = live::affine(m, at);
        assert_eq!(bit64(determinant), bit64(want.determinant()), "{m:?}");
        let elements = want.inverse().map(|i| [i.a, i.b, i.c, i.d, i.tx, i.ty]);
        assert_eq!(inverse.map(bits64), elements.map(bits64), "{m:?}");
        let to = want.apply(at[0], at[1]);
        assert_eq!(
            bits64([moved.0, moved.1]),
            bits64([to.0, to.1]),
            "{m:?} {at:?}"
        );
        singular += u32::from(elements.is_none());
    }
    assert!(singular > 10_000 && singular < 100_000, "{singular}");
}

// ------------------------------------------------------------ the planes --

/// A request on both sides: a lattice of up to 3 × 3 joined quads, warped by one homography, corner by
/// corner, or a little of each; some wound the other way, some missing, some moved apart.
fn request(random: &mut Random) -> (live::PerspectiveSpec, plane::PerspectiveSpec) {
    let (columns, rows) = (1 + random.below(3), 1 + random.below(3));
    let side = [30.0, 90.0, 400.0][random.below(3)];
    let at = [within(random, 300.0).round(), within(random, 300.0).round()];
    let shake = [0.0, 0.12, 0.25][random.below(3)] * side;
    let keystone = [within(random, 6e-4), within(random, 6e-4)];
    let slide = [0.0, 0.0, 0.02, 0.2][random.below(4)] * side;
    let mut nodes = Vec::new();
    for j in 0..=rows {
        for i in 0..=columns {
            let from = [
                at[0] + i as f64 * side + within(random, shake),
                at[1] + j as f64 * side + within(random, shake),
            ];
            let (x, y) = (from[0] - at[0], from[1] - at[1]);
            let w = 1.0 + keystone[0] * x + keystone[1] * y;
            let to = [
                at[0] + (1.1 * x + 0.1 * y) / w + within(random, slide),
                at[1] + (0.05 * x + 0.9 * y) / w + within(random, slide),
            ];
            let to = if random.below(80) == 0 {
                [to[0] - side, to[1]]
            } else {
                to
            };
            nodes.push((from, to));
        }
    }
    let mut quads: Vec<([f64; 8], [f64; 8])> = Vec::new();
    let wound = random.below(2) == 0;
    for j in 0..rows {
        for i in 0..columns {
            if (i, j) != (0, 0) && random.below(6) == 0 {
                continue;
            }
            let a = j * (columns + 1) + i;
            let mut ids = [a, a + 1, a + columns + 2, a + columns + 1];
            if wound {
                ids.reverse();
            }
            ids.rotate_left(random.below(4));
            let flat = |to: bool| -> [f64; 8] {
                std::array::from_fn(|k| {
                    let node = nodes[ids[k / 2]];
                    if to {
                        node.1[k % 2]
                    } else {
                        node.0[k % 2]
                    }
                })
            };
            let mut pair = (flat(false), flat(true));
            match random.below(120) {
                0 => pair.1[random.below(8)] += 0.5,
                1 => pair.0[random.below(8)] += 3.0 * side,
                2 => (pair.0[2], pair.0[3]) = (pair.0[0], pair.0[1]),
                _ => {}
            }
            quads.push(pair);
        }
    }
    let straighten: Vec<(usize, usize, usize, f64)> = (0..random.below(6))
        .map(|_| {
            let degrees = [0.0, 90.0, 45.0, within(random, 400.0)][random.below(4)];
            (
                random.below(quads.len()),
                random.below(4),
                random.below(6),
                degrees,
            )
        })
        .collect();
    let anchor = match random.below(4) {
        0 => {
            let to = quads[random.below(quads.len())].1;
            let k = 2 * random.below(4);
            Some([to[k], to[k + 1]])
        }
        1 if random.below(12) == 0 => Some([0.25, 0.125]),
        _ => None,
    };
    let got = live::PerspectiveSpec {
        quads: quads
            .iter()
            .map(|&(from, to)| live::PlaneQuad { from, to })
            .collect(),
        straighten: straighten
            .iter()
            .map(|&(quad, edge, wanted, degrees)| live::Straighten {
                quad,
                edge,
                direction: wanted as u64,
                degrees: if wanted == 5 { degrees } else { 0.0 },
            })
            .collect(),
        anchor,
    };
    let want = plane::PerspectiveSpec {
        quads: quads
            .iter()
            .map(|&(from, to)| plane::PlaneQuad { from, to })
            .collect(),
        straighten: straighten
            .iter()
            .map(|&(quad, edge, wanted, degrees)| plane::Straighten {
                quad,
                edge,
                wanted: match wanted {
                    0 => plane::Wanted::Auto,
                    1 => plane::Wanted::NearHorizontal,
                    2 => plane::Wanted::NearVertical,
                    3 => plane::Wanted::Horizontal,
                    4 => plane::Wanted::Vertical,
                    _ => plane::Wanted::Degrees(degrees),
                },
            })
            .collect(),
        anchor,
    };
    (got, want)
}

fn same_layout(got: &live::Layout, want: &plane::Layout, case: &str) {
    let wide = |v: &[[[f64; 2]; 2]]| -> Vec<_> { v.iter().map(|v| v.map(bits64)).collect() };
    let maps = |v: &[[f64; 9]]| -> Vec<_> { v.iter().map(|&m| bits64(m)).collect() };
    assert_eq!(wide(&got.vertices), wide(&want.vertices), "{case}");
    assert_eq!(got.quads, want.quads, "{case}");
    assert_eq!(got.shared_edges, want.shared_edges, "{case}");
    let kept: Vec<_> = got
        .straighten
        .iter()
        .map(|s| (s.quad, s.edge, s.direction, bit64(s.degrees)))
        .collect();
    let kept_want: Vec<_> = want
        .straighten
        .iter()
        .map(|&(quad, edge, direction)| {
            let (code, degrees) = match direction {
                plane::Direction::Horizontal => (0, 0.0),
                plane::Direction::Vertical => (1, 0.0),
                plane::Direction::Angle(d) => (2, d),
                plane::Direction::AsDrawn(d) => (3, d),
            };
            (quad, edge, code, bit64(degrees))
        })
        .collect();
    assert_eq!(kept, kept_want, "{case}");
    assert_eq!(maps(&got.forward), maps(&want.forward), "{case}");
    assert_eq!(maps(&got.inverse), maps(&want.inverse), "{case}");
}

#[test]
fn a_request_resolves_the_same() {
    let mut random = Random(1103);
    let mut refusals = std::collections::BTreeMap::new();
    let (mut resolved, mut kept, mut joined) = (0, 0, 0);
    for case in 0..60_000 {
        let (got, want) = request(&mut random);
        let text = format!("{case}: {want:?}");
        match (live::resolve(&got), want.resolve()) {
            (Ok(got), Ok(want)) => {
                same_layout(&got, &want, &text);
                resolved += 1;
                kept += want.straighten.len();
                joined += want.shared_edges.len();
            }
            (got, want) => {
                let (got, want) = (got.err(), want.err());
                assert_eq!(got, want, "{text}");
                let word = want.unwrap_or_default();
                let word = ["degenerate", "folds", "share", "anchor"]
                    .into_iter()
                    .find(|w| word.contains(w));
                *refusals.entry(word).or_insert(0) += 1;
            }
        }
    }
    let seen = format!("{resolved} {kept} {joined} {refusals:?}");
    assert!(
        resolved > 20_000 && kept > 20_000 && joined > 20_000,
        "{seen}"
    );
    assert!(
        refusals.len() == 4 && refusals.values().all(|&n| n > 50),
        "{seen}"
    );
}

// -------------------------------------------- the mesh and the extension --

/// A resolved layout and its plane mesh on both sides, or `None` where a sub-triangle folds the same.
#[allow(clippy::type_complexity)]
fn planes(
    random: &mut Random,
) -> Option<(
    live::Layout,
    plane::Layout,
    live::PlaneMesh,
    mesh::PlaneMesh,
    String,
)> {
    let (layout, layout_want, text) = loop {
        let (got, want) = request(random);
        if let (Ok(got), Ok(layout)) = (live::resolve(&got), want.resolve()) {
            break (got, layout, format!("{want:?}"));
        }
    };
    let subdivisions = mesh::subdivisions(&layout_want);
    assert_eq!(live::subdivisions(&layout), subdivisions, "{text}");
    match (live::plane_mesh(&layout), mesh::build(&layout_want)) {
        (Ok(got), Ok(want)) => {
            let wide = |v: &[[f64; 2]]| -> Vec<_> { v.iter().map(|&p| bits64(p)).collect() };
            assert_eq!(wide(&got.rest), wide(&want.rest), "{text}");
            assert_eq!(wide(&got.warped), wide(&want.warped), "{text}");
            let triangles: Vec<_> = got.triangles.iter().map(|t| (t.vertices, t.quad)).collect();
            assert_eq!(triangles, want.triangles, "{text}");
            let ranges: Vec<_> = got.ranges.iter().map(|r| (r[0], r[1])).collect();
            assert_eq!(ranges, want.ranges, "{text}");
            let projective: Vec<bool> = got.subdivisions.iter().map(|&n| n == 1).collect();
            assert_eq!(projective, want.projective, "{text}");
            Some((layout, layout_want, got, want, text))
        }
        (got, want) => {
            assert_eq!(got.err(), want.err(), "{text}");
            None
        }
    }
}

#[test]
fn a_plane_mesh_builds_the_same() {
    let mut random = Random(1104);
    let (mut affine, mut projective, mut folded) = (0, 0, 0);
    for _ in 0..2_500 {
        match planes(&mut random) {
            Some((.., want, _)) => {
                affine += want.projective.iter().filter(|p| !**p).count();
                projective += want.projective.iter().filter(|p| **p).count();
            }
            None => folded += 1,
        }
    }
    let seen = format!("{affine} {projective} {folded}");
    assert!(
        affine > 1_000 && projective > 1_000 && folded > 20,
        "{seen}"
    );
}

#[test]
fn an_extension_pins_and_maps_the_same() {
    let mut random = Random(1105);
    let (mut mapped, mut inside, mut through) = (0, 0, 0);
    for case in 0..150 {
        let Some((layout, layout_want, planes, planes_want, text)) = planes(&mut random) else {
            continue;
        };
        let around = grid::outward_bounds(
            &layout_want
                .vertices
                .iter()
                .map(|v| v[0])
                .collect::<Vec<_>>(),
        );
        let margin = random.below(120) as i64;
        let rect = (
            around.0 - margin,
            around.1 - margin,
            around.2 + 2 * margin as u32,
            around.3 + random.below(200) as u32,
        );
        let subject = align::grid(rect, align::Density::Fewer).expect("not empty");
        let subject_want = grid::grid(rect, grid::Density::Fewer).expect("not empty");
        let case = format!("{case}: {rect:?} {text}");
        same_run(
            &mut random,
            &case,
            |control| {
                let (pins, by) = live::extension_pins(&layout, &planes, &subject, control)?;
                let parts = pins.iter().map(live::pin_parts);
                let pins: Vec<_> = parts
                    .map(|(from, to, depth, turn)| (bits64(from), bits64(to), depth, turn))
                    .collect();
                Ok((pins, by))
            },
            |job| {
                let (pins, by) =
                    warp::extension_pins(&layout_want, &planes_want, &subject_want, job)?;
                let pins: Vec<_> = pins
                    .iter()
                    .map(|p| (bits64(p.from), bits64(p.to), p.depth, p.rotate))
                    .collect();
                let by = by.iter().map(|q| q.map_or(u64::MAX, |q| q as u64));
                Ok((pins, by.collect::<Vec<_>>()))
            },
        );
        let job = Job::default();
        let (pins, by) = warp::extension_pins(
            &layout_want,
            &planes_want,
            &subject_want,
            JobContext::new(&job),
        )
        .expect("nothing stops it");
        through += by.iter().filter(|q| q.is_some()).count();
        let want = arap::solve(
            &subject_want,
            &pins,
            arap::Mode::Distort,
            JobContext::new(&job),
        );
        let Ok(want) = want else { continue };
        let control = doctored_core::job_control::DrJobControl::default();
        let (pins, _) =
            live::extension_pins(&layout, &planes, &subject, &control).expect("the same");
        let (got, _) =
            live::solve(&subject, &pins, live::Mode::Distort, &control).expect("the same");
        let got = live::warp_map(&layout, &planes, &got).expect("it fits");
        let want = warp::map(&layout_want, &planes_want, &want).expect("it fits");
        inside += same_map(&mut random, &got, &want, 900, &case);
        // A point the map takes through a plane, and one the grid takes at rest.
        let at = [
            f64::from(rect.0 as i32) + 0.5,
            f64::from(rect.1 as i32) + 0.5,
        ];
        assert_eq!(landed(got.locate(at)), landed(want.locate(at)), "{case}");
        let tags = want.triangles.iter();
        let extension = |t: &&puppet_render_oracle::MapTriangle| t.tag == u32::MAX;
        assert_eq!(tags.filter(extension).count(), subject.triangles().len());
        mapped += 1;
    }
    let seen = format!("{mapped} {inside} {through}");
    assert!(mapped > 80 && inside > 40_000 && through > 2_000, "{seen}");
}

// ------------------------------------------------------------- the crops --

#[test]
fn a_perspective_crops_maps_are_the_same() {
    let mut random = Random(1106);
    let mut refusals = std::collections::BTreeMap::new();
    let (mut mapped, mut beyond) = (0, 0);
    for _ in 0..100_000 {
        let at = [within(&mut random, 3000.0), within(&mut random, 3000.0)];
        let side = [3.0, 500.0, 5000.0][random.below(3)];
        let quad = quad(&mut random, at, side);
        let size = match random.below(20) {
            0 => (0, 7),
            1 => (7, 0),
            2 => (10_000, 10_000 + random.below(2) as u32),
            3 => (u32::MAX, u32::MAX),
            _ => (1 + random.below(6000) as u32, 1 + random.below(6000) as u32),
        };
        let points: Vec<[f64; 2]> = (0..3)
            .map(|_| match random.below(9) {
                0 => [ODD[random.below(ODD.len())], 3.0],
                _ => at.map(|v| v + within(&mut random, 4.0 * side)),
            })
            .collect();
        let want = perspective_crop_oracle::PerspectiveCropRequest {
            quad,
            width: size.0,
            height: size.1,
        };
        let case = format!("{want:?} {points:?}");
        let (map, back, factor) = live::crop(quad, size, &points);
        let map_want = want.source_map();
        assert_eq!(map.map(bits64), map_want.clone().map(bits64), "{case}");
        let place = |p: (f64, f64)| bits64([p.0, p.1]);
        let back_want = want.destination_map().map(|to| {
            let there = points.iter().map(|p| to(p[0], p[1]));
            there.map(place).collect::<Vec<_>>()
        });
        let back = back.map(|there| there.into_iter().map(place).collect::<Vec<_>>());
        assert_eq!(back, back_want, "{case}");
        assert_eq!(bit64(factor), bit64(want.style_factor()), "{case}");
        match map_want {
            Ok(_) => mapped += 1,
            Err(why) => *refusals.entry(why).or_insert(0) += 1,
        }
        let nan = bit64(f64::NAN);
        beyond += back_want.map_or(0, |b| b.iter().filter(|p| p[0] == nan).count());
    }
    let seen = format!("{mapped} {beyond} {refusals:?}");
    assert!(
        mapped > 40_000 && beyond > 3_000 && refusals.len() == 3,
        "{seen}"
    );
}

#[test]
fn a_background_pads_to_the_same_rectangle() {
    let mut random = Random(1107);
    let (mut padded, mut inside, mut singular, mut large) = (0, 0, 0, 0);
    for _ in 0..200_000 {
        let rect = |random: &mut Random| -> Rect {
            let far = [90, 4000, 2_147_000_000][random.below(3)];
            let place = |random: &mut Random| random.below(2 * far) as i64 - far as i64;
            let side = |random: &mut Random| 1 + random.below(6000) as u32;
            (place(random), place(random), side(random), side(random))
        };
        let extent = rect(&mut random);
        let mut window = rect(&mut random);
        if random.below(3) == 0 {
            window = (
                extent.0,
                extent.1,
                extent.2.min(window.2),
                extent.3.min(window.3),
            );
        }
        let mut matrix = match random.below(3) {
            0 => [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            1 => {
                let (s, c) = within(&mut random, 3.2).sin_cos();
                [
                    c,
                    s,
                    -s,
                    c,
                    within(&mut random, 900.0),
                    within(&mut random, 900.0),
                ]
            }
            _ => std::array::from_fn(|_| within(&mut random, 2.0)),
        };
        match random.below(12) {
            // Either side of what counts as the identity.
            0 => matrix[random.below(6)] += [1e-9, 9.99e-10, -1.01e-9][random.below(3)],
            1 => matrix[random.below(6)] = ODD[random.below(ODD.len())],
            2 => (matrix[2], matrix[3]) = (matrix[0], matrix[1]),
            _ => {}
        }
        let want = crop_background_oracle::pad_rect(extent, matrix, window);
        let got = live::pad_rect(extent, matrix, window);
        assert_eq!(got, want, "{extent:?} {matrix:?} {window:?}");
        match want {
            Ok(Some(_)) => padded += 1,
            Ok(None) => inside += 1,
            Err(why) if why.contains("singular") => singular += 1,
            Err(_) => large += 1,
        }
    }
    let seen = format!("{padded} {inside} {singular} {large}");
    let every = [padded, inside, singular, large];
    assert!(every.iter().all(|&n| n > 5_000), "{seen}");
}

/// One type's pad against the oracle's.
macro_rules! same_pad {
    ($random:ident, $live:ident, $sample:ty, $bits:expr, $key:expr, $extent:ident, $to:ident) => {{
        let count = $extent.2 as usize * $extent.3 as usize - usize::from($random.below(20) == 0);
        let sample = |random: &mut Random| -> $sample { std::array::from_fn(|_| $bits(random)) };
        let src: Vec<$sample> = (0..count).map(|_| sample(&mut $random)).collect();
        let fill = sample(&mut $random);
        let want = crop_background_oracle::padded(&src, $extent, $to, fill);
        let got = live::$live(&src, $extent, $to, fill);
        // A float's own bits move, whatever NaN they are.
        let keys = |v: Result<Vec<$sample>, String>| {
            v.map(|v| v.into_iter().map(|p| p.map($key)).collect::<Vec<_>>())
        };
        let whole = want.is_ok();
        assert_eq!(keys(got), keys(want), "{:?} {:?}", $extent, $to);
        whole
    }};
}

#[test]
fn a_background_is_padded_the_same() {
    let mut random = Random(1108);
    let (mut padded, mut refused) = (0, 0);
    for case in 0..4_000 {
        let side = |random: &mut Random| random.below(14) as u32 + 1;
        let extent: Rect = (
            random.below(40) as i64 - 20,
            random.below(40) as i64 - 20,
            side(&mut random),
            side(&mut random),
        );
        let grow = [0, 1, 2, 3].map(|_| random.below(5) as i64 - i64::from(random.below(12) == 0));
        let to: Rect = (
            extent.0 - grow[0],
            extent.1 - grow[1],
            (i64::from(extent.2) + grow[0] + grow[2]).max(0) as u32,
            (i64::from(extent.3) + grow[1] + grow[3]).max(0) as u32,
        );
        let byte = |r: &mut Random| r.next() as u8;
        let code = |r: &mut Random| r.next() as u16;
        let float = |r: &mut Random| r.component();
        let whole = match case % 4 {
            0 => same_pad!(random, padded8, [u8; 4], byte, u32::from, extent, to),
            1 => same_pad!(random, padded16, [u16; 4], code, u32::from, extent, to),
            2 => same_pad!(random, padded32, [f32; 4], float, f32::to_bits, extent, to),
            _ => same_pad!(random, padded_cmyk, [u16; 5], code, u32::from, extent, to),
        };
        padded += u32::from(whole);
        refused += u32::from(!whole);
    }
    assert!(padded > 2_000 && refused > 300, "{padded} {refused}");
}

// -------------------------------------------------------------- the trim --

/// An image mostly of one pixel, `clear` or another, with some others in it; often in a corner.
fn bordered<P: Copy>(
    random: &mut Random,
    size: (u32, u32),
    mut pixel: impl FnMut(&mut Random, bool) -> P,
) -> Vec<P> {
    let count = size.0 as usize * size.1 as usize;
    let edge = pixel(random, true);
    let mut out = vec![edge; count];
    if count > 0 && random.below(8) > 0 {
        for _ in 0..1 + random.below(5) {
            out[random.below(count)] = pixel(random, false);
        }
        for _ in 0..random.below(4) {
            out[random.below(count)] = pixel(random, true);
        }
    }
    out
}

#[test]
fn an_image_trims_to_the_same_rectangle() {
    let mut random = Random(1109);
    let (mut kept, mut nothing) = (0, 0);
    for case in 0..60_000 {
        let side = |random: &mut Random| random.below(18) as u32 + u32::from(random.below(9) > 0);
        let size = (side(&mut random), side(&mut random));
        let (w, h) = size;
        let basis = match random.below(20) {
            0 => 3 + random.next() as u32 % 9,
            _ => random.below(3) as u32,
        };
        let edges = random.below(32) as u32;
        let code = |random: &mut Random, clear: bool| -> u16 {
            if clear {
                0
            } else {
                random.below(3) as u16
            }
        };
        let (got, want) = match case % 4 {
            0 => {
                let p = bordered(&mut random, size, |r, c| {
                    [7, code(r, false) as u8, 9, code(r, c) as u8]
                });
                (
                    live::trim_rect(w, h, live::Samples::Rgba8(&p), basis, edges),
                    trim_bounds_oracle::trim_rect(w, h, |i| p[i][3] == 0, |i| p[i], basis, edges),
                )
            }
            1 => {
                let p = bordered(&mut random, size, |r, c| [7, code(r, false), 9, code(r, c)]);
                (
                    live::trim_rect(w, h, live::Samples::Rgba16(&p), basis, edges),
                    trim_bounds_oracle::trim_rect(w, h, |i| p[i][3] == 0, |i| p[i], basis, edges),
                )
            }
            2 => {
                let p = bordered(&mut random, size, |r, c| {
                    let zero = [0.0, -0.0][r.below(2)];
                    let any = r.component();
                    [
                        1.0,
                        [zero, f32::NAN][r.below(2)],
                        0.5,
                        if c { zero } else { any },
                    ]
                });
                let at = |i: usize| p[i].map(f32::to_bits);
                (
                    live::trim_rect(w, h, live::Samples::Rgba32(&p), basis, edges),
                    trim_bounds_oracle::trim_rect(w, h, |i| p[i][3] == 0.0, at, basis, edges),
                )
            }
            _ => {
                let p = bordered(&mut random, size, |r, c| {
                    [7, code(r, false), 9, code(r, false), code(r, c)]
                });
                let row = |y: u32, out: &mut [[u16; 5]]| {
                    let from = y as usize * w as usize;
                    out.copy_from_slice(&p[from..from + w as usize]);
                };
                (
                    live::trim_rect(w, h, live::Samples::Cmyk(&row), basis, edges),
                    trim_bounds_oracle::trim_rect(w, h, |i| p[i][4] == 0, |i| p[i], basis, edges),
                )
            }
        };
        assert_eq!(got, want, "{case}: {size:?} {basis} {edges}");
        kept += u32::from(want.is_some());
        nothing += u32::from(want.is_none());
    }
    assert!(kept > 25_000 && nothing > 8_000, "{kept} {nothing}");
    // A panic in the closure that reads the rows is the caller's own.
    let stop = |_: u32, _: &mut [[u16; 5]]| panic!("no such row");
    let ended =
        std::panic::catch_unwind(|| live::trim_rect(3, 3, live::Samples::Cmyk(&stop), 0, 15));
    assert!(ended.is_err());
}
