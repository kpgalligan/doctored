//! Inputs for the tests that hold the layer styles' Blood kernels to the Rust they replaced (`blood_style_*.rs`).

use doctored_core::style::{
    Contour, ContourCurve, ContourPoint, ContourPreset, GradientFill, GradientStop, GradientStyle,
};

use crate::random_bits::{Random, EDGES};

/// In [0, 1), with all the bits an f64 has.
pub fn unit(random: &mut Random) -> f64 {
    (random.next() >> 11) as f64 / (1u64 << 53) as f64
}

/// Coverage: a disc with a hard or soft edge, noise, two codes, a few touched pixels, nothing or everything.
pub fn coverage(random: &mut Random, (w, h): (u32, u32)) -> Vec<u8> {
    let (cx, cy) = (unit(random) * f64::from(w), unit(random) * f64::from(h));
    let reach = 1.0 + unit(random) * f64::from(w.max(h)) * 0.5;
    let soft = [0.001, 1.0, 6.0][random.below(3)];
    let kind = random.below(9);
    (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| match kind {
            0 => random.next() as u8,
            1 => [0, 255, 127, 128][random.below(4)],
            2 => [0, 255][usize::from(reach > 6.0)],
            3 => [0, random.next() as u8][usize::from(random.below(30) == 0)],
            4 => [0, 255][usize::from(x > w / 3 && y > h / 4)],
            _ => {
                let far = (f64::from(x) + 0.5 - cx).hypot(f64::from(y) + 0.5 - cy);
                (((reach - far) / soft + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8
            }
        })
        .collect()
}

/// A size or a radius a plane is worked at: whole, fractional up to `most`, or one no plane should be: none, below 0,
/// infinite or a NaN. Not an f32's largest numbers, at which the kernels walk every offset or sum every row.
pub fn px(random: &mut Random, most: f32) -> f32 {
    match random.below(12) {
        0 => EDGES[random.below(EDGES.len())].min(most),
        1 => [f32::INFINITY, f32::NEG_INFINITY, f32::NAN, -3.0][random.below(4)],
        2..=5 => (random.unit() * most).round(),
        6 => (random.unit() * most).round() + 0.5,
        _ => random.unit() * most,
    }
}

/// A fraction: whole percents, 0, 1, any, or an edge.
pub fn share(random: &mut Random) -> f32 {
    match random.below(8) {
        0 => 0.0,
        1 => 1.0,
        2 => EDGES[random.below(EDGES.len())],
        3 | 4 => random.below(101) as f32 / 100.0,
        _ => random.unit(),
    }
}

/// A place on a layer, around its corner or as far as an i64 goes without its pixels wrapping past it.
pub fn origin(random: &mut Random) -> (i64, i64) {
    let mut one = || match random.below(6) {
        0 => (random.next() >> 2) as i64 - (1 << 61),
        _ => random.below(400) as i64 - 200,
    };
    (one(), one())
}

/// A preset, or a curve through 2 to 16 points with or without corners.
pub fn contour(random: &mut Random) -> Contour {
    if random.below(3) == 0 {
        return Contour::Preset(ContourPreset::ALL[random.below(10)]);
    }
    let count = 2 + random.below(15);
    let whole = random.below(2) == 0;
    let mut xs: Vec<f32> = (0..count)
        .map(|_| {
            let x = random.unit() * 255.0;
            if whole {
                x.round()
            } else {
                x
            }
        })
        .collect();
    if random.below(2) == 0 {
        xs[0] = 0.0;
        xs[count - 1] = 255.0;
    }
    xs.sort_by(f32::total_cmp);
    xs.dedup();
    let odd = random.below(20) == 0;
    let points: Vec<ContourPoint> = xs
        .into_iter()
        .map(|x| ContourPoint {
            x,
            y: match odd {
                true if random.below(4) == 0 => EDGES[random.below(EDGES.len())],
                _ => (random.unit() * 255.0).round(),
            },
            corner: random.below(4) == 0,
        })
        .collect();
    ContourCurve::new(&points).map_or(Contour::default(), Contour::Custom)
}

pub const GRADIENT_STYLES: [GradientStyle; 6] = [
    GradientStyle::Linear,
    GradientStyle::Radial,
    GradientStyle::Angle,
    GradientStyle::Reflected,
    GradientStyle::Diamond,
    GradientStyle::ShapeBurst,
];

/// A fill of up to `most` stops, some at one position, and none now and then.
pub fn fill(random: &mut Random, most: usize) -> GradientFill {
    let count = if random.below(40) == 0 {
        0
    } else {
        1 + random.below(most)
    };
    let shared = random.below(3) == 0;
    let mut stops: Vec<GradientStop> = (0..count)
        .map(|_| {
            let midpoint = |random: &mut Random| match random.below(3) {
                0 => 0.5,
                1 => [0.05, 0.95][random.below(2)],
                _ => 0.05 + 0.9 * random.unit(),
            };
            let position = random.unit();
            GradientStop {
                position: match random.below(4) {
                    _ if shared => (position * 3.0).round() / 3.0,
                    0 => position.round(),
                    1 => (position * 100.0).round() / 100.0,
                    _ => position,
                },
                color: std::array::from_fn(|_| random.next() as u8),
                opacity: match random.below(12) {
                    0 => EDGES[random.below(EDGES.len())],
                    1..=4 => random.below(101) as f32 / 100.0,
                    _ => random.unit(),
                },
                ink: None,
                midpoint: midpoint(random),
                opacity_midpoint: midpoint(random),
            }
        })
        .collect();
    stops.sort_by(|a, b| a.position.total_cmp(&b.position));
    GradientFill {
        stops,
        style: GRADIENT_STYLES[random.below(6)],
        angle: match random.below(6) {
            0 => EDGES[random.below(EDGES.len())],
            1..=3 => random.below(49) as f32 * 15.0 - 360.0,
            _ => random.unit() * 720.0 - 360.0,
        },
        scale: match random.below(6) {
            0 => EDGES[random.below(EDGES.len())],
            1 | 2 => 1.0,
            _ => 0.1 + random.unit() * 1.5,
        },
        reverse: random.below(2) == 0,
        align_with_layer: random.below(2) == 0,
        dither: random.below(3) == 0,
        smoothness: match random.below(5) {
            0 => 0.0,
            1 => EDGES[random.below(EDGES.len())],
            2 | 3 => 1.0,
            _ => random.unit(),
        },
    }
}
