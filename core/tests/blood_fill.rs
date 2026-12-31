//! Content-Aware Fill's kernels in `blood/patchmatch.blood`, `blood/patchmatch_nnf.blood`,
//! `blood/inpaint_exemplar.blood` and `blood/inpaint_em.blood`, against the Rust they replaced
//! (`common/<module>_oracle.rs`), bit for bit: the finished window, and what it hides, the whole field with its
//! distances and its streams after every sweep, every vote, the start and the numbers its order rests on.

use doctored_core::blood::probe_fill::{self as live, Ask, Cell, Window};
use doctored_core::spot_heal_type::{SpotHealType, SHIPPED};

use crate::inpaint_em_oracle::{self as em, Caller};
use crate::inpaint_exemplar_oracle as exemplar;
use crate::inpaint_sample_oracle::Sample;
use crate::job_oracle::{Job, JobContext};
use crate::kernel_parity::same_run;
use crate::patchmatch_nnf_oracle::Nnf;
use crate::patchmatch_oracle::{self as patchmatch, Plane};
use crate::random_bits::{bit, bit64, bits, Random};

/// A sample type on both sides.
pub trait Kind: Cell + Sample + Sync {
    /// A sample of about `unit` of the full scale.
    fn of(random: &mut Random, unit: f32) -> Self;
    fn key(self) -> u32;
}

impl Kind for u8 {
    fn of(_: &mut Random, unit: f32) -> u8 {
        (unit * 255.0).round() as u8
    }
    fn key(self) -> u32 {
        u32::from(self)
    }
}

impl Kind for f32 {
    /// A 16-bit code, or a float document's: past the scale and between the codes.
    fn of(random: &mut Random, unit: f32) -> f32 {
        match random.0 % 3 {
            0 => (unit * 65535.0).round(),
            1 => unit * 65535.0,
            _ => (unit * 1.3 - 0.1) * 65535.0,
        }
    }
    fn key(self) -> u32 {
        bit(self)
    }
}

pub fn keys<S: Kind>(plane: Vec<S>) -> Vec<u32> {
    plane.into_iter().map(Kind::key).collect()
}

/// A picture: stripes, a ramp, a flat field, noise, a checker or a line across a ramp, a little noise over some.
fn picture<S: Kind>(random: &mut Random, (w, h): (usize, usize), c: usize) -> Vec<S> {
    let kind = random.below(7);
    let period = 2 + random.below(9);
    let grain = [0.0, 0.0, 0.02, 0.2][random.below(4)];
    let slant = random.below(4);
    let mut out = Vec::with_capacity(w * h * c);
    // One draw a plane decides how its codes are made.
    let codes = random.next();
    for y in 0..h {
        for x in 0..w {
            let along = x + slant * y / 2;
            for k in 0..c {
                let base = match kind {
                    0 => 0.2 + 0.5 * (along / period % 2) as f32,
                    1 => (x as f32 + 0.3 * (k * y) as f32) / (w + h) as f32,
                    2 => 0.4,
                    3 => random.unit(),
                    4 => 0.1 + 0.7 * ((x / period + y / period) % 2) as f32,
                    5 if along % (w / 2 + 1) < 3 => 0.9,
                    _ => 0.3 + 0.2 * (y as f32 / h as f32),
                };
                let v = (base + grain * (random.unit() - 0.5)).clamp(0.0, 1.0);
                out.push(S::of(&mut Random(codes), v));
            }
        }
    }
    out
}

/// A hole and the pixels of real colour around it, in a shape a fill meets.
fn masks(random: &mut Random, (w, h): (usize, usize)) -> (Vec<bool>, Vec<bool>) {
    let n = w * h;
    let (cx, cy) = (random.below(w), random.below(h));
    let (rx, ry) = (1 + random.below(w / 3 + 1), 1 + random.below(h / 3 + 1));
    let shape = random.below(9);
    let edge = 1 + random.below(14);
    let hole: Vec<bool> = (0..n)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let (dx, dy) = (x.abs_diff(cx), y.abs_diff(cy));
            match shape {
                0..=2 => dx <= rx && dy <= ry,
                3 | 4 => (dx * dx) * (ry * ry) + (dy * dy) * (rx * rx) <= rx * rx * ry * ry,
                // A scratch from corner to corner.
                5 => (x * h).abs_diff(y * w) <= 2 * w.max(h),
                // A border around the picture.
                6 => x < edge || y < edge || x + edge >= w || y + edge >= h,
                // Two strips in opposite corners, a line joining them along the edge.
                7 => x < edge || x + edge >= w || y == 0,
                _ => x.min(w - 1 - x) + y.min(h - 1 - y) < 2 * edge,
            }
        })
        .collect();
    let mut data: Vec<bool> = hole.iter().map(|h| !*h).collect();
    // Another component's hole, or a transparent corner.
    if random.below(3) == 0 {
        let (left, top) = (random.below(w), random.below(h));
        let (across, down) = (random.below(w / 3 + 1), random.below(h / 3 + 1));
        for (i, data) in data.iter_mut().enumerate() {
            let (x, y) = (i % w, i / w);
            *data &= x < left || x >= left + across || y < top || y >= top + down;
        }
    }
    (hole, data)
}

pub fn window<S: Kind>(random: &mut Random, c: usize, most: usize) -> Window<S> {
    let side = |random: &mut Random| match random.below(5) {
        0 => 7 + random.below(25),
        _ => 30 + random.below(most - 30),
    };
    let (w, h) = (side(random), side(random));
    let rgb = picture(random, (w, h), c);
    let (hole, data) = masks(random, (w, h));
    let eligibility = (random.below(4) == 0).then(|| {
        let (x0, y0) = (random.below(w / 2), random.below(h / 2));
        let allowed = |i: usize| i % w >= x0 && i / w >= y0;
        (0..w * h).map(allowed).collect()
    });
    Window {
        w,
        h,
        c,
        rgb,
        hole,
        data,
        eligibility,
    }
}

pub fn plane<S: Copy, const C: usize>(window: &Window<S>) -> Plane<S, C> {
    assert_eq!(window.c, C);
    Plane {
        w: window.w,
        h: window.h,
        rgb: window.rgb.clone(),
        hole: window.hole.clone(),
        data: window.data.clone(),
        eligibility: window.eligibility.clone(),
    }
}

/// What a case is, for a message.
pub fn told<S>(window: &Window<S>) -> String {
    let hole = window.hole.iter().filter(|h| **h).count();
    format!("{}x{}x{}, {hole} px", window.w, window.h, window.c)
}

/// The distance to a hole's contour, from the oracle.
pub fn distance<S>(window: &Window<S>) -> Vec<f32> {
    let job = Job::default();
    em::hole_distance(&window.hole, window.w, window.h, JobContext::new(&job)).expect("no cancel")
}

type Filled = Option<(Vec<u32>, Vec<u8>)>;

fn fill<S: Kind, const C: usize>(random: &mut Random, window: &Window<S>, case: &str) -> Filled {
    let ring = [0.0, 21.0, 33.7, 90.0][random.below(4)];
    let (seed, lift) = (random.next(), [0, 0, 1, 2][random.below(4)]);
    let content_aware = random.below(2) == 0;
    let sdf = (random.below(2) == 0).then(|| distance(window));
    let case = format!("{case}: {}, ring {ring}, lift {lift}", told(window));
    let caller = [Caller::SpotHeal, Caller::Fill][usize::from(content_aware)];
    same_run(
        random,
        &case,
        |control| {
            let ask = Ask {
                kind: SpotHealType::ContentAware,
                params: SHIPPED,
                solid: None,
                ring,
                seed,
                sdf: sdf.clone(),
                fill: content_aware,
                lift,
            };
            S::synthesize(window.clone(), ask, control).map(|(rgb, region)| (keys(rgb), region))
        },
        |job| {
            let plane = plane::<S, C>(window);
            let most = 1_000_000;
            em::inpaint_plane(plane, ring, seed, sdf.clone(), caller, lift, most, job)
                .map(|(rgb, region)| (keys(rgb), region))
        },
    )
}

fn fills<S: Kind, const C: usize>(random: &mut Random, cases: usize) {
    let (mut filled, mut refused) = (0, 0);
    for case in 0..cases {
        let window = window::<S>(random, C, 150);
        match fill::<S, C>(random, &window, &case.to_string()) {
            Some((rgb, _)) => filled += u32::from(rgb != keys(window.rgb)),
            None => refused += 1,
        }
    }
    let seen = format!("{filled} filled, {refused} refused");
    assert!(filled as usize > cases / 2 && refused > 0, "{seen}");
}

#[test]
fn a_byte_fill_is_the_same() {
    fills::<u8, 3>(&mut Random(1201), 240);
}

#[test]
fn a_native_fill_is_the_same() {
    fills::<f32, 3>(&mut Random(1202), 160);
}

#[test]
fn an_ink_fill_is_the_same() {
    fills::<f32, 4>(&mut Random(1203), 100);
}

/// A sample no picture should hold: nothing of it may turn a search another way.
#[test]
fn a_fill_beside_odd_samples_is_the_same() {
    let mut random = Random(1204);
    for case in 0..80 {
        let mut window = window::<f32>(&mut random, 3, 70);
        let odd = [f32::NAN, f32::INFINITY, -1e30, -0.0, 1e-40, 3e38];
        for _ in 0..4 {
            let at = random.below(window.rgb.len());
            window.rgb[at] = odd[random.below(odd.len())];
        }
        fill::<f32, 3>(&mut random, &window, &format!("odd {case}"));
    }
}

/// Past a million sources the draws come from every other one.
#[test]
fn a_fill_among_a_million_sources_is_the_same() {
    let mut random = Random(1206);
    let (w, h) = (1_100, 1_020);
    let at = |i: usize| (i % w).abs_diff(500) <= 12 && (i / w).abs_diff(480) <= 9;
    let hole: Vec<bool> = (0..w * h).map(at).collect();
    let window = Window::<u8> {
        w,
        h,
        c: 3,
        rgb: (0..w * h * 3).map(|_| random.below(256) as u8).collect(),
        data: hole.iter().map(|h| !*h).collect(),
        hole,
        eligibility: None,
    };
    let ask = Ask {
        kind: SpotHealType::ContentAware,
        params: SHIPPED,
        solid: None,
        ring: 900.0,
        seed: 5,
        sdf: None,
        fill: false,
        lift: 0,
    };
    let got = u8::synthesize(window.clone(), ask, &Default::default());
    let job = Job::default();
    let (plane, job) = (plane::<u8, 3>(&window), JobContext::new(&job));
    let want = em::inpaint_plane(plane, 900.0, 5, None, Caller::SpotHeal, 0, 1_000_000, job);
    assert!(want.is_ok());
    assert!(got == want);
}

#[test]
fn a_fill_refuses_the_same() {
    let mut random = Random(1205);
    // A box under four patches wide that a lift cannot reduce, with more than a megapixel to search.
    let (w, h) = (28, 36_000);
    let n = w * h;
    let narrow = Window::<u8> {
        w,
        h,
        c: 3,
        rgb: vec![90; n * 3],
        hole: vec![true; n],
        data: vec![false; n],
        eligibility: None,
    };
    let job = Job::default();
    for content_aware in [false, true] {
        let ask = Ask {
            kind: SpotHealType::ContentAware,
            params: SHIPPED,
            solid: None,
            ring: 21.0,
            seed: 1,
            sdf: None,
            fill: content_aware,
            lift: 1,
        };
        let got = u8::synthesize(narrow.clone(), ask, &Default::default());
        let caller = [Caller::SpotHeal, Caller::Fill][usize::from(content_aware)];
        let (plane, job) = (plane::<u8, 3>(&narrow), JobContext::new(&job));
        let want = em::inpaint_plane(plane, 21.0, 1, None, caller, 1, 1_000_000, job);
        assert!(want.as_ref().is_err_and(|e| e.contains("1008000 pixels")));
        assert_eq!(got, want);
    }
    // Nothing around the hole, a band thinner than a patch, and a mask that leaves no patch.
    let said = std::cell::RefCell::new(std::collections::BTreeSet::new());
    for case in 0..60 {
        let mut window = window::<u8>(&mut random, 3, 60);
        let band = random.below(7);
        for i in 0..window.hole.len() {
            let (x, y) = (i % window.w, i / window.w);
            let inside = x.min(window.w - 1 - x).min(y).min(window.h - 1 - y) >= band;
            window.hole[i] = inside;
            window.data[i] = !inside && case % 3 > 0;
        }
        let ask = |sdf| Ask {
            kind: SpotHealType::ContentAware,
            params: SHIPPED,
            solid: None,
            ring: 21.0,
            seed: 1,
            sdf,
            fill: case % 2 == 0,
            lift: 0,
        };
        let caller = [Caller::Fill, Caller::SpotHeal][case % 2];
        let answer = same_run(
            &mut random,
            &format!("refusal {case}"),
            |control| u8::synthesize(window.clone(), ask(None), control),
            |job| {
                let plane = plane::<u8, 3>(&window);
                let out = em::inpaint_plane(plane, 21.0, 1, None, caller, 0, 1_000_000, job);
                if let Err(e) = &out {
                    said.borrow_mut().insert(e.clone());
                }
                out
            },
        );
        assert!(answer.is_none(), "{case}");
    }
    // The two sentences for each caller, one for the mask, and the cancels'.
    assert_eq!(said.borrow().len(), 6, "{said:?}");
}

// ----------------------------------------------------------- the search --

/// A log of a field: the offsets and distances of every stage, the streams each sweep left and the votes.
type Moves = (Vec<[i32; 2]>, Vec<u64>, Vec<u64>, Vec<u32>);

/// The oracle's field, run and logged as `blood/patchmatch_nnf.blood`'s `trace`.
fn traced<S: Kind, const C: usize>(
    mut window: Plane<S, C>,
    seed: u64,
    searches: u32,
    alone: bool,
    job: JobContext<'_>,
) -> Result<Moves, String> {
    let mut log = Vec::new();
    let mut above = None;
    if !alone {
        let level = patchmatch::reduce(&window, job)?;
        let sources = patchmatch::sources(&level.data, level.w, level.h, job)?;
        above = Nnf::new(&level, sources, seed, 1, None, job)?;
        if let Some(field) = above.as_mut() {
            field.logging = true;
            field.note();
            log.append(&mut field.log);
        }
    }
    let sources = patchmatch::sources(&window.data, window.w, window.h, job)?;
    let (mut left, mut votes) = (Vec::new(), Vec::new());
    if let Some(mut nnf) = Nnf::new(&window, sources, seed, 0, above.as_ref(), job)? {
        nnf.logging = true;
        nnf.note();
        let hole = Plane::<S, C>::indices(&window.hole);
        for k in 0..searches {
            if k == 1 {
                nnf.cool();
            }
            nnf.search(&window, job)?;
            let mut voted = vec![[S::default(); C]; hole.len()];
            nnf.vote(&window, &hole, &mut voted, job)?;
            for (colour, &p) in voted.iter().zip(&hole) {
                window.rgb[p as usize * C..p as usize * C + C].copy_from_slice(colour);
            }
            votes.extend(voted.into_iter().flatten().map(Kind::key));
        }
        log.append(&mut nnf.log);
        left = nnf.left;
    } else {
        // The live trace counts nothing when there is no field.
        log.clear();
    }
    let off = log
        .iter()
        .flat_map(|(off, _)| off.iter().map(|o| [o.0, o.1]));
    let dist = log
        .iter()
        .flat_map(|(_, dist)| dist.iter().map(|d| bit64(*d)));
    Ok((off.collect(), dist.collect(), left, votes))
}

fn searches<S: Kind, const C: usize>(random: &mut Random, cases: usize) {
    let mut settled = 0;
    for case in 0..cases {
        let window = window::<S>(random, C, 80);
        let (seed, rounds) = (random.next(), 1 + random.below(3) as u32);
        let alone = random.below(3) == 0;
        let answer = same_run(
            random,
            &format!("{case}: {}, {rounds} searches", told(&window)),
            |control| {
                let trace = S::trace(window.clone(), seed, rounds, alone, control)?;
                let dist = trace.dist.into_iter().map(bit64).collect();
                let vote = |v: &[f32; 4]| -> Vec<u32> {
                    v[..C].iter().map(|&v| S::filtered(v).key()).collect()
                };
                let votes = trace.votes.iter().flat_map(vote).collect();
                Ok((trace.off, dist, trace.left, votes))
            },
            |job| traced(plane::<S, C>(&window), seed, rounds, alone, job),
        );
        let (off, ..) = answer.expect("nothing refuses");
        settled += off.len();
    }
    assert!(settled > 8_000 * cases, "{settled} in {cases}");
}

#[test]
fn a_byte_search_moves_the_same_field() {
    searches::<u8, 3>(&mut Random(1211), 60);
}

#[test]
fn a_native_search_moves_the_same_field() {
    searches::<f32, 3>(&mut Random(1212), 60);
}

#[test]
fn an_ink_search_moves_the_same_field() {
    searches::<f32, 4>(&mut Random(1213), 40);
}

// ------------------------------------------------ the pyramid, the start --

fn steps<S: Kind, const C: usize>(random: &mut Random, cases: usize) {
    for case in 0..cases {
        let window = window::<S>(random, C, 60);
        let number = |plane: &[S]| -> Vec<u32> { plane.iter().map(|v| bit(v.number())).collect() };
        same_run(
            random,
            &format!("{case}: {}", told(&window)),
            |control| {
                let step = S::step(window.clone(), control)?;
                let float = |plane: Vec<f32>| -> Vec<u32> { plane.into_iter().map(bit).collect() };
                Ok((
                    float(step.coarse),
                    step.masks,
                    float(step.band),
                    keys(step.rgb),
                ))
            },
            |job| {
                let mut fine = plane::<S, C>(&window);
                let coarse = patchmatch::reduce(&fine, job)?;
                let mut masks = [&coarse.hole[..], &coarse.data].concat();
                let all = vec![true; coarse.data.len()];
                masks.extend(coarse.eligibility.as_ref().unwrap_or(&all));
                let band = patchmatch::coarse_band(&coarse, &fine, job)?;
                patchmatch::prolongate(&coarse, &mut fine, job)?;
                Ok((number(&coarse.rgb), masks, number(&band), keys(fine.rgb)))
            },
        );
    }
}

#[test]
fn a_pyramid_steps_the_same() {
    let mut random = Random(1221);
    steps::<u8, 3>(&mut random, 150);
    steps::<f32, 3>(&mut random, 150);
    steps::<f32, 4>(&mut random, 80);
}

#[test]
fn a_pyramid_is_scheduled_the_same() {
    let mut random = Random(1222);
    let (mut deeper, mut stopped, mut long) = (0, 0, 0);
    for _ in 0..6_000 {
        let (w, h) = (8 + random.below(130), 8 + random.below(130));
        let (x0, y0) = (random.below(w), random.below(h));
        let (x1, y1) = (x0 + random.below(w - x0), y0 + random.below(h - y0));
        let empty = random.below(50) == 0;
        let hole: Vec<bool> = (0..w * h)
            .map(|i| {
                let (x, y) = (i % w, i / w);
                !empty && x >= x0 && x <= x1 && y >= y0 && y <= y1
            })
            .collect();
        let searched = random.below(9);
        let got = live::schedule(w, h, &hole, searched);
        let plane = Plane::<u8, 3> {
            w,
            h,
            rgb: Vec::new(),
            data: Vec::new(),
            hole,
            eligibility: None,
        };
        let want = (
            patchmatch::should_coarsen(&plane),
            patchmatch::coarsenable(&plane),
            patchmatch::coarsest_iterations(&plane, searched),
        );
        assert_eq!(got, want, "{w}x{h}: {x0} {y0} {x1} {y1}, {searched}");
        deeper += u32::from(want.0);
        stopped += u32::from(want.1 && !want.0);
        long += u32::from(want.2 > 10);
    }
    let seen = format!("{deeper} {stopped} {long}");
    assert!(deeper > 1_000 && stopped > 300 && long > 300, "{seen}");
}

fn starts<S: Kind, const C: usize>(random: &mut Random, cases: usize) {
    for case in 0..cases {
        let window = window::<S>(random, C, 60);
        let sdf = distance(&window);
        // The onion peel, an exemplar start its bound refuses, and one it admits.
        let targets = [0, 1, 1_000_000, 1_000_000][random.below(4)];
        let ring = [21.0, 40.0][random.below(2)];
        same_run(
            random,
            &format!("{case}: {}, {targets}", told(&window)),
            |control| S::start(window.clone(), &sdf, ring, targets, control).map(keys),
            |job| {
                let mut plane = plane::<S, C>(&window);
                let (sources, valid) = em::build_sources(&plane, &sdf, ring, job)?;
                let fallback = em::mean_colour(&plane, &valid);
                if targets > 0 {
                    exemplar::exemplar_start(&mut plane, &sources, &sdf, fallback, targets, job)?;
                } else {
                    patchmatch::onion_peel(&mut plane, &sdf, fallback, job)?;
                }
                Ok(keys(plane.rgb))
            },
        );
    }
}

#[test]
fn a_coarsest_level_starts_the_same() {
    let mut random = Random(1223);
    starts::<u8, 3>(&mut random, 100);
    starts::<f32, 3>(&mut random, 100);
    starts::<f32, 4>(&mut random, 60);
}

fn fronts<S: Kind, const C: usize>(random: &mut Random, cases: usize) -> usize {
    let mut on = 0;
    for case in 0..cases {
        let window = window::<S>(random, C, 60);
        let plane = plane::<S, C>(&window);
        // Some of the hole copied already, at the confidence of its steps.
        let share = random.below(4);
        let filled: Vec<bool> = (0..window.hole.len())
            .map(|i| window.data[i] || (window.hole[i] && random.below(4) < share))
            .collect();
        let conf: Vec<f32> = filled
            .iter()
            .zip(&window.hole)
            .map(|(f, h)| match (f, h) {
                (false, _) => 0.0,
                (true, true) => random.unit(),
                (true, false) => 1.0,
            })
            .collect();
        let got = S::front(&window, &filled, &conf);
        for (i, got) in got.into_iter().enumerate() {
            let want = exemplar::priority(&plane, &filled, &conf, i);
            on += usize::from(want.is_some());
            let want = want.map_or([f32::NAN; 2], |(p, c)| [p, c]);
            assert_eq!(
                bits(got),
                bits(want),
                "{case}: {}, pixel {i}",
                told(&window)
            );
        }
    }
    on
}

#[test]
fn a_front_is_ordered_the_same() {
    let mut random = Random(1224);
    let on = fronts::<u8, 3>(&mut random, 60)
        + fronts::<f32, 3>(&mut random, 60)
        + fronts::<f32, 4>(&mut random, 40);
    assert!(on > 20_000, "{on}");
}

fn numbers<const C: usize>(random: &mut Random, cases: usize) -> [usize; 2] {
    let mut seen = [0; 2];
    for case in 0..cases {
        let window = window::<f32>(random, C, 60);
        let plane = plane::<f32, C>(&window);
        for _ in 0..300 {
            let mut origin = |past: usize| {
                let x = random.below(window.w - 6 + 2 * past) as i64 - past as i64;
                let y = random.below(window.h - 6 + 2 * past) as i64 - past as i64;
                [x, y]
            };
            let (target, source) = (origin(3), origin(0));
            let mut near =
                |c: i64, side: usize| (c - 7 + random.below(15) as i64).clamp(0, side as i64 - 7);
            let used = [near(source[0], window.w), near(source[1], window.h)];
            let shift = [random.below(41) as i64 - 20, random.below(41) as i64 - 20];
            let (d, repeat) = live::exemplar_numbers(&window, [target, source, used, shift]);
            let pair = |p: [i64; 2]| (p[0], p[1]);
            let far = f64::INFINITY;
            let known = &window.data;
            let want = exemplar::known_distance(&plane, known, pair(target), pair(source), far);
            let case = format!("{case}: {} {target:?} {source:?} {used:?}", told(&window));
            assert_eq!(bit64(d), bit64(want), "{case}");
            seen[0] += usize::from(want > 0.0);
            // The guard with the one earlier copy, at an offset `shift` from this one's.
            let copies = exemplar::Copies {
                uses: vec![(pair(used), pair(shift))],
                near: vec![vec![0]; window.w * window.h],
                compared: Default::default(),
            };
            let refused = copies.refuses(&plane, pair(source), (0, 0));
            if shift == [0, 0] {
                continue;
            }
            let want = copies.compared.get();
            let two = |v: Option<(f64, f64)>| v.map(|(a, b)| (bit64(a), bit64(b)));
            assert_eq!(two(repeat), two(want), "{case} {shift:?}");
            seen[1] += usize::from(refused);
        }
    }
    seen
}

#[test]
fn a_copy_is_judged_by_the_same_numbers() {
    let mut random = Random(1225);
    let [apart, refused] = numbers::<3>(&mut random, 80);
    assert!(apart > 10_000 && refused > 500, "{apart} {refused}");
    numbers::<4>(&mut random, 40);
}
