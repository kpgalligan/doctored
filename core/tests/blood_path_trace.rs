//! Make Work Path's tracer in `blood/path_trace.blood` and `blood/path_fit.blood` against the Rust they replaced
//! (`common/<module>_oracle.rs`), bit for bit: the path, and in binary64 what its four decimals hide: every contour's
//! points and every fitted anchor, with the refusals, the checkpoints, the reports and the cancels.

use doctored_core::blood::probe_paths as live;

use crate::job_oracle::{Job, JobContext};
use crate::kernel_parity::same_run;
use crate::path_inputs::{point_bits, shape, unit, Reach, ShapeBits, EDGES};
use crate::path_trace_oracle as oracle;
use crate::random_bits::Random;

/// A coverage plane to trace: a shape's own, soft discs, blocks, saddles, noise, single pixels, a slope across the
/// half level, or codes about it.
fn plane(random: &mut Random, (w, h): (u32, u32)) -> Vec<u16> {
    let kind = random.below(9);
    if kind < 3 {
        let mut shape = shape(random, f64::from(w.max(h)), Reach::Canvas, 4, false);
        shape.ops = None;
        let anti_alias = kind > 0;
        let control = doctored_core::job_control::DrJobControl::default();
        return live::coverage(&shape, (0, 0), (w, h), anti_alias, &control).unwrap();
    }
    let center = [unit(random) * f64::from(w), unit(random) * f64::from(h)];
    let radius = unit(random) * f64::from(w.max(h)) * 0.6;
    let soft = [0.5, 1.0, 6.0][random.below(3)];
    let turn = unit(random) * std::f64::consts::TAU;
    let block = 1 + random.below(6) as u32;
    let at = |random: &mut Random, x: u32, y: u32| -> u16 {
        let (dx, dy) = (
            f64::from(x) + 0.5 - center[0],
            f64::from(y) + 0.5 - center[1],
        );
        let share = match kind {
            3 => 0.5 - (dx.hypot(dy) - radius) / soft,
            // A ring with a hole in it.
            4 => 0.5 - ((dx.hypot(dy) - radius).abs() - radius * 0.3) / soft,
            5 => f64::from((x / block + y / block) % 2),
            6 => 0.5 + (dx * turn.cos() + dy * turn.sin()) / 20.0,
            7 => return [0, 32766, 32767, 32768, 32769, 65535][random.below(6)],
            _ => {
                return if random.below(9) == 0 {
                    random.next() as u16
                } else {
                    0
                }
            }
        };
        (share.clamp(0.0, 1.0) * 65535.0) as u16
    };
    (0..w * h).map(|i| at(random, i % w, i / w)).collect()
}

type Parts = (Vec<Vec<[u64; 2]>>, Vec<[u64; 2]>);

/// What the path's four decimals hide: each contour's points and each anchor's three, as they were fitted.
fn wanted_parts(plane: &[u16], size: (u32, u32), tolerance: f64) -> Result<Parts, String> {
    let mut contours = Vec::new();
    let mut anchors = Vec::new();
    let job = Job::default();
    oracle::trace(
        plane,
        size.0,
        size.1,
        tolerance,
        JobContext::new(&job),
        |ring| {
            contours.push(point_bits(ring));
            let none = Job::default();
            let fitted = oracle::subpath(ring, tolerance, JobContext::new(&none)).unwrap();
            for a in fitted.iter().flat_map(|s| &s.anchors) {
                anchors.extend(point_bits(&[a.point, a.handle_in, a.handle_out]));
            }
        },
    )?;
    Ok((contours, anchors))
}

#[test]
fn a_traced_plane_matches() {
    let mut random = Random(1430);
    let (mut points, mut anchors, mut smooth, mut refused) = (0, 0, 0, 0);
    for case in 0..5_000 {
        let most = if case % 10 == 0 { 220 } else { 60 };
        let size = (1 + random.below(most) as u32, 1 + random.below(most) as u32);
        let plane = plane(&mut random, size);
        let tolerance = [0.25, 1.0, 2.0, 64.0, 0.25 + unit(&mut random) * 5.0][random.below(5)];
        let case = format!("case {case}: {size:?} at {tolerance}");
        let whole = same_run(
            &mut random,
            &case,
            |control| live::trace(&plane, size, tolerance, control).map(|s| ShapeBits::from(&s)),
            |job| {
                let traced = oracle::trace(&plane, size.0, size.1, tolerance, job, |_| {});
                traced.map(|s| ShapeBits::from(&s))
            },
        );
        if whole.is_none() {
            // Noise at the tightest tolerance can pass the anchors' cap.
            refused += 1;
            continue;
        }
        let (contours, fitted) = wanted_parts(&plane, size, tolerance).unwrap();
        let got = live::contours(&plane, size, tolerance).unwrap();
        let got: Vec<_> = got.iter().map(|ring| point_bits(ring)).collect();
        assert!(got == contours, "{case}: contours");
        let got = point_bits(&live::traced(&plane, size, tolerance).unwrap());
        assert!(got == fitted, "{case}: the fitted anchors");
        points += contours.iter().map(Vec::len).sum::<usize>();
        anchors += fitted.len() / 3;
        let control = doctored_core::job_control::DrJobControl::default();
        let path = live::trace(&plane, size, tolerance, &control).unwrap();
        let all = path.subpaths.iter().flat_map(|s| &s.anchors);
        smooth += all.filter(|a| a.smooth).count();
    }
    let seen = format!("{points} {anchors} {smooth} {refused}");
    assert!(
        points > 1_500_000 && anchors > 100_000 && smooth > 10_000 && refused < 20,
        "{seen}"
    );
}

#[test]
fn a_trace_is_refused_alike() {
    let mut random = Random(1431);
    let mut refuses = |plane: &[u16], size: (u32, u32), tolerance: f64, why: &str| {
        let answer = same_run(
            &mut random,
            why,
            |control| live::trace(plane, size, tolerance, control).map(|s| ShapeBits::from(&s)),
            |job| {
                let traced = oracle::trace(plane, size.0, size.1, tolerance, job, |_| {});
                traced.map(|s| ShapeBits::from(&s))
            },
        );
        assert!(answer.is_none(), "{why}");
        let job = Job::default();
        let job = JobContext::new(&job);
        let want = oracle::trace(plane, size.0, size.1, tolerance, job, |_| {}).unwrap_err();
        assert!(want.contains(why), "{want}");
    };
    for tolerance in EDGES {
        if !(0.25..=64.0).contains(&tolerance) {
            refuses(&[0; 4], (2, 2), tolerance, "between 0.25 and 64 pixels");
        }
    }
    refuses(&[0; 4], (3, 2), 1.0, "does not match its dimensions");
    refuses(&[], (0, 2), 1.0, "pixel limit");
    // Blocks of three pixels by their thousands, each a loop past the tolerance.
    let (w, h) = (300u32, 300u32);
    let block = |i: u32| {
        if i % w % 4 < 3 && i / w % 4 < 3 {
            65535
        } else {
            0
        }
    };
    let blocks: Vec<u16> = (0..w * h).map(block).collect();
    refuses(&blocks, (w, h), 0.25, "4096 subpaths");
    // Single pixels, four points each: too many to follow.
    let (w, h) = (1_500u32, 1_500u32);
    let dot = |i: u32| {
        if (i % w).is_multiple_of(2) && (i / w).is_multiple_of(2) {
            65535
        } else {
            0
        }
    };
    let dots: Vec<u16> = (0..w * h).map(dot).collect();
    refuses(&dots, (w, h), 2.0, "too intricate");
}
