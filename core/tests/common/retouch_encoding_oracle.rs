//! The Rust kernel `blood/retouch_encoding.blood` replaced, kept as its oracle: the core's own code as it
//! stood.

use std::sync::OnceLock;

use crate::adjust_math_oracle::{linear_to_srgb, srgb_to_linear};

const FLOAT_RANGE_MAX: f32 = 65504.0;

/// The logarithm's slope above white: the sRGB OETF's own derivative at 1
/// (`1.055 · (1 / 2.4)`), which is what makes the join C1.
const SHOULDER: f64 = 1.055 / 2.4;

/// `S`: the code of one unit of `f`, so that `f(FLOAT_RANGE_MAX)` is 65535.
fn scale() -> f64 {
    static SCALE: OnceLock<f64> = OnceLock::new();
    *SCALE.get_or_init(|| 65535.0 / (1.0 + SHOULDER * f64::from(FLOAT_RANGE_MAX).ln()))
}

/// One linear sample as its W code (module doc). Odd in `linear`; a sample
/// inside the stored range lands inside ±65535.
pub fn encode(linear: f32) -> f32 {
    let u = f64::from(linear.abs());
    let f = if u <= 1.0 {
        f64::from(linear_to_srgb(u as f32))
    } else {
        1.0 + SHOULDER * u.ln()
    };
    (scale() * f).copysign(f64::from(linear)) as f32
}

/// One W code as its linear sample, the inverse of [`encode`], answered
/// inside `±FLOAT_RANGE_MAX` whatever the code.
pub fn decode(code: f32) -> f32 {
    let f = f64::from(code.abs()) / scale();
    let u = if f <= 1.0 {
        f64::from(srgb_to_linear(f as f32))
    } else {
        ((f - 1.0) / SHOULDER).exp()
    };
    u.min(f64::from(FLOAT_RANGE_MAX)).copysign(f64::from(code)) as f32
}

/// `linear` with every RGB sample encoded and alpha kept: the plane a float
/// heal or fill hands its kernel. `Err` when it cannot be allocated.
pub fn encode_plane(linear: &[[f32; 4]]) -> Result<Vec<[f32; 4]>, String> {
    let mut work = Vec::new();
    work.try_reserve_exact(linear.len())
        .map_err(|_| "could not allocate precision output".to_string())?;
    work.extend(
        linear
            .iter()
            .map(|p| [encode(p[0]), encode(p[1]), encode(p[2]), p[3]]),
    );
    Ok(work)
}

/// The write: each RGB sample of `linear` whose code in `work` differs
/// bitwise from its own encoding becomes `decode` of that code. A sample the
/// kernel left alone is not decoded, so it keeps its bits; alpha is never
/// written (the kernels keep it).
pub fn decode_changed(work: &[[f32; 4]], linear: &mut [[f32; 4]]) {
    for (code, pixel) in work.iter().zip(linear.iter_mut()) {
        for c in 0..3 {
            if encode(pixel[c]).to_bits() != code[c].to_bits() {
                pixel[c] = decode(code[c]);
            }
        }
    }
}
