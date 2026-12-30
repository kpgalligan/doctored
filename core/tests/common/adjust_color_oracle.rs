//! The Rust kernel `blood/adjust_color.blood` replaced, kept as its oracle: the core's own code as it
//! stood, but for its JSON.

use crate::adjust_math_oracle::{linear_to_srgb, rgb_to_hsl, srgb_to_linear};
use crate::vibrance_law_oracle::gain_and_anchor;

/// The Saturation slider's anchor weights: ROMM RGB's Y row (Photoshop's,
/// fitted on take3 VB-sat with the weights free: (0.287997, 0.712007,
/// -0.000004)), applied to the document's own linear values.
const S_ANCHOR: [f64; 3] = [0.288040, 0.711874, 0.000086];

/// A parsed `vibrance` op: the chroma-weighted gain and the flat
/// saturation slider that rides with it in the same dialog, as fractions
/// (Photoshop's units / 100).
#[derive(Clone)]
pub struct Vibrance {
    vibrance: f32,
    saturation: f32,
}

impl Vibrance {
    pub fn new(vibrance: f32, saturation: f32) -> Vibrance {
        Vibrance {
            vibrance,
            saturation,
        }
    }

    pub fn is_identity(&self) -> bool {
        self.vibrance == 0.0 && self.saturation == 0.0
    }

    /// Whether the Saturation stage moves anything (a slider at 0 skips its
    /// stage, so a caller skips the decode and encode around it too).
    pub fn moves_saturation(&self) -> bool {
        self.saturation != 0.0
    }

    /// The unbound form: one ENCODED triple in [0, 1] decoded through the sRGB
    /// curve, both stages, encoded back. Identity returns `rgb` bit for bit.
    pub fn apply(&self, rgb: [f32; 3]) -> [f32; 3] {
        if self.is_identity() {
            return rgb;
        }
        let linear = self.vibrance_linear(rgb.map(srgb_to_linear));
        self.saturation_linear(linear).map(linear_to_srgb)
    }

    /// The Vibrance stage alone through the sRGB curve, on one ENCODED triple:
    /// the Sponge's target on a CMYK record's `L` pass and through a float
    /// document's display encoding. At 0 it returns `encoded` bit for bit.
    pub fn vibrance_srgb(&self, encoded: [f32; 3]) -> [f32; 3] {
        if self.vibrance == 0.0 {
            return encoded;
        }
        self.vibrance_linear(encoded.map(srgb_to_linear))
            .map(linear_to_srgb)
    }

    /// The Vibrance stage (module doc) on the caller's LINEAR decode of a
    /// pixel; returns linear light. At 0 it returns `linear` bit for bit.
    pub fn vibrance_linear(&self, linear: [f32; 3]) -> [f32; 3] {
        if self.vibrance == 0.0 {
            return linear;
        }
        let l = linear.map(|c| f64::from(c).clamp(0.0, 1.0));
        let hi = l[0].max(l[1]).max(l[2]);
        let lo = l[0].min(l[1]).min(l[2]);
        let chroma = if hi > 0.0 {
            ((hi - lo) / hi).clamp(0.0, 1.0)
        } else {
            0.0
        };
        // Only the skin term of a positive slider reads the hue.
        let hue =
            (self.vibrance > 0.0 && hi > lo).then(|| f64::from(rgb_to_hsl(l.map(|c| c as f32))[0]));
        let (gain, share) = gain_and_anchor(f64::from(self.vibrance), chroma, hi, hue);
        pull(l, share * hi, gain).map(|c| c as f32)
    }

    /// The Saturation stage (module doc) on the caller's LINEAR decode of a
    /// pixel; returns linear light. At 0 it returns `linear` bit for bit.
    pub fn saturation_linear(&self, linear: [f32; 3]) -> [f32; 3] {
        if !self.moves_saturation() {
            return linear;
        }
        let l = linear.map(f64::from);
        let anchor = (0..3).map(|c| S_ANCHOR[c] * l[c]).sum();
        pull(l, anchor, (1.0 + f64::from(self.saturation)).max(0.0)).map(|c| c as f32)
    }
}

/// One stage's pull: `clamp01(anchor + (c − anchor)·k)` per component.
fn pull(rgb: [f64; 3], anchor: f64, k: f64) -> [f64; 3] {
    rgb.map(|c| (anchor + (c - anchor) * k).clamp(0.0, 1.0))
}
