//! Auto-Align's fits in `blood/align_vignette.blood`, `blood/align_distortion*.blood` and
//! `blood/feature_*.blood` against the Rust they replaced (`common/<module>_oracle.rs`), bit for bit:
//! values, the samples and matches kept, refusals, checkpoints, reports and cancels.

use doctored_core::blood::probe::align as live;

use crate::blood_lens::{unit, within};
use crate::job_oracle::{controlled, same_job, Job, JobContext};
use crate::random_bits::{bit, bit64, bits64, Random};
use crate::{
    align_distortion_match_oracle, align_distortion_oracle, align_distortion_pair_oracle,
    align_vignette_oracle, feature_points_oracle, feature_register_oracle, lens_model_oracle,
};

type Rect = (i64, i64, u32, u32);
type Pair = ([f64; 2], [f64; 2]);

fn map_bits(m: Option<[f64; 9]>) -> Option<[u64; 9]> {
    m.map(bits64)
}

/// A map near a translation: a small turn, scale and tilt.
fn near(random: &mut Random, shift: [f64; 2], tilt: f64) -> [f64; 9] {
    [
        1.0 + within(random, 0.03),
        within(random, 0.03),
        shift[0],
        within(random, 0.03),
        1.0 + within(random, 0.03),
        shift[1],
        within(random, tilt),
        within(random, tilt),
        1.0,
    ]
}

/// Smooth texture in 0…1 with detail at every scale the matcher and the pyramid look at.
fn scene(x: f64, y: f64) -> f64 {
    let waves = [
        (0.31, 0.17, 0.4),
        (-0.23, 0.29, 1.9),
        (0.11, -0.37, 4.2),
        (0.071, 0.053, 2.2),
        (-0.041, 0.067, 0.7),
        (0.019, 0.013, 5.1),
        (0.47, -0.21, 3.3),
    ];
    let bent = (x * 0.013).sin() * 9.0 + (y * 0.017).cos() * 7.0;
    let sum: f64 = waves
        .iter()
        .map(|(a, b, c)| ((x + bent) * a + (y - bent) * b + c).sin())
        .sum();
    0.45 + 0.05 * sum
}

/// A pixel no reader has, by a hash of its place.
fn hole(frame: usize, x: i64, y: i64, share: u64) -> bool {
    share != 0
        && Random((frame as u64) << 48 ^ (x as u64) << 24 ^ y as u64)
            .next()
            .is_multiple_of(share)
}

fn inside(rect: Rect, x: i64, y: i64) -> bool {
    x >= rect.0 && y >= rect.1 && x < rect.0 + i64::from(rect.2) && y < rect.1 + i64::from(rect.3)
}

/// Checkpoints to cancel at: the first, the last and some between.
fn cuts(random: &mut Random, seen: u64, count: usize) -> Vec<u64> {
    let mut out = vec![1, seen];
    out.extend((0..count).map(|_| 1 + random.below(seen as usize) as u64));
    out
}

// ------------------------------------------------------- the homography --

/// `count` points and their images under a map near a translation, moved by up to `noise`.
fn matched(random: &mut Random, count: usize, noise: f64) -> Vec<Pair> {
    let shift = [within(random, 300.0), within(random, 300.0)];
    let map = near(random, shift, 1e-4);
    (0..count)
        .map(|_| {
            let p = [unit(random) * 600.0, unit(random) * 400.0];
            let q = align_vignette_oracle::apply(&map, p[0], p[1]).unwrap_or(p);
            let moved = [q[0] + within(random, noise), q[1] + within(random, noise)];
            (p, moved)
        })
        .collect()
}

#[test]
fn a_homography_fits_the_same() {
    let mut random = Random(310);
    let mut refused = 0;
    for case in 0..60_000 {
        let count = match case % 3 {
            0 => 4,
            1 => random.below(9),
            _ => 4 + random.below(60),
        };
        let noise = [0.0, 1e-3, 1.0, 60.0][random.below(4)];
        let mut pairs = matched(&mut random, count, noise);
        match random.below(16) {
            // Coincident, collinear and whole-pixel points: ties and zero pivots.
            0 => pairs.iter_mut().for_each(|p| p.0 = [3.0, 4.0]),
            1 => pairs.iter_mut().for_each(|p| p.0[1] = p.0[0]),
            2 | 3 => pairs.iter_mut().for_each(|p| {
                *p = (
                    p.0.map(|v| (v / 100.0).floor()),
                    p.1.map(|v| (v / 100.0).floor()),
                )
            }),
            4 if count > 0 => pairs[0].1[0] = [f64::NAN, f64::INFINITY, 1e200][random.below(3)],
            5 => {
                pairs = (0..4)
                    .map(|k| [[0.0, 0.0], [8.0, 0.0], [8.0, 8.0], [0.0, 8.0]][k])
                    .map(|p| (p, p))
                    .collect()
            }
            _ => {}
        }
        let want = align_distortion_match_oracle::homography(&pairs);
        assert_eq!(
            map_bits(live::homography(&pairs)),
            map_bits(want),
            "{case}: {pairs:?}"
        );
        refused += u32::from(want.is_none());
    }
    assert!(refused > 2_000 && refused < 30_000);
}

#[test]
fn one_pairs_lens_fits_the_same() {
    let mut random = Random(311);
    let (mut fitted, mut refused) = (0, 0);
    for case in 0..500 {
        let rect: Rect = (
            random.below(200) as i64 - 100,
            random.below(200) as i64 - 100,
            40 + random.below(900) as u32,
            40 + random.below(900) as u32,
        );
        let to = if case % 2 == 0 {
            rect
        } else {
            (rect.0 + 90, rect.1 - 30, rect.2 + 11, rect.3)
        };
        let k = within(&mut random, 0.08);
        let (ci, ri) = align_distortion_oracle::lens_frame(rect);
        let (ca, ra) = align_distortion_oracle::lens_frame(to);
        let shift = [within(&mut random, 60.0), within(&mut random, 60.0)];
        let map = near(&mut random, shift, 5e-5);
        let count = 20 + random.below(120);
        let noise = [0.0, 0.05, 2.0][random.below(3)];
        let pairs: Vec<Pair> = (0..count)
            .filter_map(|_| {
                let u = [
                    rect.0 as f64 + unit(&mut random) * f64::from(rect.2),
                    rect.1 as f64 + unit(&mut random) * f64::from(rect.3),
                ];
                let v = align_vignette_oracle::apply(&map, u[0], u[1])?;
                let p = lens_model_oracle::radial_map(ci, ri, u, [k, 0.0, 0.0], 1.0);
                let q = lens_model_oracle::radial_map(ca, ra, v, [k, 0.0, 0.0], 1.0);
                Some((p, [q[0] + within(&mut random, noise), q[1]]))
            })
            .collect();
        let got = live::pair_coefficient(rect, to, &pairs);
        let want = align_distortion_pair_oracle::pair_coefficient(rect, to, &pairs);
        let bits = |f: Option<(f64, [f64; 9])>| f.map(|(k, m)| (bit64(k), bits64(m)));
        assert_eq!(bits(got), bits(want), "{case}: {rect:?} {to:?} {k}");
        fitted += u32::from(want.is_some());
        refused += u32::from(want.is_none());
    }
    assert!(fitted > 350 && refused > 5);
}

#[test]
fn a_frames_step_and_folds_match() {
    let mut random = Random(312);
    let mut folding = 0;
    for _ in 0..200_000 {
        let side = |random: &mut Random| match random.below(20) {
            0 => random.below(2) as u32,
            1 => u32::MAX - random.below(3) as u32,
            _ => 1 + random.below(9000) as u32,
        };
        let rect = (
            random.below(9000) as i64 - 4500,
            random.below(9000) as i64 - 4500,
            side(&mut random),
            side(&mut random),
        );
        let k = match random.below(12) {
            0 => 0.0,
            1 => [f64::NAN, f64::INFINITY, -1e300][random.below(3)],
            _ => within(&mut random, 0.4),
        };
        assert_eq!(live::step(rect), align_distortion_oracle::step(rect));
        let want = align_distortion_oracle::folds(rect, k);
        assert_eq!(live::folds(rect, k), want, "{rect:?} {k}");
        folding += u32::from(want);
    }
    assert!(folding > 40_000 && folding < 190_000);
    // The coefficients either side of where a frame starts to fold, one step at a time.
    for case in 0..3_000 {
        let rect = (
            random.below(900) as i64,
            random.below(900) as i64,
            1 + random.below(6000) as u32,
            1 + random.below(6000) as u32,
        );
        let sign = if case % 2 == 0 { 1.0 } else { -1.0 };
        let (mut low, mut high) = (0u64, 1.0f64.to_bits());
        while high - low > 1 {
            let middle = low + (high - low) / 2;
            if align_distortion_oracle::folds(rect, sign * f64::from_bits(middle)) {
                high = middle;
            } else {
                low = middle;
            }
        }
        for bits in high - 6..high + 6 {
            let k = sign * f64::from_bits(bits);
            let want = align_distortion_oracle::folds(rect, k);
            assert_eq!(live::folds(rect, k), want, "{rect:?} {k:e}");
        }
    }
}

// --------------------------------------------------------- the vignette --

/// Frames of one scene under one falloff, with the maps to the first.
struct Stack {
    rects: Vec<Rect>,
    maps: Vec<[f64; 9]>,
    /// The maps a registration sends: `maps`, a little off.
    sent: Vec<[f64; 9]>,
    /// The falloff's coefficient, or the distortion's.
    lens: f64,
    exposures: Vec<f64>,
    holes: u64,
}

fn stack(random: &mut Random, count: usize, sides: (usize, usize), lens: f64, off: f64) -> Stack {
    let mut out = Stack {
        rects: Vec::new(),
        maps: Vec::new(),
        sent: Vec::new(),
        lens,
        exposures: Vec::new(),
        holes: [0, 0, 400][random.below(3)],
    };
    for i in 0..count {
        let w = (sides.0 + random.below(sides.0 / 4)) as u32;
        let h = (sides.1 + random.below(sides.1 / 4)) as u32;
        let rect = (
            random.below(300) as i64 - 150,
            random.below(300) as i64 - 150,
            w,
            h,
        );
        let map = if i == 0 {
            [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]
        } else {
            let first = out.rects[0];
            let shift = [
                (first.0 - rect.0) as f64 + 0.4 * i as f64 * f64::from(w),
                (first.1 - rect.1) as f64 + within(random, 20.0),
            ];
            near(random, shift, 2e-5)
        };
        let mut sent = map;
        if i > 0 {
            sent[2] += within(random, off);
            sent[5] += within(random, off);
        }
        out.rects.push(rect);
        out.maps.push(map);
        out.sent.push(sent);
        out.exposures.push(1.0 + within(random, 0.1));
    }
    out
}

impl Stack {
    fn live(&self) -> Vec<live::VignetteFrame> {
        let frame = |(&rect, &map)| live::VignetteFrame { rect, map };
        self.rects.iter().zip(&self.sent).map(frame).collect()
    }

    fn oracle(&self) -> Vec<align_vignette_oracle::VignetteFrame> {
        let frame = |(&rect, &map)| align_vignette_oracle::VignetteFrame { rect, map };
        self.rects.iter().zip(&self.sent).map(frame).collect()
    }

    /// A frame's pixel with `at`, its point of the scene's plane, and a gain.
    fn pixel(&self, frame: usize, at: [f64; 2], gain: f64) -> Option<[f64; 3]> {
        let m = align_vignette_oracle::apply(&self.maps[frame], at[0], at[1])?;
        let v = scene(m[0], m[1]) * gain * self.exposures[frame];
        Some([0.9 * v, v, 1.1 * v])
    }

    fn vignetted(&self, frame: usize, x: i64, y: i64) -> Option<[f64; 3]> {
        if !inside(self.rects[frame], x, y) || hole(frame, x, y, self.holes) {
            return None;
        }
        let at = [x as f64 + 0.5, y as f64 + 0.5];
        let radial = align_vignette_oracle::Radial::of(self.rects[frame]);
        self.pixel(frame, at, 1.0 + self.lens * radial.rho2(at[0], at[1]))
    }

    fn distorted(&self, frame: usize, x: i64, y: i64) -> Option<[f64; 3]> {
        if !inside(self.rects[frame], x, y) || hole(frame, x, y, 40 * self.holes) {
            return None;
        }
        let (centre, radius) = align_distortion_oracle::lens_frame(self.rects[frame]);
        let at = [x as f64 + 0.5, y as f64 + 0.5];
        let k = [self.lens, 0.0, 0.0];
        self.pixel(
            frame,
            lens_model_oracle::radial_unmap(centre, radius, at, k)?,
            1.0,
        )
    }
}

type Frame = Vec<Option<[f64; 3]>>;

impl Stack {
    /// Every frame's distorted pixels, row by row.
    fn render(&self) -> Vec<Frame> {
        let frame = |(f, &(x, y, w, h)): (usize, &Rect)| {
            let row = |py| (0..i64::from(w)).map(move |px| self.distorted(f, x + px, y + py));
            (0..i64::from(h)).flat_map(row).collect()
        };
        self.rects.iter().enumerate().map(frame).collect()
    }
}

#[test]
fn the_vignette_fit_matches() {
    let mut random = Random(313);
    let (mut fitted, mut refused, mut kept) = (0, 0, 0);
    for case in 0..60 {
        let count = 1 + random.below(4);
        let side = [30, 90, 160][case % 3];
        let lens = within(&mut random, 0.6);
        let mut stack = stack(&mut random, count, (side, side), lens, 1.0);
        if case % 10 == 9 {
            // A map with no inverse reaches no other frame.
            *stack.sent.last_mut().expect("a frame") = [0.0; 9];
        }
        let read = |f: usize, x: i64, y: i64| stack.vignetted(f, x, y);
        let (frames, frames_want) = (stack.live(), stack.oracle());
        let text = format!("{case}: {:?}", stack.rects);
        let run = |at: u64| {
            let job = Job::refusing(at);
            let want = align_vignette_oracle::fit(&frames_want, read, JobContext::new(&job));
            let (got, control) = controlled(at, |c| live::fit_vignette(&frames, read, c));
            same_job(&control, &job, &format!("{text} at {at}"));
            let bits = |c: f64, g: f64, n: u64| (bit64(c), bit64(g), n);
            assert_eq!(
                got.as_ref().map(|f| bits(f.coefficient, f.gain, f.samples)),
                want.as_ref()
                    .map(|f| bits(f.coefficient, f.gain, f.samples)),
                "{text} at {at}"
            );
            (want, job.seen.get())
        };
        let (want, seen) = run(0);
        match want {
            Ok(fit) => {
                fitted += 1;
                kept += fit.samples;
                let mine = live::VignetteFit {
                    coefficient: fit.coefficient,
                    gain: fit.gain,
                    samples: fit.samples,
                };
                for &rect in &stack.rects {
                    let radial = live::Radial::of(rect);
                    let radial_want = align_vignette_oracle::Radial::of(rect);
                    for _ in 0..2_000 {
                        let x = rect.0 as f64 + unit(&mut random) * f64::from(rect.2) * 1.5;
                        let y = rect.1 as f64 + unit(&mut random) * f64::from(rect.3) * 1.5;
                        assert_eq!(
                            bit(radial.stops(&mine, x, y)),
                            bit(radial_want.stops(&fit, x, y)),
                            "{rect:?} {mine:?} ({x}, {y})"
                        );
                    }
                }
            }
            Err(_) => refused += 1,
        }
        if seen > 0 {
            for at in cuts(&mut random, seen, 3) {
                assert!(run(at).0.is_err());
            }
        }
    }
    assert!(fitted > 25 && refused > 10 && kept > 200_000);
}

/// The golden-section search settles before the objective's last bits do, so they are compared here.
#[test]
fn the_vignettes_objective_matches() {
    let mut random = Random(317);
    let mut solved = 0;
    for case in 0..4_000 {
        let frames = 2 + random.below(5);
        let samples: Vec<([u32; 2], [f64; 3])> = (0..1 + random.below(300))
            .map(|_| {
                let j = 1 + random.below(frames - 1);
                let pair = [random.below(j) as u32, j as u32];
                let d = within(&mut random, 0.8);
                (pair, [d, unit(&mut random), unit(&mut random)])
            })
            .collect();
        let sample = |&([i, j], [d, ri, rj]): &([u32; 2], [f64; 3])| {
            align_vignette_oracle::Sample { i, j, d, ri, rj }
        };
        let oracle: Vec<_> = samples.iter().map(sample).collect();
        let system = align_vignette_oracle::Exposures::of(&oracle, frames);
        for _ in 0..4 {
            let a = -15.0 / 16.0 + unit(&mut random) * 31.0 / 16.0;
            let job = Job::default();
            let want = system.as_ref().ok().map(|s| {
                s.objective(&oracle, a, JobContext::new(&job))
                    .expect("no cancel")
            });
            assert_eq!(
                live::vignette_objective(&samples, frames, a).map(bit64),
                want.map(bit64),
                "{case}: {frames} {a}"
            );
            solved += u32::from(want.is_some());
        }
    }
    assert!(solved > 15_000);
}

// ------------------------------------------------------- the distortion --

#[test]
fn the_distortion_fit_matches() {
    let mut random = Random(314);
    let (mut fitted, mut refused, mut kept) = (0, 0, 0);
    for case in 0..14 {
        let count = 2 + random.below(2);
        // Sides past 900 take a step of 2, so level 2's search has room.
        let sides = [(960, 300), (200, 160), (910, 360), (90, 40)][case % 4];
        let lens = within(&mut random, 0.03);
        // A registration far off finds no matches.
        let off = if case % 4 == 3 { 90.0 } else { 1.5 };
        let stack = stack(&mut random, count, sides, lens, off);
        let frames = stack.render();
        let read = |f: usize, x: i64, y: i64| {
            let rect = stack.rects[f];
            let at = || (y - rect.1) as usize * rect.2 as usize + (x - rect.0) as usize;
            inside(rect, x, y).then(|| frames[f][at()]).flatten()
        };
        let anchors: Vec<usize> = (0..count).map(|i: usize| i.saturating_sub(1)).collect();
        let (frames, frames_want) = (stack.live(), stack.oracle());
        let text = format!("{case}: {:?} {lens}", stack.rects);
        let run = |at: u64| {
            let job = Job::refusing(at);
            let want =
                align_distortion_oracle::fit(&frames_want, &anchors, read, JobContext::new(&job));
            let (got, control) =
                controlled(at, |c| live::fit_distortion(&frames, &anchors, read, c));
            same_job(&control, &job, &format!("{text} at {at}"));
            let bits = |k: f64, maps: &[[f64; 9]], n: u64, r: f64| {
                let maps: Vec<[u64; 9]> = maps.iter().map(|m| bits64(*m)).collect();
                (bit64(k), maps, n, bit64(r))
            };
            assert_eq!(
                got.map(|f| bits(f.coefficient, &f.maps, f.matches, f.residual)),
                want.as_ref()
                    .map(|f| bits(f.coefficient, &f.maps, f.matches, f.residual))
                    .map_err(String::clone),
                "{text} at {at}"
            );
            (want, job.seen.get())
        };
        let (want, seen) = run(0);
        match want {
            Ok(fit) => {
                fitted += 1;
                kept += fit.matches;
            }
            Err(_) => refused += 1,
        }
        for at in cuts(&mut random, seen, 1) {
            assert!(run(at).0.is_err());
        }
    }
    assert!(
        fitted >= 5 && refused >= 3 && kept > 3_000,
        "{fitted} {refused} {kept}"
    );
}

// ----------------------------------------------------- the registration --

/// A view of the scene in grey bytes through `map`, with a gain, noise and a flat part.
fn view(random: &mut Random, size: (usize, usize), map: &[f64; 9], gain: f64) -> Vec<u8> {
    let (w, h) = size;
    let noise = random.below(3) as f64;
    let flat = random.below(w);
    (0..w * h)
        .map(|i| {
            let (x, y) = ((i % w) as f64 + 0.5, (i / w) as f64 + 0.5);
            let p = align_vignette_oracle::apply(map, x, y).unwrap_or([0.0; 2]);
            let v = 255.0 * gain * scene(1.7 * p[0], 1.7 * p[1]) + within(random, noise);
            if i % w > flat && i / w < h / 5 {
                128
            } else {
                v.round() as u8
            }
        })
        .collect()
}

const IDENTITY: [f64; 9] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];

#[test]
fn features_are_the_same() {
    let mut random = Random(315);
    let mut found = 0;
    for case in 0..40 {
        let size = match case % 5 {
            0 => (1 + random.below(70), 1 + random.below(70)),
            1 => (520 + random.below(60), 130 + random.below(40)),
            _ => (60 + random.below(200), 60 + random.below(200)),
        };
        let mut samples = view(&mut random, size, &IDENTITY, 1.0);
        match case % 8 {
            // Equal strengths and equal neighbours: a pattern that repeats exactly, and flat grey.
            6 => samples.iter_mut().enumerate().for_each(|(i, v)| {
                let (x, y) = (i % size.0, i / size.0);
                *v = if (x / 9 + y / 9).is_multiple_of(2) {
                    40
                } else {
                    200
                };
            }),
            7 => samples.fill(77),
            _ => {}
        }
        let got = live::detect(&samples, size.0, size.1);
        let want = feature_points_oracle::detect(&samples, size.0, size.1);
        assert_eq!(got.len(), want.len(), "{case}: {size:?}");
        for (i, ((place, descriptor), f)) in got.iter().zip(&want).enumerate() {
            let case = format!("{case}: {size:?} feature {i}");
            assert_eq!(bits64(*place), bits64([f.x, f.y]), "{case}");
            assert_eq!(descriptor.map(bit), f.descriptor.map(bit), "{case}");
        }
        found += want.len();
    }
    assert!(found > 8_000);
}

/// The matcher compares distances and RANSAC counts draws, so neither shows its last bits in an answer.
#[test]
fn descriptor_distances_and_draws_match() {
    let mut random = Random(318);
    for _ in 0..200_000 {
        let [a, b] =
            std::array::from_fn(|_| std::array::from_fn(|_| within(&mut random, 3.0) as f32));
        assert_eq!(
            bit(live::feature_distance(&a, &b)),
            bit(feature_register_oracle::distance(&a, &b))
        );
    }
    for n in 24..=2000 {
        for count in (0..=n).step_by(1 + n / 200) {
            assert_eq!(
                live::feature_draws(count, n),
                feature_register_oracle::draws_for(count, n) as u64,
                "{count} of {n}"
            );
        }
    }
}

#[test]
fn a_registration_is_the_same() {
    let mut random = Random(316);
    let (mut registered, mut refused, mut departed) = (0, 0, 0);
    for case in 0..24 {
        let size = (110 + random.below(160), 110 + random.below(120));
        let shift = [
            within(&mut random, 0.3) * size.0 as f64,
            within(&mut random, 0.2) * size.1 as f64,
        ];
        let map = near(&mut random, shift, 1e-4);
        let reference = view(&mut random, size, &IDENTITY, 1.0);
        let floating = if case % 6 == 5 {
            // No picture at all.
            (0..size.0 * size.1).map(|_| random.next() as u8).collect()
        } else {
            view(&mut random, size, &map, 0.9)
        };
        let got = live::register(&floating, &reference, size.0, size.1);
        let want = feature_register_oracle::register(&floating, &reference, size.0, size.1);
        let pairs = |p: &[Pair]| -> Vec<[u64; 4]> {
            p.iter()
                .map(|(p, q)| bits64([p[0], p[1], q[0], q[1]]))
                .collect()
        };
        assert_eq!(
            got.map(|f| (bits64(f.map), pairs(&f.pairs), f.departure.map(bit64))),
            want.as_ref()
                .map(|f| (bits64(f.map), pairs(&f.pairs), f.departure.map(bit64))),
            "{case}: {size:?}"
        );
        match want {
            Some(fit) => {
                registered += 1;
                departed += u32::from(fit.departure.is_some());
            }
            None => refused += 1,
        }
    }
    assert!(
        registered > 12 && departed > 12 && refused >= 3,
        "{registered} {departed} {refused}"
    );
}

#[test]
fn the_registrations_plan_is_the_same() {
    for w in (0..5000).step_by(37).chain([15, 16, 511, 512, 4096, 4097]) {
        for h in [0, 15, 16, 300, 511, 512, 4096, 4097] {
            assert_eq!(
                live::scratch_bytes(w, h),
                feature_register_oracle::scratch_bytes(w, h),
                "{w} {h}"
            );
        }
    }
}
