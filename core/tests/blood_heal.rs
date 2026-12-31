//! The Spot Healing Brush's types in `blood/spot_heal_type.blood`, the healing family's components in
//! `blood/heal_components.blood`, the contour offset in `blood/doc_select.blood` and the two bounds in
//! `blood/layer_rect.blood` and `blood/fill_align_box.blood`, against the Rust they replaced
//! (`common/<module>_oracle.rs`), bit for bit: pixels, regions, indices in order, refusals, checkpoints and
//! cancels, and in binary64 a fitted trend and an offset's score.

use doctored_core::blood::probe_fill::{self as live, AlignMask, Ask, Cell, Window};
use doctored_core::spot_heal_type::{SpotHealParams, SpotHealType, SHIPPED};

use crate::blood_fill::{distance, keys, plane, told, window, Kind};
use crate::doc_select_oracle;
use crate::fill_align_box_oracle::{align_box, nonzero_rect, MaskCoverage};
use crate::heal_components_oracle as parts;
use crate::kernel_parity::same_run;
use crate::random_bits::{bit, bit64, Random};
use crate::spot_heal_type_oracle as types;

// ----------------------------------------------------- the two types --

/// Heals `cases` windows as `kind`; answers how many were healed and how many refused.
fn heals<S: Kind, const C: usize>(
    random: &mut Random,
    kind: SpotHealType,
    cases: usize,
) -> [usize; 2] {
    let mut seen = [0; 2];
    for case in 0..cases {
        let window = window::<S>(random, C, 80);
        let params = match random.below(3) {
            0 => SHIPPED,
            _ => SpotHealParams {
                band: 1 + random.below(8),
                tile: random.below(12),
                detrend: random.below(3) > 0,
            },
        };
        let wanted = types::SpotHealParams {
            band: params.band,
            tile: params.tile,
            detrend: params.detrend,
        };
        let (ring, seed) = ([-3.0, 0.0, 9.5, 30.0, 60.0][random.below(5)], random.next());
        let sdf = (random.below(2) == 0).then(|| distance(&window));
        let bare = random.below(8);
        let solid: Option<Vec<bool>> = (random.below(2) == 0).then(|| {
            let real = |_| random.below(8) >= bare;
            (0..window.hole.len()).map(real).collect()
        });
        let case = format!("{kind:?} {case}: {}, {params:?}, {ring}", told(&window));
        let answer = same_run(
            random,
            &case,
            |control| {
                let ask = Ask {
                    kind,
                    params,
                    solid: solid.as_deref(),
                    ring,
                    seed,
                    sdf: sdf.clone(),
                    fill: false,
                    lift: 0,
                };
                S::synthesize(window.clone(), ask, control).map(|(rgb, region)| (keys(rgb), region))
            },
            |job| {
                let plane = plane::<S, C>(&window);
                let (solid, sdf) = (solid.as_deref(), sdf.clone());
                let out = if kind == SpotHealType::ProximityMatch {
                    types::proximity_match(&plane, wanted, ring, sdf, job)
                } else {
                    types::create_texture(&plane, wanted, solid, seed, sdf, job)
                };
                out.map(|(rgb, region)| (keys(rgb), region))
            },
        );
        seen[usize::from(answer.is_none())] += 1;
    }
    seen
}

#[test]
fn a_proximity_match_is_the_same() {
    let mut random = Random(1301);
    let kind = SpotHealType::ProximityMatch;
    for [healed, refused] in [
        heals::<u8, 3>(&mut random, kind, 150),
        heals::<f32, 3>(&mut random, kind, 150),
        heals::<f32, 4>(&mut random, kind, 150),
    ] {
        assert!(healed > 15 && refused > 15, "{healed} {refused}");
    }
}

/// A stroke wide enough that the search's stride is coarse, and refined after.
#[test]
fn a_wide_proximity_match_is_the_same() {
    let mut random = Random(1302);
    let (w, h) = (330usize, 300usize);
    let hole: Vec<bool> = (0..w * h)
        .map(|i| (i % w).abs_diff(70) <= 50 && (i / w).abs_diff(150) <= 50)
        .collect();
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
        kind: SpotHealType::ProximityMatch,
        params: SHIPPED,
        solid: None,
        ring: 170.0,
        seed: 0,
        sdf: None,
        fill: false,
        lift: 0,
    };
    let (got, control) =
        crate::job_oracle::controlled(0, |control| u8::synthesize(window.clone(), ask, control));
    let job = crate::job_oracle::Job::default();
    let context = crate::job_oracle::JobContext::new(&job);
    let plane = plane::<u8, 3>(&window);
    let want = types::proximity_match(&plane, types::SHIPPED, 170.0, None, context);
    assert!(want.is_ok());
    assert!(got == want);
    crate::job_oracle::same_job(&control, &job, "a wide stroke");
}

#[test]
fn a_created_texture_is_the_same() {
    let mut random = Random(1303);
    let kind = SpotHealType::CreateTexture;
    for [healed, _] in [
        heals::<u8, 3>(&mut random, kind, 150),
        heals::<f32, 3>(&mut random, kind, 150),
        heals::<f32, 4>(&mut random, kind, 150),
    ] {
        assert!(healed > 60, "{healed}");
    }
    // Nothing solid under the stroke.
    let window = window::<u8>(&mut random, 3, 40);
    let none = vec![false; window.hole.len()];
    let ask = Ask {
        kind,
        params: SHIPPED,
        solid: Some(&none),
        ring: 21.0,
        seed: 0,
        sdf: None,
        fill: false,
        lift: 0,
    };
    let got = u8::synthesize(window, ask, &Default::default());
    assert_eq!(got, Err(types::TEXTURE_NOTHING.to_string()));
}

#[test]
fn a_trend_and_a_score_are_the_same() {
    let mut random = Random(1304);
    let (mut scored, mut flat) = (0, 0);
    for case in 0..400 {
        let window = window::<f32>(&mut random, 3, 60);
        let place = |i: usize| [(i % window.w) as i64, (i / window.w) as i64];
        // A scatter, one pixel, a row, a column or a diagonal.
        let line = random.below(6);
        let row = random.below(window.h.min(window.w)) as i64;
        let share = 1 + random.below(20);
        let mut pool: Vec<[i64; 2]> = (0..window.rgb.len() / 3).map(place).collect();
        pool.retain(|p| match line {
            0 => p[1] == row,
            1 => p[0] == row,
            2 => p[0] == p[1],
            3 => *p == [row, row],
            _ => random.below(20) < share,
        });
        let pairs: Vec<(i64, i64)> = pool.iter().map(|p| (p[0], p[1])).collect();
        let plane = plane::<f32, 3>(&window);
        let want = types::Trend::<3>::fit(&plane, &pairs);
        let got = live::trend(&window, &pool);
        let mut flat_want = [0.0; 14];
        flat_want[..3].copy_from_slice(&want.mean);
        flat_want[4..7].copy_from_slice(&want.slope_x);
        flat_want[8..11].copy_from_slice(&want.slope_y);
        (flat_want[12], flat_want[13]) = want.centre;
        assert_eq!(
            got.map(bit64),
            flat_want.map(bit64),
            "{case}: {}",
            told(&window)
        );
        flat += u32::from(want.slope_x == [0.0; 3]);

        // The score, summed here as the oracle's closure sums it.
        let d = [random.below(9) as i64 - 4, random.below(9) as i64 - 4];
        let usable = |p: [i64; 2]| {
            let (x, y) = (p[0] + d[0], p[1] + d[1]);
            let inside = x >= 0 && y >= 0 && x < window.w as i64 && y < window.h as i64;
            let q = inside.then(|| y as usize * window.w + x as usize);
            q.filter(|q| window.data[*q])
        };
        let (mut sum, mut landed) = (0f64, 0);
        for &p in &pool {
            if let Some(q) = usable(p) {
                let at = p[1] as usize * window.w + p[0] as usize;
                let mut one = 0f64;
                for c in 0..3 {
                    let v = f64::from(window.rgb[at * 3 + c]) - f64::from(window.rgb[q * 3 + c]);
                    one += v * v;
                }
                sum += one;
                landed += 1;
            }
        }
        let want = match landed {
            _ if landed * 2 < pool.len() => f64::NAN,
            0 => 0.0,
            _ => sum / landed as f64,
        };
        let got = live::proximity_score(&window, &[], &pool, d);
        assert_eq!(bit64(got), bit64(want), "{case}: {d:?}");
        scored += u32::from(want > 0.0);
    }
    assert!(scored > 150 && flat > 100, "{scored} {flat}");
}

// ----------------------------------------------------- the components --

fn covered(random: &mut Random, (w, h): (usize, usize)) -> Vec<bool> {
    let share = random.below(9);
    let kind = random.below(5);
    let period = 1 + random.below(6);
    (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            match kind {
                0 => true,
                1 => (x / period + y / period).is_multiple_of(2),
                // Rings, one inside another.
                2 => x.min(w - 1 - x).min(y).min(h - 1 - y) % 3 == 0,
                _ => random.below(8) < share,
            }
        })
        .collect()
}

#[test]
fn a_covered_set_splits_the_same() {
    let mut random = Random(1311);
    let mut found = 0;
    for case in 0..300 {
        let (w, h) = (1 + random.below(120), 1 + random.below(90));
        let covered = covered(&mut random, (w, h));
        let name = format!("{case}: {w}x{h}");
        let split = same_run(
            &mut random,
            &name,
            |control| live::components(&covered, (w, h), control),
            |job| {
                let all = parts::components_with_context(&covered, w, h, job)?;
                Ok(all.into_iter().map(|c| (c.pixels, c.bounds)).collect())
            },
        );
        let bound = same_run(
            &mut random,
            &name,
            |control| live::component_bound(&covered, (w, h), control),
            |job| parts::component_count_bound(&covered, w, h, job),
        );
        let bytes: Vec<u8> = (covered.iter())
            .map(|c| if *c { 128 + random.below(128) } else { random.below(128) } as u8)
            .collect();
        for threshold in [128, 1] {
            same_run(
                &mut random,
                &name,
                |control| live::component_bound_bytes(&bytes, threshold, (w, h), control),
                |job| {
                    let over = |i: usize| bytes[i] >= threshold;
                    parts::component_count_bound_where(w, h, over, job)
                },
            );
        }
        let split = split.expect("nothing refuses").len();
        assert!(split as u64 <= bound.expect("nothing refuses"), "{name}");
        found += split;
    }
    assert!(found > 20_000, "{found}");
}

#[test]
fn a_component_has_the_same_window() {
    let mut random = Random(1312);
    // Every premultiplied byte under every alpha, malformed ones too, then strokes.
    for case in 0..80 {
        let (w, h) = if case == 0 {
            (256, 256)
        } else {
            (3 + random.below(110), 3 + random.below(110))
        };
        let overlay: Vec<u8> = (0..w * h)
            .flat_map(|i| {
                let (value, alpha) = ((i % 256) as u8, (i / 256) as u8);
                if case == 0 {
                    return [value, 255 - value, value / 2, alpha];
                }
                let alpha = [0, 255, random.below(256)][random.below(3)];
                let colour = |random: &mut Random| random.below(alpha + 2).min(255) as u8;
                let rgb = [(); 3].map(|()| colour(&mut random));
                [rgb[0], rgb[1], rgb[2], alpha as u8]
            })
            .collect();
        let covered: Vec<bool> = overlay
            .iter()
            .skip(3)
            .step_by(4)
            .map(|a| *a >= 128)
            .collect();
        let job = crate::job_oracle::Job::default();
        let context = crate::job_oracle::JobContext::new(&job);
        let all = parts::components_with_context(&covered, w, h, context).expect("no cancel");
        for part in all.iter().take(3) {
            let (x0, y0, x1, y1) = match case {
                0 => (0, 0, 255, 255),
                _ => part.box_padded(w as u32, h as u32),
            };
            let size = ((x1 - x0 + 1) as usize, (y1 - y0 + 1) as usize);
            same_run(
                &mut random,
                &format!("{case}: {w}x{h} at {x0} {y0}, {size:?}"),
                |control| {
                    let at = ((x0, y0), size);
                    live::window_buffers(part.pixels.clone(), &overlay, w, at, control)
                },
                |job| part.window_buffers(&overlay, w, (x0, y0), size, job),
            );
        }
    }
}

// ---------------------------------------------- the contour, the bounds --

#[test]
fn a_contour_moves_the_same() {
    let mut random = Random(1321);
    for case in 0..200 {
        let (w, h) = (1 + random.below(90), 1 + random.below(90));
        let covered = covered(&mut random, (w, h));
        let mask: Vec<u8> = (covered.iter())
            .map(|c| if *c { 128 + random.below(128) } else { random.below(128) } as u8)
            .collect();
        let offset = [1.0, -1.0, 0.0, 0.25, 7.5, -3.3, f32::INFINITY][random.below(7)];
        same_run(
            &mut random,
            &format!("{case}: {w}x{h}, {offset}"),
            |control| {
                let mut out = mask.clone();
                let field = live::offset_contour(&mut out, (w, h), offset, control)?;
                Ok((field.into_iter().map(bit).collect::<Vec<_>>(), out))
            },
            |job| {
                let inside = |i: usize| mask[i] >= 128;
                let field = doc_select_oracle::signed_distance_from_membership(w, h, inside, job)?;
                let mut out = mask.clone();
                doc_select_oracle::offset_contour(&mut out, w, h, offset, job)?;
                Ok((field.into_iter().map(bit).collect(), out))
            },
        );
        same_run(
            &mut random,
            &format!("{case}: {w}x{h}, a hole"),
            |control| {
                let field = live::hole_distance(&covered, (w, h), control)?;
                Ok(field.into_iter().map(bit).collect::<Vec<_>>())
            },
            |job| {
                let field = crate::inpaint_em_oracle::hole_distance(&covered, w, h, job)?;
                Ok(field.into_iter().map(bit).collect())
            },
        );
    }
}

#[test]
fn a_plane_and_a_mask_are_bounded_the_same() {
    let mut random = Random(1322);
    let (mut boxed, mut whole) = (0, 0);
    for case in 0..20_000 {
        let (w, h) = (random.below(40), random.below(40));
        let share = [0, 1, 1, 2, 40][random.below(5)];
        let covered: Vec<bool> = (0..w * h).map(|_| random.below(200) < share).collect();
        let size = (w as u32, h as u32);
        let set = |i: usize| covered[i];
        assert_eq!(
            live::nonzero_rect(size, set),
            nonzero_rect(size, set),
            "{case}: {covered:?}"
        );
        let canvas = match random.below(8) {
            0 => (u32::MAX, u32::MAX),
            _ => (random.below(60) as u32, random.below(60) as u32),
        };
        let mut place = || match random.below(12) {
            0 => i32::MAX - random.below(30) as i32,
            1 => i32::MIN + random.below(30) as i32,
            _ => random.below(80) as i32 - 40,
        };
        let offset = (place(), place());
        let samples = (w * h) as u64 + u64::from(random.below(20) == 0);
        let (outside, enabled) = ([0, 0, 0, 0, 255][random.below(5)], random.below(8) > 0);
        let got = live::align_box(
            canvas,
            Some(AlignMask {
                covered: &set,
                samples,
                dimensions: size,
                offset,
                outside,
                enabled,
            }),
        );
        let want = align_box(
            canvas,
            Some(MaskCoverage {
                covered: &set,
                samples,
                dimensions: size,
                offset,
                outside,
                enabled,
            }),
        );
        assert_eq!(got, want, "{case}: {canvas:?} {size:?} {offset:?}");
        let all = align_box(canvas, None);
        assert_eq!(live::align_box(canvas, None), all);
        boxed += u32::from(want != all);
        whole += u32::from(want == all);
    }
    assert!(boxed > 1_000 && whole > 2_000, "{boxed} {whole}");
}
