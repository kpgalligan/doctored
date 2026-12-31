//! The Rust kernel `blood/gradient_field.blood` replaced, kept as its oracle: the core's own code as it stood, but for what checks a request.

use doctored_core::blood::probe::stacks::{FieldStop, FieldStyle};

pub fn midpoint_fraction(f: f32, m: f32) -> f32 {
    if m == 0.5 {
        return f;
    }
    if f <= m {
        f / (2.0 * m)
    } else {
        0.5 + (f - m) / (2.0 * (1.0 - m))
    }
}

pub fn parameter(point: [f64; 2], from: [f64; 2], to: [f64; 2], radial: bool) -> f64 {
    let delta = [to[0] - from[0], to[1] - from[1]];
    let length = delta[0].hypot(delta[1]);
    if radial {
        (point[0] - from[0]).hypot(point[1] - from[1]) / length
    } else {
        // Normalize first to retain stable finite behavior for tiny segments.
        ((point[0] - from[0]) * (delta[0] / length) + (point[1] - from[1]) * (delta[1] / length))
            / length
    }
    .clamp(0., 1.)
}

pub fn round_midpoint(m: f32) -> f32 {
    ((f64::from(m) * 100.0).round() / 100.0) as f32
}

pub fn styled_parameter(point: [f64; 2], from: [f64; 2], to: [f64; 2], style: FieldStyle) -> f64 {
    match style {
        FieldStyle::Linear => return parameter(point, from, to, false),
        FieldStyle::Radial => return parameter(point, from, to, true),
        FieldStyle::Angle | FieldStyle::Reflected | FieldStyle::Diamond => {}
    }
    let delta = [to[0] - from[0], to[1] - from[1]];
    let length = delta[0].hypot(delta[1]);
    let unit = [delta[0] / length, delta[1] / length];
    let offset = [point[0] - from[0], point[1] - from[1]];
    let u = (offset[0] * unit[0] + offset[1] * unit[1]) / length;
    let v = (offset[1] * unit[0] - offset[0] * unit[1]) / length;
    let t = match style {
        FieldStyle::Angle => {
            let turn = v.atan2(u) / std::f64::consts::TAU;
            turn - turn.floor()
        }
        FieldStyle::Reflected => u.abs(),
        _ => u.abs() + v.abs(),
    };
    if t.is_finite() {
        t.clamp(0., 1.)
    } else {
        0.
    }
}

pub fn segment(
    count: usize,
    t: f32,
    position_of: impl Fn(usize) -> f32,
) -> Option<(usize, usize, f32)> {
    if count == 0 {
        return None;
    }
    let (first, last) = (0, count - 1);
    if t.is_nan() || t <= position_of(first) {
        return Some((first, first, 0.0));
    }
    if t >= position_of(last) {
        return Some((last, last, 0.0));
    }
    for i in 0..last {
        let (a, b) = (position_of(i), position_of(i + 1));
        if t >= a && t < b {
            let span = b - a;
            let f = if span > 0.0 { (t - a) / span } else { 1.0 };
            return Some((i, i + 1, f));
        }
    }
    Some((last, last, 0.0))
}

pub fn classic_color<const N: usize>(
    count: usize,
    t: f32,
    position_of: impl Fn(usize) -> f32,
    midpoint_of: impl Fn(usize) -> f32,
    color_of: impl Fn(usize) -> [f32; N],
) -> [f32; N] {
    let Some((i, j, f)) = segment(count, t, position_of) else {
        return [0.0; N];
    };
    let a = color_of(i);
    if i == j {
        return a;
    }
    let f = midpoint_fraction(f, midpoint_of(i));
    let b = color_of(j);
    let before = if i > 0 { color_of(i - 1) } else { a };
    let after = if j + 1 < count { color_of(j + 1) } else { b };
    let (f2, f3) = (f * f, f * f * f);
    let h00 = 2.0 * f3 - 3.0 * f2 + 1.0;
    let h10 = f3 - 2.0 * f2 + f;
    let h01 = -2.0 * f3 + 3.0 * f2;
    let h11 = f3 - f2;
    std::array::from_fn(|c| {
        let (m_i, m_j) = ((b[c] - before[c]) / 2.0, (after[c] - a[c]) / 2.0);
        h00 * a[c] + h10 * m_i + h01 * b[c] + h11 * m_j
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClassicBound {
    Unbounded,
    Bracket,
}

pub fn smooth_color<const N: usize>(
    count: usize,
    t: f32,
    k: f32,
    bound: ClassicBound,
    position_of: impl Fn(usize) -> f32,
    midpoint_of: impl Fn(usize) -> f32,
    color_of: impl Fn(usize) -> [f32; N],
) -> [f32; N] {
    if k >= 1.0 && bound == ClassicBound::Unbounded {
        return classic_color(count, t, position_of, midpoint_of, color_of);
    }
    let Some((i, j, f)) = segment(count, t, &position_of) else {
        return [0.0; N];
    };
    let f = if i == j {
        f
    } else {
        midpoint_fraction(f, midpoint_of(i))
    };
    let (a, b) = (color_of(i), color_of(j));
    let mut classic = classic_color(count, t, position_of, midpoint_of, color_of);
    if bound == ClassicBound::Bracket {
        // `max`/`min`, not `clamp`: never a panic, whatever the numbers.
        for (c, v) in classic.iter_mut().enumerate() {
            *v = v.max(a[c].min(b[c])).min(a[c].max(b[c]));
        }
        if k >= 1.0 {
            return classic;
        }
    }
    std::array::from_fn(|c| {
        let linear = a[c] + (b[c] - a[c]) * f;
        (1.0 - k) * linear + k * classic[c]
    })
}

pub fn classic_two<const N: usize>(a: [f32; N], b: [f32; N], t: f32) -> [f32; N] {
    classic_color(2, t, |i| i as f32, |_| 0.5, |i| if i == 0 { a } else { b })
}

pub fn stop_color(stops: &[FieldStop], t: f32, style: FieldStyle, k: f32) -> [f32; 4] {
    let Some((i, j, f)) = segment(stops.len(), t, |i| stops[i].position) else {
        return [0.0; 4];
    };
    let a = stops[i].color;
    if i == j {
        return a;
    }
    let b = stops[j].color;
    let fc = midpoint_fraction(f, stops[i].midpoint);
    let fa = midpoint_fraction(f, stops[i].opacity_midpoint);
    let mut out: [f32; 4] = std::array::from_fn(|c| {
        let g = if c == 3 { fa } else { fc };
        a[c] + (b[c] - a[c]) * g
    });
    if classic(style) {
        let rgb = smooth_color(
            stops.len(),
            t,
            k,
            ClassicBound::Unbounded,
            |s| stops[s].position,
            |s| stops[s].midpoint,
            |s| {
                let c = stops[s].color;
                [c[0], c[1], c[2]]
            },
        );
        out[..3].copy_from_slice(&rgb);
    }
    out
}

pub fn scalar_over(
    original: u16,
    stops: &[FieldStop],
    t: f32,
    opacity: f64,
    style: FieldStyle,
    k: f32,
) -> u16 {
    let color = stop_color(stops, t, style, k);
    let a = opacity * f64::from(color[3]);
    (f64::from(original) * (1. - a) + f64::from(color[0]) * 65535. * a)
        .clamp(0., 65535.)
        .round() as u16
}

/// `FieldStyle::classic`.
fn classic(style: FieldStyle) -> bool {
    !matches!(style, FieldStyle::Diamond)
}
