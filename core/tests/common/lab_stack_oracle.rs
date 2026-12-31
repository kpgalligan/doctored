//! The Rust kernel `blood/lab_stack.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::icc_lut_oracle::{lab_to_xyz, xyz_to_lab};
use crate::lab_select_oracle::{codes, units};

/// The luma weights over the stored channels that read L\* alone (the red
/// codes): `focus_stack::winners`' and `panorama_seam::seams`' `luma`.
pub const LIGHTNESS_LUMA: [f32; 3] = [1.0, 0.0, 0.0];

/// The codes' L\*a\*b\* as `f64`.
fn lab(codes: [u16; 4]) -> [f64; 3] {
    units(codes).map(f64::from)
}

/// `[Y, Y, Y]`: Y = `icc_lut::lab_to_xyz(lab_select::units(codes))[1]`, D50
/// linear light (module doc, **The reader**). Alpha is ignored.
pub fn linear_y(codes: [u16; 4]) -> [f64; 3] {
    let y = lab_to_xyz(lab(codes))[1];
    [y, y, y]
}

/// The codes with their XYZ multiplied by `2^stops` (module doc, **The
/// write**): codes → L\*a\*b\* → XYZ × 2^stops → L\*a\*b\* →
/// `lab_select::codes`; alpha kept. `stops == 0` returns `codes` unchanged.
pub fn vignette_codes(pixel: [u16; 4], stops: f32) -> [u16; 4] {
    if stops == 0.0 {
        return pixel;
    }
    let gain = f64::from(stops).exp2();
    let xyz = lab_to_xyz(lab(pixel)).map(|v| v * gain);
    let out = codes(xyz_to_lab(xyz).map(|v| v as f32));
    [out[0], out[1], out[2], pixel[3]]
}

/// Each frame's Seamless Tones gain becomes `[g[0], 1, 1]`: the Lightness
/// gain alone (module doc, **Auto-Blend**).
pub fn lightness_gains(gains: &mut [[f32; 3]]) {
    for gain in gains {
        gain[1] = 1.0;
        gain[2] = 1.0;
    }
}
