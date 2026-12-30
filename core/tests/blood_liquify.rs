//! Liquify's field, dabs and render in `blood/` against the Rust they replaced (`common/liquify_oracle.rs`), bit
//! for bit: nodes, pixels, refusals, checkpoints, reports and cancels.

use doctored_core::blood::probe::ops::{self as live, Field, Stroke};

use crate::blood_detail::{picture, range, range_of};
use crate::blood_ops::image;
use crate::job_oracle::{Job, JobContext};
use crate::kernel_parity::{plane_bits, same_run, size};
use crate::liquify_oracle::{LinearUnit, LiquifyField, LiquifyStroke, LiquifyTool};
use crate::random_bits::{bit, bits, bits64, Random};

fn unit(random: &mut Random) -> f64 {
    (random.next() >> 11) as f64 / (1u64 << 53) as f64
}

fn stroke(random: &mut Random, (w, h): (u32, u32)) -> Stroke {
    let share = |random: &mut Random| match random.below(5) {
        0 => 0.0,
        1 => 1.0,
        _ => unit(random),
    };
    let largest = f64::from(w.max(h)) * 1.5;
    let count = 1 + random.below(5);
    let mut points: Vec<[f64; 2]> = Vec::new();
    for _ in 0..count {
        let point = match (random.below(8), points.last()) {
            // A dwell, a whole-pixel step, and a point far outside.
            (0, Some(last)) => *last,
            (1, Some(last)) => [last[0] + 3.0, last[1]],
            (2, _) => [-40.0, f64::from(h) + 25.0],
            _ => [
                (unit(random) * 1.4 - 0.2) * f64::from(w),
                (unit(random) * 1.4 - 0.2) * f64::from(h),
            ],
        };
        points.push(point);
    }
    Stroke {
        tool: random.below(8),
        size: match random.below(4) {
            0 => [1.0, 2.0, 9.0][random.below(3)],
            _ => 1.0 + unit(random) * largest.min(90.0),
        },
        strength: share(random),
        density: share(random),
        continued: random.below(3) == 0,
        points,
    }
}

fn oracle(stroke: &Stroke) -> LiquifyStroke {
    LiquifyStroke {
        tool: [
            LiquifyTool::ForwardWarp,
            LiquifyTool::Pucker,
            LiquifyTool::Bloat,
            LiquifyTool::TwirlClockwise,
            LiquifyTool::TwirlCounterclockwise,
            LiquifyTool::Reconstruct,
            LiquifyTool::Freeze,
            LiquifyTool::Thaw,
        ][stroke.tool],
        size: stroke.size,
        strength: stroke.strength,
        density: stroke.density,
        continued: stroke.continued,
        points: stroke.points.clone(),
    }
}

type Nodes = (Vec<[u32; 2]>, Vec<u32>);

fn nodes(displacement: &[[f32; 2]], freeze: &[f32]) -> Nodes {
    let moved = displacement.iter().map(|d| bits(*d)).collect();
    (moved, freeze.iter().map(|v| bit(*v)).collect())
}

/// Both sides' fields after `strokes`, held to each other.
fn fields(random: &mut Random, size: (u32, u32), strokes: &[Stroke]) -> (Field, LiquifyField) {
    let wanted: Vec<LiquifyStroke> = strokes.iter().map(oracle).collect();
    // What a cancelled or refused job had done by then is part of the answer.
    same_run(
        random,
        &format!("{strokes:?} over {size:?}"),
        |job| {
            let mut field = Field::new(size)?;
            let answer = field.apply(strokes, job);
            let (displacement, freeze) = field.nodes();
            Ok((answer, nodes(displacement, freeze)))
        },
        |job| {
            let mut field = LiquifyField::new(size)?;
            let answer = field.apply(&wanted, job);
            Ok((answer, nodes(&field.displacement, &field.freeze)))
        },
    );
    let control = doctored_core::job_control::DrJobControl::default();
    let job = Job::default();
    let mut live = Field::new(size).expect("a field");
    let mut want = LiquifyField::new(size).expect("a field");
    assert_eq!(
        live.apply(strokes, &control),
        want.apply(&wanted, JobContext::new(&job))
    );
    assert_eq!(live.is_identity(), want.is_identity());
    (live, want)
}

/// A plane, now and then one whose grid is coarser than its pixels.
fn plane_size(random: &mut Random, case: usize) -> (u32, u32) {
    match random.below(12) {
        0 => (
            2049 + random.below(4000) as u32,
            1 + random.below(24) as u32,
        ),
        1 => (
            1 + random.below(24) as u32,
            2049 + random.below(4000) as u32,
        ),
        _ => size(random, [10, 50, 140][case % 3]),
    }
}

struct Squared;

impl LinearUnit for Squared {
    fn linear(&self, encoded: [f32; 3]) -> [f32; 3] {
        encoded.map(|v| v * v)
    }
    fn encoded(&self, linear: [f32; 3]) -> [f32; 3] {
        linear.map(f32::sqrt)
    }
}

fn rect(random: &mut Random, (w, h): (u32, u32)) -> (u32, u32, u32, u32) {
    let mut below = |n: u32| random.below(n as usize) as u32;
    match below(10) {
        0 => (0, 0, w, h),
        1 => (1, 0, w, h),
        2 => (0, 0, 0, h),
        _ => {
            let (x, y) = (below(w), below(h));
            (x, y, 1 + below(w - x), 1 + below(h - y))
        }
    }
}

#[test]
fn a_field_and_its_render_match() {
    let mut random = Random(740);
    let mut moved = 0;
    for case in 0..1_200 {
        let size = plane_size(&mut random, case);
        let strokes: Vec<Stroke> = (0..1 + random.below(5))
            .map(|_| stroke(&mut random, size))
            .collect();
        let (live, want) = fields(&mut random, size, &strokes);
        moved += usize::from(!live.is_identity());

        // The plane itself, or a picture of it at another size.
        let of = if random.below(2) == 0 {
            size
        } else {
            crate::kernel_parity::size(&mut random, 90)
        };
        let plane = picture(&mut random, of);
        let visible = range_of(&mut random, &plane);
        let linear = visible.is_none() && random.below(3) == 0;
        let part = rect(&mut random, of);
        same_run(
            &mut random,
            &format!("{part:?} of {of:?} through {size:?} in {visible:?}, linear {linear}"),
            |job| {
                live.render((&plane, of), part, visible, linear, job)
                    .map(plane_bits)
            },
            |job| {
                let linear: Option<&dyn LinearUnit> = if linear { Some(&Squared) } else { None };
                want.render(|i| plane[i], of, part, &range(visible), linear, job)
                    .map(plane_bits)
            },
        );

        let img = image(&mut random, of);
        let same = random.below(9) > 0;
        let previous = image(&mut random, if same { of } else { (3, 200) });
        let previous = (random.below(3) > 0).then_some(&previous);
        assert!(
            live.render_bytes(&img, previous, part) == want.render_rgba8(&img, previous, part),
            "bytes {part:?} of {of:?} through {size:?}, over another {}",
            previous.is_some()
        );
        assert_eq!(live.freeze(of), want.freeze(of), "freeze at {of:?}");
    }
    assert!(moved > 700, "{moved}");
}

/// A ramp whose 0 is where one pushed column reads, at an alpha of each row's own: what binary64 rounded in
/// summing the taps is all that column holds.
#[test]
fn a_render_about_zero_matches() {
    let mut random = Random(744);
    let visible = Some(([-1000.0; 3], [1000.0; 3]));
    let mut kept = 0;
    for _ in 0..500 {
        let (w, h) = (24 + random.below(40) as u32, 6 + random.below(20) as u32);
        let push = Stroke {
            tool: 0,
            size: 400.0,
            strength: 1.0,
            density: 1.0,
            continued: false,
            points: vec![[12.0, 3.0], [12.0 + unit(&mut random) * 7.0, 3.0]],
        };
        let (live, want) = fields(&mut random, (w, h), &[push]);
        let column = w / 2;
        let moved = f64::from(live.nodes().0[column as usize][0]);
        let zero = f64::from(column) + 0.5 + moved;
        let slope = 0.1 + unit(&mut random) * 3.0;
        let alphas: Vec<f32> = (0..h).map(|_| 0.05 + random.unit() * 0.9).collect();
        let plane: Vec<[f32; 4]> = (0..w * h)
            .map(|i| {
                let v = ((f64::from(i % w) + 0.5 - zero) * slope) as f32;
                [v, -v, v, alphas[(i / w) as usize]]
            })
            .collect();
        let made = same_run(
            &mut random,
            &format!("a ramp of {slope} over {w} by {h}, pushed {moved}"),
            |job| {
                live.render((&plane, (w, h)), (0, 0, w, h), visible, false, job)
                    .map(plane_bits)
            },
            |job| {
                let (rect, range) = ((0, 0, w, h), range(visible));
                want.render(|i| plane[i], (w, h), rect, &range, None, job)
                    .map(plane_bits)
            },
        );
        let made = made.expect("a render");
        kept += usize::from(f32::from_bits(made[column as usize][0]).abs() < 1e-5);
    }
    assert!(kept > 300, "{kept}");
}

/// What the nodes and the coverage round away, on fields the strokes made.
#[test]
fn the_field_numbers_match() {
    let mut random = Random(741);
    let mut stays = 0;
    for case in 0..1_500 {
        let size = plane_size(&mut random, case);
        let strokes: Vec<Stroke> = (0..3).map(|_| stroke(&mut random, size)).collect();
        let (live, want) = fields(&mut random, size, &strokes);
        let cell = f64::from(size.0.max(size.1).div_ceil(2048));
        let columns = size.0.div_ceil(cell as u32) as usize;
        let rows = size.1.div_ceil(cell as u32) as usize;
        for _ in 0..300 {
            let mut by = stroke(&mut random, size);
            by.tool = random.below(5);
            let node = (random.below(columns), random.below(rows));
            let near = |random: &mut Random, k: usize| {
                (k as f64 + 0.5) * cell + (unit(random) - 0.5) * by.size
            };
            let dab = [
                near(&mut random, node.0),
                near(&mut random, node.1),
                unit(&mut random) * 20.0 - 10.0,
                [0.0, unit(&mut random) * 20.0 - 10.0][random.below(2)],
                [1.0, unit(&mut random)][random.below(2)],
            ];
            let point = [
                (unit(&mut random) * 1.6 - 0.3) * f64::from(size.0),
                (unit(&mut random) * 1.6 - 0.3) * f64::from(size.1),
            ];
            let got = live.numbers(&by, dab, node, point);
            let expected = want.numbers(&oracle(&by), dab, node, point);
            stays += usize::from(expected[3].is_nan());
            assert_eq!(
                bits64(got),
                bits64(expected),
                "{by:?} with {dab:?} at node {node:?}, and {point:?}, of {size:?}"
            );
        }
    }
    assert!(stays > 20_000 && stays < 400_000, "{stays}");
}

#[test]
fn a_strokes_work_matches() {
    let mut random = Random(742);
    for _ in 0..200_000 {
        let size = (
            1 + random.below(30_000) as u32,
            1 + random.below(30_000) as u32,
        );
        let mut stroke = stroke(&mut random, size);
        stroke.size = [1.0, 5000.0, 1.0 + unit(&mut random) * 4999.0][random.below(3)];
        assert_eq!(
            live::stroke_work(size, &stroke),
            LiquifyField::work_of(size, &oracle(&stroke)),
            "{stroke:?} over {size:?}"
        );
    }
}

/// A list past the limit keeps the strokes before the one that is refused.
#[test]
fn a_refused_stroke_changes_nothing_more() {
    let mut random = Random(743);
    let size = (2048, 2048);
    let mut first = stroke(&mut random, (40, 40));
    (first.tool, first.strength, first.density) = (0, 1.0, 0.5);
    first.points = vec![[10.0, 10.0], [30.0, 24.0]];
    let far = Stroke {
        tool: 1,
        size: 5000.0,
        points: vec![[1000.0, 1000.0]; 260],
        ..first.clone()
    };
    let (live, want) = fields(&mut random, size, &[first, far]);
    assert!(!live.is_identity() && !want.is_identity());
}
