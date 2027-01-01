//! Puppet Warp's kernels in `blood/puppet_cholesky.blood`, `blood/puppet_arap.blood` and
//! `blood/puppet_render.blood` against the Rust they replaced (`common/<module>_oracle.rs`), bit for bit: the
//! factor, the solution and its steps in binary64, a map's buckets, where a point lands, and a render's
//! binary64 sums, with refusals, checkpoints, reports and cancels.

use std::cell::RefCell;
use std::collections::BTreeSet;

use doctored_core::blood::probe::align::{self, PuppetMesh};
use doctored_core::blood::probe_warp as live;
use doctored_core::pixels::RgbaImage;

use crate::align_projection_oracle;
use crate::job_oracle::JobContext;
use crate::kernel_parity::same_run;
use crate::puppet_arap_oracle as arap;
use crate::puppet_cholesky_oracle as cholesky;
use crate::puppet_mesh_oracle as mesh_oracle;
use crate::puppet_render_oracle as render;
use crate::random_bits::{bit64, bits64, Random};

type Rect = (i64, i64, u32, u32);

/// In [0, 1), 53 bits.
pub fn unit(random: &mut Random) -> f64 {
    (random.next() >> 11) as f64 / (1u64 << 53) as f64
}

/// In [−`reach`, `reach`).
pub fn within(random: &mut Random, reach: f64) -> f64 {
    (unit(random) * 2.0 - 1.0) * reach
}

fn points(p: &[[f64; 2]]) -> Vec<[u64; 2]> {
    p.iter().map(|&p| bits64(p)).collect()
}

// ------------------------------------------------------------ the solver --

/// The Laplacian of a random graph with weight added to its diagonal: a grid, a scatter, a dense one
/// or parts that do not touch. One in twelve is made indefinite, singular or not finite.
fn system(random: &mut Random) -> (usize, Vec<(usize, usize, f64)>) {
    let most = [160, 40, 40, 40][random.below(4)];
    let n = 1 + random.below(most);
    let mut lower = Vec::new();
    let across = 1 + random.below(12);
    let kind = random.below(4);
    let mut join = |random: &mut Random, a: usize, b: usize| {
        let w = 0.05 + unit(random);
        lower.push((a.max(b), a.min(b), -w));
        lower.push((a, a, w));
        lower.push((b, b, w));
    };
    for v in 1..n {
        match kind {
            0 => {
                if v % across != 0 {
                    join(random, v, v - 1);
                }
                if v >= across {
                    join(random, v, v - across);
                }
            }
            1 => join(random, v, random.0 as usize % v),
            2 => (0..v).for_each(|u| join(random, v, u)),
            _ if v % 7 != 0 => join(random, v, v - 1),
            _ => {}
        }
    }
    for v in 0..n {
        lower.push((v, v, 1e-3 + unit(random)));
    }
    match random.below(36) {
        0 => lower.push((0, 0, -1e3)),
        1 => lower.push((n - 1, n - 1, f64::NAN)),
        2 => lower.push((n, 0, 1.0)),
        _ => {}
    }
    (n, lower)
}

type FactorBits = (Vec<[u64; 3]>, Vec<u64>, Vec<u64>);

#[test]
fn a_system_factors_and_solves_the_same() {
    let mut random = Random(1001);
    let (mut solved, mut refused) = (0, 0);
    for case in 0..1_500 {
        let (n, lower) = system(&mut random);
        let b: Vec<f64> = (0..n).map(|_| within(&mut random, 900.0)).collect();
        let wide = |v: Vec<f64>| -> Vec<u64> { v.into_iter().map(bit64).collect() };
        let answer = same_run(
            &mut random,
            &format!("{case}: {n}"),
            |control| -> Result<FactorBits, String> {
                let f = live::factor(n, &lower, control)?;
                let mut x = b.clone();
                f.solve_in_place(&mut x);
                Ok((f.rows(), wide(f.values), wide(x)))
            },
            |job| {
                let f = cholesky::factor(n, &lower, job)?;
                let mut x = b.clone();
                f.solve_in_place(&mut x);
                let row = |i: usize| [f.perm[i], f.first[i], f.start[i]].map(|v| v as u64);
                Ok(((0..n).map(row).collect(), wide(f.values), wide(x)))
            },
        );
        solved += u32::from(answer.is_some());
        refused += u32::from(answer.is_none());
    }
    assert!(solved > 1_200 && refused > 60, "{solved} {refused}");
}

// -------------------------------------------------------------- the pose --

/// The same mesh on both sides: a whole grid, or the opaque pixels of a scatter of blots, which may
/// lie apart.
pub fn meshes(random: &mut Random) -> (PuppetMesh, mesh_oracle::PuppetMesh) {
    let corner = |random: &mut Random| random.below(2000) as i64 - 1000;
    let (x, y) = (corner(random), corner(random));
    if random.below(2) == 0 {
        let rect = (
            x,
            y,
            1 + random.below(220) as u32,
            1 + random.below(220) as u32,
        );
        let got = align::grid(rect, align::Density::Fewer).expect("not empty");
        let want = mesh_oracle::grid(rect, mesh_oracle::Density::Fewer).expect("not empty");
        return (got, want);
    }
    let (w, h) = (20 + random.below(90) as u32, 20 + random.below(90) as u32);
    let blots: Vec<[f64; 3]> = (0..1 + random.below(4))
        .map(|_| {
            let (x, y) = (unit(random) * f64::from(w), unit(random) * f64::from(h));
            [x, y, 4.0 + unit(random) * 25.0]
        })
        .collect();
    let opaque = |x: u32, y: u32| {
        let near = |b: &[f64; 3]| (f64::from(x) - b[0]).hypot(f64::from(y) - b[1]) < b[2];
        blots.iter().any(near)
    };
    let expansion = random.below(4) as i32;
    let options = align::MeshOptions {
        density: align::Density::Fewer,
        expansion,
    };
    let options_want = mesh_oracle::MeshOptions {
        density: mesh_oracle::Density::Fewer,
        expansion,
    };
    let rect = (x, y, w, h);
    let control = doctored_core::job_control::DrJobControl::default();
    let job = crate::job_oracle::Job::default();
    let got = align::build_mesh(rect, opaque, &options, &control).expect("a blot is opaque");
    let want = mesh_oracle::build(rect, opaque, &options_want, JobContext::new(&job));
    (got, want.expect("a blot is opaque"))
}

/// Pins on and near the mesh's vertices, some turned; now and then one off the mesh, two on one
/// vertex, a drag past every canvas, or one to infinity, which no solve reaches.
fn pins(random: &mut Random, rest: &[[f64; 2]]) -> (Vec<live::Pin>, Vec<arap::Pin>) {
    let far = random.below(40) == 0;
    let one = |random: &mut Random| {
        let vertex = rest[random.below(rest.len())];
        let from = match random.below(4) {
            0 => vertex,
            _ => vertex.map(|v| v + within(random, 1.2)),
        };
        let from = if random.below(60) == 0 {
            from.map(|v| v + 5000.0)
        } else {
            from
        };
        let reach = if far {
            1e6
        } else {
            [0.0, 3.0, 40.0][random.below(3)]
        };
        let mut to = from.map(|v| v + within(random, reach));
        if random.below(90) == 0 {
            to[random.below(2)] = f64::INFINITY;
        }
        let rotate = match random.below(5) {
            0 => Some(within(random, 400.0)),
            1 => Some([0.0, -0.0, 90.0, 180.0, -270.0][random.below(5)]),
            _ => None,
        };
        (from, to, random.below(7) as i32 - 3, rotate)
    };
    let all: Vec<_> = (0..1 + random.below(6)).map(|_| one(random)).collect();
    let live = all.iter().map(|&(f, t, d, r)| live::Pin::new(f, t, d, r));
    let want = all.iter().map(|&(from, to, depth, rotate)| arap::Pin {
        from,
        to,
        depth,
        rotate,
    });
    (live.collect(), want.collect())
}

const MODES: [(live::Mode, arap::Mode); 3] = [
    (live::Mode::Rigid, arap::Mode::Rigid),
    (live::Mode::Normal, arap::Mode::Normal),
    (live::Mode::Distort, arap::Mode::Distort),
];

type Snapped = Vec<(usize, [u64; 2], i32)>;

fn posed(p: &live::PuppetPose, steps: u64) -> (Vec<[u64; 2]>, Snapped, u64) {
    let pins = live::snapped(p).into_iter();
    let pins = pins.map(|(v, from, depth)| (v, bits64(from), depth));
    (points(live::positions(p)), pins.collect(), steps)
}

fn posed_want(p: &arap::PuppetPose) -> (Vec<[u64; 2]>, Snapped, u64) {
    let pins = p.pins.iter().map(|p| (p.vertex, bits64(p.from), p.depth));
    (points(&p.positions), pins.collect(), p.steps)
}

#[test]
fn a_pose_solves_the_same() {
    let mut random = Random(1002);
    let (mut solved, mut longest) = (0, 0);
    let refusals = RefCell::new(BTreeSet::new());
    for case in 0..520 {
        let (mesh, mesh_want) = meshes(&mut random);
        let (pins, pins_want) = pins(&mut random, mesh.vertices());
        let (mode, mode_want) = MODES[random.below(3)];
        let answer = same_run(
            &mut random,
            &format!("{case}: {pins_want:?} {mode_want:?}"),
            |control| live::solve(&mesh, &pins, mode, control).map(|(p, steps)| posed(&p, steps)),
            |job| {
                let pose = arap::solve(&mesh_want, &pins_want, mode_want, job);
                if let Err(why) = &pose {
                    refusals
                        .borrow_mut()
                        .insert(why.split(' ').next_back().map(String::from));
                }
                pose.map(|p| posed_want(&p))
            },
        );
        if let Some((_, _, steps)) = answer {
            solved += 1;
            longest = longest.max(steps);
        }
    }
    let seen = format!("{solved} {longest} {refusals:?}");
    // A pin off the mesh, two on one vertex, a solve that leaves the finite numbers and a cancel.
    assert!(
        solved > 280 && longest == 51 && refusals.borrow().len() == 4,
        "{seen}"
    );
}

#[test]
fn a_mesh_of_nothing_but_pins_is_still() {
    let mut random = Random(1003);
    let rect = (3, -4, 4, 4);
    let mesh = align::grid(rect, align::Density::Fewer).expect("not empty");
    let mesh_want = mesh_oracle::grid(rect, mesh_oracle::Density::Fewer).expect("not empty");
    let all: Vec<_> = mesh
        .vertices()
        .iter()
        .map(|&v| (v, [v[0] + 2.5, v[1]]))
        .collect();
    let pins: Vec<_> = all
        .iter()
        .map(|&(f, t)| live::Pin::new(f, t, 1, None))
        .collect();
    let pins_want: Vec<_> = all
        .iter()
        .map(|&(from, to)| arap::Pin {
            from,
            to,
            depth: 1,
            rotate: None,
        })
        .collect();
    let answer = same_run(
        &mut random,
        "every vertex pinned",
        |control| {
            let (pose, steps) = live::solve(&mesh, &pins, live::Mode::Rigid, control)?;
            Ok(posed(&pose, steps))
        },
        |job| {
            let pose = arap::solve(&mesh_want, &pins_want, arap::Mode::Rigid, job)?;
            Ok(posed_want(&pose))
        },
    );
    assert_eq!(answer.map(|a| a.2), Some(0));
}

// --------------------------------------------------------------- the map --

type Place = Option<(u32, [u64; 2])>;

pub fn landed(p: Option<(u32, [f64; 2])>) -> Place {
    p.map(|(tag, at)| (tag, bits64(at)))
}

/// Both maps have the same buckets, and take points on, near and off their triangles to the same
/// places; answers how many landed.
pub fn same_map(
    random: &mut Random,
    got: &live::Map,
    want: &render::PoseMap,
    count: usize,
    case: &str,
) -> usize {
    let (dest, origin, cell, sides, offsets, entries) = got.grid();
    assert_eq!(dest, want.dest, "{case}");
    assert_eq!(bits64(origin), bits64(want.origin), "{case}");
    assert_eq!(bit64(cell), bit64(want.cell), "{case}");
    assert_eq!(sides, (want.columns, want.rows), "{case}");
    assert_eq!(offsets, want.offsets, "{case}");
    assert_eq!(entries, want.entries, "{case}");
    let mut inside = 0;
    for _ in 0..count {
        let t = &want.triangles[random.below(want.triangles.len())];
        let [a, b, c] = t.corners;
        let (u, v) = match random.below(6) {
            // On a corner or an edge, where the slack and the draw order decide.
            0 => [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)][random.below(3)],
            1 => (unit(random), 0.0),
            2 => (0.5, 0.5),
            _ => (unit(random) * 1.4 - 0.2, unit(random) * 1.4 - 0.2),
        };
        let mut p = [0, 1].map(|k| a[k] + u * (b[k] - a[k]) + v * (c[k] - a[k]));
        match random.below(60) {
            0 => p[random.below(2)] = [f64::NAN, f64::INFINITY, -1e300, -0.0][random.below(4)],
            1 => p = [f64::from(dest.0 as i32), f64::from(dest.1 as i32)],
            _ => {}
        }
        let expected = landed(want.locate(p));
        assert_eq!(landed(got.locate(p)), expected, "{case}: {p:?}");
        inside += usize::from(expected.is_some());
    }
    inside
}

/// A solved pose on both sides.
fn pose(random: &mut Random) -> (live::PuppetPose, arap::PuppetPose, String) {
    loop {
        let (mesh, mesh_want) = meshes(random);
        let (pins, pins_want) = pins(random, mesh.vertices());
        let (mode, mode_want) = MODES[random.below(3)];
        let job = crate::job_oracle::Job::default();
        let control = doctored_core::job_control::DrJobControl::default();
        let want = arap::solve(&mesh_want, &pins_want, mode_want, JobContext::new(&job));
        let Ok(want) = want else { continue };
        let (got, _) = live::solve(&mesh, &pins, mode, &control).expect("the oracle solved it");
        return (got, want, format!("{pins_want:?} {mode_want:?}"));
    }
}

#[test]
fn a_poses_map_locates_the_same() {
    let mut random = Random(1004);
    let mut inside = 0;
    for case in 0..160 {
        let (got, want, text) = pose(&mut random);
        let got = live::Map::of(&got).expect("it fits");
        let want = render::PoseMap::new(&want).expect("it fits");
        inside += same_map(&mut random, &got, &want, 700, &format!("{case}: {text}"));
    }
    assert!(inside > 60_000, "{inside}");
}

#[test]
fn any_triangles_map_the_same() {
    let mut random = Random(1005);
    let mut inside = 0;
    for case in 0..2_500 {
        // Small and many, vast ones that make the buckets coarser, flat ones and odd numbers.
        let reach = [30.0, 300.0, 40_000.0, 3e6][random.below(4)];
        let odd = random.below(10) == 0;
        let corner = |random: &mut Random| -> [f64; 2] {
            std::array::from_fn(|_| match random.below(if odd { 12 } else { 40 }) {
                0 if odd => [f64::NAN, 1e12, -1e12, f64::MIN_POSITIVE][random.below(4)],
                1 | 2 => within(random, reach).round(),
                _ => within(random, reach),
            })
        };
        let mut pairs = Vec::new();
        for tag in 0..1 + random.below(30) as u32 {
            let mut corners: [[f64; 2]; 3] = std::array::from_fn(|_| corner(&mut random));
            if random.below(9) == 0 {
                corners[2] = corners[random.below(2)];
            }
            if random.below(2) == 0 {
                let rest = std::array::from_fn(|_| corner(&mut random));
                pairs.push((
                    (corners, live::From::Rest(rest), tag),
                    render::MapTriangle {
                        corners,
                        source: render::TriangleSource::Rest(rest),
                        tag,
                    },
                ));
            } else {
                let h: [f64; 9] = std::array::from_fn(|k| {
                    let scale = [1.0, 1.0, 90.0, 1.0, 1.0, 90.0, 1e-3, 1e-3, 1.0][k];
                    within(&mut random, scale) + f64::from(k % 4 == 0)
                });
                pairs.push((
                    (corners, live::From::Projective(h), tag),
                    render::MapTriangle {
                        corners,
                        source: render::TriangleSource::Projective(h),
                        tag,
                    },
                ));
            }
        }
        let cell = [0.2, 4.0, 7.5, 64.0][random.below(4)];
        let (records, wanted): (Vec<_>, Vec<_>) = pairs.into_iter().unzip();
        let got = live::Map::from_triangles(&records, cell).expect("it fits");
        let want = render::PoseMap::from_triangles(wanted, cell).expect("it fits");
        inside += same_map(
            &mut random,
            &got,
            &want,
            60,
            &format!("{case}: {records:?}"),
        );
    }
    assert!(inside > 60_000, "{inside}");
}

// ------------------------------------------------------------ the render --

fn samples(random: &mut Random, rect: Rect) -> Vec<[f32; 4]> {
    let count = rect.2 as usize * rect.3 as usize;
    (0..count)
        .map(|_| std::array::from_fn(|_| random.unit() * 2.0 - 0.5))
        .collect()
}

/// `render` over the oracle's map as the probe's.
fn summed<M: render::InverseMap>(
    map: &M,
    rects: (Rect, Rect),
    samples: &[[f32; 4]],
    job: JobContext<'_>,
) -> Result<Vec<[u64; 4]>, String> {
    let mut out = vec![[7.0; 4]; rects.1 .2 as usize * rects.1 .3 as usize];
    render::render(
        map,
        rects.0,
        rects.1,
        |i| samples[i],
        |acc: &mut [f64; 4], p: [f32; 4], w| (0..4).for_each(|c| acc[c] += w * f64::from(p[c])),
        |acc| acc,
        |i, acc| out[i] = acc,
        job,
    )?;
    Ok(out.into_iter().map(bits64).collect())
}

fn sums(out: Result<Vec<[f64; 4]>, String>) -> Result<Vec<[u64; 4]>, String> {
    out.map(|out| out.into_iter().map(bits64).collect())
}

/// A destination over part of `whole`, or past its edge, small enough to draw whole.
fn window(random: &mut Random, whole: Rect) -> Rect {
    let mut place = |start: i64, len: u32| {
        let from = start - 5 + random.below(len.min(400) as usize + 5) as i64;
        (from, 1 + random.below(90) as u32)
    };
    let (x, w) = place(whole.0, whole.2);
    let (y, h) = place(whole.1, whole.3);
    (x, y, w, h)
}

#[test]
fn a_pose_renders_the_same() {
    let mut random = Random(1006);
    let mut drawn = 0;
    for case in 0..150 {
        let (got, want, text) = pose(&mut random);
        let got = live::Map::of(&got).expect("it fits");
        let want = render::PoseMap::new(&want).expect("it fits");
        let whole = want.dest;
        let mut source = window(&mut random, whole);
        source.2 += 60;
        source.3 += 60;
        let dest = if case == 0 {
            // Past the interval the walk polls at.
            (whole.0, whole.1, 9_000, 2)
        } else {
            window(&mut random, whole)
        };
        let samples = samples(&mut random, source);
        let answer = same_run(
            &mut random,
            &format!("{case}: {source:?} {dest:?} {text}"),
            |control| sums(got.render((source, dest), &samples, control)),
            |job| summed(&want, (source, dest), &samples, job),
        );
        let out = answer.expect("nothing refuses");
        drawn += out.iter().filter(|p| p[0] != 0).count();
    }
    assert!(drawn > 20_000, "{drawn}");
}

#[test]
fn a_projection_renders_the_same() {
    use align_projection_oracle::{LayerProjection, ProjectionKind};
    let mut random = Random(1007);
    let mut drawn = 0;
    for case in 0..90 {
        let source = (
            random.below(400) as i64 - 200,
            random.below(400) as i64 - 200,
            20 + random.below(90) as u32,
            20 + random.below(90) as u32,
        );
        let distortion = [0.0, within(&mut random, 0.1)][random.below(2)];
        let (got, want) = if case % 3 == 0 {
            let map = [
                1.0 + within(&mut random, 0.2),
                within(&mut random, 0.2),
                within(&mut random, 50.0),
                within(&mut random, 0.2),
                1.0 + within(&mut random, 0.2),
                within(&mut random, 50.0),
                within(&mut random, 1e-4),
                within(&mut random, 1e-4),
                1.0,
            ];
            (
                live::LayerProjection::plane(map, source, distortion),
                LayerProjection::plane(map, source, distortion),
            )
        } else {
            let (s, c) = within(&mut random, 0.6).sin_cos();
            let turned = [c, 0.0, s, 0.0, 1.0, 0.0, -s, 0.0, c];
            let focal = 60.0 + unit(&mut random) * 200.0;
            let centre = [
                source.0 as f64 + f64::from(source.2) / 2.0,
                source.1 as f64 + f64::from(source.3) / 2.0,
            ];
            let origin = [within(&mut random, 90.0), within(&mut random, 90.0)];
            let (kind, kind_want) = if case % 3 == 1 {
                (
                    align::ProjectionKind::Cylindrical,
                    ProjectionKind::Cylindrical,
                )
            } else {
                (align::ProjectionKind::Spherical, ProjectionKind::Spherical)
            };
            (
                live::LayerProjection::new(kind, focal, turned, centre, origin, source, distortion),
                LayerProjection::new(kind_want, focal, turned, centre, origin, source, distortion),
            )
        };
        let (Ok(got), Ok(want)) = (got, want) else {
            panic!("{case}: a projection was refused");
        };
        let Ok(mut dest) = want.dest_rect() else {
            continue;
        };
        dest.2 = dest.2.min(200) + 3;
        dest.3 = dest.3.min(200) + 3;
        let samples = samples(&mut random, source);
        let answer = same_run(
            &mut random,
            &format!("{case}: {want:?} {dest:?}"),
            |control| {
                sums(live::render_projected(
                    &got,
                    (source, dest),
                    &samples,
                    control,
                ))
            },
            |job| summed(&want, (source, dest), &samples, job),
        );
        let out = answer.expect("nothing refuses");
        drawn += out.iter().filter(|p| p[0] != 0).count();
    }
    assert!(drawn > 100_000, "{drawn}");
}

#[test]
fn a_preview_is_the_same() {
    let mut random = Random(1008);
    let (mut drawn, mut refused) = (0, 0);
    for case in 0..160 {
        let (got, want, text) = pose(&mut random);
        let got = live::Map::of(&got).expect("it fits");
        let want = render::PoseMap::new(&want).expect("it fits");
        let whole = want.dest;
        // A far drag's preview is thousands of pixels each way.
        if whole.2.max(whole.3) > 3_000 && case > 4 {
            continue;
        }
        let source = (
            whole.0 + random.below(9) as i64 - 4,
            whole.1 + random.below(9) as i64 - 4,
            whole.2.min(2_000) + random.below(9) as u32,
            whole.3.min(2_000) + random.below(9) as u32,
        );
        let side = |random: &mut Random| match random.below(30) {
            0 => 0,
            _ => 1 + random.below(140) as u32,
        };
        let (w, h) = (side(&mut random), side(&mut random));
        let count = w as usize * h as usize;
        let bytes = (0..count * 4).map(|_| random.next() as u8).collect();
        let proxy = RgbaImage::from_raw(w, h, bytes).expect("four a pixel");
        let coverage: Option<Vec<u8>> = match random.below(8) {
            0..4 => None,
            4 => Some(vec![255; count + 1]),
            _ => Some((0..count).map(|_| random.next() as u8).collect()),
        };
        let answer = got.preview(&proxy, source, coverage.as_deref());
        let expected = render::render_preview(&want, &proxy, source, coverage.as_deref());
        let bits = |(image, rect): (RgbaImage, [f64; 4])| {
            (image.dimensions(), image.into_raw(), bits64(rect))
        };
        let (answer, expected) = (answer.map(bits), expected.map(bits));
        assert!(answer == expected, "{case}: {w}x{h} {source:?} {text}");
        match expected {
            Ok((_, raw, _)) => drawn += raw.iter().filter(|&&v| v != 0).count(),
            Err(_) => refused += 1,
        }
    }
    assert!(drawn > 200_000 && refused > 5, "{drawn} {refused}");
}
