//! The kernels beside the matting solvers in `blood/` against the Rust they replaced
//! (`common/<module>_oracle.rs`), bit for bit: trimap strokes and Content-Aware Fill's source brushes, the
//! foreground's colors and their protection, the unpremultiply, a mask's growth, a model's mask and Color Range.

use doctored_core::blood::probe::matting::{
    self as live, CanvasSpan, ModelMaskRequest, PlaneRect, Values,
};
use doctored_core::foreground_protection::protect;
use doctored_core::pixels::{GrayImage, RgbaImage};
use serde_json::{json, Value};

use crate::kernel_parity::{plane, plane_bits, same_run, size};
use crate::random_bits::{bit, bit64, bits64, Random, EDGES};
use crate::{color_range_band_oracle as range_oracle, foreground_protection_oracle};
use crate::{foreground_solve_oracle, mask_grow_oracle as grow_oracle, model_mask_oracle};
use crate::{sampling_radial_oracle, trimap_strokes_oracle, unpremultiply_oracle};

fn wide(random: &mut Random) -> f64 {
    (random.next() >> 11) as f64 / (1u64 << 53) as f64
}

/// A place on or around a canvas, at a pixel's center, on its edge or anywhere.
fn place(random: &mut Random, size: (u32, u32)) -> [f64; 2] {
    let mut along = |side: u32| {
        let v = (wide(random) * 1.6 - 0.3) * f64::from(side);
        match random.below(4) {
            0 => v.floor() + 0.5,
            1 => v.floor(),
            _ => v,
        }
    };
    [along(size.0), along(size.1)]
}

fn radius(random: &mut Random) -> f64 {
    [0.5, 1.0, 2.5, 0.5 + wide(random) * 9.0][random.below(4)]
}

fn labels(random: &mut Random, n: usize) -> Vec<u8> {
    let label = |random: &mut Random| [0, 128, 255][random.below(3)];
    (0..n).map(|_| label(random)).collect()
}

fn area(size: (u32, u32)) -> usize {
    size.0 as usize * size.1 as usize
}

#[test]
fn a_strokes_segment_matches() {
    let mut random = Random(930);
    let mut held = 0;
    for case in 0..60_000 {
        let size = size(&mut random, 40);
        let a = place(&mut random, size);
        let b = match random.below(4) {
            0 => a,
            1 => [a[0], place(&mut random, size)[1]],
            _ => place(&mut random, size),
        };
        let r = radius(&mut random);
        let got = live::segment(a, b, r, size);
        let want = trimap_strokes_oracle::Segment::new(a, b, r, 7, size.0, size.1);
        assert_eq!(bits64(got.origin), bits64(want.origin), "case {case}");
        assert_eq!(bits64(got.vector), bits64(want.vector), "case {case}");
        assert_eq!(
            bits64([got.inverse_length_squared, got.radius_squared]),
            bits64([want.inverse_length_squared, want.radius_squared]),
            "case {case}"
        );
        assert_eq!(got.bounds, want.bounds, "case {case}");
        // Points anywhere, and points a rounding away from the round cap's edge.
        let at: Vec<[f64; 2]> = (0..24)
            .map(|k| {
                if k < 8 {
                    return place(&mut random, size);
                }
                let (t, turn) = (wide(&mut random), wide(&mut random) * std::f64::consts::TAU);
                let near = |c: usize| a[c] + t * (b[c] - a[c]);
                [near(0) + r * turn.cos(), near(1) + r * turn.sin()]
            })
            .collect();
        for (p, got) in at.iter().zip(live::segment_distances(&got, &at)) {
            let from = want.distance_squared(p[0], p[1]);
            assert_eq!(bit64(got), bit64(from), "case {case}: {p:?}");
            held += usize::from(want.contains(p[0], p[1]));
        }
    }
    assert!(held > 100_000, "{held}");
}

fn stroke(random: &mut Random, size: (u32, u32)) -> Value {
    let points: Vec<[f64; 2]> = (0..1 + random.below(6))
        .map(|_| place(random, size))
        .collect();
    let label = ["background", "unknown", "foreground"][random.below(3)];
    json!({"label": label, "radius": radius(random), "points": points})
}

#[test]
fn trimap_strokes_match() {
    let mut random = Random(931);
    let mut refused = 0;
    for case in 0..220 {
        let most = [6, 40, 160][random.below(3)];
        let at = size(&mut random, most);
        let mut input = labels(&mut random, area(at));
        let strokes: Vec<Value> = (0..random.below(6))
            .map(|_| stroke(&mut random, at))
            .collect();
        let mut payload = json!({"version": 1, "width": at.0, "height": at.1, "strokes": strokes});
        match random.below(24) {
            0 => payload["version"] = json!(2),
            1 => payload["strokes"] = json!([{"label": "unknown", "radius": 1.0, "points": []}]),
            2 => {
                let far = json!([[0.0, 100_001.0]]);
                payload["strokes"] = json!([{"label": "unknown", "radius": 1.0, "points": far}]);
            }
            3 => payload["strokes"] = json!([{"label": "blue", "radius": 1.0, "points": [[0, 0]]}]),
            4 => {
                let n = input.len();
                input[random.below(n)] = 127;
            }
            _ => {}
        }
        let text = payload.to_string();
        let answer = same_run(
            &mut random,
            &format!("case {case}, {at:?}"),
            |control| live::strokes(&input, at, &text, control),
            |job| trimap_strokes_oracle::apply_strokes(&input, at.0, at.1, &text, job),
        );
        refused += usize::from(answer.is_none());
    }
    assert!((15..90).contains(&refused), "{refused}");
}

#[test]
fn a_trimaps_work_is_refused_as_it_was() {
    let at = (4000u32, 3000u32);
    let input = vec![128; area(at)];
    let across = [[0.0, 0.0], [4000.0, 3000.0]];
    let points: Vec<[f64; 2]> = (0..7).map(|k| across[k % 2]).collect();
    let stroke = json!({"label": "unknown", "radius": 3.0, "points": points});
    let text = json!({"version": 1, "width": at.0, "height": at.1, "strokes": [stroke]});
    let text = text.to_string();
    let answer = same_run(
        &mut Random(932),
        "72 million visits",
        |control| live::strokes(&input, at, &text, control),
        |job| trimap_strokes_oracle::apply_strokes(&input, at.0, at.1, &text, job),
    );
    assert!(answer.is_none());
}

/// Content-Aware Fill's source permission over brushes alone, as `inpaint_source_mask` drew them.
fn source_brushes(
    size: (u32, u32),
    all: bool,
    brushes: &[(bool, f64, Vec<[f64; 2]>)],
    job: crate::job_oracle::JobContext,
) -> Result<Vec<bool>, String> {
    job.check()?;
    let n = area(size);
    let mut output = Vec::with_capacity(n);
    while output.len() < n {
        job.check()?;
        output.resize((output.len() + 65536).min(n), all);
    }
    for (include, radius, points) in brushes {
        for i in 0..points.len().saturating_sub(1).max(1) {
            let next = points[(i + 1).min(points.len() - 1)];
            let label = u8::from(*include);
            let s = trimap_strokes_oracle::Segment::new(
                points[i], next, *radius, label, size.0, size.1,
            );
            for y in s.bounds[1]..s.bounds[3] {
                job.check()?;
                for x in s.bounds[0]..s.bounds[2] {
                    job.every(x - s.bounds[0])?;
                    if s.contains(x as f64 + 0.5, y as f64 + 0.5) {
                        output[y * size.0 as usize + x] = s.label != 0;
                    }
                }
            }
        }
    }
    Ok(output)
}

#[test]
fn a_source_brush_matches() {
    let mut random = Random(933);
    for case in 0..160 {
        let most = [12, 90][random.below(2)];
        let at = size(&mut random, most);
        let all = random.below(2) == 0;
        let brushes: Vec<(bool, f64, Vec<[f64; 2]>)> = (0..random.below(5))
            .map(|_| {
                let points = (0..1 + random.below(5)).map(|_| place(&mut random, at));
                let points = points.collect();
                (random.below(2) == 0, radius(&mut random), points)
            })
            .collect();
        let operations: Vec<Value> = brushes
            .iter()
            .map(|(include, radius, points)| {
                let op = if *include {
                    "include_brush"
                } else {
                    "exclude_brush"
                };
                json!({"op": op, "radius": radius, "points": points})
            })
            .collect();
        let initial = if all { "all" } else { "none" };
        let request = json!({"version": 1, "initial": initial, "operations": operations});
        same_run(
            &mut random,
            &format!("case {case}, {at:?}"),
            |control| live::source_mask(request.clone(), at, control),
            |job| source_brushes(at, all, &brushes, job),
        );
    }
}

#[test]
fn a_foregrounds_protection_matches() {
    let mut random = Random(934);
    let (mut corrected, mut protected) = (0, 0);
    for case in 0..160 {
        let most = [5, 30, 80][random.below(3)];
        let at = size(&mut random, most);
        let n = area(at);
        let codes = [3, 40, 256][random.below(3)];
        let opaque = |random: &mut Random| -> Vec<u8> {
            let mut byte = |c: usize| {
                if c == 3 {
                    255
                } else {
                    (random.below(codes) * 3) as u8
                }
            };
            (0..n * 4).map(|i| byte(i % 4)).collect()
        };
        let (mut source, mut estimated) = (opaque(&mut random), opaque(&mut random));
        for i in 0..n {
            if random.below(3) == 0 {
                estimated.copy_within(i * 4..i * 4 + 4, i * 4);
                let own: [u8; 4] = std::array::from_fn(|c| source[i * 4 + c]);
                estimated[i * 4..i * 4 + 4].copy_from_slice(&own);
            }
        }
        let share = random.below(5);
        let coverage = |random: &mut Random| -> Vec<u8> {
            let near = [0, 1, 127, 128, 246, 247, 255];
            let low = |random: &mut Random| random.below(150) as u8;
            let any = |random: &mut Random| near[random.below(7)];
            (0..n)
                .map(|_| {
                    if random.below(5) > share {
                        any(random)
                    } else {
                        low(random)
                    }
                })
                .collect()
        };
        let (alpha, prior) = (coverage(&mut random), coverage(&mut random));
        let mut user = labels(&mut random, n);
        if share > 1 {
            user.iter_mut()
                .for_each(|l| *l = if *l == 0 { 128 } else { *l });
        }
        match random.below(16) {
            0 => source[random.below(n) * 4 + 3] = 254,
            1 => estimated[random.below(n) * 4 + 3] = 0,
            2 => user[random.below(n)] = 3,
            _ => {}
        }
        let rgba = |bytes: Vec<u8>| RgbaImage::from_raw(at.0, at.1, bytes).expect("its size");
        let gray = |bytes: Vec<u8>| GrayImage::from_raw(at.0, at.1, bytes).expect("its size");
        let (source, estimated) = (rgba(source), rgba(estimated));
        let (alpha, prior) = (gray(alpha), gray(prior));
        let answer = same_run(
            &mut random,
            &format!("case {case}, {at:?}"),
            |control| {
                let p = protect(&source, &estimated, &alpha, &prior, &user, Some(control))?;
                let counts = [
                    p.eligible_pixels,
                    p.protected_by_source_color,
                    p.corrected_pixels,
                ];
                Ok((p.image.map(RgbaImage::into_raw), counts))
            },
            |job| {
                let p = foreground_protection_oracle::protect(
                    &source, &estimated, &alpha, &prior, &user, job,
                )?;
                let counts = [
                    p.eligible_pixels,
                    p.protected_by_source_color,
                    p.corrected_pixels,
                ];
                Ok((p.image.map(RgbaImage::into_raw), counts))
            },
        );
        if let Some((_, counts)) = answer {
            protected += counts[1];
            corrected += counts[2];
        }
    }
    assert!(
        protected > 1000 && corrected > 1000,
        "{protected} {corrected}"
    );
}

#[test]
fn a_foregrounds_colors_match() {
    let mut random = Random(935);
    for case in 0..150 {
        let at = match case {
            0 => (1, 1),
            1 => (1, 300),
            2 => (300, 1),
            3 => (90, 70),
            _ => size(&mut random, 50),
        };
        let mut input = plane(&mut random, at);
        if case % 3 > 0 {
            // A matte's own values, with flat stretches.
            for p in &mut input {
                p[3] = [0.0, 1.0, p[3].clamp(0.0, 1.0), 0.5][random.below(4)];
            }
        }
        same_run(
            &mut random,
            &format!("case {case}, {at:?}"),
            |control| live::foreground(input.clone(), at, control).map(plane_bits),
            |job| foreground_solve_oracle::solve(input.clone(), at, job).map(plane_bits),
        );
        let any = |random: &mut Random| std::array::from_fn(|_| random.unit());
        let colors: Vec<[f32; 6]> = input.iter().map(|_| any(&mut random)).collect();
        let size = (at.0 as usize, at.1 as usize);
        for (i, got) in live::foreground_relaxed(&input, size, &colors)
            .iter()
            .enumerate()
        {
            let place = (i % size.0, i / size.0);
            let want = foreground_solve_oracle::relaxed(&input, size, &colors, place);
            assert_eq!(bits64(*got), bits64(want), "case {case}: {place:?}");
        }
    }
}

#[test]
fn an_unpremultiply_matches() {
    for alpha in 0..=255 {
        for value in 0..=255 {
            let want = unpremultiply_oracle::straight(value, alpha, 255);
            assert_eq!(live::straight(value, alpha, 255), want, "{value} {alpha}");
        }
    }
    let mut random = Random(936);
    let edges = [
        0,
        1,
        2,
        254,
        255,
        256,
        32767,
        32768,
        65534,
        65535,
        u32::MAX - 1,
        u32::MAX,
    ];
    for value in edges {
        for alpha in edges {
            for maximum in edges {
                let want = unpremultiply_oracle::straight(value, alpha, maximum);
                assert_eq!(
                    live::straight(value, alpha, maximum),
                    want,
                    "{value} {alpha}"
                );
            }
        }
    }
    for _ in 0..3_000_000 {
        let (value, alpha) = (random.below(65536) as u32, random.below(65536) as u32);
        let want = unpremultiply_oracle::straight(value, alpha, 65535);
        assert_eq!(live::straight(value, alpha, 65535), want, "{value} {alpha}");
    }
    for _ in 0..200_000 {
        let planes = random.below(6);
        let wide: Vec<u16> = (0..planes).map(|_| random.next() as u16).collect();
        let narrow: Vec<u8> = (0..planes).map(|_| random.next() as u8).collect();
        let (mut got, mut want) = (wide.clone(), wide.clone());
        live::straighten_u16(&mut got);
        unpremultiply_oracle::straighten_u16(&mut want);
        assert_eq!(got, want, "{wide:?}");
        let (mut got, mut want) = (narrow.clone(), narrow.clone());
        live::straighten_u8(&mut got);
        unpremultiply_oracle::straighten_u8(&mut want);
        assert_eq!(got, want, "{narrow:?}");
    }
}

/// A small rect near the canvas's origin, or one whose ends reach what an offset and a size can hold.
fn rect(random: &mut Random) -> PlaneRect {
    let far = [i32::MIN, i32::MIN + 1, i32::MAX - 1, i32::MAX];
    let sides = [0, 1, u32::MAX - 1, u32::MAX];
    let mut side = || match random.below(12) {
        0 => sides[random.below(4)],
        _ => random.below(7) as u32,
    };
    let of = (side(), side());
    let mut offset = || match random.below(12) {
        0 => far[random.below(4)],
        _ => random.below(9) as i32 - 4,
    };
    (of, (offset(), offset()))
}

fn span(random: &mut Random) -> CanvasSpan {
    let far = [
        -(1i64 << 40),
        i64::from(i32::MIN),
        i64::from(u32::MAX),
        1 << 40,
    ];
    let mut end = || match random.below(16) {
        0 => far[random.below(4)],
        _ => random.below(12) as i64 - 4,
    };
    (end(), end(), end(), end())
}

#[test]
fn a_masks_rects_match() {
    let mut random = Random(937);
    let mut joined = 0;
    for _ in 0..400_000 {
        let (plane, span) = (rect(&mut random), span(&mut random));
        let got = live::union_with(plane, span);
        assert_eq!(
            got,
            grow_oracle::union_with(plane, span),
            "{plane:?} {span:?}"
        );
        joined += usize::from(got.is_some());
        let canvas = rect(&mut random).0;
        let want = grow_oracle::union_with_canvas(plane, canvas);
        assert_eq!(
            live::union_with_canvas(plane, canvas),
            want,
            "{plane:?} {canvas:?}"
        );
        let want = grow_oracle::holds(plane, span.0, span.1);
        assert_eq!(
            live::holds(plane, span.0, span.1),
            want,
            "{plane:?} {span:?}"
        );
        let before = [None, Some(span)][random.below(2)];
        let (x, y) = (random.below(20) as i64 - 9, random.below(20) as i64 - 9);
        let want = grow_oracle::widened(before, x, y);
        assert_eq!(live::widened(before, x, y), want, "{before:?} {x} {y}");
    }
    assert!(joined > 40_000, "{joined}");
}

#[test]
fn a_masks_growth_matches() {
    let mut random = Random(938);
    let small = |random: &mut Random| -> PlaneRect {
        let mut side = || random.below(9) as u32;
        let of = (side(), side());
        (of, (random.below(9) as i32 - 4, random.below(9) as i32 - 4))
    };
    let (mut cut, mut laid) = (0, 0);
    for case in 0..150_000 {
        let (from, other) = (small(&mut random), small(&mut random));
        // Mostly rects of which one holds the other, as the callers' do.
        let (x, y) = from.1;
        let inside = |random: &mut Random| -> PlaneRect {
            let (dx, dy) = (
                random.below(1 + from.0 .0 as usize) as u32,
                random.below(1 + from.0 .1 as usize) as u32,
            );
            let within = (from.0 .0 - dx, from.0 .1 - dy);
            let w = random.below(1 + within.0 as usize) as u32;
            let h = random.below(1 + within.1 as usize) as u32;
            ((w, h), (x + dx as i32, y + dy as i32))
        };
        let part = if random.below(5) == 0 {
            other
        } else {
            inside(&mut random)
        };
        let mut n = area(from.0);
        if random.below(20) == 0 {
            n += 1;
        }
        let outside = [0u16, 65535, 257][random.below(3)];
        let sparse = 1 + random.below(30);
        let mut sample = |outside: u16| match random.below(sparse) {
            0 => random.next() as u16,
            _ => outside,
        };
        let samples: Vec<u16> = (0..n).map(|_| sample(outside)).collect();
        let bytes: Vec<u8> = samples.iter().map(|v| (v >> 8) as u8).collect();
        let byte = (outside >> 8) as u8;
        let got = live::settled_u16(samples.clone(), from, part, outside);
        let want = grow_oracle::settled(samples.clone(), from, part, outside);
        assert_eq!(got, want, "case {case}: {from:?} {part:?}");
        cut += usize::from(got.is_some_and(|(to, _)| to != from));
        let got = live::settled_u8(bytes.clone(), from, part, byte);
        let want = grow_oracle::settled(bytes.clone(), from, part, byte);
        assert_eq!(got, want, "case {case}: {from:?} {part:?}");
        let samples = &samples[..area(part.0).min(n)];
        let bytes = &bytes[..samples.len()];
        let got = live::grown_u16(samples, part, from, outside);
        assert_eq!(
            got,
            grow_oracle::grown(samples, part, from, outside),
            "case {case}"
        );
        laid += usize::from(got.is_some());
        let got = live::grown_u8(bytes, part, from, byte);
        assert_eq!(
            got,
            grow_oracle::grown(bytes, part, from, byte),
            "case {case}"
        );
    }
    assert!(cut > 20_000 && laid > 50_000, "{cut} {laid}");
}

#[test]
fn a_models_mask_matches() {
    let mut random = Random(939);
    let mut refused = 0;
    for case in 0..300 {
        let mut side = || 1 + random.below(14) as u32;
        let (pw, ph, pc) = (side(), side(), 1 + side() % 4);
        let at = size(&mut random, 70);
        let logit = random.below(2) == 0;
        let mut plane: Vec<f32> = (0..(pw * ph * pc) as usize)
            .map(|_| match random.below(6) {
                0 => [0.0, -0.0, 1.0, 1.0 / 256.0, -1.0][random.below(5)],
                _ if logit => (random.unit() - 0.5) * 20.0,
                _ => random.unit() / pc as f32,
            })
            .collect();
        if random.below(12) == 0 {
            let n = plane.len();
            plane[random.below(n)] = [f32::NAN, f32::INFINITY][random.below(2)];
        }
        let x = random.below(at.0 as usize) as u32;
        let y = random.below(at.1 as usize) as u32;
        let frame = match random.below(3) {
            0 => [0, 0, at.0, at.1],
            _ => {
                let w = 1 + random.below((at.0 - x) as usize) as u32;
                [x, y, w, 1 + random.below((at.1 - y) as usize) as u32]
            }
        };
        let mut channels: Vec<usize> = (0..pc as usize).filter(|_| random.below(2) == 0).collect();
        if logit || channels.is_empty() {
            channels = vec![random.below(pc as usize)];
        }
        let request = ModelMaskRequest {
            frame,
            values: if logit {
                Values::Logit
            } else {
                Values::Probability
            },
            channels,
        };
        let clip: Option<Vec<u8>> =
            (random.below(2) == 0).then(|| (0..area(at)).map(|_| random.next() as u8).collect());
        let (clip, size) = (clip.as_deref(), (pw, ph, pc));
        let answer = same_run(
            &mut random,
            &format!("case {case}, {size:?} over {at:?}, {request:?}"),
            |control| live::model_coverage(&plane, size, &request, clip, at, control),
            |job| model_mask_oracle::model_mask_coverage(&plane, size, &request, clip, at, job),
        );
        refused += usize::from(answer.is_none());
        let cells = (pw as usize, ph as usize);
        let plane = &plane[..cells.0 * cells.1];
        let read = |i: usize| [plane[i], 0.0, 0.0, 1.0];
        for _ in 0..200 {
            let u = (wide(&mut random) * 1.4 - 0.2) * f64::from(pw);
            let v = (wide(&mut random) * 1.4 - 0.2) * f64::from(ph);
            let want = sampling_radial_oracle::sample_exact(&read, cells, (u, v), true)[0];
            let got = live::model_sample(plane, cells, (u, v));
            assert_eq!(bit64(got), bit64(want), "case {case}: {u} {v}");
        }
    }
    assert!((3..90).contains(&refused), "{refused}");
}

#[test]
fn a_hue_bands_coverage_matches() {
    let mut random = Random(940);
    let codes: Vec<f32> = (0..=20).map(|v| v as f32 / 20.0).collect();
    let check = |rgb: [f32; 3]| {
        for band in 0..7 {
            let want = range_oracle::band_coverage(band, rgb);
            assert_eq!(
                bit(live::band_coverage(band, rgb)),
                bit(want),
                "{band} {rgb:?}"
            );
        }
    };
    for &r in codes.iter().chain(&EDGES) {
        for &g in codes.iter().chain(&EDGES) {
            for &b in codes.iter().chain(&EDGES) {
                check([r, g, b]);
            }
        }
    }
    for _ in 0..400_000 {
        check(random.components());
    }
}

#[test]
fn color_ranges_distances_match() {
    let mut random = Random(941);
    let numbers = |random: &mut Random| match random.below(5) {
        0 => EDGES[random.below(EDGES.len())],
        1 => random.below(200) as f32,
        2 => f32::from_bits(random.next() as u32),
        _ => random.unit() * 200.0,
    };
    for _ in 0..1_500_000 {
        let (a, b, c) = (
            numbers(&mut random),
            numbers(&mut random),
            numbers(&mut random),
        );
        assert_eq!(
            bit(live::ramp(a, b, c)),
            bit(range_oracle::ramp(a, b, c)),
            "{a} {b} {c}"
        );
        let want = range_oracle::cluster_weight(a, b);
        assert_eq!(bit(live::cluster_weight(a, b)), bit(want), "{a} {b}");
        let size = (
            random.next() as u32 >> random.below(32),
            random.below(9000) as u32,
        );
        let want = range_oracle::cluster_radius(a, size);
        assert_eq!(
            bit(live::cluster_radius(a, size)),
            bit(want),
            "{a} {size:?}"
        );
        // Colors about the skin's centre, where the ramp falls.
        let near = [70.0f32, 18.0, 19.0].map(|v| v + (random.unit() - 0.5) * 70.0);
        let lab = [near, near, near, [a, b, c]][random.below(4)];
        let fuzziness = [0.0, 40.0, 200.0, random.unit() * 200.0, a][random.below(5)];
        let want = range_oracle::skin_coverage([0.0; 3], lab, fuzziness);
        assert_eq!(
            bit(live::skin_coverage(lab, fuzziness)),
            bit(want),
            "{lab:?} {fuzziness}"
        );
    }
}
