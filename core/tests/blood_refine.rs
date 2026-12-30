//! The edge stage with its distance field, Depth Blur, the premultiplied mix and the reference point in
//! `blood/` against the Rust they replaced (`common/<module>_oracle.rs`), bit for bit: values, refusals,
//! checkpoints, reports and cancels.

use doctored_core::blood::probe::ops::{self as live, Display};
use serde_json::{json, Map, Value};

use crate::blood_detail::{percent, picture, range, range_of};
use crate::depth_blur_oracle::{self, DepthBlur, DepthPlane, DisplayEncoding};
use crate::doc_select_oracle::signed_distance_from_membership;
use crate::edge_refine_oracle::{self, EdgeRefine};
use crate::kernel_parity::{plane_bits, same_run, size};
use crate::random_bits::{bit, bits, bits64, Random};
use crate::{reference_point_oracle, style_composite_oracle};

fn unit(random: &mut Random) -> f64 {
    (random.next() >> 11) as f64 / (1u64 << 53) as f64
}

fn floats(values: Vec<f32>) -> Vec<u32> {
    values.into_iter().map(bit).collect()
}

/// A canvas map: a turn, a flip, a scale, a rotation or any six numbers.
fn matrix(random: &mut Random) -> [f64; 6] {
    let (x, y) = (
        unit(random) * 8000.0 - 4000.0,
        (unit(random) * 800.0).round(),
    );
    let forms = [
        [0.0, 1.0, -1.0, 0.0],
        [-1.0, 0.0, 0.0, -1.0],
        [0.0, -1.0, 1.0, 0.0],
        [-1.0, 0.0, 0.0, 1.0],
        [1.0, 0.0, 0.0, -1.0],
        [1.0, 0.0, 0.0, 1.0],
    ];
    match random.below(5) {
        0 => {
            let near = (unit(random) - 0.5) * [0.0, 0.9, 1.1][random.below(3)];
            let [a, b, c, d] = forms[random.below(6)].map(|v| v + near);
            [a, b, c, d, x, y]
        }
        1 => {
            let (sin, cos) = (unit(random) * 6.3).sin_cos();
            [cos, sin, -sin, cos, x, y]
        }
        2 => [unit(random) * 9.0, 0.0, 0.0, unit(random) * 9.0, x, y],
        3 => std::array::from_fn(|_| f64::from(random.component()) * 1000.0),
        _ => std::array::from_fn(|_| f64::from_bits(random.next())),
    }
}

#[test]
fn a_reference_point_matches() {
    let mut random = Random(720);
    let forms = [
        [0.0, 1.0, -1.0, 0.0],
        [-1.0, 0.0, 0.0, -1.0],
        [0.0, -1.0, 1.0, 0.0],
        [-1.0, 0.0, 0.0, 1.0],
        [1.0, 0.0, 0.0, -1.0],
    ];
    let mut turned = [0; 6];
    for _ in 0..2_000_000 {
        let m = matrix(&mut random);
        let mut place = || match random.below(6) {
            0 => [i32::MIN, i32::MAX, 0, -1][random.below(4)],
            1 => random.next() as i32,
            _ => random.below(20_000) as i32 - 10_000,
        };
        let (point, anchor) = ((place(), place()), [place(), place()]);
        let offsets = [(place(), place()), (place(), place())];
        assert_eq!(
            live::mapped(point, m),
            reference_point_oracle::mapped(point, m),
            "{point:?} by {m:?}"
        );
        assert_eq!(
            live::mapped_anchor(anchor, m, offsets),
            reference_point_oracle::mapped_anchor(anchor, m, offsets[0], offsets[1]),
            "{anchor:?} by {m:?} from {offsets:?}"
        );
        let before = (random.below(9000) as u32, random.next() as u32);
        assert_eq!(
            bits64(live::rotate_canvas_map(m, before)),
            bits64(reference_point_oracle::rotate_canvas_map(m, before)),
            "{m:?} of {before:?}"
        );
        let linear = [m[0], m[1], m[2], m[3]].map(f64::round);
        let want = forms.iter().position(|form| *form == linear);
        assert_eq!(live::turn(m).map(|k| k as usize), want, "{m:?}");
        turned[want.unwrap_or(5)] += 1;
    }
    assert!(turned.iter().all(|&n| n > 10_000), "{turned:?}");
}

#[test]
fn a_premultiplied_mix_matches() {
    let mut random = Random(721);
    for _ in 0..2_000_000 {
        let (a, b): ([f32; 5], [f32; 5]) = (random.components(), random.components());
        let t = random.component();
        for clamp in [false, true] {
            assert_eq!(
                bits(live::mix_planes(a, b, t, clamp)),
                bits(style_composite_oracle::mix_premultiplied_planes(
                    a, b, t, clamp
                )),
                "{a:?} to {b:?} by {t}, {clamp}"
            );
            let [a, b]: [[f32; 4]; 2] = [a, b].map(|p| [p[0], p[1], p[2], p[3]]);
            assert_eq!(
                bits(live::mix_planes(a, b, t, clamp)),
                bits(style_composite_oracle::mix_premultiplied_planes(
                    a, b, t, clamp
                )),
                "{a:?} to {b:?} by {t}, {clamp}"
            );
        }
    }
}

/// Coverage: a hard or soft disc, noise, nothing or everything.
fn coverage(random: &mut Random, (w, h): (u32, u32)) -> Vec<f32> {
    let centre = (unit(random) * f64::from(w), unit(random) * f64::from(h));
    let reach = 1.0 + unit(random) * f64::from(w.max(h)) * 0.6;
    let soft = [0.001, 1.0, 9.0][random.below(3)];
    let kind = random.below(7);
    (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| {
            let (dx, dy) = (f64::from(x) + 0.5 - centre.0, f64::from(y) + 0.5 - centre.1);
            match kind {
                0 => random.unit(),
                1 => [0.0, 1.0, 0.5, 0.499_999_97][random.below(4)],
                2 => [0.0, 1.0][usize::from(reach > 9.0)],
                _ => (((reach - dx.hypot(dy)) / soft + 0.5).clamp(0.0, 1.0)) as f32,
            }
        })
        .collect()
}

#[test]
fn a_signed_distance_matches() {
    let mut random = Random(722);
    for case in 0..1_500 {
        let (w, h) = size(&mut random, [8, 40, 150][case % 3]);
        let inside: Vec<bool> = coverage(&mut random, (w, h))
            .iter()
            .map(|v| *v >= 0.5)
            .collect();
        let size = (w as usize, h as usize);
        same_run(
            &mut random,
            &format!("distance over {size:?}"),
            |job| live::signed_distance(size, &inside, job).map(floats),
            |job| signed_distance_from_membership(size.0, size.1, |i| inside[i], job).map(floats),
        );
    }
}

/// A guide: a picture's, or spikes among zeros, whose windows keep only what the running sums rounded.
fn guide(random: &mut Random, size: (u32, u32)) -> Vec<[f32; 3]> {
    if random.below(3) > 0 {
        let plane = picture(random, size);
        return plane.iter().map(|p| [p[0], p[1], p[2]]).collect();
    }
    let reach = [1.0, 1e4, 1e7][random.below(3)];
    (0..size.0 * size.1)
        .map(|_| match random.below(6) {
            0 => std::array::from_fn(|_| (random.unit() - 0.5) * reach),
            _ => [0.0; 3],
        })
        .collect()
}

#[test]
fn an_edge_stage_matches() {
    let mut random = Random(723);
    let mut refused = 0;
    for case in 0..1_500 {
        let size = size(&mut random, [8, 40, 130][case % 3]);
        let n = size.0 as usize * size.1 as usize;
        let (coverage, guide) = (coverage(&mut random, size), guide(&mut random, size));
        let marks = [0, 1, 40][random.below(3)];
        let area: Option<Vec<u8>> = (random.below(2) == 0).then(|| {
            let mut area: Vec<u8> = (0..n)
                .map(|_| match random.below(60) {
                    k if k < marks => [0, 255][random.below(2)],
                    _ => 128,
                })
                .collect();
            if random.below(12) == 0 {
                area[random.below(n)] = [1, 127, 129, 254][random.below(4)];
            }
            area
        });
        let radius = match random.below(6) {
            0 => 0.0,
            1 => 64.0,
            _ => random.unit() * 12.0,
        };
        let smart = random.below(2) == 0;
        if let Some(area) = &area {
            let want = edge_refine_oracle::area_includes(area);
            assert_eq!(live::area_includes(area), want);
            refused += usize::from(want.is_err());
        }
        same_run(
            &mut random,
            &format!(
                "{radius}, smart {smart}, over {size:?}, area {}",
                area.is_some()
            ),
            |job| {
                let how = (radius, smart);
                live::refine(&guide, &coverage, area.as_deref(), size, how, job).map(floats)
            },
            |job| {
                edge_refine_oracle::refine(
                    |i| guide[i],
                    &coverage,
                    area.as_deref(),
                    size,
                    EdgeRefine { radius, smart },
                    job,
                )
                .map(floats)
            },
        );
    }
    assert!(refused > 30, "{refused}");
    let control = doctored_core::job_control::DrJobControl::default();
    let short = live::refine(&[], &[0.5], None, (2, 1), (4.0, false), &control);
    assert!(short.is_err_and(|why| why.contains("plane length")));
}

impl DisplayEncoding for Display {
    fn encode(&self, linear: [f32; 4]) -> [f32; 4] {
        Display::encode(self, linear)
    }
    fn decode(&self, code: [f32; 4]) -> [f32; 4] {
        Display::decode(self, code)
    }
    fn scaled(&self, rgb: [f32; 3], op: &dyn Fn([f32; 3]) -> [f32; 3]) -> [f32; 3] {
        Display::scaled(self, rgb, op)
    }
    fn decode_changed(&self, linear: [f32; 4], code: [f32; 4], result: [f32; 4]) -> [f32; 4] {
        Display::decode_changed(self, linear, code, result)
    }
}

/// RFC 4648 base64 with padding.
fn base64(bytes: &[u8]) -> String {
    const CODE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for three in bytes.chunks(3) {
        let word = three
            .iter()
            .fold(0_u32, |word, b| word << 8 | u32::from(*b))
            << (8 * (3 - three.len()));
        for k in 0..4 {
            out.push(if k <= three.len() {
                char::from(CODE[(word >> (18 - 6 * k)) as usize & 63])
            } else {
                '='
            });
        }
    }
    out
}

/// A Depth Blur request as the live side takes it and as the oracle does.
struct Request {
    live: Map<String, Value>,
    oracle: DepthBlur,
}

/// A model's map: a ramp, two planes, a few levels (equal depths among them) or noise, in any units.
fn samples(random: &mut Random, (w, h): (u32, u32)) -> Vec<f32> {
    let (scale, base) = (random.unit() * 900.0 + 0.01, random.unit() * 50.0 - 25.0);
    let kind = random.below(4);
    let edge = random.below(w as usize) as u32;
    (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let v = match kind {
                0 => (x + 2 * y) as f32 / (w + 2 * h) as f32,
                1 => f32::from(u8::from(x > edge)),
                2 => random.below(5) as f32 / 4.0,
                _ => random.unit(),
            };
            v * scale + base
        })
        .collect()
}

fn request(random: &mut Random, map: (u32, u32), frame: [u32; 4]) -> Option<Request> {
    let raw = samples(random, map);
    let nearness = DepthPlane::normalized(raw.clone()).ok()?;
    let subject: Option<Vec<u8>> = (random.below(3) > 0).then(|| {
        let kind = random.below(3);
        let edge = random.below(map.0 as usize) as u32;
        (0..map.0 * map.1)
            .map(|i| match kind {
                0 => random.next() as u8,
                1 => [0, 255][usize::from(i % map.0 >= edge)],
                _ => [0, 0, 128, 255][random.below(4)],
            })
            .collect()
    });
    let [focal_distance, focal_range, blur_strength, haze, grain] =
        std::array::from_fn(|_| percent(random, 0.0, 100.0));
    let [warmth, brightness, saturation] = std::array::from_fn(|_| percent(random, -50.0, 50.0));
    let focus_subject = random.below(3) == 0 && subject.is_some();
    let focal_point = (random.below(3) == 0).then(|| {
        let [x, y, w, h] = frame.map(f64::from);
        [x + unit(random) * w, y + unit(random) * h]
    });
    let depth_only = random.below(6) == 0;
    let bytes: Vec<u8> = raw.iter().flat_map(|v| v.to_le_bytes()).collect();
    let mut depth = json!({
        "width": map.0, "height": map.1, "samples": base64(&bytes), "frame": frame,
    });
    if let Some(subject) = &subject {
        depth["subject"] = base64(subject).into();
    }
    let mut live = json!({
        "focus_subject": focus_subject, "focal_distance": focal_distance,
        "focal_range": focal_range, "blur_strength": blur_strength, "haze": haze,
        "warmth": warmth, "brightness": brightness, "saturation": saturation, "grain": grain,
        "depth_map_only": depth_only, "depth": depth,
    });
    if let Some(point) = focal_point {
        live["focal_point"] = json!(point);
    }
    let Value::Object(live) = live else {
        unreachable!("an object")
    };
    let oracle = DepthBlur {
        focal_distance,
        focal_range,
        blur_strength,
        haze,
        warmth,
        brightness,
        saturation,
        grain,
        focus_subject,
        focal_point,
        depth_only,
        depth: DepthPlane {
            width: map.0,
            height: map.1,
            nearness,
            subject,
            frame,
        },
    };
    Some(Request { live, oracle })
}

fn same_blur(
    random: &mut Random,
    request: &Request,
    size: (u32, u32),
    plane: &[[f32; 4]],
    visible: live::Visible,
    display: &Display,
) {
    // Every NaN of a float picture is one NaN here. `DisplayEncoding::decode_changed` (Rust still) keeps a component
    // whose bits Add Grain left alone, so of two NaNs in a pixel the one its luma's sum answers would
    // decide between a NaN and 65504; which it is, is the compiler's choice, and Rust's own debug and
    // release builds differ. A float document stores no NaN.
    let plane: Vec<[f32; 4]> = plane
        .iter()
        .map(|p| {
            p.map(|v| {
                if v.is_nan() && visible.is_some() {
                    f32::NAN
                } else {
                    v
                }
            })
        })
        .collect();
    let mut shown = request.live.clone();
    shown.remove("depth");
    same_run(
        random,
        &format!("{shown:?} over {size:?} in {visible:?}"),
        |job| {
            live::depth_blur(&request.live, (&plane, size), visible, display, job).map(plane_bits)
        },
        |job| {
            let encoding: Option<&dyn DisplayEncoding> = if visible.is_some() {
                Some(display)
            } else {
                None
            };
            let read = |i: usize| plane[i];
            request
                .oracle
                .plane_in(read, size, &range(visible), encoding, job)
                .map(plane_bits)
        },
    );
}

fn frame(random: &mut Random, (w, h): (u32, u32)) -> [u32; 4] {
    if random.below(2) == 0 {
        return [0, 0, w, h];
    }
    let (x, y) = (random.below(w as usize), random.below(h as usize));
    let (across, down) = (w as usize - x, h as usize - y);
    [x, y, 1 + random.below(across), 1 + random.below(down)].map(|v| v as u32)
}

#[test]
fn a_depth_blur_matches() {
    let mut random = Random(724);
    let display = Display::srgb();
    for case in 0..1_400 {
        let size = size(&mut random, [12, 60, 170][case % 3]);
        let plane = picture(&mut random, size);
        let map = (1 + random.below(24) as u32, 1 + random.below(24) as u32);
        let frame = frame(&mut random, size);
        let Some(request) = request(&mut random, map, frame) else {
            continue;
        };
        assert_eq!(
            live::depth_focus(&request.live).map(f64::to_bits),
            request.oracle.focus().map(f64::to_bits),
        );
        let visible = range_of(&mut random, &plane);
        same_blur(&mut random, &request, size, &plane, visible, &display);
    }
}

/// A frame past the field's most pixels: its guide is reduced first.
#[test]
fn a_depth_blur_over_a_reduced_field_matches() {
    let mut random = Random(725);
    let display = Display::srgb();
    let size = (2110, 2003);
    let plane = picture(&mut random, size);
    for visible in [None, Some(([0.0; 3], [7.0; 3]))] {
        let mut request =
            request(&mut random, (19, 14), [3, 1, 2103, 2001]).expect("a map with a range");
        // The disc is the slow part, and the small planes have it.
        request.live.insert("blur_strength".into(), 0.into());
        request.oracle.blur_strength = 0.0;
        same_blur(&mut random, &request, size, &plane, visible, &display);
    }
}

#[test]
fn the_depth_numbers_match() {
    let mut random = Random(726);
    for _ in 0..600_000 {
        let (fw, fh) = (1 + random.below(9000), 1 + random.below(9000));
        assert_eq!(
            live::depth_field_size((fw, fh)),
            DepthBlur::field_size(fw, fh),
            "{fw} by {fh}"
        );
        let size = (fw as u32, fh as u32);
        assert_eq!(live::depth_max_radius(size), DepthBlur::max_radius(size));
    }
    for _ in 0..4_000 {
        let field = [1 + random.below(12), 1 + random.below(12)];
        let cells = field[0] * field[1];
        let nearness: Vec<f32> = (0..cells).map(|_| random.unit() * 1.2 - 0.1).collect();
        let subject: Vec<f32> = match random.below(2) {
            0 => Vec::new(),
            _ => (0..cells).map(|_| random.unit() * 1.4 - 0.2).collect(),
        };
        let frame = [
            random.below(30),
            random.below(30),
            1 + random.below(60),
            1 + random.below(60),
        ];
        let radius = (
            [0.0, 1.0, 0.05, unit(&mut random)][random.below(4)],
            percent(&mut random, 0.0, 100.0),
            percent(&mut random, 0.0, 100.0),
            1 + random.below(100) as u32,
        );
        for _ in 0..200 {
            let at = (random.below(100), random.below(100));
            let of = (&nearness[..], &subject[..]);
            let want = depth_blur_oracle::depth_at(of, field, frame, at)
                .map(|(d, s)| bits64([d, s, depth_blur_oracle::rho(radius, d, s)]));
            let got = live::depth_numbers([[100, 100], field], frame, radius, of, at);
            assert_eq!(got.map(bits64), want, "{at:?} in {frame:?}, {radius:?}");
        }
    }
}

#[test]
fn a_depth_map_is_normalized_the_same() {
    let mut random = Random(727);
    let mut refused = [0; 2];
    for _ in 0..60_000 {
        let count = 1 + random.below(40) as u32;
        let mut raw = samples(&mut random, (count, 1));
        match random.below(12) {
            0 => raw[random.below(count as usize)] = random.component(),
            1 => {
                let one = raw[0];
                for v in &mut raw {
                    *v = one + (*v - one) * 1e-9;
                }
            }
            2 => raw[0] = [f32::MAX, f32::MIN, f32::INFINITY, f32::NAN][random.below(4)],
            _ => {}
        }
        let want = match DepthPlane::normalized(raw.clone()) {
            Ok(nearness) => Ok(floats(nearness)),
            Err(why) if why.contains("finite") => Err(3),
            Err(_) => Err(4),
        };
        if let Err(kind) = want {
            refused[kind as usize - 3] += 1;
        }
        assert_eq!(live::depth_normalized(raw).map(floats), want);
    }
    assert!(refused.iter().all(|&n| n > 1000), "{refused:?}");
}
