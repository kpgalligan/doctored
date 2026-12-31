//! The Rust kernel `blood/doc_retouch.blood` replaced, kept as its oracle: the core's own code as it stood: its two tone curves.

pub fn shaped(v: f32, e: f32, range: u8, burn: bool) -> f32 {
    let k = e / 3.0;
    match (range, burn) {
        (0, false) => k + v * (1.0 - k),
        (0, true) => ((v - k) / (1.0 - k)).max(0.0),
        (1, false) => v.powf(1.0 / (1.0 + e)),
        (1, true) => v.powf(1.0 + e),
        (2, false) => (v / (1.0 - k)).min(1.0),
        (2, true) => v * (1.0 - k),
        _ => unreachable!("range is validated by dodge_burn_layer"),
    }
}

/// Protect Tones (#1): the fully exposed values of one channel GROUP — an
/// RGB pixel's [R, G, B], or one of a CMYK document's two `L` passes — moved
/// together so the group keeps its hue and saturation. With `V` the group's
/// largest value, every value is scaled by `shaped(V) / V`, so the brightest
/// channel takes the plain curve and the others keep their ratios to it; a
/// group at `V = 0` (black) takes `shaped(0)` on each value. Every result
/// stays in [0, 1]: each value is at most `V`, so at most `shaped(V)`. A group
/// of one value, or of equal values, is the plain curve — so a single plane
/// and the CMYK K pass `[L_k; 3]` are unchanged by it. `values` are
/// overwritten with their targets; the caller's coverage lerp follows.
pub fn protected(values: &mut [f32], e: f32, range: u8, burn: bool) {
    let v = values.iter().copied().fold(0.0f32, f32::max);
    if v <= 0.0 {
        let floor = shaped(0.0, e, range, burn);
        values.iter_mut().for_each(|value| *value = floor);
        return;
    }
    let scale = shaped(v, e, range, burn) / v;
    values.iter_mut().for_each(|value| *value *= scale);
}
