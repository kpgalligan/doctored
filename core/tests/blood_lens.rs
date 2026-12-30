//! `blood/lens_model.blood`, `blood/puppet_mesh.blood` and `blood/align_projection.blood` against the Rust
//! they replaced (`common/<module>_oracle.rs`), bit for bit: values, refusals, checkpoints and cancels.
//! `blood_align.rs` has the fits that read them.

use doctored_core::blood::probe::align as live;

use crate::job_oracle::{controlled, same_job, Job, JobContext};
use crate::random_bits::{bit64, bits64, Random};
use crate::{align_projection_oracle, lens_model_oracle, puppet_mesh_oracle};

/// In [0, 1), 53 bits.
pub fn unit(random: &mut Random) -> f64 {
    (random.next() >> 11) as f64 / (1u64 << 53) as f64
}

/// In [−`reach`, `reach`).
pub fn within(random: &mut Random, reach: f64) -> f64 {
    (unit(random) * 2.0 - 1.0) * reach
}

/// A canvas number: a pixel centre, a whole pixel, any place near, one far off, an edge or raw bits.
fn place(random: &mut Random) -> f64 {
    const EDGES: [f64; 12] = [
        0.0,
        -0.0,
        0.5,
        -0.5,
        1e-300,
        f64::MIN_POSITIVE / 8.0,
        1e300,
        f64::MAX,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NAN,
        f64::from_bits(0x7FF0_0000_0000_0001),
    ];
    match random.below(12) {
        0 | 1 => random.below(4000) as f64 - 1000.5,
        2 => random.below(4000) as f64 - 1000.0,
        3 => within(random, 1e9),
        4 => EDGES[random.below(EDGES.len())],
        5 if random.below(3) == 0 => f64::from_bits(random.next()),
        _ => within(random, 3000.0),
    }
}

/// A radial coefficient: absent, a lens's, a large one or anything.
fn coefficient(random: &mut Random) -> f64 {
    match random.below(8) {
        0 | 1 => 0.0,
        2 => within(random, 3.0),
        3 => place(random),
        _ => within(random, 0.3),
    }
}

fn triple(random: &mut Random) -> [f64; 3] {
    std::array::from_fn(|_| coefficient(random))
}

pub fn point(p: Option<[f64; 2]>) -> Option<[u64; 2]> {
    p.map(bits64)
}

#[test]
fn the_radial_map_and_its_folds_match() {
    let mut random = Random(300);
    let (mut inverted, mut refused) = (0, 0);
    for case in 0..600_000 {
        let center = [place(&mut random), place(&mut random)];
        let p = match random.below(20) {
            0 => center,
            _ => [place(&mut random), place(&mut random)],
        };
        let radius = match random.below(20) {
            0 => place(&mut random),
            _ => 1.0 + unit(&mut random) * 4000.0,
        };
        let k = triple(&mut random);
        let scale = if case % 2 == 0 {
            1.0
        } else {
            0.9 + 0.2 * unit(&mut random)
        };
        let text = format!("{center:?} {radius} {p:?} {k:?} {scale}");
        assert_eq!(
            bits64(live::radial_map(center, radius, p, k, scale)),
            bits64(lens_model_oracle::radial_map(center, radius, p, k, scale)),
            "{text}"
        );
        let got = live::radial_unmap(center, radius, p, k);
        let want = lens_model_oracle::radial_unmap(center, radius, p, k);
        assert_eq!(point(got), point(want), "{text}");
        if want.is_some() {
            inverted += 1;
        } else {
            refused += 1;
        }
        let r2 = match random.below(3) {
            0 => place(&mut random),
            _ => 4.0 * unit(&mut random),
        };
        assert_eq!(
            live::radial_folds(k, r2),
            lens_model_oracle::radial_folds(k, r2),
            "{k:?} {r2}"
        );
        assert_eq!(
            live::radial_monotone(r2, k),
            lens_model_oracle::radial_monotone(r2, k),
            "{k:?} {r2}"
        );
    }
    assert!(inverted > 100_000 && refused > 50_000);
}

#[test]
fn the_vignette_matches() {
    let mut random = Random(301);
    for _ in 0..600_000 {
        let center = [place(&mut random), place(&mut random)];
        let side = |random: &mut Random| match random.below(20) {
            0 => 0,
            1 => u32::MAX,
            _ => 1 + random.below(9000) as u32,
        };
        let (w, h) = (side(&mut random), side(&mut random));
        assert_eq!(
            bit64(live::vignette_radius(center, w, h)),
            bit64(lens_model_oracle::vignette_radius(center, w, h)),
            "{center:?} {w} {h}"
        );
        let stops = within(&mut random, 5.0);
        let fraction = match random.below(8) {
            0 => place(&mut random),
            _ => unit(&mut random),
        };
        let falloff = match random.below(8) {
            0 => place(&mut random),
            1 => random.below(5) as f64,
            _ => 0.25 + unit(&mut random) * 4.0,
        };
        assert_eq!(
            bit64(live::vignette_stops(stops, fraction, falloff)),
            bit64(lens_model_oracle::vignette_stops(stops, fraction, falloff)),
            "{stops} {fraction} {falloff}"
        );
    }
}

/// One profile as both sides hold it.
fn profile(random: &mut Random) -> (live::LensProfile, lens_model_oracle::LensProfile) {
    use lens_model_oracle as oracle;
    let [a, b, c, d, e, f] = std::array::from_fn(|_| match random.below(6) {
        0 => 0.0,
        1 => within(random, 1.0),
        _ => within(random, 0.1),
    });
    let (distortion, distortion_want) = match random.below(4) {
        0 => (None, None),
        1 => (
            Some(live::Distortion::Poly3 { k1: a }),
            Some(oracle::Distortion::Poly3 { k1: a }),
        ),
        2 => (
            Some(live::Distortion::Poly5 { k1: a, k2: b }),
            Some(oracle::Distortion::Poly5 { k1: a, k2: b }),
        ),
        _ => (
            Some(live::Distortion::PtLens { a, b, c }),
            Some(oracle::Distortion::PtLens { a, b, c }),
        ),
    };
    let (red, blue) = ([1.0 + a, b, c], [1.0 + d, e, f]);
    let (tca, tca_want) = match random.below(3) {
        0 => (None, None),
        1 => (
            Some(live::Tca::Linear {
                kr: red[0],
                kb: blue[0],
            }),
            Some(oracle::Tca::Linear {
                kr: red[0],
                kb: blue[0],
            }),
        ),
        _ => (
            Some(live::Tca::Poly3 { red, blue }),
            Some(oracle::Tca::Poly3 { red, blue }),
        ),
    };
    let vignetting = (random.below(4) != 0).then_some([10.0 * d, 10.0 * e, 10.0 * f]);
    let crop_factor = 0.2 + 5.0 * unit(random);
    let calibration_crop_factor = 0.2 + 5.0 * unit(random);
    let aspect_ratio = 1.0 + 3.0 * unit(random);
    let center = [within(random, 0.5), within(random, 0.5)];
    (
        live::LensProfile {
            distortion,
            tca,
            vignetting,
            crop_factor,
            calibration_crop_factor,
            aspect_ratio,
            center,
        },
        oracle::LensProfile {
            distortion: distortion_want,
            tca: tca_want,
            vignetting,
            crop_factor,
            calibration_crop_factor,
            aspect_ratio,
            center,
        },
    )
}

#[test]
fn a_lens_profile_matches() {
    let mut random = Random(302);
    let mut folded = 0;
    for _ in 0..60_000 {
        let (got, want) = profile(&mut random);
        assert_eq!(got.neutral(), want.neutral());
        let dims = match random.below(40) {
            0 => (0, 40),
            _ => (1 + random.below(6000) as u32, 1 + random.below(6000) as u32),
        };
        for _ in 0..8 {
            let q = match random.below(6) {
                0 => [place(&mut random), place(&mut random)],
                _ => [
                    unit(&mut random) * f64::from(dims.0),
                    unit(&mut random) * f64::from(dims.1),
                ],
            };
            for channel in 0..4 {
                let source = want.source(dims, q, channel);
                assert_eq!(
                    point(got.source(dims, q, channel)),
                    point(source),
                    "{want:?} {dims:?} {q:?} {channel}"
                );
                folded += u32::from(source.is_none());
            }
            assert_eq!(
                bit64(got.vignette_stops(dims, q)),
                bit64(want.vignette_stops(dims, q)),
                "{want:?} {dims:?} {q:?}"
            );
        }
    }
    assert!(folded > 10_000);
}

// ------------------------------------------------------------- the mesh --

const DENSITIES: [(live::Density, puppet_mesh_oracle::Density); 3] = [
    (live::Density::Fewer, puppet_mesh_oracle::Density::Fewer),
    (live::Density::Normal, puppet_mesh_oracle::Density::Normal),
    (live::Density::More, puppet_mesh_oracle::Density::More),
];

fn same_mesh(
    got: &live::PuppetMesh,
    want: &puppet_mesh_oracle::PuppetMesh,
    random: &mut Random,
    case: &str,
) {
    let flat = |v: &[[f64; 2]]| v.iter().map(|p| bits64(*p)).collect::<Vec<_>>();
    assert_eq!(flat(got.vertices()), flat(want.vertices()), "{case}");
    assert_eq!(got.triangles(), want.triangles(), "{case}");
    assert_eq!(bit64(got.spacing()), bit64(want.spacing()), "{case}");
    // The rect is in the description alone.
    assert_eq!(got.describe(), want.describe(), "{case}");
    let vertices = want.vertices();
    let h = want.spacing();
    for _ in 0..200 {
        let v = vertices[random.below(vertices.len())];
        let step = |random: &mut Random| match random.below(5) {
            0 => 0.0,
            1 => 0.5 * h,
            2 => h,
            _ => within(random, 1.5 * h),
        };
        let p = match random.below(20) {
            0 => [place(random), place(random)],
            // A point on a diagonal, where two triangles hold it.
            1 => {
                let t = h * unit(random);
                [v[0] + t, v[1] + t]
            }
            _ => [v[0] + step(random), v[1] + step(random)],
        };
        assert_eq!(got.locate(p), want.locate(p), "{case} {p:?}");
        assert_eq!(got.snap(p), want.snap(p), "{case} {p:?}");
    }
}

/// An opaque set: blobs, scattered pixels, thin lines, everything or nothing.
fn opaque(random: &mut Random, w: u32, h: u32) -> Vec<bool> {
    let mut out = vec![false; (w * h) as usize];
    match random.below(8) {
        0 => out.fill(true),
        1 => {}
        2 => {
            for _ in 0..1 + random.below(12) {
                let at = random.below(out.len());
                out[at] = true;
            }
        }
        3 => {
            let share = 2 + random.below(40);
            out.iter_mut().for_each(|v| *v = random.below(share) == 0);
        }
        _ => {
            for _ in 0..1 + random.below(4) {
                let (cx, cy) = (unit(random) * f64::from(w), unit(random) * f64::from(h));
                let (rx, ry) = (
                    1.0 + unit(random) * f64::from(w) / 2.0,
                    1.0 + unit(random) * f64::from(h) / 2.0,
                );
                for y in 0..h {
                    for x in 0..w {
                        let (dx, dy) = ((f64::from(x) - cx) / rx, (f64::from(y) - cy) / ry);
                        if dx * dx + dy * dy < 1.0 {
                            out[(y * w + x) as usize] = true;
                        }
                    }
                }
            }
        }
    }
    out
}

#[test]
fn a_mesh_builds_the_same() {
    let mut random = Random(303);
    let (mut built, mut empty, mut cancelled) = (0, 0, 0);
    for case in 0..700 {
        // A few are large enough that the vertex budget grows the spacing.
        let most = if case % 50 == 0 { 700 } else { 90 };
        let (w, h) = (1 + random.below(most) as u32, 1 + random.below(most) as u32);
        let set = opaque(&mut random, w, h);
        let read = |x: u32, y: u32| set[(y * w + x) as usize];
        let rect = (
            random.below(4000) as i64 - 2000,
            random.below(4000) as i64 - 2000,
            w,
            h,
        );
        let (density, density_want) = DENSITIES[random.below(3)];
        let expansion = match random.below(3) {
            0 => 0,
            1 => 2,
            _ => random.below(24) as i32 - 12,
        };
        let options = live::MeshOptions { density, expansion };
        let options_want = puppet_mesh_oracle::MeshOptions {
            density: density_want,
            expansion,
        };
        let text = format!("{case}: {rect:?} {options_want:?}");
        let job = Job::default();
        let want = puppet_mesh_oracle::build(rect, read, &options_want, JobContext::new(&job));
        let (got, control) = controlled(0, |c| live::build_mesh(rect, read, &options, c));
        same_job(&control, &job, &text);
        match (got, want) {
            (Ok(got), Ok(want)) => {
                same_mesh(&got, &want, &mut random, &text);
                built += 1;
            }
            (got, want) => {
                assert_eq!(got.err(), want.err(), "{text}");
                empty += 1;
            }
        }
        let at = 1 + random.below(job.seen.get() as usize) as u64;
        let job = Job::refusing(at);
        let want = puppet_mesh_oracle::build(rect, read, &options_want, JobContext::new(&job));
        let (got, control) = controlled(at, |c| live::build_mesh(rect, read, &options, c));
        assert_eq!(got.err(), want.err(), "{text} cancelled at {at}");
        same_job(&control, &job, &text);
        cancelled += 1;
    }
    assert!(built > 400 && empty > 50 && cancelled == 700);
}

#[test]
fn a_full_grid_is_the_same() {
    let mut random = Random(304);
    // Areas a whole number of cells fill exactly, where the spacing's root is a whole number.
    for h in 1..400u32 {
        for (k, across) in [(0, 15), (1, 25), (2, 50), (2, 60)] {
            let (density, density_want) = DENSITIES[k];
            let down = [300, 1000, 3000][k] / across;
            let rect = (0, 0, across * h, down * h);
            let got = live::grid(rect, density).expect("not empty");
            let want = puppet_mesh_oracle::grid(rect, density_want).expect("not empty");
            assert_eq!(bit64(got.spacing()), bit64(want.spacing()), "{rect:?}");
        }
    }
    for case in 0..1500 {
        let side = |random: &mut Random| match random.below(6) {
            0 => random.below(6) as u32,
            1 => 1 + random.below(300_000) as u32,
            _ => 1 + random.below(3000) as u32,
        };
        let rect = (
            random.below(9000) as i64 - 4000,
            random.below(9000) as i64 - 4000,
            side(&mut random),
            side(&mut random),
        );
        let (density, density_want) = DENSITIES[random.below(3)];
        let got = live::grid(rect, density);
        let want = puppet_mesh_oracle::grid(rect, density_want);
        match (got, want) {
            (Ok(got), Ok(want)) => {
                same_mesh(&got, &want, &mut random, &format!("{case}: {rect:?}"))
            }
            (got, want) => assert_eq!(got.err(), want.err(), "{rect:?}"),
        }
    }
}

#[test]
fn bounds_round_outward_the_same() {
    let mut random = Random(305);
    assert_eq!(
        live::outward_bounds(&[]),
        puppet_mesh_oracle::outward_bounds(&[])
    );
    for _ in 0..200_000 {
        let points: Vec<[f64; 2]> = (0..1 + random.below(5))
            .map(|_| [place(&mut random), place(&mut random)])
            .collect();
        assert_eq!(
            live::outward_bounds(&points),
            puppet_mesh_oracle::outward_bounds(&points),
            "{points:?}"
        );
    }
}

// ------------------------------------------------------- the projections --

/// A rotation by the three angles.
fn rotation(a: f64, b: f64, c: f64) -> [f64; 9] {
    let (sa, ca) = a.sin_cos();
    let (sb, cb) = b.sin_cos();
    let (sc, cc) = c.sin_cos();
    [
        ca * cc + sa * sb * sc,
        -ca * sc + sa * sb * cc,
        sa * cb,
        cb * sc,
        cb * cc,
        -sb,
        -sa * cc + ca * sb * sc,
        sa * sc + ca * sb * cc,
        ca * cb,
    ]
}

type Projections = (
    Result<live::LayerProjection, String>,
    Result<align_projection_oracle::LayerProjection, String>,
);

fn projection(random: &mut Random) -> (Projections, String) {
    use align_projection_oracle as oracle;
    let source = (
        random.below(3000) as i64 - 1000,
        random.below(3000) as i64 - 1000,
        1 + random.below(700) as u32,
        1 + random.below(700) as u32,
    );
    let distortion = match random.below(3) {
        0 => 0.0,
        1 => within(random, 0.05),
        _ => within(random, 0.4),
    };
    if random.below(3) == 0 {
        let mut map = [
            1.0 + within(random, 0.3),
            within(random, 0.3),
            within(random, 900.0),
            within(random, 0.3),
            1.0 + within(random, 0.3),
            within(random, 900.0),
            0.0,
            0.0,
            1.0,
        ];
        if random.below(3) == 0 {
            map[6] = within(random, 1e-3);
            map[7] = within(random, 1e-3);
        }
        if random.below(12) == 0 {
            map[random.below(9)] = place(random);
        }
        let got = live::LayerProjection::plane(map, source, distortion);
        let want = oracle::LayerProjection::plane(map, source, distortion);
        return ((got, want), format!("{map:?} {source:?} {distortion}"));
    }
    let reach = if random.below(4) == 0 { 3.0 } else { 0.7 };
    let mut turned = rotation(
        within(random, reach),
        within(random, 0.5 * reach),
        within(random, 0.2),
    );
    let mut focal = 100.0 + unit(random) * 2000.0;
    let mut centre = [
        source.0 as f64 + f64::from(source.2) / 2.0 + within(random, 20.0),
        source.1 as f64 + f64::from(source.3) / 2.0 + within(random, 20.0),
    ];
    let mut origin = [within(random, 1000.0).floor() + 0.5, within(random, 1000.0)];
    match random.below(20) {
        0 => focal = place(random),
        1 => centre[random.below(2)] = place(random),
        2 => origin[random.below(2)] = place(random),
        3 => turned[random.below(9)] = place(random),
        4 => turned[random.below(9)] += within(random, 2e-6),
        // A reflection.
        5 => turned[..3].iter_mut().for_each(|v| *v = -*v),
        _ => {}
    }
    let (kind, kind_want) = if random.below(2) == 0 {
        (
            live::ProjectionKind::Cylindrical,
            oracle::ProjectionKind::Cylindrical,
        )
    } else {
        (
            live::ProjectionKind::Spherical,
            oracle::ProjectionKind::Spherical,
        )
    };
    let got = live::LayerProjection::new(kind, focal, turned, centre, origin, source, distortion);
    let want =
        oracle::LayerProjection::new(kind_want, focal, turned, centre, origin, source, distortion);
    (
        (got, want),
        format!("{kind:?} {focal} {turned:?} {centre:?} {origin:?} {source:?} {distortion}"),
    )
}

#[test]
fn a_projection_matches_both_ways_with_its_rect() {
    let mut random = Random(306);
    let (mut made, mut refused, mut placed, mut far, mut read) = (0, 0, 0, 0, 0);
    for _ in 0..9_000 {
        let ((got, want), case) = projection(&mut random);
        let (got, want) = match (got, want) {
            (Ok(got), Ok(want)) => (got, want),
            (got, want) => {
                assert_eq!(got.err(), want.err(), "{case}");
                refused += 1;
                continue;
            }
        };
        made += 1;
        let rect = want.dest_rect();
        assert_eq!(got.dest_rect(), rect, "{case}");
        let (x, y, w, h) = match &rect {
            Ok(rect) => {
                placed += 1;
                *rect
            }
            Err(_) => {
                far += 1;
                (-500, -500, 2000, 2000)
            }
        };
        let source = want.source;
        for _ in 0..60 {
            let p = match random.below(15) {
                0 => [place(&mut random), place(&mut random)],
                _ => [
                    (x + random.below(w as usize + 4) as i64 - 2) as f64 + 0.5,
                    (y + random.below(h as usize + 4) as i64 - 2) as f64 + 0.5,
                ],
            };
            let q = want.inverse(p);
            assert_eq!(point(got.inverse(p)), point(q), "{case} {p:?}");
            read += u32::from(q.is_some());
            let q = match random.below(15) {
                0 => [place(&mut random), place(&mut random)],
                _ => [
                    source.0 as f64 + unit(&mut random) * f64::from(source.2),
                    source.1 as f64 + unit(&mut random) * f64::from(source.3),
                ],
            };
            assert_eq!(
                point(live::forward(&got, q)),
                point(want.forward(q)),
                "{case} {q:?}"
            );
        }
    }
    assert!(made > 6_000 && refused > 500 && placed > 4_000 && far > 300 && read > 100_000);
}

#[test]
fn a_projection_past_the_pixel_limit_is_refused_the_same() {
    use align_projection_oracle as oracle;
    let mut limited = 0;
    for exponent in 0..40 {
        let scale = 1.5f64.powi(exponent);
        for shift in [0.0, 1e6, -3e9, 3e9] {
            let map = [scale, 0.0, shift, 0.0, scale, 0.0, 0.0, 0.0, 1.0];
            let source = (3, -7, 640, 480);
            let got = live::LayerProjection::plane(map, source, 0.0).expect("invertible");
            let want = oracle::LayerProjection::plane(map, source, 0.0).expect("invertible");
            let rect = want.dest_rect();
            assert_eq!(got.dest_rect(), rect, "{map:?}");
            limited += u32::from(rect.is_err());
        }
    }
    assert!(limited > 80);
}
