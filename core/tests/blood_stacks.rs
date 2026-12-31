//! Merge to HDR, focus stacking, Focus Area with its hole fill, and the Stack Modes in `blood/` against the
//! Rust they replaced (`common/<module>_oracle.rs`), bit for bit: values, refusals, checkpoints, reports and
//! cancels.

use doctored_core::blood::probe::stacks::{
    self as live, Estimate, FrameRows, FrameSample, Merged, StackMode, StackSample,
};

use crate::kernel_parity::{plane_bits, same_run, size};
use crate::merge_hdr_oracle as merge;
use crate::random_bits::{bit, bit64, bits64, Random, EDGES};
use crate::stack_stat_oracle as stack;
use crate::{focus_area_oracle, focus_stack_oracle, selection_quick_oracle};

fn unit(random: &mut Random) -> f64 {
    (random.next() >> 11) as f64 / (1u64 << 53) as f64
}

/// A bracket held in memory.
struct Bracket {
    size: (u32, u32),
    frames: Vec<Vec<FrameSample>>,
}

impl FrameRows for Bracket {
    fn frames(&self) -> usize {
        self.frames.len()
    }
    fn size(&self) -> (u32, u32) {
        self.size
    }
    fn row(&self, frame: usize, y: u32, out: &mut [FrameSample]) {
        let at = y as usize * self.size.0 as usize;
        out.copy_from_slice(&self.frames[frame][at..at + out.len()]);
    }
}

/// One scene at several exposures, each clipped at white and quantized, with noise, holes, something that
/// moved, and now and then a sample that is not finite. Or two halves of a bracket that hold each other's
/// opposite: their mean leaves nothing but what binary64 rounded, which an f32 then shows whole.
fn bracket(random: &mut Random, size: (u32, u32)) -> (Bracket, Vec<f64>) {
    let frames = 2 + random.below(4);
    let n = size.0 as usize * size.1 as usize;
    let steps = [0.0, 0.5, 1.0, 2.0][random.below(4)];
    let evs: Vec<f64> = (0..frames)
        .map(|k| {
            let jitter = [0.0, unit(random) * 0.2][random.below(2)];
            (k as f64 - 1.0) * steps + jitter
        })
        .collect();
    let scene: Vec<[f32; 3]> = (0..n)
        .map(|_| {
            let level = (random.unit() * 8.0 - 7.0).exp2();
            std::array::from_fn(|_| level * (0.7 + 0.5 * random.unit()))
        })
        .collect();
    let (codes, noise) = (
        [255.0, 65535.0][random.below(2)],
        [0.0, 0.01][random.below(2)],
    );
    let holes = random.below(3);
    if random.below(4) == 0 {
        let alphas: Vec<f32> = (0..n).map(|_| 0.5 + 0.5 * random.unit()).collect();
        let opposed = |k: usize| {
            let sign = [1.0, -1.0][k % 2];
            let sample = |(p, &alpha): (&[f32; 3], &f32)| FrameSample {
                linear: p.map(|v| v * sign),
                level: 0.5,
                alpha,
            };
            scene.iter().zip(&alphas).map(sample).collect()
        };
        let bracket = Bracket {
            size,
            frames: (0..frames).map(opposed).collect(),
        };
        return (bracket, evs);
    }
    let planes = evs
        .iter()
        .map(|ev| {
            let gain = ev.exp2() as f32;
            scene
                .iter()
                .map(|p| {
                    let moved = random.below(12) == 0;
                    let light = p.map(|v| {
                        let v = if moved { random.unit() } else { v * gain };
                        let v = v * (1.0 + noise * (random.unit() - 0.5));
                        (v.min(1.0) * codes).round() / codes
                    });
                    let mut sample = FrameSample {
                        linear: light,
                        level: light[0].max(light[1]).max(light[2]),
                        alpha: 1.0,
                    };
                    if holes > 0 && random.below(6) == 0 {
                        sample.alpha = [0.0, random.unit()][random.below(2)];
                    }
                    if holes > 1 && random.below(30) == 0 {
                        let odd = random.component();
                        match random.below(3) {
                            0 => sample.level = odd,
                            1 => sample.alpha = odd,
                            _ => sample.linear[random.below(3)] = odd,
                        }
                    }
                    sample
                })
                .collect()
        })
        .collect();
    let bracket = Bracket {
        size,
        frames: planes,
    };
    (bracket, evs)
}

#[test]
fn a_level_is_trusted_as_it_was() {
    let mut random = Random(820);
    let levels = (0..=65535).map(|code| code as f32 / 65535.0);
    let near = [0.02f32, 0.10, 0.90, 0.98];
    let near = near.iter().flat_map(|v| [v.next_down(), *v, v.next_up()]);
    let any = (0..3_000_000).map(|_| match random.below(2) {
        0 => f32::from_bits(random.next() as u32),
        _ => random.unit(),
    });
    for level in levels.chain(near).chain(EDGES).chain(any) {
        assert_eq!(
            bit(live::merge_weight(level)),
            bit(merge::weight(level)),
            "{level:?}"
        );
    }
}

#[test]
fn the_exposures_of_a_bracket_match() {
    let mut random = Random(821);
    let mut paired = [0; 2];
    for round in 0..260 {
        // The last few are past the lattice's sample count, so its step is 2.
        let size = match round {
            0..=2 => (700, 400 + 3 * round),
            _ => (1 + random.below(60) as u32, 1 + random.below(40) as u32),
        };
        let (bracket, _) = bracket(&mut random, size);
        let bits_of = |e: Vec<f64>| Ok(e.into_iter().map(bit64).collect::<Vec<_>>());
        let case = format!("{} frames of {size:?}, round {round}", bracket.frames());
        let whole = same_run(
            &mut random,
            &case,
            |control| match live::estimate_evs(&bracket, control)? {
                Estimate::Evs(evs) => Ok(bits_of(evs)),
                Estimate::Unpaired { a, b } => Ok(Err((a, b))),
            },
            |job| match merge::estimate_evs(&bracket, job)? {
                merge::Estimate::Evs(evs) => Ok(bits_of(evs)),
                merge::Estimate::Unpaired { a, b } => Ok(Err((a, b))),
            },
        );
        paired[usize::from(whole.is_some_and(|w| w.is_ok()))] += 1;
    }
    assert!(paired.iter().all(|&n| n > 40), "{paired:?}");
}

type MergeBits = (Vec<[u32; 4]>, [u64; 3], Vec<Option<u64>>);

fn merged_bits(m: Merged) -> MergeBits {
    let sigma = m.noise_sigma.into_iter().map(|s| s.map(bit64)).collect();
    let counts = [m.all_clipped, m.all_dark, m.deghosted];
    (plane_bits(m.pixels), counts, sigma)
}

#[test]
fn a_merge_matches() {
    let mut random = Random(822);
    let (mut met, mut judged) = ([0; 3], 0);
    for round in 0..300 {
        let size = match round {
            0 | 1 => (700, 401),
            _ => (1 + random.below(40) as u32, 1 + random.below(40) as u32),
        };
        let (bracket, evs) = bracket(&mut random, size);
        let reference = random.below(evs.len());
        for deghost in [false, true] {
            let case = format!("{evs:?} against {reference}, {size:?}, {deghost}, round {round}");
            let whole = same_run(
                &mut random,
                &case,
                |control| live::merge(&bracket, &evs, reference, deghost, control).map(merged_bits),
                |job| {
                    let m = merge::merge(&bracket, &evs, reference, deghost, job)?;
                    let sigma = m.noise_sigma.into_iter().map(|s| s.map(bit64)).collect();
                    let counts = [m.all_clipped, m.all_dark, m.deghosted];
                    Ok((plane_bits(m.pixels), counts, sigma))
                },
            )
            .expect("nothing refuses");
            for (total, count) in met.iter_mut().zip(whole.1) {
                *total += count;
            }
            judged += whole.2.iter().flatten().count();
        }
    }
    assert!(met.iter().all(|&n| n > 500), "{met:?}");
    assert!(judged > 200, "{judged}");
    let (bracket, evs) = bracket(&mut random, (3, 3));
    let control = Default::default();
    let refused = live::merge(&bracket, &evs[1..], 0, false, &control).map(merged_bits);
    assert!(refused.is_err_and(|why| why.contains("one exposure value per frame")));
}

/// Each frame's median residual and threshold, which a merge only compares with.
#[test]
fn the_ghost_tests_match() {
    let mut random = Random(830);
    let mut judged = 0;
    for round in 0..200 {
        let size = (10 + random.below(50) as u32, 10 + random.below(50) as u32);
        let (bracket, evs) = bracket(&mut random, size);
        let reference = random.below(evs.len());
        let whole = same_run(
            &mut random,
            &format!("{evs:?} against {reference}, {size:?}, round {round}"),
            |control| {
                let tests = live::ghosts(&bracket, &evs, reference, control)?;
                let numbers = |t: &live::Ghost| [t.median, t.tau, t.sigma].map(bit64);
                let test = |t: &live::Ghost| (t.judged != 0).then(|| numbers(t));
                Ok(tests.iter().map(test).collect::<Vec<_>>())
            },
            |job| {
                let tests = merge::ghosts(&bracket, &evs, reference, job)?;
                let numbers = |t: merge::Ghost| [t.median, t.tau, t.sigma].map(bit64);
                Ok(tests.into_iter().map(|t| t.map(numbers)).collect())
            },
        );
        judged += whole.expect("nothing refuses").iter().flatten().count();
    }
    assert!(judged > 150, "{judged}");
}

/// A stack in memory: straight samples, each frame sharp somewhere else, with holes and equal frames; or
/// one flat colour under soft alphas, whose detail is nothing but what binary64 rounded.
struct Stack {
    size: (u32, u32),
    frames: Vec<Vec<[f32; 4]>>,
}

impl Stack {
    fn new(random: &mut Random, size: (u32, u32), frames: usize) -> Stack {
        let n = size.0 as usize * size.1 as usize;
        let kind = random.below(6);
        let base: Vec<f32> = (0..n).map(|_| random.unit()).collect();
        let planes = (0..frames)
            .map(|k| {
                let (from, to) = (k * n / frames, (k + 1) * n / frames);
                (0..n)
                    .map(|i| {
                        let sharp = (from..to).contains(&i) || kind == 1;
                        let v = if sharp { base[i] } else { 0.5 };
                        let mut p = match kind {
                            0 => [[0.0, 1.0, 0.5][random.below(3)]; 4],
                            2 => std::array::from_fn(|_| random.unit()),
                            3 => [v * 1.5 - 0.2, v, v * v, 1.0],
                            _ => [v, 1.0 - v, v * 0.5, 1.0],
                        };
                        p[3] = match random.below(8) {
                            0 => 0.0,
                            1 => random.unit(),
                            _ => 1.0,
                        };
                        if kind == 4 && i % 7 < 2 {
                            p[3] = 0.0;
                        }
                        if kind == 5 {
                            p = [0.1, 0.7, 0.3, random.unit()];
                        }
                        p
                    })
                    .collect()
            })
            .collect();
        Stack {
            size,
            frames: planes,
        }
    }

    fn read(&self) -> impl Fn(usize, u32, &mut [[f32; 4]]) + Sync + '_ {
        |frame, y, out| {
            let at = y as usize * self.size.0 as usize;
            out.copy_from_slice(&self.frames[frame][at..at + out.len()]);
        }
    }
}

const REC_709: [f32; 3] = [0.2126, 0.7152, 0.0722];

#[test]
fn the_sharpest_frame_matches() {
    let mut random = Random(823);
    for round in 0..260 {
        let most = if round % 40 == 0 { 90 } else { 34 };
        let size = size(&mut random, most);
        let frames = 1 + random.below(4);
        let stack = Stack::new(&mut random, size, frames);
        let (read, luma) = (stack.read(), [REC_709, [1.0, 0.0, 0.0]][random.below(2)]);
        let case = format!("{frames} frames of {size:?}, round {round}");
        same_run(
            &mut random,
            &case,
            |control| live::winners(size, frames, &read, luma, control),
            |job| focus_stack_oracle::winners(size, frames, &read, luma, job),
        );
        same_run(
            &mut random,
            &format!("the score of {case}"),
            |control| {
                let (score, coarse, vote) = live::sharpness(size, &read, luma, control)?;
                let bits: Vec<u32> = score.into_iter().map(bit).collect();
                Ok((bits, coarse, vote))
            },
            |job| {
                let (score, coarse, vote) = focus_stack_oracle::sharpness(size, &read, luma, job)?;
                let bits: Vec<u32> = score.into_iter().map(bit).collect();
                Ok((bits, coarse, vote))
            },
        );
    }
    let nothing = |_: usize, _: u32, _: &mut [[f32; 4]]| {};
    let control = Default::default();
    for (size, frames) in [((0, 4), 1), ((4, 0), 1), ((4, 4), 0), ((4, 4), 256)] {
        let job = crate::job_oracle::Job::default();
        let job = crate::job_oracle::JobContext::new(&job);
        assert_eq!(
            live::winners(size, frames, &nothing, REC_709, &control),
            focus_stack_oracle::winners(size, frames, &nothing, REC_709, job),
            "{size:?} of {frames}"
        );
    }
}

#[test]
fn a_canvas_past_4000_pixels_is_scored_at_wider_radii() {
    let mut random = Random(824);
    let size = (4001, 4000);
    let row: Vec<[f32; 4]> = (0..4001 + 97)
        .map(|_| [random.unit(), random.unit(), random.unit(), 1.0])
        .collect();
    let read = |_: usize, y: u32, out: &mut [[f32; 4]]| {
        let from = y as usize % 97;
        out.copy_from_slice(&row[from..from + out.len()]);
    };
    let control = Default::default();
    let (score, coarse, vote) = live::sharpness(size, &read, REC_709, &control).expect("a score");
    let job = crate::job_oracle::Job::default();
    let job = crate::job_oracle::JobContext::new(&job);
    let want = focus_stack_oracle::sharpness(size, &read, REC_709, job).expect("a score");
    assert_eq!((coarse, vote), (want.1, want.2));
    assert_eq!((coarse, vote), (8, 16));
    let same = score.iter().zip(&want.0).all(|(a, b)| bit(*a) == bit(*b));
    assert!(same, "the score at {size:?}");
}

#[test]
fn a_pyramid_blend_matches() {
    let mut random = Random(825);
    for round in 0..240 {
        let most = if round % 30 == 0 { 150 } else { 70 };
        let size = size(&mut random, most);
        let frames = 1 + random.below(4);
        let stack = Stack::new(&mut random, size, frames);
        let read = stack.read();
        let n = stack.frames[0].len();
        let (kind, wide) = (random.below(4), 1 + random.below(20));
        let mut labels: Vec<u8> = (0..n)
            .map(|i| match kind {
                0 => random.below(frames) as u8,
                1 => 0,
                2 => [(i / wide % frames) as u8, 255][usize::from(i % 50 < 9)],
                _ => (i / wide % frames) as u8,
            })
            .collect();
        if random.below(20) == 0 {
            labels[random.below(n)] = frames as u8;
        }
        let case = format!("{frames} frames of {size:?}, labels {kind}, round {round}");
        same_run(
            &mut random,
            &case,
            |control| live::focus_blend(size, frames, &labels, &read, control).map(plane_bits),
            |job| focus_stack_oracle::blend(size, frames, &labels, &read, job).map(plane_bits),
        );
    }
}

/// A picture with a sharp part, a smooth part, clear stretches and enclosed holes.
fn picture(random: &mut Random, (w, h): (u32, u32)) -> Vec<u8> {
    let kind = random.below(6);
    let (cx, cy) = (
        random.below(w as usize) as i32,
        random.below(h as usize) as i32,
    );
    let reach = 1 + random.below(w.max(h) as usize) as i32;
    let mut rgba = Vec::new();
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let far = (x - cx).pow(2) + (y - cy).pow(2);
            let sharp = far < reach * reach && far > reach * reach / 9;
            let v = match kind {
                0 => 128,
                1 => random.below(256) as u8,
                _ if sharp => random.below(256) as u8,
                2 => (120 + random.below(3)) as u8,
                _ => (100 + (x + y) % 40) as u8,
            };
            let alpha = match random.below(if kind == 5 { 6 } else { 60 }) {
                0 => 0,
                1 => random.below(256) as u8,
                _ => 255,
            };
            rgba.extend([v, v.wrapping_add(9), v / 2, alpha]);
        }
    }
    rgba
}

#[test]
fn a_focus_area_matches() {
    let mut random = Random(826);
    let mut auto = [0; 3];
    for round in 0..420 {
        let most = if round % 60 == 0 { 130 } else { 48 };
        let size = size(&mut random, most);
        let rgba = picture(&mut random, size);
        let range = match random.below(4) {
            0 => None,
            1 => Some([0.0, 100.0, 50.0][random.below(3)]),
            2 => None,
            _ => Some(unit(&mut random) * 100.0),
        };
        let softens = random.below(2) == 0;
        let case = format!("{range:?} of {size:?}, {softens}, round {round}");
        let params = focus_area_oracle::FocusAreaParams {
            range,
            soften_edge: softens,
        };
        let whole = same_run(
            &mut random,
            &case,
            |control| {
                let (mask, range) = live::focus_area(&rgba, size, range, softens, control)?;
                Ok((mask, bit64(range)))
            },
            |job| {
                let (mask, range) = focus_area_oracle::focus_area(&rgba, size, &params, job)?;
                Ok((mask, bit64(range)))
            },
        );
        if let (None, Some((_, used))) = (range, whole) {
            let kind = match f64::from_bits(used) {
                0.0 => 0,
                100.0 => 1,
                _ => 2,
            };
            auto[kind] += 1;
        }
    }
    assert!(auto.iter().all(|&n| n > 10), "{auto:?}");
}

/// The cut, and Otsu's variance and gap, which the mask and the range hide.
#[test]
fn a_focus_areas_threshold_matches() {
    let mut random = Random(831);
    let mut split = 0;
    for _ in 0..40_000 {
        let n = 1 + random.below(300);
        let spread = 1.0 + random.unit() * 16.0;
        let score: Vec<f32> = (0..n)
            .map(|_| match random.below(20) {
                0 => [0.0, 1.0 / 65025.0, 0.25][random.below(3)],
                _ => (-random.unit() * spread).exp2(),
            })
            .collect();
        let rgba: Vec<u8> = (0..n)
            .flat_map(|_| [0, 0, 0, [0, 255, 255, 9][random.below(4)]])
            .collect();
        let range = [None, Some(100.0), Some(unit(&mut random) * 100.0)][random.below(3)];
        let (low, high) = (-11.0 - unit(&mut random), -unit(&mut random));
        let got = live::focus_area_numbers(&rgba, &score, range, [low, high]);
        let cut = focus_area_oracle::threshold(&rgba, &score, range).map_or(0.0, |t| t.1);
        let best = focus_area_oracle::split(&rgba, &score, low, high);
        let (between, _, gap) = best.unwrap_or((0.0, 0, 0.0));
        assert_eq!(
            bits64(got),
            bits64([cut, between, gap]),
            "{score:?}, {range:?}"
        );
        split += usize::from(best.is_some());
    }
    assert!(split > 20_000, "{split}");
}

#[test]
fn a_hole_fill_matches() {
    let mut random = Random(827);
    let mut filled = 0;
    for round in 0..3000 {
        let most = if round % 100 == 0 { 120 } else { 20 };
        let (w, h) = size(&mut random, most);
        let n = w as usize * h as usize;
        let (solid, clear) = (1 + random.below(6), 5 + random.below(60));
        let alpha: Vec<u16> = (0..n)
            .map(|_| match random.below(clear) {
                0 => 0,
                1 => 1 + random.below(65535) as u16,
                _ => 65535,
            })
            .collect();
        let start: Vec<u16> = (0..n)
            .map(|i| match random.below(solid + 1) {
                0 => 0,
                _ => alpha[i],
            })
            .collect();
        let cap = [0, 1, 4, n][random.below(4)];
        let (size, cap_of) = ((w as usize, h as usize), format!("{cap} of {w} × {h}"));
        let whole = same_run(
            &mut random,
            &format!("{cap_of}, round {round}"),
            |control| {
                let mut out = start.clone();
                live::fill_holes_u16(&mut out, size, &alpha, cap, control)?;
                Ok(out)
            },
            |job| {
                let (mut out, mut list) = (start.clone(), Vec::new());
                let at = |i: usize| alpha[i];
                selection_quick_oracle::fill_holes(&mut out, size, &at, cap, &mut list, job)?;
                Ok(out)
            },
        );
        filled += usize::from(whole.is_some_and(|out| out != start));
        let narrow = |v: &Vec<u16>| v.iter().map(|&v| v.to_le_bytes()[1]).collect::<Vec<u8>>();
        let (alpha, start) = (narrow(&alpha), narrow(&start));
        same_run(
            &mut random,
            &format!("{cap_of} in bytes, round {round}"),
            |control| {
                let mut out = start.clone();
                live::fill_holes_u8(&mut out, size, &alpha, cap, control)?;
                Ok(out)
            },
            |job| {
                let (mut out, mut list) = (start.clone(), Vec::new());
                let at = |i: usize| alpha[i];
                selection_quick_oracle::fill_holes(&mut out, size, &at, cap, &mut list, job)?;
                Ok(out)
            },
        );
    }
    assert!(filled > 500, "{filled}");
}

const MODES: [StackMode; 12] = [
    StackMode::Mean,
    StackMode::Median,
    StackMode::Minimum,
    StackMode::Maximum,
    StackMode::Range,
    StackMode::StandardDeviation,
    StackMode::Summation,
    StackMode::Variance,
    StackMode::Entropy,
    StackMode::Kurtosis,
    StackMode::Skewness,
    StackMode::Majority,
];

/// One row of `count` members through every mode, on both sides.
fn same_row<P>(rows: &[P], count: usize, width: usize, case: &str, bits: fn(&P) -> [u32; 4])
where
    P: StackSample + stack::StackSample,
{
    let views: Vec<&[P]> = rows.chunks_exact(width).collect();
    assert_eq!(views.len(), count);
    let mut lent = live::StackScratch::new(count).expect("buffers");
    let mut own = stack::StackScratch::new(count).expect("buffers");
    for mode in MODES {
        let mut out = vec![<P as StackSample>::TRANSPARENT; width];
        let mut want = out.clone();
        let any = live::stack_row(mode, rows, &mut out, &mut lent);
        let covered = stack::stack_row(mode, &views, &mut want, &mut own);
        assert_eq!(any, covered, "{mode:?} of {count}, {case}");
        for (x, (got, want)) in out.iter().zip(&want).enumerate() {
            let column: Vec<[u32; 4]> = views.iter().map(|row| bits(&row[x])).collect();
            assert_eq!(
                bits(got),
                bits(want),
                "{mode:?} of {count}, {case}: {column:x?}"
            );
        }
    }
}

/// Every count of members up to 70 and some past the 256 bins, up to the most layers a file holds, with
/// ties, equal members, one apart from the rest, and members half covered or not at all.
#[test]
fn a_stacks_statistics_match_at_every_count() {
    let mut random = Random(828);
    let counts = (1..=70).chain([100, 127, 128, 129, 255, 256, 257, 300, 511, 1023, 1024]);
    for count in counts {
        let width = if count > 70 { 60 } else { 400 };
        let kinds: Vec<(usize, u16)> = (0..width)
            .map(|_| (random.below(8), random.next() as u16))
            .collect();
        let mut codes: Vec<[u16; 4]> = Vec::new();
        for k in 0..count {
            for &(kind, own) in &kinds {
                let value = |random: &mut Random| match kind {
                    0 => own,
                    1 => own.wrapping_add(random.below(3) as u16),
                    2 => [own, !own][random.below(2)],
                    3 => [own, !own][usize::from(k == 0)],
                    4 => [0, 65535][random.below(2)],
                    5 => (random.below(4) * 13_107) as u16,
                    _ => random.next() as u16,
                };
                let alpha = match (kind, random.below(6)) {
                    (6, 0..=3) => 0,
                    (7, _) => random.below(33_000) as u16,
                    (_, 0) => 0,
                    (_, 1) => [32767, 32768, 1][random.below(3)],
                    (_, 2) => random.next() as u16,
                    _ => 65535,
                };
                let rgb: [u16; 3] = std::array::from_fn(|_| value(&mut random));
                codes.push([rgb[0], rgb[1], rgb[2], alpha]);
            }
        }
        same_row(&codes, count, width, "16 bits", |p| p.map(u32::from));
        let bytes: Vec<[u8; 4]> = codes
            .iter()
            .map(|p| p.map(|v| v.to_le_bytes()[1]))
            .collect();
        same_row(&bytes, count, width, "8 bits", |p| p.map(u32::from));
        let floats: Vec<[f32; 4]> = codes
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let mut p = p.map(|v| f32::from(v) / 65535.0);
                match (i % width) % 5 {
                    // Light past white and below 0.
                    0 => (0..3).for_each(|c| p[c] = p[c] * 9000.0 - 20.0),
                    // The values no document stores.
                    1 if random.below(count * 2) == 0 => {
                        p[random.below(4)] = EDGES[random.below(EDGES.len())];
                    }
                    2 => (0..3).for_each(|c| p[c] = if p[c] < 0.5 { -0.0 } else { 0.0 }),
                    _ => {}
                }
                p
            })
            .collect();
        same_row(&floats, count, width, "float", |p| p.map(bit));
        for x in 0..width {
            let column = floats.iter().skip(x).step_by(width);
            let members: Vec<[f64; 4]> = column
                .filter(|p| p[3] > 0.0)
                .map(|p| p.map(f64::from))
                .collect();
            for mode in MODES {
                let got = live::stack_real(mode, members.clone());
                let (mut own, mut order) = (members.clone(), Vec::new());
                let want = crate::stack_moments_oracle::real_statistic(mode, &mut own, &mut order);
                assert_eq!(bits64(got), bits64(want), "{mode:?} of {members:?}");
            }
        }
    }
}

#[test]
fn a_stacks_extent_matches() {
    let mut random = Random(829);
    let mut none = 0;
    for _ in 0..300_000 {
        let rects: Vec<(i32, i32, u32, u32)> = (0..random.below(5))
            .map(|_| {
                let mut place = || match random.below(8) {
                    0 => i32::MIN,
                    1 => i32::MAX,
                    _ => random.below(9000) as i32 - 4000,
                };
                let (x, y) = (place(), place());
                let mut side = || match random.below(12) {
                    0 => 0,
                    1 => u32::MAX,
                    _ => random.below(9000) as u32,
                };
                (x, y, side(), side())
            })
            .collect();
        let want = stack::union_extent(rects.iter().copied());
        let got = doctored_core::stack_stat::union_extent(rects.iter().copied());
        assert_eq!(got, want, "{rects:?}");
        none += usize::from(want.is_none());
    }
    assert!((30_000..250_000).contains(&none), "{none}");
}
