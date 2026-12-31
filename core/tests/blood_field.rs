//! The gradients' field and ramp and the stroke's distance in `blood/` against the Rust they replaced
//! (`common/<module>_oracle.rs`), bit for bit: values, refusals, checkpoints and cancels.

use doctored_core::blood::probe::stacks::{self as live, FieldStop, FieldStyle};

use crate::gradient_field_oracle::{self as field, ClassicBound};
use crate::kernel_parity::{same_run, size};
use crate::random_bits::{bit, bit64, bits, Random, EDGES};
use crate::style_stroke_distance_oracle as stroke;

fn unit(random: &mut Random) -> f64 {
    (random.next() >> 11) as f64 / (1u64 << 53) as f64
}

const STYLES: [FieldStyle; 5] = [
    FieldStyle::Linear,
    FieldStyle::Radial,
    FieldStyle::Angle,
    FieldStyle::Reflected,
    FieldStyle::Diamond,
];

#[test]
fn a_place_in_the_field_matches() {
    let mut random = Random(860);
    for round in 0..1_500_000 {
        let mut place = || -> [f64; 2] {
            std::array::from_fn(|_| match (round % 5, random.below(9)) {
                (0, _) => random.below(9) as f64 - 4.0,
                (1, 0) => f64::from(EDGES[random.below(EDGES.len())]),
                (2, _) => (unit(&mut random) - 0.5) * 2e-12,
                (3, _) => (unit(&mut random) - 0.5) * 2e9,
                _ => (unit(&mut random) * 8000.0).round() + 0.5 * (random.below(2) as f64),
            })
        };
        let (point, from, to) = (place(), place(), place());
        for style in STYLES {
            assert_eq!(
                bit64(live::styled_parameter(point, [from, to], style)),
                bit64(field::styled_parameter(point, from, to, style)),
                "{style:?} at {point:?} from {from:?} to {to:?}"
            );
        }
        for radial in [false, true] {
            assert_eq!(
                bit64(live::parameter(point, from, to, radial)),
                bit64(field::parameter(point, from, to, radial)),
                "{radial} at {point:?} from {from:?} to {to:?}"
            );
        }
    }
}

#[test]
fn a_midpoint_matches() {
    let mut random = Random(861);
    for m in (0..=1000).map(|k| k as f32 / 1000.0).chain(EDGES) {
        assert_eq!(
            bit(live::round_midpoint(m)),
            bit(field::round_midpoint(m)),
            "{m:?}"
        );
        for f in (0..=1000).map(|k| k as f32 / 1000.0).chain(EDGES) {
            assert_eq!(
                bit(live::midpoint_fraction(f, m)),
                bit(field::midpoint_fraction(f, m)),
                "{f:?} at {m:?}"
            );
        }
    }
    for _ in 0..2_000_000 {
        let (f, m) = (random.unit(), random.unit());
        assert_eq!(
            bit(live::midpoint_fraction(f, m)),
            bit(field::midpoint_fraction(f, m)),
            "{f:?} at {m:?}"
        );
        assert_eq!(
            bit(live::round_midpoint(m)),
            bit(field::round_midpoint(m)),
            "{m:?}"
        );
    }
}

/// A sorted list of up to `most` stops, some at one position.
fn stops(random: &mut Random, most: usize) -> Vec<FieldStop> {
    let count = random.below(most + 1);
    let (shared, coarse) = (random.below(3) == 0, random.below(3) == 0);
    let mut stops: Vec<FieldStop> = (0..count)
        .map(|_| {
            let midpoint = |random: &mut Random| match random.below(3) {
                0 => 0.5,
                1 => [0.05, 0.95][random.below(2)],
                _ => 0.05 + 0.9 * random.unit(),
            };
            let position = random.unit();
            FieldStop {
                position: if shared {
                    (position * 3.0).round() / 3.0
                } else if coarse {
                    (position * 100.0).round() / 100.0
                } else {
                    position
                },
                color: match random.below(12) {
                    0 => random.components(),
                    _ => std::array::from_fn(|_| random.unit()),
                },
                midpoint: midpoint(random),
                opacity_midpoint: midpoint(random),
            }
        })
        .collect();
    stops.sort_by(|a, b| a.position.total_cmp(&b.position));
    stops
}

#[test]
fn a_stops_ramp_matches() {
    let mut random = Random(862);
    let mut lengths = [0; 41];
    for _ in 0..60_000 {
        let most = [4, 4, 12, 40][random.below(4)];
        let stops = stops(&mut random, most);
        lengths[stops.len()] += 1;
        let count = stops.len();
        for _ in 0..12 {
            let t = match random.below(6) {
                0 => EDGES[random.below(EDGES.len())],
                1 if count > 0 => {
                    let at = stops[random.below(count)].position;
                    [at.next_down(), at, at.next_up()][random.below(3)]
                }
                _ => random.unit() * 1.1 - 0.05,
            };
            let k = match random.below(5) {
                0 => 1.0,
                1 => 0.0,
                2 => EDGES[random.below(EDGES.len())],
                _ => random.unit(),
            };
            let case = format!("{stops:?} at {t:?}, {k:?}");
            let position = |i: usize| stops[i].position;
            let segment =
                |found: Option<(usize, usize, f32)>| found.map(|(i, j, f)| (i, j, bit(f)));
            assert_eq!(
                segment(live::segment(&stops, t)),
                segment(field::segment(count, t, position)),
                "{case}"
            );
            let midpoint = |i: usize| stops[i].midpoint;
            macro_rules! ramps {
                ($n:literal) => {
                    let color =
                        |i: usize| -> [f32; $n] { std::array::from_fn(|c| stops[i].color[c]) };
                    let smooth = |bound| {
                        field::smooth_color::<$n>(count, t, k, bound, position, midpoint, color)
                    };
                    let want = [
                        field::classic_color::<$n>(count, t, position, midpoint, color),
                        smooth(ClassicBound::Unbounded),
                        smooth(ClassicBound::Bracket),
                    ];
                    assert_eq!(
                        live::ramps::<$n>(&stops, t, k).map(bits),
                        want.map(bits),
                        "{case}, {} channels",
                        $n
                    );
                };
            }
            ramps!(1);
            ramps!(3);
            ramps!(4);
            let style = STYLES[random.below(5)];
            assert_eq!(
                bits(live::stop_color(&stops, t, style, k)),
                bits(field::stop_color(&stops, t, style, k)),
                "{case}, {style:?}"
            );
            let (original, opacity) = (
                random.next() as u16,
                [1.0, unit(&mut random)][random.below(2)],
            );
            assert_eq!(
                live::scalar_over(original, &stops, t, opacity, style, k),
                field::scalar_over(original, &stops, t, opacity, style, k),
                "{original} under {case}, {style:?}, {opacity}"
            );
            let [a, b]: [[f32; 3]; 2] = [random.components(), random.components()];
            assert_eq!(
                bits(live::classic_two(a, b, t)),
                bits(field::classic_two(a, b, t)),
                "{a:?} to {b:?} at {t:?}"
            );
        }
    }
    assert!(lengths.iter().all(|&n| n > 100), "{lengths:?}");
}

/// Coverage: a disc with a hard or soft edge, noise, two codes, a few touched pixels, nothing or everything.
fn coverage(random: &mut Random, (w, h): (u32, u32)) -> Vec<u8> {
    let (cx, cy) = (unit(random) * f64::from(w), unit(random) * f64::from(h));
    let reach = 1.0 + unit(random) * f64::from(w.max(h)) * 0.5;
    let soft = [0.001, 1.0, 6.0][random.below(3)];
    let kind = random.below(8);
    (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| match kind {
            0 => random.next() as u8,
            1 => [0, 255, 127, 128][random.below(4)],
            2 => [0, 255][usize::from(reach > 6.0)],
            3 => [0, random.next() as u8][usize::from(random.below(30) == 0)],
            _ => {
                let far = (f64::from(x) + 0.5 - cx).hypot(f64::from(y) + 0.5 - cy);
                (((reach - far) / soft + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8
            }
        })
        .collect()
}

#[test]
fn a_strokes_distance_matches() {
    let mut random = Random(863);
    for round in 0..2500 {
        let most = if round % 100 == 0 { 140 } else { 40 };
        let size = size(&mut random, most);
        let plane = coverage(&mut random, size);
        let (w, h) = (size.0 as usize, size.1 as usize);
        let distances = |d: Vec<f32>| d.into_iter().map(bit).collect::<Vec<_>>();
        let case = format!("{size:?}, round {round}");
        same_run(
            &mut random,
            &case,
            |control| live::chamfer(&plane, size, control).map(distances),
            |job| stroke::chamfer_distance_to_inside(&plane, w, h, job).map(distances),
        );
        for to_inside in [false, true] {
            same_run(
                &mut random,
                &format!("{case}, to the inside {to_inside}"),
                |control| live::contour(&plane, size, to_inside, control).map(distances),
                |job| stroke::contour_distance(&plane, w, h, to_inside, job).map(distances),
            );
        }
        let width = match random.below(8) {
            0 => EDGES[random.below(EDGES.len())],
            1..=4 => 1.0 + random.below(12) as f32,
            _ => random.unit() * 9.0,
        };
        // A plane of another size grows nothing.
        let told = (size.0 + u32::from(random.below(12) == 0), size.1);
        same_run(
            &mut random,
            &format!("{case}, {width:?} outside"),
            |control| live::corner_band(&plane, told, width, true, control),
            |job| stroke::outside_corner_band(&plane, told.0, told.1, width, job),
        );
        same_run(
            &mut random,
            &format!("{case}, {width:?} inside"),
            |control| live::corner_band(&plane, told, width, false, control),
            |job| stroke::inside_corner_band(&plane, told.0, told.1, width, job),
        );
    }
}

#[test]
fn a_bands_alphas_match() {
    let mut random = Random(864);
    let codes = (0..=255).map(|code| code as f32 / 255.0);
    let known: Vec<f32> = codes.chain(EDGES).collect();
    for &a in &known {
        for &b in &known {
            assert_eq!(
                bit(live::band_under_layer(a, b)),
                bit(stroke::band_under_layer(a, b)),
                "{a:?} under {b:?}"
            );
            let c = known[random.below(known.len())];
            assert_eq!(
                bit(live::inner_half_alpha(a, b, c)),
                bit(stroke::inner_half_alpha(a, b, c)),
                "{a:?}, {b:?}, {c:?}"
            );
        }
    }
    for _ in 0..3_000_000 {
        let [a, b, c]: [f32; 3] = random.components();
        assert_eq!(
            bit(live::band_under_layer(a, b)),
            bit(stroke::band_under_layer(a, b)),
            "{a:?} under {b:?}"
        );
        assert_eq!(
            bit(live::inner_half_alpha(a, b, c)),
            bit(stroke::inner_half_alpha(a, b, c)),
            "{a:?}, {b:?}, {c:?}"
        );
        let x = [c * 40.0 - 20.0, f32::from_bits(random.next() as u32)][random.below(2)];
        assert_eq!(live::coverage_byte(x), stroke::coverage_byte(x), "{x:?}");
    }
    let pairs: Vec<[u8; 2]> = (0..=255u8)
        .flat_map(|a| (0..=255).map(move |b| [a, b]))
        .collect();
    let b: Vec<u8> = pairs.iter().map(|p| p[1]).collect();
    let mut got: Vec<u8> = pairs.iter().map(|p| p[0]).collect();
    let mut want = got.clone();
    live::multiply_planes(&mut got, &b);
    stroke::multiply_planes(&mut want, &b);
    assert!(got == want, "a product of two bytes");
}
