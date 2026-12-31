//! Panorama's cut, gains and seams in `blood/` against the Rust they replaced
//! (`common/<module>_oracle.rs`), bit for bit: values, the cut's whole flow, refusals, checkpoints, reports and
//! cancels.

use doctored_core::blood::probe::stacks::{self as live, CutGrid};

use crate::job_oracle::{Job, JobContext};
use crate::kernel_parity::{same_run, size};
use crate::panorama_seam_oracle::SeamPreference;
use crate::random_bits::{bit, bits, bits64, Random};
use crate::{graph_cut_oracle, panorama_gain_oracle, panorama_seam_oracle};

/// A grid to cut: capacities of one value, of two or three, small, any, or huge; few or many fixed pixels.
fn grid(random: &mut Random, (w, h): (u32, u32)) -> CutGrid {
    let n = w as usize * h as usize;
    let kind = random.below(7);
    let one = random.below(5) as u32;
    let capacity = |random: &mut Random| match kind {
        0 => one,
        1 => random.below(2) as u32,
        2 => 7 * random.below(3) as u32,
        3 => random.below(9) as u32,
        4 => random.next() as u32,
        5 => [0, u32::MAX, u32::MAX / 2, u32::MAX / 2 + 1, 1][random.below(5)],
        _ => random.below(4096) as u32,
    };
    let (held, bare) = ([0, 3, 10, 60][random.below(4)], random.below(4) == 0);
    let fixed = |random: &mut Random, i: usize| {
        let (x, y) = (i % w as usize, i / w as usize);
        // A seam's grid: one side fixed at the left, the other at the right.
        if kind == 6 && (x == 0 || x + 1 == w as usize) {
            return Some(x > 0);
        }
        (random.below(100) < held).then(|| (x + y) % 2 == 0)
    };
    CutGrid {
        width: w as usize,
        height: h as usize,
        fixed: (0..n).map(|i| fixed(random, i)).collect(),
        unary: (0..n)
            .map(|_| {
                let costs = [capacity(random), capacity(random)];
                if bare && random.below(3) > 0 {
                    [0; 2]
                } else {
                    costs
                }
            })
            .collect(),
        right: (0..n).map(|_| capacity(random)).collect(),
        down: (0..n).map(|_| capacity(random)).collect(),
    }
}

/// A node as the flow left it: its capacities, the terminal's, its stamp and distance, its parent and flags.
type State = ([u32; 4], i64, u32, u32, u8, bool, bool);

fn cut_live(
    grid: &CutGrid,
    control: &doctored_core::job_control::DrJobControl,
) -> Result<(Vec<bool>, Vec<State>), String> {
    let (sides, nodes) = live::min_cut(grid, control)?;
    let state = nodes
        .iter()
        .map(|n| {
            let flags = (n.sink != 0, n.active != 0);
            (n.cap, n.tr, n.ts, n.dist, n.parent, flags.0, flags.1)
        })
        .collect();
    Ok((sides, state))
}

fn cut_oracle(grid: &CutGrid, job: JobContext) -> Result<(Vec<bool>, Vec<State>), String> {
    let (sides, f) = graph_cut_oracle::min_cut_with_context(grid, job)?;
    assert!(f.queue.is_empty() && f.orphans.is_empty() && (f.w, f.h) == (grid.width, grid.height));
    let state = (0..sides.len())
        .map(|i| {
            let tree = (f.parent[i], f.sink[i], f.active[i]);
            (
                f.cap[i], f.tr[i], f.ts[i], f.dist[i], tree.0, tree.1, tree.2,
            )
        })
        .collect();
    Ok((sides, state))
}

/// The labelling, and every node's residual capacities, tree, parent, stamp and distance: with many equal
/// capacities several cuts are least, and only the same visits in the same order leave the same state.
#[test]
fn a_least_cut_and_its_flow_match() {
    let mut random = Random(840);
    let (mut mixed, mut deepest) = (0, 0);
    for round in 0..9000 {
        let most = match round % 300 {
            0 => 120,
            1..=9 => 40,
            _ => 9,
        };
        let size = size(&mut random, most);
        let grid = grid(&mut random, size);
        let case = format!("{size:?}, round {round}");
        let whole = same_run(
            &mut random,
            &case,
            |control| cut_live(&grid, control),
            |job| cut_oracle(&grid, job),
        );
        let (sides, state) = whole.expect("nothing refuses");
        mixed += usize::from(sides.contains(&true) && sides.contains(&false));
        deepest = state.iter().map(|s| s.3).max().unwrap_or(0).max(deepest);
    }
    assert!(mixed > 3000, "{mixed}");
    assert!(deepest > 30, "{deepest}");
}

/// Every labelling problem of a 2 × 2 grid with capacities 0 to 2 on one link after another: the ties.
#[test]
fn every_small_cut_matches() {
    let control = Default::default();
    let fixed = [None, Some(false), Some(true)];
    let mut met = 0;
    for code in 0..3usize.pow(4) * 3usize.pow(8) {
        let digit = |k: u32| code / 3usize.pow(k) % 3;
        // An eighth of them, spread over every digit.
        if (0..12).map(digit).sum::<usize>() % 8 != 3 {
            continue;
        }
        let v = |k: u32| digit(k) as u32;
        let grid = CutGrid {
            width: 2,
            height: 2,
            fixed: (0..4).map(|k| fixed[digit(k)]).collect(),
            unary: vec![[v(4), 1], [1, v(5)], [v(6), 0], [0, v(7)]],
            right: vec![v(8), 9, v(9), 9],
            down: vec![v(10), v(11), 9, 9],
        };
        let job = Job::default();
        assert_eq!(
            cut_live(&grid, &control),
            cut_oracle(&grid, JobContext::new(&job)),
            "{grid:?}"
        );
        met += 1;
    }
    assert!(met > 50_000, "{met}");
    let short = CutGrid {
        width: 2,
        height: 2,
        ..CutGrid::default()
    };
    let job = Job::default();
    assert_eq!(
        cut_live(&short, &control),
        cut_oracle(&short, JobContext::new(&job))
    );
}

/// Frames laid across a canvas with overlaps: one picture at different exposures, holes, soft edges.
struct Strip {
    size: (u32, u32),
    frames: Vec<Vec<[f32; 4]>>,
}

impl Strip {
    fn new(random: &mut Random, size: (u32, u32)) -> Strip {
        let count = 1 + random.below(4);
        let (w, h) = (size.0 as usize, size.1 as usize);
        let kind = random.below(5);
        let flat = random.unit() * 0.8 + 0.1;
        let base: Vec<[f32; 3]> = (0..w * h)
            .map(|_| match kind {
                0 => [flat; 3],
                1 => std::array::from_fn(|_| (random.below(3) as f32) * 0.3 + 0.1),
                _ => random.components::<3>().map(|v| v.clamp(0.0, 1.0)),
            })
            .collect();
        let step = (w / count).max(1);
        let frames = (0..count)
            .map(|k| {
                let gain = if kind == 0 {
                    1.0
                } else {
                    0.7 + 0.6 * random.unit()
                };
                let (from, to) = match random.below(5) {
                    0 => (0, w),
                    1 => (w, w),
                    _ => (k * step, (k + 2) * step + random.below(4)),
                };
                let soft = random.below(3);
                (0..w * h)
                    .map(|i| {
                        let (x, y) = (i % w, i / w);
                        if x < from || x >= to || (soft == 2 && (x * 7 + y * 3) % 11 == 0) {
                            return [random.unit(), 0.0, 1.0, 0.0];
                        }
                        let [r, g, b] = base[i].map(|v| v * gain);
                        let edge = x == from || x + 1 == to;
                        let alpha = [1.0, random.unit()][usize::from(soft == 1 && edge)];
                        [r, g, b, alpha]
                    })
                    .collect()
            })
            .collect();
        Strip { size, frames }
    }

    fn read(&self) -> impl Fn(usize, u32, &mut [[f32; 4]]) + Sync + '_ {
        |frame, y, out| {
            let at = y as usize * self.size.0 as usize;
            out.copy_from_slice(&self.frames[frame][at..at + out.len()]);
        }
    }
}

fn wide(gains: Vec<[f64; 3]>) -> Vec<[u64; 3]> {
    gains.into_iter().map(bits64).collect()
}

#[test]
fn the_gains_match() {
    let mut random = Random(841);
    let mut moved = 0;
    for round in 0..1500 {
        let most = if round % 100 == 0 { 90 } else { 24 };
        let size = size(&mut random, most);
        let strip = Strip::new(&mut random, size);
        let (read, frames) = (strip.read(), strip.frames.len());
        let whole = same_run(
            &mut random,
            &format!("{frames} frames of {size:?}, round {round}"),
            |control| {
                let gains = live::gains(size, frames, &read, control)?;
                Ok(wide(gains))
            },
            |job| {
                let gains = panorama_gain_oracle::gains(size, frames, &read, job)?;
                Ok(wide(gains))
            },
        );
        let one = 1.0f64.to_bits();
        moved += usize::from(whole.is_some_and(|g| g.iter().flatten().any(|&v| v != one)));
        let gain: [f32; 3] = random.components();
        let (mut row, mut want) = (strip.frames[0].clone(), strip.frames[0].clone());
        live::gained(gain, &mut row);
        panorama_gain_oracle::gained(gain, &mut want);
        assert!(row.iter().zip(&want).all(|(a, b)| bits(*a) == bits(*b)));
    }
    assert!(moved > 500, "{moved}");
}

#[test]
fn an_analysis_step_matches() {
    let mut random = Random(842);
    let sizes = [
        (0, 0),
        (1, 1),
        (2048, 2048),
        (2049, 2048),
        (300_000, 300_000),
    ];
    let any = (0..200_000).map(|_| {
        let most = [300_000, 9000][random.below(2)];
        let mut side = || 1 + random.below(most) as u32;
        (side(), side())
    });
    for size in sizes.into_iter().chain(any) {
        assert_eq!(
            live::analysis_step(size),
            panorama_seam_oracle::analysis_step(size),
            "{size:?}"
        );
    }
}

#[test]
fn the_seams_match() {
    let mut random = Random(843);
    let preferences = [
        SeamPreference::Centre,
        SeamPreference::Upper,
        SeamPreference::Lower,
    ];
    let mut shared = 0;
    for round in 0..900 {
        let most = if round % 90 == 0 { 100 } else { 26 };
        let size = size(&mut random, most);
        let strip = Strip::new(&mut random, size);
        let (read, frames) = (strip.read(), strip.frames.len());
        let luma = [[0.2126, 0.7152, 0.0722], [1.0, 0.0, 0.0]][random.below(2)];
        for (place, preference) in preferences.into_iter().enumerate() {
            let whole = same_run(
                &mut random,
                &format!("{frames} frames of {size:?}, {preference:?}, round {round}"),
                |control| live::seams(size, frames, &read, luma, place, control),
                |job| panorama_seam_oracle::seams(size, frames, &read, luma, preference, job),
            );
            let labels = whole.expect("nothing refuses");
            shared += usize::from(labels.contains(&0) && labels.contains(&1));
        }
    }
    assert!(shared > 500, "{shared}");
}

/// The blocks' mean colours and every cost of a cut, which the labels hide: a mean of opposed colours leaves
/// nothing but what binary64 rounded.
#[test]
fn a_seams_blocks_and_costs_match() {
    let mut random = Random(845);
    let mut met = 0;
    for round in 0..4000 {
        let most = if round % 100 == 0 { 60 } else { 18 };
        let size = size(&mut random, most);
        let n = size.0 as usize * size.1 as usize;
        let (step, opposed) = (1 + random.below(5), random.below(2) == 0);
        let frame: Vec<[f32; 4]> = (0..n)
            .map(|i| {
                let sign = [1.0, -1.0][(i % size.0 as usize) % 2];
                let [r, g, b] = random.components();
                let flat = [0.1 * sign, 0.7 * sign, 0.3 * sign];
                let [r, g, b] = if opposed { flat } else { [r, g, b] };
                let alpha = [1.0, 0.0, random.unit(), random.component()][random.below(4)];
                [r, g, b, alpha]
            })
            .collect();
        let read = |_: usize, y: u32, out: &mut [[f32; 4]]| {
            let at = y as usize * size.0 as usize;
            out.copy_from_slice(&frame[at..at + out.len()]);
        };
        let luma = [0.2126, 0.7152, 0.0722];
        let grid = |step: usize| panorama_seam_oracle::Grid {
            step,
            w: size.0 as usize,
            h: size.1 as usize,
            gw: (size.0 as usize).div_ceil(step),
            gh: (size.1 as usize).div_ceil(step),
            luma,
        };
        let colours = |c: Vec<[f32; 3]>| c.into_iter().map(bits).collect::<Vec<_>>();
        same_run(
            &mut random,
            &format!("{size:?} in blocks of {step}, round {round}"),
            |control| {
                let (covered, colour) = live::seam_blocks(size, step, &read, control)?;
                Ok((covered, colours(colour)))
            },
            |job| {
                let grid = grid(step);
                let (covered, colour) = panorama_seam_oracle::frame_blocks(grid, 0, &read, job)?;
                Ok((covered, colours(colour)))
            },
        );
        let meeting = live::Meeting {
            size,
            label: (0..n).map(|_| [0, 1, 255][random.below(3)]).collect(),
            composite: (0..n).map(|_| random.components()).collect(),
            covered: (0..n).map(|_| random.below(3) > 0).collect(),
            colour: (0..n).map(|_| random.components()).collect(),
        };
        let place = random.below(3);
        let preference = [
            SeamPreference::Centre,
            SeamPreference::Upper,
            SeamPreference::Lower,
        ][place];
        let floats = |v: Vec<f32>| v.into_iter().map(bit).collect::<Vec<_>>();
        let whole = same_run(
            &mut random,
            &format!("a cut of {size:?}, {preference:?}, round {round}"),
            |control| {
                let costs = live::seam_costs(&meeting, luma, place, control)?;
                Ok(costs.map(|c| {
                    let planes = [c.energy, c.d_p, c.d_k].map(floats);
                    (c.at, planes, format!("{:?}", c.cut))
                }))
            },
            |job| {
                let of = &meeting;
                let costs = panorama_seam_oracle::costs(
                    grid(1),
                    &of.label,
                    &of.composite,
                    &of.covered,
                    &of.colour,
                    preference,
                    job,
                )?;
                Ok(costs.map(|c| {
                    let planes = [c.energy, c.d_p, c.d_k].map(floats);
                    (c.at, planes, format!("{:?}", c.cut))
                }))
            },
        );
        met += usize::from(whole.is_some_and(|w| w.is_some()));
    }
    assert!(met > 3000, "{met}");
}

/// A canvas past the analysis grid's cap, whose blocks are 2 pixels a side.
#[test]
fn a_seam_over_blocks_of_two_pixels_matches() {
    let mut random = Random(844);
    let size = (4100, 1031);
    let noise: Vec<[f32; 3]> = (0..4100 + 61).map(|_| random.components()).collect();
    let read = |frame: usize, y: u32, out: &mut [[f32; 4]]| {
        let from = y as usize % 61;
        for (x, p) in out.iter_mut().enumerate() {
            let inside = if frame == 0 {
                x < 2700
            } else {
                x >= 1301 + y as usize / 9
            };
            let [r, g, b] = noise[from + x].map(|v| if v.is_finite() { v } else { 0.5 });
            let lift = 0.02 * frame as f32 * (x % 5) as f32;
            *p = [r + lift, g, b, f32::from(u8::from(inside))];
        }
    };
    let luma = [0.2126, 0.7152, 0.0722];
    assert_eq!(live::analysis_step(size), 2);
    let control = Default::default();
    let got = live::seams(size, 2, &read, luma, 2, &control).expect("seams");
    let job = Job::default();
    let lower = SeamPreference::Lower;
    let want = panorama_seam_oracle::seams(size, 2, &read, luma, lower, JobContext::new(&job));
    assert!(got == want.expect("seams"));
    assert!(got.contains(&0) && got.contains(&1));
    let gains = live::gains(size, 2, &read, &control).expect("gains");
    let job = Job::default();
    let want = panorama_gain_oracle::gains(size, 2, &read, JobContext::new(&job)).expect("gains");
    assert_eq!(wide(gains), wide(want));
}
