//! The Rust kernel `blood/color_range_band.blood` replaced, kept as its oracle: the core's own
//! code as it stood, but for the bands' names.

use crate::adjust_math_oracle::decompose;

pub fn band_coverage(band: usize, rgb: [f32; 3]) -> f32 {
    let rgb = rgb.map(|v| v.clamp(0.0, 1.0));
    let parts = decompose(rgb);
    let amount = if parts.primary == band {
        parts.primary_amount
    } else if parts.secondary == band {
        parts.secondary_amount
    } else {
        0.0
    };
    let max = rgb[0].max(rgb[1]).max(rgb[2]);
    (amount * (2.0 - max)).clamp(0.0, 1.0)
}

pub const SKIN_DEFAULT_FUZZINESS: f32 = 40.0;

const SKIN_LAB: [f32; 3] = [70.0, 18.0, 19.0];
const SKIN_RAMP: [f32; 4] = [0.0, 18.0, 0.25, 0.0];
const SKIN_MIN_SHOULDER: f32 = 0.01;

pub fn skin_coverage(rgb: [f32; 3], lab: [f32; 3], fuzziness: f32) -> f32 {
    // The shipped LAB member reads only Lab; `rgb` is the HSV family's input,
    // kept so the take's three families share one signature.
    let _ = rgb;
    let d = lab
        .iter()
        .zip(SKIN_LAB)
        .map(|(v, c)| (v - c) * (v - c))
        .sum::<f32>()
        .sqrt();
    let [t1, t0, s1, s0] = SKIN_RAMP;
    let tolerance = t1 * fuzziness + t0;
    let shoulder = (s1 * fuzziness + s0).max(SKIN_MIN_SHOULDER);
    ramp(d, tolerance, shoulder)
}

pub fn ramp(distance: f32, tolerance: f32, softness: f32) -> f32 {
    if distance <= tolerance {
        1.0
    } else if softness == 0.0 {
        0.0
    } else {
        (1.0 - (distance - tolerance) / softness).clamp(0.0, 1.0)
    }
}

pub fn cluster_radius(range_percent: f32, dimensions: (u32, u32)) -> f32 {
    range_percent / 100.0 * dimensions.0.max(dimensions.1) as f32
}

pub fn cluster_weight(distance: f32, radius: f32) -> f32 {
    if radius <= 0.0 {
        return if distance <= 0.0 { 1.0 } else { 0.0 };
    }
    (1.0 - distance / radius).clamp(0.0, 1.0)
}
