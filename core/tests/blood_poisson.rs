//! `blood/poisson.blood` against the Rust solver it replaced (`common/poisson_oracle.rs`), bit for
//! bit: the unknowns solved, every value written, the checkpoints polled and the errors, over the
//! shapes healing makes and over random regions, at both stopping rules.

use std::cell::Cell;

use doctored_core::blood::probe;
use doctored_core::job_control::DrJobControl;
use doctored_core::poisson::{sweep_budget, Region};

use crate::poisson_oracle as oracle;
use crate::random_bits::{bit, Random, EDGES};

struct Case {
    name: String,
    w: usize,
    h: usize,
    covered: Vec<bool>,
    usable: Vec<bool>,
    b: Vec<f32>,
}

impl Case {
    fn new(name: &str, w: usize, h: usize, covered: impl Fn(usize, usize) -> bool) -> Case {
        let at = (0..h).flat_map(|y| (0..w).map(move |x| (x, y)));
        Case {
            name: format!("{name} {w}x{h}"),
            w,
            h,
            covered: at.map(|(x, y)| covered(x, y)).collect(),
            usable: vec![true; w * h],
            b: vec![0.0; w * h],
        }
    }

    /// Boundary data in `range`, a step every few pixels.
    fn filled(mut self, random: &mut Random, range: f32) -> Case {
        let mut value = 0.0;
        for b in &mut self.b {
            if random.below(7) == 0 {
                value = (random.unit() - 0.5) * 2.0 * range;
            }
            *b = value + random.unit();
        }
        self
    }

    fn check(&self, precision: bool) {
        self.check_refused_at(precision, u64::MAX);
    }

    /// Both solvers, with every checkpoint from number `refuse_at` on refused.
    fn check_refused_at(&self, precision: bool, refuse_at: u64) -> u64 {
        let (w, h) = (self.w, self.h);
        // Not zero, so a pixel either solver should leave alone shows if it is written.
        let mut want = vec![7.5f32; w * h];
        let seen = Cell::new(0);
        let job = oracle::JobContext {
            seen: &seen,
            refuse_at,
        };
        let (covered, usable) = (&self.covered[..], &self.usable[..]);
        let reference = oracle::Region {
            w,
            h,
            covered,
            usable,
        };
        let side = w.max(h);
        let solve = if precision {
            oracle::solve_membrane_precision
        } else {
            oracle::solve_membrane_with_context
        };
        let expected = solve(&reference, &self.b, side, &mut want, job);
        if refuse_at != u64::MAX {
            return seen.get();
        }

        let region = Region {
            w,
            h,
            covered,
            usable,
        };
        let mut got = vec![7.5f32; w * h];
        let control = DrJobControl::default();
        let answer = probe::membrane(&region, &self.b, side, &mut got, &control, precision);
        let name = &self.name;
        assert_eq!(answer, expected, "{name}, precision {precision}");
        assert_eq!(control.checkpoints(), seen.get(), "{name}: checkpoints");
        for (i, (got, want)) in got.iter().zip(&want).enumerate() {
            assert_eq!(
                bit(*got),
                bit(*want),
                "{name}, precision {precision}, at ({}, {}): {got:?}, not {want:?}",
                i % w,
                i / w
            );
        }
        seen.get()
    }
}

/// The module doc's six geometries, and the small windows each branch of the hierarchy needs.
fn shapes() -> Vec<Case> {
    let mut cases = vec![
        Case::new("block", 161, 161, |x, y| {
            (40..120).contains(&x) && (40..120).contains(&y)
        }),
        Case::new("disc", 161, 161, |x, y| {
            x.abs_diff(80).pow(2) + y.abs_diff(80).pow(2) < 54 * 54
        }),
        Case::new("L", 161, 161, |x, y| {
            (20..140).contains(&x) && (20..140).contains(&y) && (x < 60 || y > 100)
        }),
        Case::new("strip on an edge", 161, 161, |x, _| x < 40),
        Case::new("U on three edges", 161, 161, |x, y| {
            x < 40 || y >= 121 || x >= 121
        }),
        Case::new("frame on all four edges", 161, 161, |x, y| {
            x < 40 || y < 40 || x >= 121 || y >= 121
        }),
        Case::new("covered whole", 70, 41, |_, _| true),
        Case::new("uncovered", 30, 30, |_, _| false),
        Case::new("one pixel", 9, 9, |x, y| (x, y) == (4, 4)),
        Case::new("thin line", 200, 3, |_, y| y == 1),
        Case::new("one row", 50, 1, |x, _| x > 5),
        Case::new("one column", 1, 50, |_, y| y > 5),
        Case::new("one level", 8, 8, |x, y| x > 0 && y > 0),
        Case::new("checks", 64, 64, |x, y| (x / 5 + y / 5) % 2 == 0),
    ];
    // A hole in the layer: unusable pixels, some of them covered, and an island of its own.
    let mut holed = Case::new("holed", 90, 75, |x, y| (10..80).contains(&x) && y > 8);
    for (i, usable) in holed.usable.iter_mut().enumerate() {
        let (x, y) = (i % 90, i / 90);
        *usable = !((30..50).contains(&x) && (20..40).contains(&y)) || (x, y) == (40, 30);
    }
    cases.push(holed);
    cases
}

#[test]
fn every_shape_solves_the_same_at_both_stopping_rules() {
    let mut random = Random(30);
    for case in shapes() {
        for range in [0.3, 255.0] {
            let case = Case {
                name: format!("{} ±{range}", case.name),
                covered: case.covered.clone(),
                usable: case.usable.clone(),
                b: case.b.clone(),
                ..case
            }
            .filled(&mut random, range);
            case.check(false);
            case.check(true);
        }
        // u16 codes, whose gate is absolute.
        let wide = case.filled(&mut random, 65535.0);
        wide.check(false);
        wide.check(true);
    }
}

#[test]
fn random_regions_solve_the_same() {
    let mut random = Random(31);
    for round in 0..300 {
        let (w, h) = (1 + random.below(60), 1 + random.below(60));
        let (cover, use_) = (1 + random.below(20), 2 + random.below(30));
        let mut case = Case::new(&format!("random {round}"), w, h, |_, _| false);
        case.covered.fill_with(|| random.below(20) < cover);
        case.usable.fill_with(|| random.below(use_) > 0);
        let case = case.filled(&mut random, 255.0);
        case.check(round % 2 == 0);
    }
}

#[test]
fn a_large_solve_polls_within_its_passes_the_same() {
    let mut random = Random(32);
    Case::new("large", 401, 397, |x, y| x > 3 && y > 3 && x < 390)
        .filled(&mut random, 255.0)
        .check(false);
}

#[test]
fn data_no_image_holds_ends_the_same() {
    let mut random = Random(33);
    for edge in EDGES {
        let mut case = Case::new(&format!("{edge:?} in the data"), 40, 33, |x, y| {
            (5..35).contains(&x) && (5..28).contains(&y)
        })
        .filled(&mut random, 255.0);
        case.b[5 * 40 + 17] = edge;
        case.b[14 * 40 + 20] = edge;
        case.check(false);
        case.check(true);
    }
}

#[test]
fn a_short_buffer_or_an_empty_window_solves_nothing() {
    let control = DrJobControl::default();
    let flags = [true; 12];
    let mut u = [7.5f32; 12];
    for (w, h, b) in [(0, 5, 12), (4, 0, 12), (4, 3, 11), (usize::MAX, 2, 12)] {
        let region = Region {
            w,
            h,
            covered: &flags,
            usable: &flags,
        };
        let answer = probe::membrane(&region, &[1.0; 12][..b], 4, &mut u, &control, false);
        assert_eq!(answer, Ok(0), "{w} x {h}, b of {b}");
        assert_eq!(u, [7.5; 12]);
    }
}

#[test]
fn a_cancel_at_the_first_checkpoint_writes_nothing() {
    let case = Case::new("cancelled", 40, 40, |x, y| x > 5 && y > 5);
    assert_eq!(case.check_refused_at(false, 1), 1);
    let control = DrJobControl::default();
    control.cancel();
    let region = Region {
        w: 40,
        h: 40,
        covered: &case.covered,
        usable: &case.usable,
    };
    let mut u = vec![7.5f32; 1600];
    let answer = probe::membrane(&region, &case.b, 40, &mut u, &control, false);
    assert_eq!(answer, Err("operation cancelled".into()));
    assert_eq!(control.checkpoints(), 1);
    assert!(u.iter().all(|&v| v == 7.5));
}

#[test]
fn the_budgets_match() {
    for n in [0, 1, 77, 90_000, 32_000_000, usize::MAX / 1000] {
        assert_eq!(sweep_budget(n), oracle::sweep_budget(n));
        assert_eq!(
            probe::membrane_precision_budget(n),
            oracle::precision_sweep_budget(n)
        );
    }
}
