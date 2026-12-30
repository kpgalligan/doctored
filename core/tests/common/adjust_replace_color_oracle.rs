//! The Rust kernel `blood/adjust_replace_color.blood` replaced, kept as its oracle: the core's own code as it
//! stood, but for its JSON.

use crate::adjust_hue_saturation_oracle::HueSaturation;

/// The distance, in code units, that still counts as the exact colour: a
/// code's trip through [0, 1] in f32 (`v / 255 · 255`) can land a few 1e-5
/// away from itself, and `fuzziness: 0` must still match the colour it was
/// sampled from. Far below any real colour difference (one code is 1.0).
const EXACT: f32 = 1e-3;

/// A parsed `replace_color` op.
#[derive(Clone)]
pub struct ReplaceColor {
    /// The sampled colours in 0…255 code units.
    colors: Vec<[f32; 3]>,
    fuzziness: f32,
    edit: HueSaturation,
}

impl ReplaceColor {
    pub fn new(colors: Vec<[f32; 3]>, fuzziness: f32, edit: HueSaturation) -> ReplaceColor {
        ReplaceColor {
            colors,
            fuzziness,
            edit,
        }
    }

    /// The weight in [0, 1] of the straight RGB triple `rgb` (in [0, 1])
    /// against the nearest listed colour (module doc).
    pub fn weight(&self, rgb: [f32; 3]) -> f32 {
        let code = rgb.map(|v| v * 255.0);
        let d = self
            .colors
            .iter()
            .map(|c| {
                let e = [code[0] - c[0], code[1] - c[1], code[2] - c[2]];
                (e[0] * e[0] + e[1] * e[1] + e[2] * e[2]).sqrt()
            })
            .fold(f32::INFINITY, f32::min);
        falloff(d, self.fuzziness)
    }

    /// One straight RGB triple in [0, 1]: `w` of the way to its
    /// Hue/Saturation edit. Full weight takes the edit verbatim and zero
    /// weight returns the input untouched, so neither end is a lerp's
    /// rounding.
    pub fn apply(&self, rgb: [f32; 3]) -> [f32; 3] {
        let w = self.weight(rgb);
        if w <= 0.0 {
            return rgb;
        }
        let edited = self.edit.apply(rgb);
        if w >= 1.0 {
            return edited;
        }
        std::array::from_fn(|c| rgb[c] + w * (edited[c] - rgb[c]))
    }
}

/// The weight of a pixel `distance` code units from its nearest colour at
/// `fuzziness` (module doc): 1 within `f/2` (or [`EXACT`]), a linear falloff
/// to 0 at `f`, 0 beyond. The CMYK op measures its distance over the four
/// inks (`cmyk_adjust_ink`).
pub fn falloff(distance: f32, fuzziness: f32) -> f32 {
    let f = fuzziness;
    if distance <= (f / 2.0).max(EXACT) {
        1.0
    } else if distance < f {
        2.0 * (f - distance) / f
    } else {
        0.0
    }
}
