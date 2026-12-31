//! The f32 Lab pair, `lab_to_srgb` and a profile's matrix back from the PCS as the core ran them before Blood, for
//! `blood_neural.rs`.

use crate::adjust_math_oracle::linear_to_srgb;

const D50: [f32; 3] = [0.96422, 1.00000, 0.82521];
const EPSILON: f32 = 216.0 / 24389.0;
const KAPPA: f32 = 24389.0 / 27.0;
const GAMUT_SLACK: f64 = 1.0e-3;

fn f_inverse(t: f32) -> f32 {
    let cube = t * t * t;
    if cube > EPSILON {
        cube
    } else {
        (116.0 * t - 16.0) / KAPPA
    }
}

pub fn pcs_to_linear(rows: &[[f64; 3]; 3], xyz: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| (0..3).map(|k| rows[i][k] * xyz[k]).sum())
}

/// Through the built-in sRGB model's matrix.
pub fn lab_to_srgb(lab: [f32; 3]) -> Option<([f32; 3], bool)> {
    if lab.iter().any(|v| !v.is_finite()) {
        return None;
    }
    let fy = (lab[0] + 16.0) / 116.0;
    let fx = fy + lab[1] / 500.0;
    let fz = fy - lab[2] / 200.0;
    let xyz = [
        f_inverse(fx) * D50[0],
        f_inverse(fy) * D50[1],
        f_inverse(fz) * D50[2],
    ];
    let rows = doctored_core::blood::probe_edges::srgb_rows()?;
    let linear = pcs_to_linear(&rows, xyz.map(f64::from));
    let in_gamut = linear
        .iter()
        .all(|v| (-GAMUT_SLACK..=1.0 + GAMUT_SLACK).contains(v));
    Some((linear.map(|v| linear_to_srgb(v as f32)), in_gamut))
}
