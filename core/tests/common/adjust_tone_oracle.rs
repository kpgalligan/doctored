//! The Rust kernel `blood/adjust_tone.blood` replaced, kept as its oracle: the core's own code as it
//! stood, but for its JSON and the guide plane.

use crate::adjust_math_oracle::{linear_to_srgb, luma, srgb_to_linear};

/// A parsed `exposure` op: the gain (already `2^stops`), the linear
/// pedestal, and the linear-light exponent `1/gamma` (module doc).
#[derive(Clone)]
pub struct Exposure {
    gain: f32,
    offset: f32,
    inv_gamma: f32,
}

impl Exposure {
    /// The same light-linear gain used by spatially varying calibrated exposure.
    pub fn gain_only(stops: f32) -> Self {
        Self {
            gain: stops.exp2(),
            offset: 0.0,
            inv_gamma: 1.0,
        }
    }
    pub fn new(stops: f32, offset: f32, gamma: f32) -> Exposure {
        Exposure {
            offset,
            inv_gamma: 1.0 / gamma,
            ..Self::gain_only(stops)
        }
    }

    /// The version-2 kernel in its fixed reference linear RGB basis. The
    /// legacy encoded kernel below stays untouched for persisted descriptions.
    pub fn apply_linear(&self, rgb: [f64; 3]) -> [f64; 3] {
        rgb.map(|v| {
            let u = v * f64::from(self.gain) + f64::from(self.offset);
            // The reference basis can contain negative components for real
            // wide-gamut colours. Signed power extends gamma continuously;
            // clipping happens only after returning to the document gamut.
            u.signum() * u.abs().powf(f64::from(self.inv_gamma))
        })
    }

    /// One straight RGB triple in [0, 1]. The defaults (0 stops, 0 offset,
    /// gamma 1) are a byte-for-byte no-op: the gain is exactly 1, the
    /// pedestal exactly 0, `powf(1.0)` is the identity, and the sRGB
    /// transfer pair round-trips every 8-bit code exactly.
    pub fn apply(&self, rgb: [f32; 3]) -> [f32; 3] {
        rgb.map(|v| {
            let u = (srgb_to_linear(v) * self.gain + self.offset).max(0.0);
            linear_to_srgb(u.powf(self.inv_gamma))
        })
    }
}

/// A parsed `shadows_highlights` op. ONE radius serves both bands (two
/// radii would mean two blurred guide planes per composite for the same
/// picture), and the amounts/tones are stored as fractions.
#[derive(Clone)]
pub struct ShadowsHighlights {
    shadow_amount: f32,
    shadow_tone: f32,
    highlight_amount: f32,
    highlight_tone: f32,
    color: f32,
    midtone_contrast: f32,
}

impl ShadowsHighlights {
    pub fn new(numbers: [f32; 7]) -> ShadowsHighlights {
        let [shadow_amount, shadow_tone, highlight_amount, highlight_tone, _, color, midtone_contrast] =
            numbers;
        ShadowsHighlights {
            shadow_amount,
            shadow_tone,
            highlight_amount,
            highlight_tone,
            color,
            midtone_contrast,
        }
    }

    /// One straight RGB triple with `guide` = the blurred luma of its
    /// neighbourhood (the module doc's `B`). See the module doc for why the
    /// clamp is at the end and why `w` gates the Color step.
    pub fn apply(&self, rgb: [f32; 3], guide: f32) -> [f32; 3] {
        self.unclamped(rgb, guide).map(|c| c.clamp(0.0, 1.0))
    }

    /// **H, Highlights and Shadows at 32 bits**, on a float layer's
    /// display-encoded copy (the Develop Filter's stage 4 and a RAW local's
    /// Highlights and Shadows, `raw_local_tone_float`): the guide is read as
    /// at 16 bits (clamped to 0…1); with `l = luma(rgb)`, a pixel with `l < 1`
    /// takes [`Self::apply`]'s expression without its final clamp. A pixel
    /// with `l ≥ 1` keeps its luma (`L^e` fixes white, so above white is held
    /// there), and the Color step's chroma scale about it, `l + (c − l)·boost`
    /// with the `boost` a pixel below white takes, is kept too: below white
    /// the expression tends to exactly that as `l → 1`, so the rule has no
    /// step at white. At `boost` 1 (Color 0, the Develop Filter's, or no band
    /// weighing the pixel) the pixel is returned bit for bit.
    pub fn apply_float(&self, rgb: [f32; 3], guide: f32) -> [f32; 3] {
        let l = luma(rgb);
        if l < 1.0 {
            return self.unclamped(rgb, guide);
        }
        let (w_s, w_h) = self.weights(guide);
        let boost = self.boost(w_s, w_h);
        if boost == 1.0 {
            return rgb;
        }
        rgb.map(|c| l + (c - l) * boost)
    }

    /// `(w_s, w_h)`, the shadow and highlight weights of a pixel whose guide
    /// is `guide` (read clamped to 0…1).
    fn weights(&self, guide: f32) -> (f32, f32) {
        let b = guide.clamp(0.0, 1.0);
        let w_s = (1.0 - b / self.shadow_tone).clamp(0.0, 1.0);
        let w_h = (1.0 - (1.0 - b) / self.highlight_tone).clamp(0.0, 1.0);
        (w_s * w_s, w_h * w_h)
    }

    /// The Color step's chroma scale at weights `(w_s, w_h)`: `1 + color·moved`.
    fn boost(&self, w_s: f32, w_h: f32) -> f32 {
        let moved = (self.shadow_amount * w_s + self.highlight_amount * w_h).clamp(0.0, 1.0);
        1.0 + self.color * moved
    }

    /// [`Self::apply`] before its one trailing clamp.
    fn unclamped(&self, rgb: [f32; 3], guide: f32) -> [f32; 3] {
        let l = luma(rgb);
        let (w_s, w_h) = self.weights(guide);
        let exponent = (1.0 + self.highlight_amount * w_h) / (1.0 + self.shadow_amount * w_s);
        // `powf(1.0)` is exactly `l`, so the shortcut is bit-identical — and
        // it is taken for every pixel of an amount-free pass and for every
        // midtone pixel of a normal one, where `powf` is otherwise the most
        // expensive instruction in the whole adjustment.
        let mut lifted = if l <= 0.0 {
            0.0
        } else if exponent == 1.0 {
            l
        } else {
            l.powf(exponent)
        };
        let m = self.midtone_contrast;
        lifted += m * (3.0 * lifted * lifted - 2.0 * lifted * lifted * lifted - lifted);
        let k = if l > 0.0 { lifted / l } else { 1.0 };
        let boost = self.boost(w_s, w_h);
        rgb.map(|c| lifted + (c * k - lifted) * boost)
    }
}
