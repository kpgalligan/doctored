//! The matting solvers in `blood/` against the Rust they replaced (`common/<module>_oracle.rs`), bit for bit: the
//! color-line system and its conjugate gradients, the boundary samples' index, the sampled matte, and the Bayesian
//! estimate, with every refusal, checkpoint, report and cancel, and the binary64 numbers a byte of alpha hides.

use std::collections::BTreeMap;

use doctored_core::bayesian_color::{self, Gaussian};
use doctored_core::blood::probe::matting::{self as live, Nearby, Sample};
use doctored_core::closed_form_matting::{self, ClosedFormParams};
use doctored_core::matting_input::SoftPriorInput;
use doctored_core::sampled_matting::{self, MattingParams};
use doctored_core::{bayesian_matting, tiled_soft_matting};

use crate::closed_form_matting_oracle::{self as closed_oracle, ConstraintInput};
use crate::job_oracle::{controlled, Job, JobContext};
use crate::kernel_parity::{same_run, size, wide_bits};
use crate::matting_laplacian_oracle::Laplacian;
use crate::matting_samples_oracle::{self as samples_oracle, SampleIndex, CANDIDATES};
use crate::random_bits::{bit, bit64, bits, bits64, Random};
use crate::tiled_soft_matting_oracle;
use crate::{bayesian_color_oracle, bayesian_matting_oracle, sampled_matting_oracle};

fn wide(random: &mut Random) -> f64 {
    (random.next() >> 11) as f64 / (1u64 << 53) as f64
}

/// A picture to cut out: its colors, an automatic prior and a trimap.
struct Scene {
    size: (u32, u32),
    colors: Vec<[f32; 3]>,
    prior: Vec<u8>,
    trimap: Vec<u8>,
}

impl Scene {
    /// A disc of one color over another, mixed along its edge, with a texture, noise or neither, in 8-bit codes or
    /// not. The band left unknown is narrow, wide or the whole picture, with a few labels anywhere.
    fn of(random: &mut Random, size: (u32, u32)) -> Scene {
        let (w, h) = (f64::from(size.0), f64::from(size.1));
        let center = [
            w * (0.3 + 0.4 * wide(random)),
            h * (0.3 + 0.4 * wide(random)),
        ];
        let radius = w.min(h) * (0.2 + 0.25 * wide(random));
        let soft = [1.0, 4.0, 9.0][random.below(3)];
        let band = [2.0, 6.0, 1e9][random.below(3)];
        let sides: [[f32; 3]; 2] = std::array::from_fn(|_| std::array::from_fn(|_| random.unit()));
        let noise = [0.0, 0.02, 0.3][random.below(3)];
        let texture = [0.0, 0.2][random.below(2)];
        let quantized = random.below(3) > 0;
        let strays = random.below(3);
        let (mut colors, mut prior, mut trimap) = (vec![], vec![], vec![]);
        for y in 0..size.1 {
            for x in 0..size.0 {
                let away = (f64::from(x) + 0.5 - center[0]).hypot(f64::from(y) + 0.5 - center[1]);
                let alpha = ((radius - away) / soft + 0.5).clamp(0.0, 1.0) as f32;
                let wave = texture * ((x * 3 + y * 2) as f32 * 0.4).sin();
                colors.push(std::array::from_fn(|c| {
                    let mixed = alpha * sides[1][c] + (1.0 - alpha) * sides[0][c];
                    let v = (mixed + wave + noise * (random.unit() - 0.5)).clamp(0.0, 1.0);
                    if quantized {
                        (v * 255.0).round() / 255.0
                    } else {
                        v
                    }
                }));
                let guess = alpha + 0.1 * (random.unit() - 0.5) * noise.signum();
                prior.push((guess.clamp(0.0, 1.0) * 255.0).round() as u8);
                let stray = strays > 0 && random.below(60) == 0;
                trimap.push(if stray {
                    [0, 128, 255][random.below(3)]
                } else if away < radius - band {
                    255
                } else if away > radius + band {
                    0
                } else {
                    128
                });
            }
        }
        Scene {
            size,
            colors,
            prior,
            trimap,
        }
    }

    /// Now and then one color or label no request may hold.
    fn spoiled(mut self, random: &mut Random) -> Scene {
        let at = random.below(self.colors.len());
        match random.below(12) {
            0 => {
                let odd = [f32::NAN, f32::INFINITY, -0.001, 1.000_000_1, -0.0][random.below(5)];
                self.colors[at][random.below(3)] = odd;
            }
            1 => self.trimap[at] = [1, 127, 129, 254][random.below(4)],
            _ => {}
        }
        self
    }
}

fn params(random: &mut Random) -> ClosedFormParams {
    let whole = ClosedFormParams::default();
    ClosedFormParams {
        epsilon: [whole.epsilon, 1e-9, 1e-5, 1e-2, 1.0][random.below(5)],
        max_iterations: [500, 1 + random.below(9), 1 + random.below(40), 1000][random.below(4)],
        residual_rms_tolerance: [1e-6, 1e-9, 1e-3][random.below(3)],
    }
}

/// How often each refusal, or an answer, came.
#[derive(Default)]
struct Seen(BTreeMap<String, usize>);

impl Seen {
    fn note<T>(&mut self, answer: &Result<T, String>) {
        let why = answer.as_ref().err().map_or("answered", |why| why);
        let short: String = why.chars().take(48).collect();
        *self.0.entry(short).or_default() += 1;
    }
    fn has(&self, starts: &[&str]) {
        for start in starts {
            let found = self.0.keys().any(|why| why.starts_with(start));
            assert!(found, "never {start:?}: {:?}", self.0);
        }
    }
}

#[test]
fn a_closed_form_system_and_its_solution_match() {
    let mut random = Random(910);
    let mut statuses = BTreeMap::new();
    for case in 0..900 {
        let most = [6, 20, 40][random.below(3)];
        let at = size(&mut random, most);
        let scene = Scene::of(&mut random, at);
        let unknown = scene.trimap.iter().filter(|&&l| l == 128).count();
        if unknown == 0 {
            continue;
        }
        let mut params = params(&mut random);
        if random.below(6) == 0 {
            // No request may ask for these: a covariance without a factor, a system that is not definite.
            params.epsilon = [-1e-7, -1e-3, -0.02, -0.3][random.below(4)];
        }
        let weight = [0.0, 0.0, 1e-6, 0.01, 1.0, 100.0][random.below(6)];
        let got = live::closed_form(
            &scene.colors,
            scene.size,
            &scene.trimap,
            &scene.prior,
            weight,
            &params,
        );
        let job = Job::default();
        let job = JobContext::new(&job);
        let soft = (weight > 0.0).then_some((scene.prior.as_slice(), weight));
        let system = Laplacian::build(
            &scene.colors,
            scene.size,
            &scene.trimap,
            unknown,
            params.epsilon,
            soft,
            job,
        );
        let system = match system {
            Ok(system) => system,
            Err(why) => {
                let status = if why.contains("covariance") { 3 } else { 4 };
                assert_eq!(got.0, status, "case {case}: {why}");
                *statuses.entry(status).or_insert(0) += 1;
                continue;
            }
        };
        for k in 0..unknown {
            assert_eq!(
                bits64(got.1[k]),
                bits64(system.rows[k]),
                "case {case}: row {k}"
            );
            assert_eq!(
                bit64(got.2[k]),
                bit64(system.rhs[k]),
                "case {case}: right side {k}"
            );
        }
        let initial = system.pixels.iter();
        let initial = initial.map(|&i| f64::from(scene.prior[i as usize]) / 255.0);
        let solved = closed_oracle::solve(&system, initial.collect(), &params, job);
        let status = match &solved {
            Ok(_) => 1,
            Err(why) if why.contains("lost") => 5,
            Err(_) => 6,
        };
        assert_eq!(got.0, status, "case {case}: {:?}", solved.as_ref().err());
        *statuses.entry(status).or_insert(0) += 1;
        if let Ok((values, ..)) = solved {
            assert!(
                wide_bits(got.3) == wide_bits(values),
                "case {case}: the solution"
            );
        }
    }
    let few = [1, 3, 4, 5, 6].map(|status| statuses.get(&status).copied().unwrap_or(0) < 3);
    assert!(few == [false; 5] && statuses[&1] > 300, "{statuses:?}");
}

/// A closed-form matte's bits.
type Matte = (Vec<u8>, [usize; 4], [u64; 2]);

fn live_matte(m: closed_form_matting::ClosedFormMatte) -> Matte {
    (
        m.alpha.into_raw(),
        [
            m.unknown_pixels,
            m.active_windows,
            m.iterations,
            m.clipped_pixels,
        ],
        [m.residual_rms, m.relative_residual].map(bit64),
    )
}

fn oracle_matte(m: closed_oracle::ClosedFormMatte) -> Matte {
    (
        m.alpha.into_raw(),
        [
            m.unknown_pixels,
            m.active_windows,
            m.iterations,
            m.clipped_pixels,
        ],
        [m.residual_rms, m.relative_residual].map(bit64),
    )
}

#[test]
fn a_closed_form_matte_matches() {
    let mut random = Random(911);
    let mut seen = Seen::default();
    for case in 0..260 {
        let most = [5, 24, 24, 90][random.below(4)];
        let at = size(&mut random, most);
        let scene = Scene::of(&mut random, at).spoiled(&mut random);
        let params = params(&mut random);
        let (colors, prior, trimap) = (&scene.colors, &scene.prior, &scene.trimap);
        let weight = [1e-6, 0.01, 1.0, 100.0, 0.0][random.below(5)];
        let soft = SoftPriorInput {
            version: if random.below(20) == 0 { 2 } else { 1 },
            user_constraints: (random.below(2) == 0).then_some(trimap),
            prior_weight: weight,
        };
        let hard = random.below(2) == 0;
        let case = format!("case {case}, {at:?}, hard {hard}, {params:?}, {weight}");
        let answer = same_run(
            &mut random,
            &case,
            |control| {
                let control = Some(control);
                let made = if hard {
                    closed_form_matting::estimate(
                        colors, at.0, at.1, trimap, prior, &params, control,
                    )
                } else {
                    closed_form_matting::estimate_soft_prior(
                        colors, at, prior, soft, &params, control,
                    )
                };
                made.map(live_matte)
            },
            |job| {
                job.report(0.0, 1)?;
                let input = if hard {
                    ConstraintInput::Legacy(trimap)
                } else {
                    ConstraintInput::Soft(soft)
                };
                closed_oracle::estimate_input_job(colors, at, input, prior, &params, job)
                    .map(oracle_matte)
            },
        );
        seen.note(&answer.ok_or_else(|| {
            let job = Job::default();
            let input = if hard {
                ConstraintInput::Legacy(trimap)
            } else {
                ConstraintInput::Soft(soft)
            };
            let job = JobContext::new(&job);
            let made = closed_oracle::estimate_input_job(colors, at, input, prior, &params, job);
            made.err().unwrap_or_default()
        }));
    }
    seen.has(&[
        "answered",
        "closed-form matting did not converge",
        "closed-form colors",
        "closed-form trimap labels",
        "closed-form matting needs known",
        "unsupported matting input",
        "soft matting prior",
    ]);
}

#[test]
fn a_closed_form_budget_refuses_as_it_did() {
    // Unknown pixels two apart: every window touches one, and there are more windows than the budget.
    let side = 1100usize;
    let trimap: Vec<u8> = (0..side * side)
        .map(|i| {
            if (i % side) & 1 == 0 && (i / side) & 1 == 0 {
                128
            } else {
                255 * (i % 2) as u8
            }
        })
        .collect();
    let colors = vec![[0.5; 3]; side * side];
    let prior = vec![9; side * side];
    let params = ClosedFormParams {
        max_iterations: 1,
        ..ClosedFormParams::default()
    };
    let at = (side as u32, side as u32);
    let job = Job::default();
    let input = ConstraintInput::Legacy(&trimap);
    let want = closed_oracle::estimate_input_job(
        &colors,
        at,
        input,
        &prior,
        &params,
        JobContext::new(&job),
    );
    let (got, control) = controlled(0, |control| {
        live::closed_form_job(&colors, at, &trimap, &prior, &params, control).map(|m| m.0)
    });
    assert_eq!(got.err(), want.err());
    assert_eq!(control.checkpoints(), job.seen.get());
}

#[test]
fn a_tiled_matte_matches() {
    let mut random = Random(912);
    let mut answered = 0;
    for case in 0..34 {
        let at = match case {
            0 => (300, 262),
            1 => (257, 3),
            2 => (3, 530),
            3 => (256, 256),
            _ => size(&mut random, 40),
        };
        let scene = Scene::of(&mut random, at);
        let params = ClosedFormParams {
            residual_rms_tolerance: 1e-3,
            ..ClosedFormParams::default()
        };
        let (colors, prior) = (&scene.colors, &scene.prior);
        let input = SoftPriorInput {
            version: 1,
            user_constraints: (case % 2 == 0).then_some(&scene.trimap[..]),
            prior_weight: [0.01, 1.0][random.below(2)],
        };
        let answer = same_run(
            &mut random,
            &format!("case {case}, {at:?}"),
            |control| {
                let control = Some(control);
                tiled_soft_matting::estimate(colors, at, prior, input, &params, control).map(|m| {
                    let counts = [m.tile_count, m.iteration_limit, m.iterations_total];
                    let work = [m.processed_tile_pixels, m.estimated_stencil_terms];
                    let worst = bit64(m.maximum_tile_residual_rms);
                    (m.alpha.into_raw(), counts, work, worst)
                })
            },
            |job| {
                tiled_soft_matting_oracle::estimate(colors, at, prior, input, &params, job).map(
                    |m| {
                        let counts = [m.tile_count, m.iteration_limit, m.iterations_total];
                        let work = [m.processed_tile_pixels, m.estimated_stencil_terms];
                        let worst = bit64(m.maximum_tile_residual_rms);
                        (m.alpha.into_raw(), counts, work, worst)
                    },
                )
            },
        );
        answered += usize::from(answer.is_some());
    }
    assert!(answered > 25, "{answered}");
}

fn near_bits(n: &Nearby) -> (u32, u32, [u32; 3], u32) {
    let s = n.sample;
    (s.x, s.y, bits(s.rgb), bit(n.distance))
}

fn oracle_near_bits(n: &samples_oracle::Nearby) -> (u32, u32, [u32; 3], u32) {
    let s = n.sample;
    (s.x, s.y, bits(s.rgb), bit(n.distance))
}

/// Samples at places of their own: scattered, on a line, or a grid's, whose distances tie.
fn boundary_samples(random: &mut Random, count: usize) -> Vec<Sample> {
    let across = match random.below(4) {
        0 => 1,
        1 => count.max(1),
        _ => (count as f64).sqrt().ceil() as usize + 1,
    };
    let step = [1, 1, 7][random.below(3)];
    let colors = [2, 5, 256][random.below(3)];
    let drop = random.below(3);
    (0..count * 2)
        .filter(|_| drop == 0 || random.below(3) > 0)
        .take(count)
        .collect::<Vec<_>>()
        .into_iter()
        .map(|i| Sample {
            x: (i % across * step) as u32,
            y: (i / across * step) as u32,
            rgb: std::array::from_fn(|_| random.below(colors) as f32 / 255.0),
        })
        .collect()
}

#[test]
fn the_nearest_samples_match() {
    let mut random = Random(913);
    let mut exhausted = 0;
    for case in 0..600 {
        let most = [4, 12, 60, 900][random.below(4)];
        let count = random.below(most);
        let points = boundary_samples(&mut random, count);
        let at: Vec<[u32; 2]> = (0..1 + random.below(60))
            .map(|_| std::array::from_fn(|_| random.below(80) as u32))
            .collect();
        let allowance = [u64::MAX, u64::MAX, random.below(4000) as u64][random.below(3)];
        let answer = same_run(
            &mut random,
            &format!("case {case}, {} samples", points.len()),
            |control| {
                let (near, counts, left) = live::nearby(&points, &at, allowance, control)?;
                Ok((near.iter().map(near_bits).collect::<Vec<_>>(), counts, left))
            },
            |job| {
                let points = points.iter().map(|s| samples_oracle::Sample {
                    x: s.x,
                    y: s.y,
                    rgb: s.rgb,
                });
                let index = SampleIndex::new(points.collect(), job)?;
                let (mut near, mut counts, mut left) = (vec![], vec![], allowance);
                for &[x, y] in &at {
                    let mut found = [samples_oracle::Nearby::default(); CANDIDATES];
                    counts.push(index.nearby_bounded(x, y, &mut found, job, &mut left)?);
                    near.extend(found.iter().map(oracle_near_bits));
                }
                Ok((near, counts, left))
            },
        );
        exhausted += usize::from(answer.is_none());
    }
    assert!((20..300).contains(&exhausted), "{exhausted}");
}

fn sampling_params(random: &mut Random) -> MattingParams {
    match random.below(3) {
        0 => MattingParams::default(),
        _ => MattingParams {
            minimum_separation: 0.001 + 0.2 * random.unit(),
            maximum_residual: 0.001 + 0.4 * random.unit(),
            spatial_weight: [0.0, random.unit() * 0.1][random.below(2)],
        },
    }
}

#[test]
fn the_pair_a_pixel_is_mixed_from_matches() {
    let mut random = Random(914);
    let mut found = 0;
    for case in 0..60_000 {
        let codes = random.below(3) > 0;
        let sides: [[f32; 3]; 2] = [random.components(), random.components()];
        let sides = sides.map(|side| side.map(|v| if v.is_finite() { v } else { 0.5 }));
        let mut near = |side: usize| -> Vec<Nearby> {
            let mut distance = random.unit() * 3.0;
            (0..random.below(17))
                .map(|_| {
                    distance += random.unit() * 4.0;
                    let rgb = sides[side].map(|v| {
                        let v = (v + 0.1 * (random.unit() - 0.5)).clamp(0.0, 1.0);
                        if codes {
                            (v * 255.0).round() / 255.0
                        } else {
                            v
                        }
                    });
                    let sample = Sample { x: 0, y: 0, rgb };
                    Nearby { sample, distance }
                })
                .collect()
        };
        let (f, b) = (near(1), near(0));
        let t = random.unit();
        let color =
            std::array::from_fn(|c| (t * sides[1][c] + (1.0 - t) * sides[0][c]).clamp(0.0, 1.0));
        let params = sampling_params(&mut random);
        let other = |near: &[Nearby]| -> Vec<samples_oracle::Nearby> {
            let of = |n: &Nearby| samples_oracle::Nearby {
                sample: samples_oracle::Sample {
                    x: n.sample.x,
                    y: n.sample.y,
                    rgb: n.sample.rgb,
                },
                distance: n.distance,
            };
            near.iter().map(of).collect()
        };
        let got = live::pair(color, &f, &b, &params);
        let want = sampled_matting_oracle::choose_pair(color, &other(&f), &other(&b), &params);
        assert_eq!(
            got.map(|p| (
                bit(p.alpha),
                bits(p.foreground),
                bits(p.background),
                bit(p.confidence)
            )),
            want.map(|p| (
                bit(p.alpha),
                bits(p.foreground),
                bits(p.background),
                bit(p.confidence)
            )),
            "case {case}"
        );
        found += usize::from(got.is_some());
    }
    assert!(found > 5000, "{found}");
}

#[test]
fn a_sampled_matte_matches() {
    let mut random = Random(915);
    let mut answered = 0;
    for case in 0..400 {
        let most = [5, 24, 90][random.below(3)];
        let at = size(&mut random, most);
        let scene = Scene::of(&mut random, at).spoiled(&mut random);
        let params = sampling_params(&mut random);
        let (colors, trimap, prior) = (&scene.colors, &scene.trimap, &scene.prior);
        let answer = same_run(
            &mut random,
            &format!("case {case}, {at:?}, {params:?}"),
            |control| {
                let control = Some(control);
                let m =
                    sampled_matting::estimate(colors, at.0, at.1, trimap, prior, &params, control)?;
                let counts = [
                    m.unknown_pixels,
                    m.unresolved_pixels,
                    m.foreground_samples,
                    m.background_samples,
                ];
                let sides = [m.foreground, m.background].map(|side| side.into_iter().map(bits));
                let sides = sides.map(Iterator::collect::<Vec<_>>);
                Ok((m.alpha.into_raw(), m.confidence.into_raw(), sides, counts))
            },
            |job| {
                let m = sampled_matting_oracle::estimate(
                    colors, at.0, at.1, trimap, prior, &params, job,
                )?;
                let counts = [
                    m.unknown_pixels,
                    m.unresolved_pixels,
                    m.foreground_samples,
                    m.background_samples,
                ];
                let sides = [m.foreground, m.background].map(|side| side.into_iter().map(bits));
                let sides = sides.map(Iterator::collect::<Vec<_>>);
                Ok((m.alpha.into_raw(), m.confidence.into_raw(), sides, counts))
            },
        );
        answered += usize::from(answer.is_some());
    }
    assert!(answered > 60, "{answered}");
}

/// A Gaussian of colors: a sample covariance, a diagonal one, or one no request may hold.
fn gaussian(random: &mut Random) -> Gaussian {
    let mean = std::array::from_fn(|_| wide(random));
    let scale = [1e-3, 0.05, 0.4, 1e150][random.below(4)];
    let axes: [[f64; 3]; 3] =
        std::array::from_fn(|_| std::array::from_fn(|_| (wide(random) - 0.5) * scale));
    let floor = bayesian_color::OBSERVATION_VARIANCE;
    let mut covariance = [[0.0; 3]; 3];
    for r in 0..3 {
        for c in 0..=r {
            let value = (0..3).map(|k| axes[k][r] * axes[k][c]).sum::<f64>();
            covariance[r][c] = value + if r == c { floor } else { 0.0 };
            covariance[c][r] = covariance[r][c];
        }
    }
    match random.below(40) {
        0 => covariance[random.below(3)][random.below(3)] = [f64::NAN, 1.0, -1.0][random.below(3)],
        1 => covariance[1][1] = -covariance[1][1],
        2 => {
            covariance = [[0.0; 3]; 3];
            (0..3).for_each(|c| covariance[c][c] = f64::MAX / [1.0, 4.0][random.below(2)]);
        }
        _ => {}
    }
    Gaussian { mean, covariance }
}

#[test]
fn a_bayesian_color_matches() {
    let mut random = Random(916);
    let mut seen = Seen::default();
    for case in 0..120_000 {
        let (f, b) = (gaussian(&mut random), gaussian(&mut random));
        let mut color: [f64; 3] = std::array::from_fn(|c| {
            let t = wide(&mut random);
            (t * f.mean[c] + (1.0 - t) * b.mean[c]).clamp(0.0, 1.0)
        });
        if random.below(50) == 0 {
            color[random.below(3)] = [f64::NAN, -0.0, 1.0, 1.5][random.below(4)];
        }
        let prior = [
            0.0,
            1.0,
            wide(&mut random),
            random.below(256) as f64 / 255.0,
        ];
        let prior = prior[random.below(4)];
        let fixed = [
            None,
            None,
            Some(0.0),
            Some(1.0),
            Some(wide(&mut random)),
            Some(-0.5),
        ];
        let among = if random.below(9) == 0 { 6 } else { 5 };
        let fixed = fixed[random.below(among)];
        let of = |g: &Gaussian| bayesian_color_oracle::Gaussian {
            mean: g.mean,
            covariance: g.covariance,
        };
        let got = bayesian_color::estimate(color, prior, &f, &b, fixed).map(|e| {
            let numbers = [e.alpha, e.objective];
            (
                bits64(numbers),
                bits64(e.foreground),
                bits64(e.background),
                e.evaluations,
            )
        });
        let want = bayesian_color_oracle::estimate(color, prior, &of(&f), &of(&b), fixed);
        let want = want.map(|e| {
            let numbers = [e.alpha, e.objective];
            (
                bits64(numbers),
                bits64(e.foreground),
                bits64(e.background),
                e.evaluations,
            )
        });
        assert_eq!(
            got, want,
            "case {case}: {color:?} {prior} {f:?} {b:?} {fixed:?}"
        );
        seen.note(&got);
    }
    seen.has(&[
        "answered",
        "bayesian color requires finite normalized colors",
        "bayesian color requires normalized means",
        "bayesian color covariance is not",
    ]);
}

#[test]
fn a_populations_distribution_matches() {
    let mut random = Random(917);
    for case in 0..60_000 {
        let spread = [0.0, 0.01, 1.0][random.below(3)];
        let middle: [f32; 3] = std::array::from_fn(|_| random.unit());
        let samples: Vec<Nearby> = (0..1 + random.below(16))
            .map(|_| {
                let rgb = middle.map(|v| (v + spread * (random.unit() - 0.5)).clamp(0.0, 1.0));
                let sample = Sample { x: 0, y: 0, rgb };
                let distance = [random.unit() * 40.0, random.below(9) as f32][random.below(2)];
                Nearby { sample, distance }
            })
            .collect();
        let other: Vec<_> = samples
            .iter()
            .map(|n| samples_oracle::Nearby {
                sample: samples_oracle::Sample {
                    x: 0,
                    y: 0,
                    rgb: n.sample.rgb,
                },
                distance: n.distance,
            })
            .collect();
        let got = live::distribution(&samples);
        let want = bayesian_matting_oracle::distribution(&other);
        assert_eq!(bits64(got.mean), bits64(want.mean), "case {case}");
        assert_eq!(
            got.covariance.map(bits64),
            want.covariance.map(bits64),
            "case {case}"
        );
    }
}

#[test]
fn a_bayesian_matte_matches() {
    let mut random = Random(918);
    let mut seen = Seen::default();
    for case in 0..90 {
        let most = [8, 60, 60, 90][random.below(4)];
        let at = size(&mut random, most);
        let mut scene = Scene::of(&mut random, at);
        match random.below(5) {
            0 => scene.trimap.fill(128),
            1 => scene
                .trimap
                .iter_mut()
                .for_each(|l| *l = if *l < 200 { 0 } else { 255 }),
            _ => {}
        }
        let scene = scene.spoiled(&mut random);
        let (colors, user, prior) = (&scene.colors, &scene.trimap, &scene.prior);
        let limit = [1 << 40, 1 << 40, 1 << 40, 0][random.below(4)];
        let run = |job: JobContext| {
            let m = bayesian_matting_oracle::estimate(colors, at, prior, user, limit, job)?;
            let counts = [
                m.foreground_samples,
                m.background_samples,
                m.automatic_foreground_support,
                m.automatic_background_support,
                m.alpha_changed_pixels,
                m.high_prior_alpha_changed_pixels,
                m.foreground_changed_pixels,
            ];
            let foreground: Vec<_> = m.foreground.into_iter().map(bits).collect();
            let work = [m.joint_evaluations, m.spatial_node_visits];
            Ok((m.alpha.into_raw(), foreground, counts, work))
        };
        same_run(
            &mut random,
            &format!("case {case}, {at:?}"),
            |control| {
                let control = Some(control);
                let m = bayesian_matting::estimate(colors, at, prior, user, limit, control)?;
                let counts = [
                    m.foreground_samples,
                    m.background_samples,
                    m.automatic_foreground_support,
                    m.automatic_background_support,
                    m.alpha_changed_pixels,
                    m.high_prior_alpha_changed_pixels,
                    m.foreground_changed_pixels,
                ];
                let foreground: Vec<_> = m.foreground.into_iter().map(bits).collect();
                let work = [m.joint_evaluations, m.spatial_node_visits];
                Ok((m.alpha.into_raw(), foreground, counts, work))
            },
            run,
        );
        seen.note(&run(JobContext::new(&Job::default())));
    }
    seen.has(&[
        "answered",
        "bayesian matting requires normalized RGB",
        "bayesian matting lacks source-derived",
        "bayesian matting exceeds its complete",
    ]);
}
