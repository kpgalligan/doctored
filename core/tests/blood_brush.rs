//! The brush kernels in `blood/brush_*.blood` and `paint_mode.blood`, and what they call (`rng`,
//! `adjust_curves`, `sampling_gaussian`, `layer_rect`, `pattern_tile`, the ellipse and the segment
//! distance), against the Rust they replaced (`common/<module>_oracle.rs`), bit for bit: values,
//! checkpoints, reports and cancels. `blood_retouch.rs` has the retouch kernels.

use std::sync::Arc;
use std::time::Duration;

use doctored_core::blood::probe::brush as live;
use doctored_core::brush_coverage::{band_bound, footprint, BrushRequest};
use doctored_core::job_control::DrJobControl;
use serde_json::{json, Value};

use crate::job_oracle::{Job, JobContext};
use crate::random_bits::{bit, bit64, bits, bits64, Random};
use crate::{
    adjust_curves_oracle, brush_colour_oracle, brush_coverage_oracle, brush_dual_oracle,
    brush_dynamics_oracle, brush_texture_oracle, layer_rect_oracle, paint_mode_oracle,
    pattern_tile_oracle, rng_oracle, sampling_gaussian_oracle,
};

/// In [0, 1), 53 bits.
fn unit(random: &mut Random) -> f64 {
    (random.next() >> 11) as f64 / (1u64 << 53) as f64
}

/// A setting in 0…1: an end, a whole hundredth or any value.
fn setting(random: &mut Random) -> f64 {
    match random.below(6) {
        0 => 0.0,
        1 => 1.0,
        2 | 3 => random.below(101) as f64 / 100.0,
        _ => unit(random),
    }
}

/// One of `values`, drawn after they are.
fn pick<T: Copy, const N: usize>(values: [T; N], random: &mut Random) -> T {
    values[random.below(N)]
}

/// Any f64: a component widened, a value in ±`scale`, or raw bits.
fn any(random: &mut Random, scale: f64) -> f64 {
    match random.below(8) {
        0 | 1 => f64::from(random.component()),
        2 => f64::from_bits(random.next()),
        3 => (random.below(41) as f64 - 20.0) / 2.0,
        _ => (unit(random) * 2.0 - 1.0) * scale,
    }
}

/// Runs `work` under a control cancelled exactly at checkpoint `at` (0: never), and answers the
/// control beside its result.
pub fn controlled<T: Send>(
    at: u64,
    work: impl FnOnce(&DrJobControl) -> T + Send,
) -> (T, DrJobControl) {
    let control = DrJobControl::default();
    control.record_reports();
    if at == 0 {
        let answer = work(&control);
        return (answer, control);
    }
    control.park_at(at);
    let answer = std::thread::scope(|scope| {
        let worker = scope.spawn(|| {
            let answer = work(&control);
            control.release();
            answer
        });
        control.wait_parked(Duration::from_secs(60));
        control.cancel();
        control.release();
        worker.join().expect("the kernel does not panic")
    });
    (answer, control)
}

/// The live control saw what the oracle's job did.
pub fn same_job(control: &DrJobControl, job: &Job, case: &str) {
    assert_eq!(control.checkpoints(), job.seen.get(), "{case}: checkpoints");
    assert_eq!(control.reports(), *job.reports.borrow(), "{case}: reports");
}

#[test]
fn the_generator_draws_the_same() {
    let mut random = Random(100);
    for _ in 0..20_000 {
        let [seed, a, b, c] = std::array::from_fn(|_| match random.below(3) {
            0 => random.below(40) as u64,
            1 => u64::MAX - random.below(3) as u64,
            _ => random.next(),
        });
        let mut got = live::SplitMix64::at(seed, a, b, c);
        let mut want = rng_oracle::SplitMix64::at(seed, a, b, c);
        if random.below(4) == 0 {
            got = live::SplitMix64::new(seed);
            want = rng_oracle::SplitMix64::new(seed);
        }
        for _ in 0..12 {
            match random.below(4) {
                0 => assert_eq!(got.next_u64(), want.next_u64()),
                1 => assert_eq!(bit(got.next_unit_f32()), bit(want.next_unit_f32())),
                2 => assert_eq!(bit64(got.next_unit_f64()), bit64(want.next_unit_f64())),
                _ => {
                    let n = random.below(2000);
                    assert_eq!(got.below(n), want.below(n));
                }
            }
        }
    }
}

/// 2 to 16 points in `scale`, x rising from 0 to `scale` unless `inset`.
fn curve(random: &mut Random, scale: f64, inset: bool) -> Vec<(f64, f64)> {
    let count = 2 + random.below(15);
    let mut xs: Vec<f64> = (0..count).map(|_| unit(random) * scale).collect();
    if random.below(2) == 0 {
        xs = xs.iter().map(|x| x.round()).collect();
    }
    if !inset {
        xs.push(0.0);
        xs.push(scale);
    }
    xs.sort_by(f64::total_cmp);
    xs.dedup();
    if xs.len() < 2 {
        xs = vec![0.0, scale];
    }
    xs.into_iter()
        .map(|x| (x, setting(random) * scale))
        .collect()
}

#[test]
fn the_curve_matches_in_both_forms() {
    let mut random = Random(101);
    for round in 0..4_000 {
        let points = curve(&mut random, 255.0, round % 3 == 0);
        let got = live::Spline::new(&points);
        let want = adjust_curves_oracle::Spline::new(&points);
        let knots: Vec<f64> = points.iter().map(|p| p.0).collect();
        let drawn: Vec<f64> = (0..40).map(|_| any(&mut random, 300.0)).collect();
        for x in knots.into_iter().chain(drawn) {
            assert_eq!(
                bit64(got.value(x)),
                bit64(want.value(x)),
                "{points:?} at {x:?}"
            );
            assert_eq!(
                bit64(got.value_float(x)),
                bit64(want.value_float(x)),
                "{points:?} at {x:?} in float"
            );
        }
    }
}

#[test]
fn the_gaussian_taps_match() {
    let mut random = Random(102);
    let drawn = (0..400).map(|_| 0.05 + unit(&mut random) * 63.95);
    let steps = (1..=640).map(|s| f64::from(s) / 10.0);
    for sigma in steps.chain(drawn).chain([0.0, -1.0, f64::NAN]) {
        for extended in [false, true] {
            // A sigma with no taps has a half-width only in the narrow form.
            if extended && (sigma.is_nan() || sigma <= 0.0) {
                continue;
            }
            let got = live::gaussian_taps(sigma, extended);
            let want = sampling_gaussian_oracle::gaussian_taps_in(sigma, extended);
            let bits = |v: Result<Vec<f64>, String>| {
                v.map(|v| v.into_iter().map(bit64).collect::<Vec<_>>())
            };
            assert_eq!(bits(got), bits(want), "{sigma:?} {extended}");
        }
    }
}

#[test]
fn the_ellipse_and_the_segment_match() {
    let mut random = Random(103);
    for _ in 0..400_000 {
        let mut point = || [any(&mut random, 4.0), any(&mut random, 4.0)];
        let (p, a, b) = (point(), point(), point());
        assert_eq!(
            bit64(live::distance(p, a, b)),
            bit64(brush_coverage_oracle::distance(p, a, b)),
            "{p:?} {a:?} {b:?}"
        );
        let hardness = setting(&mut random);
        assert_eq!(
            bit64(live::radial(p, a, b, hardness)),
            bit64(brush_coverage_oracle::radial(p, a, b, hardness)),
            "{p:?} {a:?} {b:?} {hardness:?}"
        );
    }
}

#[test]
fn the_plane_rects_match() {
    let mut random = Random(104);
    for round in 0..40_000 {
        let mut side = || 1 + random.below(24) as u32;
        let (canvas, plane) = ((side(), side()), (side(), side()));
        let offset: [i32; 2] = std::array::from_fn(|_| match random.below(12) {
            0 => i32::MIN,
            1 => i32::MAX,
            _ => random.below(60) as i32 - 30,
        });
        let offset = (offset[0], offset[1]);
        assert_eq!(
            live::plane_clip(canvas, plane, offset),
            layer_rect_oracle::plane_clip(canvas, plane, offset)
        );
        let sparse = 1 + random.below(200);
        let mask: Vec<u16> = (0..canvas.0 * canvas.1)
            .map(|_| match random.below(sparse) {
                0 => 1 + random.next() as u16 % 65535,
                _ => 0,
            })
            .collect();
        assert_eq!(
            live::coverage_rect16(&mask, canvas, plane, offset),
            layer_rect_oracle::coverage_bounds(&mask, canvas, plane, offset),
            "round {round}: {canvas:?} {plane:?} {offset:?}"
        );
        let mask: Vec<u8> = mask.iter().map(|v| (v >> 8) as u8).collect();
        assert_eq!(
            live::coverage_rect8(&mask, canvas, plane, offset),
            layer_rect_oracle::coverage_bounds(&mask, canvas, plane, offset),
            "round {round} in bytes: {canvas:?} {plane:?} {offset:?}"
        );
    }
}

/// A tile of random texels, some of them clear or opaque.
fn tile(random: &mut Random) -> live::PatternTile {
    let (width, height) = (1 + random.below(20) as u32, 1 + random.below(20) as u32);
    let rgba: Vec<u8> = (0..width * height)
        .flat_map(|_| {
            let alpha = pick([0, 255, random.next() as u8], random);
            [
                random.next() as u8,
                random.next() as u8,
                random.next() as u8,
                alpha,
            ]
        })
        .collect();
    live::PatternTile {
        width,
        height,
        rgba: rgba.into(),
        samples: None,
    }
}

/// The scale and angle a tile is drawn at.
fn placing(random: &mut Random) -> (f64, f64) {
    let scale = pick([1.0, 0.5, 0.01 + unit(random) * 3.0, 0.37], random);
    let angle = pick([0.0, 90.0, unit(random) * 360.0 - 180.0, -45.0], random);
    (scale, angle)
}

/// A pixel's place, some of them at the ends of the range.
fn far(random: &mut Random) -> i64 {
    match random.below(16) {
        0 => i64::MIN,
        1 => i64::MAX,
        2 => random.next() as i64,
        _ => random.below(300) as i64 - 150,
    }
}

#[test]
fn the_pattern_sampler_matches_for_colour_and_ink() {
    let mut random = Random(105);
    for round in 0..3_000 {
        let tile = tile(&mut random);
        let (scale, angle) = placing(&mut random);
        let mut level = live::tile_level(&tile, scale, angle);
        // Every other level holds values no 8-bit tile does.
        if round % 2 == 0 {
            level.extended = true;
            level.premultiplied = level
                .premultiplied
                .iter()
                .map(|_| random.components())
                .collect();
        }
        let origin = (any(&mut random, 30.0), any(&mut random, 30.0));
        let linear = random.below(2) == 0;
        let ink = live::ink_level(
            (0..tile.width * tile.height)
                .map(|_| random.components())
                .collect(),
            tile.width,
            tile.height,
            scale,
            angle,
        );
        let ink = live::InkSampler {
            level: Arc::new(ink),
            origin,
        };
        let got = live::PatternSampler {
            level: Arc::new(level.clone()),
            origin,
            linear,
        };
        for _ in 0..60 {
            let (x, y) = (far(&mut random), far(&mut random));
            let unclamped = linear && level.extended;
            let (fx, fy) = (x as f64, y as f64);
            let want = pattern_tile_oracle::sample(&level, origin, fx, fy, unclamped);
            assert_eq!(bits(got.at(x, y)), bits(want), "({x}, {y}) of {level:?}");
            let want = pattern_tile_oracle::sample(&ink.level, origin, fx, fy, false);
            assert_eq!(bits(ink.at(x, y)), bits(want), "ink ({x}, {y})");
            let (u, v) = (any(&mut random, 30.0), any(&mut random, 30.0));
            let (w, h, px) = (level.width, level.height, &level.premultiplied);
            assert_eq!(
                bits64(live::clamped_bilinear(px, w, h, u, v)),
                bits64(pattern_tile_oracle::clamped_bilinear(px, w, h, u, v)),
                "({u:?}, {v:?}) of {level:?}"
            );
        }
    }
}

/// A request for both sides; `stamped` keeps it one that shapes, a texture and a dual may modulate.
pub fn request(
    random: &mut Random,
    stamped: bool,
) -> (BrushRequest, brush_coverage_oracle::BrushRequest, String) {
    let tip = if stamped { 0 } else { random.below(4) };
    let hardness = match (tip, random.below(3)) {
        (1, _) | (_, 0) => 1.0,
        _ => setting(random),
    };
    let text = json!({
        "version": 1,
        "hardness": hardness,
        "roundness": pick([1.0, 0.01, 0.01 + 0.99 * unit(random)], random),
        "angle_degrees": pick([0.0, 90.0, 360.0 * unit(random) - 180.0], random),
        "pixel": tip == 2,
        "opacity": setting(random),
        "aliased": tip == 1,
    })
    .to_string();
    let got = BrushRequest::parse(&text).expect("a valid request");
    let want = brush_coverage_oracle::BrushRequest::parse(&text).expect("a valid request");
    (got, want, text)
}

/// Dabs along a walk near a `w` × `h` canvas: whole, half and real places, small and wide tips, and
/// the odd clear or far one.
pub fn dabs(random: &mut Random, (w, h): (u32, u32), count: usize) -> Vec<f64> {
    let mut dabs = Vec::new();
    let mut at = [unit(random) * f64::from(w), unit(random) * f64::from(h)];
    for _ in 0..count {
        for v in &mut at {
            *v += (unit(random) - 0.5) * 12.0;
            match random.below(6) {
                0 => *v = v.round(),
                1 => *v = v.floor() + 0.5,
                _ => {}
            }
        }
        let size = match random.below(8) {
            0 => 1.0,
            1 => unit(random),
            2 => 0.0,
            3 => 2.0 + random.below(12) as f64,
            4 => 60.0 * unit(random),
            _ => 14.0 * unit(random),
        };
        let (x, y) = if random.below(20) == 0 {
            (1.0e9, -1.0e9)
        } else {
            (at[0], at[1])
        };
        dabs.extend([x, y, size, setting(random)]);
    }
    dabs
}

#[test]
fn a_dab_covers_and_charges_the_same() {
    let mut random = Random(106);
    for _ in 0..20_000 {
        let (got, want, text) = request(&mut random, false);
        let size = (1 + random.below(40) as u32, 1 + random.below(40) as u32);
        let dab = dabs(&mut random, size, 1);
        let case = format!("{text} {dab:?} on {size:?}");
        assert_eq!(
            footprint(size, &dab),
            brush_coverage_oracle::footprint(size, &dab),
            "{case}"
        );
        assert_eq!(
            got.band_count(size, &dab),
            want.band_count(size, &dab),
            "{case}"
        );
        assert_eq!(
            band_bound(dab[2]),
            brush_coverage_oracle::band_bound(dab[2]),
            "{case}"
        );
        for _ in 0..12 {
            let at = (random.below(size.0 as usize), random.below(size.1 as usize));
            let (work, turn, coverage) = live::dab(&got, size, &dab, at);
            assert_eq!(work, want.dab_work(size, &dab), "{case}");
            assert_eq!(
                bits64(turn.into()),
                bits64(want.rotation().into()),
                "{case}"
            );
            let expected = want.dab_coverage(&dab, want.rotation(), at.0, at.1);
            assert_eq!(bit64(coverage), bit64(expected), "{case} at {at:?}");
            let value = any(&mut random, 1.5);
            assert_eq!(
                live::quantize(&got, value),
                want.quantize(value),
                "{value:?}"
            );
        }
    }
}

#[test]
fn a_plan_charges_and_refuses_the_same() {
    let mut random = Random(107);
    for round in 0..6_000 {
        let (got, want, text) = request(&mut random, false);
        let wide = round % 4 == 0;
        let size = if wide { (10_000, 9_000) } else { (90, 70) };
        let count = random.below(40);
        let mut list = dabs(&mut random, size, count);
        if wide {
            for d in list.as_chunks_mut::<4>().0 {
                d[2] *= 200.0;
            }
        }
        if !list.is_empty() && random.below(3) == 0 {
            let at = random.below(list.len());
            list[at] = any(&mut random, 2.0e9);
        }
        if random.below(20) == 0 {
            list.push(1.0);
        }
        let (got, want) = (got.plan(size, &list), want.plan(size, &list));
        let numbers = got.map(|p| (p.output_samples, p.work_units));
        let expected = want.map(|p| (p.output_samples, p.work_units));
        assert_eq!(numbers, expected, "{text} {list:?} on {size:?}");
    }
}

/// One stroke of every kind on both sides, cancelled at checkpoint `cancel` (0: never); the
/// checkpoints it polled.
fn stroke(random: &mut Random, round: usize, cancel: u64) -> u64 {
    let kind = round % 6;
    let (got, want, text) = request(random, kind != 0);
    let size = (1 + random.below(110) as u32, 1 + random.below(90) as u32);
    let count = random.below(9);
    let list = dabs(random, size, count);
    let shapes: Vec<f64> = (0..count)
        .flat_map(|_| {
            let angle = pick([360.0 * unit(random) - 180.0, 180.0, 0.0], random);
            [angle, 0.01 + 0.99 * setting(random)]
        })
        .collect();
    let shapes = (kind != 0 && random.below(2) == 0).then_some(&shapes[..]);
    let tile = tile(random);
    let (scale, depth) = (placing(random).0.max(0.01), setting(random));
    let texture = live::BrushTexture::new(&tile, scale, depth).expect("a valid texture");
    let reference = brush_texture_oracle::BrushTexture::new(&tile, scale, depth);
    let origin = (far(random), far(random));
    let textured = matches!(kind, 2 | 4 | 5);
    let (second, second_want, dual_text) = request(random, true);
    let dual_count = random.below(9);
    let dual_dabs = dabs(random, size, dual_count);
    let dual = matches!(kind, 3 | 4) || (kind == 5 && random.below(2) == 0);
    let case = format!(
        "round {round}, cancel {cancel}: {text} {list:?} {shapes:?} on {size:?}, texture \
         {textured} {scale:?} {depth:?} at {origin:?}, dual {dual} {dual_text} {dual_dabs:?}"
    );

    let job = Job::refusing(cancel);
    let context = JobContext(&job);
    let placed = textured.then_some((&reference, origin));
    let live_stroke = live::Stroke {
        dimensions: size,
        dabs: &list,
        shapes,
        texture: textured.then_some((&texture, origin)),
        dual: dual.then_some((&second, &dual_dabs[..])),
    };
    let samples = (size.0 * size.1) as usize;
    if kind == 5 {
        let inks: Vec<f64> = (0..3 * count).map(|_| setting(random)).collect();
        let dual = dual.then_some((&second_want, &dual_dabs[..]));
        let expected = brush_colour_oracle::rasterize_coloured(
            &want, size, &list, shapes, placed, dual, &inks, samples, context,
        );
        let (answer, control) = controlled(cancel, |control| {
            live::rasterize_coloured(&got, &live_stroke, &inks, control)
        });
        same_job(&control, &job, &case);
        match (answer, expected) {
            (Ok((coverage, ink)), Ok(expected)) => {
                assert_eq!(coverage, expected.coverage, "{case}");
                for (i, ink) in ink.into_iter().enumerate() {
                    let (x, y) = (i % size.0 as usize, i / size.0 as usize);
                    assert_eq!(
                        bits64(ink),
                        bits64(expected.ink_at(x, y)),
                        "({x}, {y}) {case}"
                    );
                }
            }
            (answer, expected) => assert_eq!(answer.err(), expected.err(), "{case}"),
        }
        return job.seen.get();
    }
    let expected = if dual {
        brush_dual_oracle::rasterize_dual(
            &want,
            &second_want,
            size,
            &list,
            shapes,
            placed,
            &dual_dabs,
            samples,
            context,
        )
    } else {
        want.rasterize_textured(size, &list, shapes, placed, context)
    };
    let (answer, control) = controlled(cancel, |control| {
        live::rasterize(&got, &live_stroke, control)
    });
    same_job(&control, &job, &case);
    assert_eq!(answer, expected, "{case}");
    job.seen.get()
}

#[test]
fn every_kind_of_stroke_lays_the_same() {
    let mut random = Random(108);
    for round in 0..1_800 {
        stroke(&mut random, round, 0);
    }
}

#[test]
fn a_cancelled_stroke_stops_at_the_same_checkpoint() {
    for round in 0..240 {
        // The same draws whole, then cut at a checkpoint it reaches.
        let polled = stroke(&mut Random(2_000 + round), round as usize, 0);
        let at = 1 + Random(round).next() % polled;
        stroke(&mut Random(2_000 + round), round as usize, at);
    }
}

#[test]
fn the_reference_stroke_equals_the_product() {
    let mut random = Random(109);
    for _ in 0..200 {
        let (got, want, text) = request(&mut random, false);
        let list = dabs(&mut random, (60, 50), 5);
        let job = Job::default();
        let expected = want.rasterize_textured((60, 50), &list, None, None, JobContext(&job));
        let answer = got.reference_rasterize((60, 50), &list);
        assert_eq!(answer, expected, "{text} {list:?}");
    }
}

/// A response section of a dynamics request.
fn response(random: &mut Random, curved: bool) -> Value {
    let mut section = json!({
        "control": pick(["off", "pressure", "tilt"], random),
        "minimum": setting(random),
        "jitter": setting(random),
    });
    if curved && random.below(2) == 0 {
        let points: Vec<[f64; 2]> = curve(random, 1.0, false)
            .into_iter()
            .map(|(x, y)| [x, y])
            .collect();
        if points.len() <= 16 {
            section["curve"] = json!(points);
        }
    }
    section
}

fn scatter(random: &mut Random) -> Value {
    json!({
        "amount": pick([0.0, 10.0, 3.0 * unit(random)], random),
        "both_axes": random.below(2) == 0,
        "count": 1 + random.below(16),
        "count_jitter": setting(random),
    })
}

/// A pen or pointer value: a real one, none, or one no pen sends.
fn pen(random: &mut Random, scale: f64) -> f64 {
    match random.below(6) {
        0 => f64::NAN,
        1 => 0.0,
        2 => any(random, scale),
        _ => (unit(random) * 2.0 - 1.0) * scale,
    }
}

#[test]
fn a_stamp_resolves_into_the_same_dabs() {
    let mut random = Random(110);
    for _ in 0..12_000 {
        let mut text = json!({"version": 1, "seed": random.next() as u32});
        for (key, curved) in [("size", true), ("opacity", true), ("roundness", false)] {
            if random.below(4) > 0 {
                text[key] = response(&mut random, curved);
            }
        }
        if random.below(4) > 0 {
            text["scatter"] = scatter(&mut random);
        }
        if random.below(3) > 0 {
            text["tip"] = json!({
                "angle_degrees": pick([180.0, -180.0, 360.0 * unit(&mut random) - 180.0], &mut random),
                "roundness": 0.01 + 0.99 * setting(&mut random),
            });
            text["angle"] = json!({
                "control": pick(["off", "rotation", "tilt", "direction"], &mut random),
                "jitter": setting(&mut random),
            });
        }
        let text = text.to_string();
        let got = live::Dynamics::parse(&text).expect(&text);
        let want = brush_dynamics_oracle::Dynamics::parse(&text).expect(&text);
        assert_eq!(got.max_dabs(), want.max_dabs());
        for _ in 0..12 {
            let sample: [f64; 11] = std::array::from_fn(|i| match i {
                0 | 1 => any(&mut random, 500.0),
                2 => any(&mut random, 90.0).abs(),
                8 => pen(&mut random, 360.0),
                _ => pen(&mut random, 1.2),
            });
            let index = pick([random.below(50) as u64, random.next()], &mut random);
            let case = format!("{text} stamp {index} of {sample:?}");
            let tilt = (sample[4], sample[5]);
            let pair = |v: Option<(f64, f64)>| v.map(|v| bits64(v.into()));
            assert_eq!(
                pair(got.nominal(sample[2], sample[3], tilt)),
                pair(want.nominal(sample[2], sample[3], tilt)),
                "{case}"
            );
            let (mut laid, mut expected) = (vec![7.0], vec![7.0]);
            assert_eq!(
                got.dabs(index, &sample, &mut laid),
                want.dabs(index, &sample, &mut expected),
                "{case}"
            );
            let all = |v: Vec<f64>| v.into_iter().map(bit64).collect::<Vec<_>>();
            assert_eq!(all(laid), all(expected), "{case}");
        }
    }
}

#[test]
fn the_second_tip_walks_the_same() {
    let mut random = Random(111);
    for _ in 0..6_000 {
        let mut text = json!({
            "version": 1,
            "seed": random.next() as u32,
            "size": 1.0 + pick([0.0, 4999.0, 40.0 * unit(&mut random)], &mut random),
            "spacing": 1.0 + 199.0 * setting(&mut random),
        });
        if random.below(3) > 0 {
            text["scatter"] = scatter(&mut random);
        }
        let text = text.to_string();
        let got = live::DualBrush::parse(&text).expect(&text);
        let want = brush_dual_oracle::DualBrush::parse(&text).expect(&text);
        let mut anchor = None;
        for _ in 0..8 {
            let to = match random.below(12) {
                0 => [any(&mut random, 1.0e300), any(&mut random, 1.0e300)],
                _ => [500.0 * unit(&mut random), 300.0 * unit(&mut random)],
            };
            let index = pick([random.below(50) as u64, u64::MAX - 2], &mut random);
            // Within a block, on its edge and past several.
            let most = pick([0, 1, 63, 64, 65, 128, random.below(400)], &mut random);
            let (mut laid, mut expected) = (vec![7.0], vec![7.0]);
            let answer = got.walk(index, anchor, to, most, &mut laid);
            let step = want.walk(index, anchor, to, most, &mut expected);
            let case = format!("{text} {index} from {anchor:?} to {to:?}, {most} at most");
            let all = |v: Vec<f64>| v.into_iter().map(bit64).collect::<Vec<_>>();
            assert_eq!(all(laid), all(expected), "{case}");
            assert_eq!(
                answer.map(|s| (bits64(s.anchor), s.stamps)),
                step.map(|s| (bits64(s.anchor), s.stamps)),
                "{case}"
            );
            anchor = answer.map(|s| s.anchor);
        }
    }
}

#[test]
fn a_dab_takes_the_same_ink() {
    let mut random = Random(112);
    for _ in 0..40_000 {
        let lab = random.below(3) == 0;
        let mut triple = || std::array::from_fn::<f64, 3, _>(|_| setting(&mut random));
        let (foreground, background, amounts) = (triple(), triple(), triple());
        let grey = [foreground[0]; 3];
        let foreground = if random.below(5) == 0 {
            grey
        } else {
            foreground
        };
        let text = json!({
            "version": 1,
            "model": if lab { "lab" } else { "rgb" },
            "seed": random.next() as u32,
            "foreground": foreground,
            "background": background,
            "mix": setting(&mut random),
            "hue": if lab { 0.0 } else { amounts[0] },
            "saturation": if lab { 0.0 } else { amounts[1] },
            "brightness": amounts[2],
        })
        .to_string();
        let got = live::ColourDynamics::parse(&text).expect(&text);
        let want = brush_colour_oracle::ColourDynamics::parse(&text).expect(&text);
        for dab in 0..6 {
            let index = pick([random.below(50) as u64, random.next()], &mut random);
            assert_eq!(
                bits64(got.ink(index, dab)),
                bits64(want.ink(index, dab)),
                "{text} stamp {index} dab {dab}"
            );
        }
        let count = random.below(5);
        let dabs = vec![0.0; 4 * count];
        let mut inks: Vec<f64> = (0..3 * count).map(|_| setting(&mut random)).collect();
        match random.below(3) {
            0 if count > 0 => inks[random.below(3 * count)] = any(&mut random, 2.0),
            1 => inks.push(0.0),
            _ => {}
        }
        assert_eq!(
            live::check_inks(&dabs, &inks),
            brush_colour_oracle::check_inks(&dabs, &inks),
            "{inks:?} for {count}"
        );
    }
}

#[test]
fn a_paint_code_names_the_same_blend() {
    let name = |paint: Option<live::PaintBlend>| match paint {
        None => "none".to_string(),
        Some(live::PaintBlend::Mode(mode)) => format!("{mode:?}"),
        Some(live::PaintBlend::Behind) => "Behind".into(),
        Some(live::PaintBlend::Clear) => "Clear".into(),
    };
    let expected = |paint: Option<paint_mode_oracle::PaintBlend>| match paint {
        None => "none".to_string(),
        Some(paint_mode_oracle::PaintBlend::Mode(mode)) => format!("{mode:?}"),
        Some(paint_mode_oracle::PaintBlend::Behind) => "Behind".into(),
        Some(paint_mode_oracle::PaintBlend::Clear) => "Clear".into(),
    };
    let mut random = Random(113);
    let drawn = (0..20_000).map(|_| random.next() as i32);
    for code in (-70_000..70_000).chain([i32::MIN, i32::MAX]).chain(drawn) {
        assert_eq!(
            name(live::PaintBlend::from_c(code)),
            expected(paint_mode_oracle::PaintBlend::from_c(code)),
            "{code}"
        );
    }
}
