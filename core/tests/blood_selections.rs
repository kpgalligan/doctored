//! The selection kernels in `blood/` against the Rust they replaced (`common/<module>_oracle.rs`), bit for bit: the
//! keys and the box mean, the wand, Grow and Similar, Quick Selection (the order its growth claims pixels in, as well
//! as the coverage) and the Background Eraser's field in binary64.

use doctored_core::blood::probe::select::{self as live, Eraser, LabGrid, Quick, Sample};
use doctored_core::brush_coverage::BrushRequest;
use serde_json::json;

use crate::background_eraser_oracle::{self as eraser_oracle, LikeRule, Limits, Sampling};
use crate::brush_coverage_oracle;
use crate::kernel_parity::{same_run, size, wide_bits};
use crate::lab_select_oracle;
use crate::random_bits::{bits, Random};
use crate::selection_quick_oracle::{self as quick_oracle, QuickParameters};
use crate::selection_region_oracle as region_oracle;
use crate::selection_similar_oracle::{self as similar_oracle, SelectionSample};

fn area(size: (u32, u32)) -> usize {
    size.0 as usize * size.1 as usize
}

/// A picture of a few near colors in blocks, with noise of up to `noise` bytes and clear or half-clear pixels among
/// them: what a flood goes around in. Bytes, or u16 codes on and off their grid.
fn scene(random: &mut Random, size: (u32, u32), noise: usize) -> Vec<[u16; 4]> {
    let base: [i32; 3] = std::array::from_fn(|_| random.below(256) as i32);
    let colors: Vec<[i32; 3]> = (0..4)
        .map(|_| base.map(|v| v + random.below(61) as i32 - 30))
        .collect();
    let block = 1 + random.below(9);
    let wide = random.below(2) == 0;
    let clear = [0, 3, 12][random.below(3)];
    let blocks: Vec<usize> = (0..area(size)).map(|_| random.below(4)).collect();
    let (w, n) = (size.0 as usize, area(size));
    (0..n)
        .map(|i| {
            let color = colors[blocks[i / w / block * w + i % w / block]];
            let [r, g, b] = color.map(|v| {
                let v = v + random.below(2 * noise + 1) as i32 - noise as i32;
                let code = v.clamp(0, 255) as u16 * 257;
                if wide {
                    code.saturating_add(random.below(257) as u16)
                } else {
                    code
                }
            });
            let alpha = match random.below(100) {
                v if v < clear => 0,
                v if v < 2 * clear => random.next() as u16,
                _ => 65535,
            };
            [r, g, b, alpha]
        })
        .collect()
}

fn bytes(pixels: &[[u16; 4]]) -> Vec<[u8; 4]> {
    pixels.iter().map(|p| p.map(|v| (v >> 8) as u8)).collect()
}

/// A selection: a few filled boxes at any coverage about one half, and stray pixels.
fn selection(random: &mut Random, size: (u32, u32)) -> Vec<u16> {
    let mut out = vec![0; area(size)];
    let w = size.0 as usize;
    for _ in 0..random.below(4) {
        let coverage = [65535, 32768, 32767, 33000, 32896, 32639, 700][random.below(7)];
        let (x, y) = (random.below(w), random.below(size.1 as usize));
        let (across, down) = (1 + random.below(9), 1 + random.below(9));
        for yy in y..(y + down).min(size.1 as usize) {
            for xx in x..(x + across).min(w) {
                out[yy * w + xx] = coverage;
            }
        }
    }
    for _ in 0..random.below(6) {
        out[random.below(area(size))] = random.next() as u16;
    }
    out
}

/// The sizes the floods run at, one past the interval of a report among them.
fn canvas(random: &mut Random, case: usize) -> (u32, u32) {
    match case % 40 {
        0 => (310, 270),
        n if n < 6 => size(random, 110),
        _ => size(random, 24),
    }
}

#[test]
fn a_codes_byte_and_keys_match() {
    for v in 0..=65535u16 {
        assert_eq!(live::nearest(v), similar_oracle::nearest(v), "{v}");
    }
    let mut random = Random(1000);
    // Every code in each channel, beside others; then any four.
    let mut wide: Vec<[u16; 4]> = (0..=65535u16)
        .flat_map(|v| {
            let [a, b, c] = std::array::from_fn(|_| random.next() as u16);
            [[v, a, b, c], [a, v, b, c], [a, b, v, c], [a, b, c, v]]
        })
        .collect();
    wide.extend((0..200_000).map(|_| std::array::from_fn(|_| random.next() as u16)));
    for (p, got) in wide.iter().zip(live::keys_u16(&wide)) {
        let want = similar_oracle::projections(similar_oracle::keys(*p));
        assert_eq!(got, want, "{p:?}");
    }
    let mut narrow: Vec<[u8; 4]> = Vec::new();
    for a in 0..=255u8 {
        for b in 0..=255u8 {
            let c = random.next() as u8;
            narrow.extend([[a, b, c, a], [c, a, b, b], [a, c, b, c]]);
        }
    }
    for (p, got) in narrow.iter().zip(live::keys_u8(&narrow)) {
        let want = similar_oracle::projections(similar_oracle::keys(*p));
        assert_eq!(got, want, "{p:?}");
    }
}

#[test]
fn an_inks_naive_rgb_matches() {
    let mut random = Random(1001);
    for v in 0..=65535u16 {
        for k in [0, 65535, random.next() as u16, random.next() as u16] {
            for depth in [8, 16] {
                let p = [v, k, random.next() as u16, k, v];
                let want = region_oracle::ink_as_rgb(p, depth);
                assert_eq!(live::ink_as_rgb(p, depth), want, "{p:?} at {depth}");
            }
        }
    }
}

#[test]
fn a_box_mean_matches() {
    let mut random = Random(1002);
    let mut outside = 0;
    for case in 0..4000 {
        let at = size(&mut random, 30);
        let pixels = bytes(&scene(&mut random, at, 90));
        let x = random.below(at.0 as usize + 12) as i64 - 6;
        let y = random.below(at.1 as usize + 12) as i64 - 6;
        let reach = random.below(8) as u32;
        let want = region_oracle::block_mean(at, |i| pixels[i], x, y, reach);
        let got = live::block_mean(&pixels, at, (x, y), reach);
        assert_eq!(got, want, "case {case}: {at:?} {x} {y} {reach}");
        outside += usize::from(want.is_none());
    }
    assert!((50..2000).contains(&outside), "{outside}");
}

fn tolerance(random: &mut Random) -> u16 {
    match random.below(5) {
        0 => 0,
        1 => random.next() as u16,
        _ => 257 * random.below(48) as u16,
    }
}

fn wands<T>(random: &mut Random, case: usize, pixels: &[[T; 4]], at: (u32, u32), tolerance: T)
where
    T: Sample + SelectionSample + PartialEq + std::fmt::Debug + Send + Sync,
{
    let mut seed = (
        random.below(at.0 as usize) as u32,
        random.below(at.1 as usize) as u32,
    );
    if random.below(30) == 0 {
        seed.0 = at.0;
    }
    let sizes = [1, 1, 3, 5, 11, 31, 51, 101, 7];
    let (contiguous, sample) = (random.below(3) > 0, sizes[random.below(sizes.len())]);
    same_run(
        random,
        &format!("case {case}, {at:?} from {seed:?}, {tolerance:?}, {contiguous}, {sample}"),
        |control| live::wand(pixels, at, seed, tolerance, contiguous, sample, control),
        |job| {
            let read = |i: usize| pixels[i];
            region_oracle::grow(at, read, seed, tolerance, contiguous, sample, job)
        },
    );
}

#[test]
fn a_wands_region_matches() {
    let mut random = Random(1003);
    for case in 0..900 {
        let at = canvas(&mut random, case);
        let noise = random.below(9);
        let pixels = scene(&mut random, at, noise);
        let t = tolerance(&mut random);
        wands(&mut random, case, &pixels, at, t);
        wands(&mut random, case, &bytes(&pixels), at, (t >> 8) as u8);
    }
}

fn similars<T>(
    random: &mut Random,
    case: usize,
    pixels: &[[T; 4]],
    at: (u32, u32),
    coverage: &[T],
    tolerance: T,
) -> bool
where
    T: Sample + SelectionSample + PartialEq + std::fmt::Debug + Send + Sync,
{
    let contiguous = random.below(2) == 0;
    same_run(
        random,
        &format!("case {case}, {at:?}, {tolerance:?}, {contiguous}"),
        |control| live::similar(pixels, at, coverage, tolerance, contiguous, control),
        |job| {
            let read = |i: usize| pixels[i];
            similar_oracle::similar(at, read, coverage, tolerance, contiguous, job)
        },
    )
    .is_none()
}

#[test]
fn grow_and_similar_match() {
    let mut random = Random(1004);
    let mut refused = 0;
    for case in 0..900 {
        let at = canvas(&mut random, case);
        let noise = random.below(9);
        let pixels = scene(&mut random, at, noise);
        let mut coverage = selection(&mut random, at);
        if random.below(40) == 0 {
            coverage.pop();
        }
        let t = tolerance(&mut random);
        refused += usize::from(similars(&mut random, case, &pixels, at, &coverage, t));
        let narrow: Vec<u8> = coverage.iter().map(|v| (v >> 8) as u8).collect();
        let pixels = bytes(&pixels);
        similars(&mut random, case, &pixels, at, &narrow, (t >> 8) as u8);
    }
    assert!((60..700).contains(&refused), "{refused}");
}

#[test]
fn the_references_range_matches() {
    let mut random = Random(1005);
    let mut found = 0;
    for case in 0..1500 {
        let at = size(&mut random, 40);
        let noise = random.below(40);
        let pixels = scene(&mut random, at, noise);
        let coverage = selection(&mut random, at);
        let read = |i: usize| pixels[i];
        let job = crate::job_oracle::Job::default();
        let job = crate::job_oracle::JobContext::new(&job);
        let range = similar_oracle::ReferenceRange::from_reference(&read, &coverage, job);
        let want = range.expect("no cancel").map(|r| [r.min, r.max].concat());
        let got = live::range(&pixels, &coverage, None).map(|v| v.to_vec());
        assert_eq!(got, want, "case {case}");
        found += usize::from(want.is_some());
        let grids = [
            (LabGrid::Eight, lab_select_oracle::LabGrid::Eight),
            (LabGrid::Sixteen, lab_select_oracle::LabGrid::Sixteen),
        ];
        for (grid, oracle) in grids {
            let range =
                lab_select_oracle::LabWandRange::from_reference(&read, &coverage, oracle, job);
            let want = range.expect("no cancel").map(|r| [r.min, r.max].concat());
            let got = live::range(&pixels, &coverage, Some(grid)).map(|v| v.to_vec());
            assert_eq!(got, want, "case {case}, {grid:?}");
        }
    }
    assert!(found > 500, "{found}");
}

// ------------------------------------------------------------- Quick Selection --

/// A Lab plane of a few near colors with noise that strays past an edge of 12 now and then, or a flat ramp.
fn lab_plane(random: &mut Random, size: (u32, u32)) -> Vec<[f32; 3]> {
    let colors: Vec<[f32; 3]> = (0..4)
        .map(|_| {
            let far = [10.0, 30.0][random.below(2)];
            [
                40.0 + random.unit() * far,
                random.unit() * far,
                random.unit() * far,
            ]
        })
        .collect();
    let noise = [0.0, 1.0, 6.0][random.below(3)];
    let (block, w) = (1 + random.below(12), size.0 as usize);
    let blocks: Vec<usize> = (0..area(size)).map(|_| random.below(4)).collect();
    (0..area(size))
        .map(|i| {
            let color = colors[blocks[i / w / block * w + i % w / block]];
            color.map(|v| v + (random.unit() - 0.5) * noise)
        })
        .collect()
}

fn quick_request(random: &mut Random, size: (u32, u32)) -> Quick {
    let seeds = 1 + random.below(5);
    Quick {
        tolerance: [0.0, 25.0f32, 60.0, 200.0][random.below(4)].powi(2),
        edge: [0.0, 3.0f32, 12.0, 30.0][random.below(4)].powi(2),
        radius: match random.below(4) {
            0 => 0.0,
            1 => 0.5 + random.below(3) as f32,
            _ => random.unit() * 7.0,
        },
        smooth: random.below(5) as u32,
        seeds: (0..seeds).map(|_| random.below(area(size))).collect(),
    }
}

fn parameters(quick: &Quick) -> QuickParameters {
    QuickParameters {
        tolerance: quick.tolerance,
        edge: quick.edge,
        radius: quick.radius,
        smooth: quick.smooth,
        seeds: quick.seeds.clone(),
    }
}

fn alphas(random: &mut Random, n: usize) -> Vec<u16> {
    let clear = [0, 4, 30][random.below(3)];
    let alpha = |random: &mut Random| match random.below(100) {
        v if v < clear => 0,
        v if v < clear + 5 => random.next() as u16,
        _ => 65535,
    };
    (0..n).map(|_| alpha(random)).collect()
}

#[test]
fn quick_selections_smoothing_matches() {
    let mut random = Random(1006);
    for case in 0..500 {
        let at = canvas(&mut random, case);
        let mut colors = lab_plane(&mut random, at);
        if random.below(12) == 0 {
            let n = colors.len();
            colors[random.below(n)] = [f32::NAN, 1.0, -0.0];
        }
        let alpha = alphas(&mut random, area(at));
        let (reach, edge) = (1 + random.below(4), (random.unit() * 9.0).powi(2));
        same_run(
            &mut random,
            &format!("case {case}, {at:?}, {reach}, {edge}"),
            |control| {
                let mut plane = colors.clone();
                live::quick_smooth(&mut plane, at, &alpha, reach, edge, control)?;
                Ok(plane.into_iter().map(bits).collect::<Vec<_>>())
            },
            |job| {
                let mut plane = colors.clone();
                let size = (at.0 as usize, at.1 as usize);
                quick_oracle::smooth(&mut plane, size, &|i| alpha[i], reach, edge, job)?;
                Ok(plane.into_iter().map(bits).collect::<Vec<_>>())
            },
        );
    }
}

/// The growth as it stood, stopped before its holes are filled: the coverage and its queue.
fn claimed<T: SelectionSample>(
    colors: &[[f32; 3]],
    size: (u32, u32),
    alpha: &[T],
    quick: &Quick,
    job: crate::job_oracle::JobContext,
) -> Result<(Vec<T>, Vec<[u32; 2]>), String> {
    let grown = quick_oracle::claimed(colors, size, &|i| alpha[i], &parameters(quick), job)?;
    let pairs = grown.1.into_iter().map(|(at, anchor)| [at, anchor]);
    Ok((grown.0, pairs.collect()))
}

#[test]
fn quick_selection_claims_in_the_same_order() {
    let mut random = Random(1007);
    let mut long = 0;
    for case in 0..1200 {
        let at = canvas(&mut random, case);
        let mut colors = lab_plane(&mut random, at);
        if case % 40 == 0 {
            colors.fill([50.0, 0.0, 0.0]);
        }
        let alpha = alphas(&mut random, area(at));
        let quick = quick_request(&mut random, at);
        let name = format!("case {case}, {at:?}, {quick:?}");
        let found = same_run(
            &mut random,
            &name,
            |control| live::quick_claimed(&colors, at, &alpha, &quick, control),
            |job| claimed(&colors, at, &alpha, &quick, job),
        );
        long += usize::from(found.is_some_and(|f| f.1.len() > 65536));
        let alpha: Vec<u8> = alpha.iter().map(|v| (v >> 8) as u8).collect();
        same_run(
            &mut random,
            &name,
            |control| live::quick_claimed(&colors, at, &alpha, &quick, control),
            |job| claimed(&colors, at, &alpha, &quick, job),
        );
    }
    assert!(long > 3, "{long}");
}

#[test]
fn quick_selection_matches() {
    let mut random = Random(1008);
    for case in 0..700 {
        let at = canvas(&mut random, case);
        let colors = lab_plane(&mut random, at);
        let alpha = alphas(&mut random, area(at));
        let quick = quick_request(&mut random, at);
        let name = format!("case {case}, {at:?}, {quick:?}");
        same_run(
            &mut random,
            &name,
            |control| live::quick(colors.clone(), at, &alpha, &quick, control),
            |job| {
                let read = |i: usize| alpha[i];
                quick_oracle::grow(colors.clone(), at, read, &parameters(&quick), job)
            },
        );
        let alpha: Vec<u8> = alpha.iter().map(|v| (v >> 8) as u8).collect();
        same_run(
            &mut random,
            &name,
            |control| live::quick(colors.clone(), at, &alpha, &quick, control),
            |job| {
                let read = |i: usize| alpha[i];
                quick_oracle::grow(colors.clone(), at, read, &parameters(&quick), job)
            },
        );
    }
}

#[test]
fn a_brushs_boxes_and_hole_match() {
    let mut random = Random(1009);
    let mut refused = 0;
    for case in 0..30_000 {
        let at = (1 + random.below(9000) as u32, 1 + random.below(9000) as u32);
        let radius = match random.below(4) {
            0 => random.below(513) as f32 / 2.0,
            _ => random.unit() * 256.0,
        };
        let count = [1, 3, 40, 900][random.below(4)];
        let seeds: Vec<usize> = (0..count).map(|_| random.below(area(at))).collect();
        let want = quick_oracle::disc_visits(at, &seeds, radius);
        assert_eq!(live::disc_visits(at, &seeds, radius), want, "case {case}");
        refused += usize::from(want.is_err());
        let cap = (std::f64::consts::PI * f64::from(radius) * f64::from(radius)).ceil() as usize;
        assert_eq!(live::hole_cap(radius), cap, "{radius}");
    }
    assert!((500..15_000).contains(&refused), "{refused}");
}

// ------------------------------------------------------------- the Background Eraser --

/// A brush's request: soft, hard, pixel or aliased.
fn brush(random: &mut Random) -> String {
    let kind = random.below(4);
    let hardness = if kind == 0 {
        f64::from(random.unit())
    } else {
        1.0
    };
    json!({
        "version": 1,
        "hardness": hardness,
        "roundness": 0.05 + 0.95 * f64::from(random.unit()),
        "angle_degrees": f64::from(random.unit()) * 360.0 - 180.0,
        "pixel": kind == 1,
        "aliased": kind == 2,
        "opacity": f64::from(random.unit()),
    })
    .to_string()
}

fn dabs(random: &mut Random, size: (u32, u32), count: usize) -> Vec<f64> {
    let mut out = Vec::new();
    for _ in 0..count {
        let along = |random: &mut Random, side: u32| {
            let v = (f64::from(random.unit()) * 1.3 - 0.15) * f64::from(side);
            [v, v.floor(), v.floor() + 0.5][random.below(3)]
        };
        out.push(along(random, size.0));
        out.push(along(random, size.1));
        out.push([0.0, 0.7, 1.0, 5.0, 14.0, 23.5][random.below(6)]);
        out.push([0.0, 1.0, 0.4, f64::from(random.unit())][random.below(4)]);
    }
    out
}

fn grids(place: usize) -> (Option<LabGrid>, LikeRule) {
    match place {
        0 => (None, LikeRule::Rgb),
        1 => (
            Some(LabGrid::Eight),
            LikeRule::Lab(lab_select_oracle::LabGrid::Eight),
        ),
        _ => (
            Some(LabGrid::Sixteen),
            LikeRule::Lab(lab_select_oracle::LabGrid::Sixteen),
        ),
    }
}

#[test]
fn the_background_erasers_field_matches() {
    let mut random = Random(1010);
    let mut erased = 0;
    for case in 0..1500 {
        let at = if case % 25 == 0 {
            (120, 90)
        } else {
            size(&mut random, 40)
        };
        let brush = brush(&mut random);
        let count = random.below(7);
        let dabs = dabs(&mut random, at, count);
        let want = brush_coverage_oracle::BrushRequest::parse(&brush).expect("a valid brush");
        let brush = BrushRequest::parse(&brush).expect("a valid brush");
        let plan = eraser_oracle::plan(&want, at, &dabs).expect("a small stroke");
        let got = live::eraser_plan(&brush, at, &dabs).expect("a small stroke");
        assert_eq!(
            got,
            (plan.work_units, plan.footprint, plan.scratch_bytes),
            "case {case}"
        );
        let Some(footprint) = plan.footprint else {
            continue;
        };
        let [x0, y0, x1, y1] = footprint;
        let noise = random.below(9);
        let samples = scene(&mut random, ((x1 - x0) as u32, (y1 - y0) as u32), noise);
        let any = |random: &mut Random| samples[random.below(samples.len())];
        let (limits, limits_name) = [
            (Limits::Contiguous, "contiguous"),
            (Limits::Discontiguous, "discontiguous"),
        ][random.below(2)];
        let (sampling, sampling_name) = [
            (Sampling::Continuous, "continuous"),
            (Sampling::Once, "once"),
            (Sampling::Swatch, "swatch"),
        ][random.below(3)];
        let swatch = (sampling == Sampling::Swatch).then(|| any(&mut random));
        let protect = (random.below(3) == 0).then(|| any(&mut random));
        let (lab, rule) = grids(random.below(3));
        let tolerance = tolerance(&mut random);
        let mut request = json!({
            "version": 1, "tolerance": tolerance, "limits": limits_name, "sampling": sampling_name,
        });
        if swatch.is_some() {
            request["swatch"] = json!({"color": [0, 0, 0, 1]});
        }
        let request = request.to_string();
        let eraser = Eraser {
            request: &request,
            swatch,
            protect,
            lab,
        };
        let asked = eraser_oracle::BackgroundEraserRequest {
            tolerance,
            limits,
            sampling,
        };
        let references = eraser_oracle::ReferenceCodes { swatch, protect };
        let field = same_run(
            &mut random,
            &format!("case {case}, {at:?}, {request}, {lab:?}, {swatch:?}, {protect:?}"),
            |control| {
                live::eraser_field(&eraser, &brush, at, &dabs, footprint, &samples, control)
                    .map(wide_bits)
            },
            |job| {
                eraser_oracle::field(
                    &asked, &want, at, &dabs, footprint, &samples, rule, references, job,
                )
                .map(wide_bits)
            },
        );
        erased += usize::from(field.is_some_and(|f| f.iter().any(|&v| v != 0)));
    }
    assert!(erased > 400, "{erased}");
}

#[test]
fn what_is_like_a_colour_matches() {
    let mut random = Random(1011);
    let mut like = 0;
    for case in 0..3000 {
        let reference: [u16; 4] = std::array::from_fn(|_| random.next() as u16);
        let tolerance = tolerance(&mut random);
        let near = [300, 9000, 65536][random.below(3)];
        let p: Vec<[u16; 4]> = (0..300)
            .map(|_| {
                reference.map(|v| {
                    let v = i64::from(v) + random.below(2 * near) as i64 - near as i64;
                    v.clamp(0, 65535) as u16
                })
            })
            .collect();
        for place in 0..3 {
            let (lab, rule) = grids(place);
            let want = eraser_oracle::Matcher::new(rule, reference);
            for (p, got) in p.iter().zip(live::like(lab, reference, tolerance, &p)) {
                let want = want.admits(*p, tolerance);
                assert_eq!(
                    got, want,
                    "case {case}, {lab:?}: {p:?} of {reference:?} at {tolerance}"
                );
                like += usize::from(want);
            }
        }
    }
    assert!(like > 50_000, "{like}");
}

#[test]
fn a_strokes_work_is_refused_as_it_was() {
    let text = json!({"version": 1, "hardness": 1.0, "roundness": 1.0, "angle_degrees": 0.0, "pixel": false});
    let want = brush_coverage_oracle::BrushRequest::parse(&text.to_string()).expect("a brush");
    let brush = BrushRequest::parse(&text.to_string()).expect("a brush");
    let at = (4000, 3000);
    let mut refused = 0;
    for count in 1..60 {
        let dabs: Vec<f64> = (0..count)
            .flat_map(|k| [40.0 * f64::from(k), 1500.0, 2000.0, 1.0])
            .collect();
        let plan = eraser_oracle::plan(&want, at, &dabs)
            .map(|p| (p.work_units, p.footprint, p.scratch_bytes));
        assert_eq!(live::eraser_plan(&brush, at, &dabs), plan, "{count} dabs");
        refused += usize::from(plan.is_err());
    }
    assert!((1..59).contains(&refused), "{refused}");
}
