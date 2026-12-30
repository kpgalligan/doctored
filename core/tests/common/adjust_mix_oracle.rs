//! The Rust kernel `blood/adjust_mix.blood` replaced, kept as its oracle: the core's own code as it
//! stood, but for its JSON and identity tests.

use crate::adjust_bw8_oracle::{gray8, set_lum8, tint8};
use crate::adjust_math_oracle::{cmyk_to_rgb, decompose, luma, rgb_to_cmyk};
use crate::blend_oracle::{lum, lum_fixed, set_lum, set_lum_within};

// ----------------------------------------------------- black and white --

/// The 8/16-bit Tint's low floor: `1/32768`, one of Photoshop's 15-bit
/// codes, added to every component when ClipColor's LOW branch fired and
/// the grey is above 0. Measured: take6 (`float-adjust-473/take6`,
/// `scripts/photoshop-probe/float_adjust_take6.py`, statement BT16-floor)
/// pinned `e15` exactly on all 126 low-clipped 16-bit patches — the minimum
/// reads code 1, not 0, where the grey is above 0 and code 0 where it is 0.
/// A HIGH-only clip adds nothing: no floor (`hi-e0`) is the best-scoring
/// member there, its residual at most 2 15-bit codes (about 6e-5), shipped
/// under the near-match rule.
const TINT_FLOOR_LOW: f32 = 1.0 / 32768.0;

/// The 32-bit Tint's floor: `1/510` (half an 8-bit code) on every
/// component when either ClipColor branch fired. Measured: take6's
/// BT32-low pinned `clip/e510/num` at 0.003 tolerance units (`e0` misses by
/// 39), as take3 had already read it.
const TINT_FLOOR_FLOAT: f32 = 1.0 / 510.0;

/// The 32-bit Tint's ceiling: the grey is capped at 16 before the tint is
/// set to it, and ClipColor's high branch pulls a component above 16 back
/// toward the grey. Take6's ladder read every grey at or above 16 as (16,
/// 16, 16) + 1/510 under a coloured tint and exactly 16 under a neutral one
/// (L100 reads 16.002, not 100); the cap fits every take6 32-bit sample
/// within 0.003 tolerance units. Take7, the fresh take meant to confirm it,
/// stalled in Photoshop, so the cap is take6's fit, not yet confirmed.
const TINT_CEILING_FLOAT: f32 = 16.0;

/// A parsed `black_and_white` op. The tint is kept as its colour's NUMBERS
/// over 255: Photoshop sets that colour's luminosity to the computed grey
/// (SetLum with ClipColor), so all three components matter, not only the hue
/// and saturation. The 8-bit form (`eight_bit`, true at parse;
/// derived, never persisted) also keeps the weights in whole percent and the
/// tint's codes, which its integer Tint reads (`adjust_bw8`).
#[derive(Clone)]
pub struct BlackAndWhite {
    weights: [f32; 6],
    tint: bool,
    tint_color: [f32; 3],
    percents: [i32; 6],
    tint_codes: [u8; 3],
    eight_bit: bool,
}

impl BlackAndWhite {
    pub fn new(weights: [f32; 6], tint: bool, tint_color: [u8; 3]) -> BlackAndWhite {
        BlackAndWhite {
            weights,
            tint,
            tint_color: tint_color.map(|c| f32::from(c) / 255.0),
            percents: weights.map(|w| (f64::from(w) * 100.0).round() as i32),
            tint_codes: tint_color,
            eight_bit: true,
        }
    }

    /// The 16-bit form: the Tint through SetLum ([`BlackAndWhite::apply`]).
    /// `PrecisionAdjustment::parse` calls it; the byte parse keeps the 8-bit
    /// form.
    pub fn use_precision(&mut self) {
        self.eight_bit = false;
    }

    /// One straight RGB triple in [0, 1], at 8 and 16 bits: the grey,
    /// clamped to [0, 1], and with Tint on the tint's numbers set to that
    /// luminosity with ClipColor at 1, plus [`TINT_FLOOR_LOW`] when the low
    /// branch fired over a grey above 0. Take6 pinned this form at 16 bits
    /// (`setlum-clip16`, 0.14 tolerance units; the HSL form it replaces
    /// missed by 135). With Tint on, the 8-bit form runs Photoshop's integer
    /// path instead (#2 phase 4, h8a-LE: `adjust_bw8`'s [`tint8`] of the
    /// tint's codes at [`gray8`] of the pixel's codes), which this SetLum form
    /// missed by up to 10 codes.
    pub fn apply(&self, rgb: [f32; 3]) -> [f32; 3] {
        if self.tint && self.eight_bit {
            let codes = rgb.map(|v| (v * 255.0).round() as u8);
            return tint8(self.tint_codes, gray8(codes, self.percents))
                .map(|c| f32::from(c) / 255.0);
        }
        let gray = self.gray_unclamped(rgb).clamp(0.0, 1.0);
        if !self.tint {
            return [gray; 3];
        }
        let (c, clipped) = set_lum_within(self.tint_color, gray, 1.0);
        if clipped.low && gray > 0.0 {
            c.map(|v| v + TINT_FLOOR_LOW)
        } else {
            c
        }
    }

    /// One stored linear triple of a 32-bit float document (`adjust_float`):
    /// `max(0, gray)` with no upper clamp; with Tint on the grey is capped at
    /// [`TINT_CEILING_FLOAT`], the tint's numbers set to it with ClipColor's
    /// ceiling at the same 16, plus [`TINT_FLOOR_FLOAT`] when either branch
    /// fired.
    pub fn apply_float(&self, rgb: [f32; 3]) -> [f32; 3] {
        let gray = self.gray_unclamped(rgb).max(0.0);
        if !self.tint {
            return [gray; 3];
        }
        let (c, clipped) = set_lum_within(
            self.tint_color,
            gray.min(TINT_CEILING_FLOAT),
            TINT_CEILING_FLOAT,
        );
        if clipped.low || clipped.high {
            c.map(|v| v + TINT_FLOOR_FLOAT)
        } else {
            c
        }
    }

    /// The weighted grey [`BlackAndWhite::apply`] clamps, before any clamp:
    /// `neutral + primary_amount * W[primary] + secondary_amount *
    /// W[secondary]` over [`decompose`]. The 32-bit float form
    /// ([`BlackAndWhite::apply_float`]) takes `max(0, gray)` of it with no
    /// upper clamp.
    pub fn gray_unclamped(&self, rgb: [f32; 3]) -> f32 {
        let parts = decompose(rgb);
        parts.neutral
            + parts.primary_amount * self.weights[parts.primary]
            + parts.secondary_amount * self.weights[parts.secondary]
    }
}

// --------------------------------------------------------- photo filter --

/// A parsed `photo_filter` op, its colour already normalized.
#[derive(Clone)]
pub struct PhotoFilter {
    density: f32,
    preserve_luminosity: bool,
}

impl PhotoFilter {
    pub fn new(color: [f32; 3], density: f32, preserve_luminosity: bool) -> PhotoFilter {
        let _ = color;
        PhotoFilter {
            density,
            preserve_luminosity,
        }
    }

    /// THE density-weighted multiply, `x ⊙ (1 - d + d·ratio)`, on an XYZ
    /// triple with the filter colour's white-normalized XYZ `ratio`. The one
    /// statement of it: the 8/16-bit form (`adjust_photo_filter`, D50 PCS)
    /// and the 32-bit form ([`PhotoFilter::filter_native_xyz`], native
    /// basis) both call it; the caller owns the basis.
    pub fn multiply_xyz(&self, xyz: [f64; 3], ratio: [f64; 3]) -> [f64; 3] {
        let d = f64::from(self.density);
        std::array::from_fn(|c| xyz[c] * (1.0 - d + d * ratio[c]))
    }

    /// Preserve Luminosity at 8/16 bits: Photoshop's Luminosity blend of the
    /// ENCODED `filtered` result over the encoded `original`, i.e.
    /// `SetLum(filtered, Lum(original))` with ClipColor (`blend::set_lum`);
    /// `filtered` unchanged when the option is off. Why the PDF/W3C Lum
    /// weights (0.3, 0.59, 0.11) and not Rec. 709: they are what Photoshop
    /// 26.10.0's 8/16-bit renders fit (`adjust_photo_filter`'s doc has
    /// the receipts); a Rec. 709 luma rescale is the earlier, unmeasured
    /// reconstruction this replaced.
    pub fn preserve_encoded(&self, original: [f32; 3], filtered: [f32; 3]) -> [f32; 3] {
        if self.preserve_luminosity {
            set_lum(filtered, lum(original))
        } else {
            filtered
        }
    }

    /// Preserve Luminosity at 8 bits, on codes: the integer SetLum
    /// ([`set_lum8`]) of the `filtered` codes to the `original` codes'
    /// luminosity, each luminosity [`lum_fixed`] of the codes; `filtered`
    /// unchanged when the option is off. Measured against Photoshop 26.10.0
    /// (`scripts/photoshop-probe/adjust_render_2_take.py` and `_take2.py`):
    /// on Photoshop's own filtered codes it is within 1 code (mean at most
    /// 0.0026) of every filter of takes 1 and 2, where
    /// [`PhotoFilter::preserve_encoded`]'s float SetLum missed by 3 to 6 /
    /// 0.25 to 0.39, its worst in ClipColor's upper branch.
    pub fn preserve_codes(&self, original: [u8; 3], filtered: [u8; 3]) -> [u8; 3] {
        if self.preserve_luminosity {
            let luma = |c: [u8; 3]| lum_fixed(c.map(u32::from));
            set_lum8(filtered, luma(filtered) as i32, luma(original) as u8)
        } else {
            filtered
        }
    }

    /// The 32-bit float form: [`PhotoFilter::multiply_xyz`] on XYZ in the
    /// profile's NATIVE (unadapted) basis with the filter's white-normalized
    /// XYZ `ratio`, then — Preserve Luminosity — the result scaled so its Y
    /// is the input's (no clamp; a zero Y is left alone). Photoshop 26.10.0
    /// at 32 bits, measured (take2: within 4.2e-4 relative); the caller
    /// (`adjust_float`) owns the basis. Do not unify it with the 8/16-bit
    /// form: Photoshop itself renders the two depths differently.
    pub fn filter_native_xyz(&self, xyz: [f64; 3], ratio: [f64; 3]) -> [f64; 3] {
        let mut out = self.multiply_xyz(xyz, ratio);
        if self.preserve_luminosity && out[1] != 0.0 {
            let k = xyz[1] / out[1];
            out = out.map(|v| v * k);
        }
        out
    }
}

// -------------------------------------------------------- channel mixer --

/// A parsed `channel_mixer` op: the 3x3 matrix in Photoshop's 1/1024 steps,
/// with Monochrome already resolved into it, and the constant column at its
/// two depths.
///
/// Why the steps: Photoshop stores the mixer as integer 1/1024 steps and
/// its 32-bit constant spans half the 16-bit one — take2, where +10 %
/// adds 51/1024 at 32 bits and 102/1024 at 16, and mono 40/40/20 gives
/// 409/409/204. Truncated coefficients with `trunc(512·K)/1024` fit the
/// 32-bit renders within 4.8e-8 (exact fractions miss by 1.95e-3), and with
/// `trunc(1024·K)/1024` the 16-bit twins within 3.05e-5, two codes (exact
/// fractions miss by 1.95e-3). The byte path runs this same kernel, so the
/// truncation holds at every depth; it moves an in-range pixel by at most
/// `Σ|v|/1024`, under one 8-bit code.
#[derive(Clone)]
pub struct ChannelMixer {
    rows: [[f32; 3]; 3],
    constant16: [f32; 3],
    constant32: [f32; 3],
}

/// `trunc(1024·value)/1024`, rounding toward zero: one mixer coefficient as
/// Photoshop stores it (see [`ChannelMixer`]).
pub fn truncate_1024(value: f64) -> f32 {
    ((1024.0 * value).trunc() / 1024.0) as f32
}

impl ChannelMixer {
    pub fn new(rows: [[f64; 4]; 3]) -> ChannelMixer {
        ChannelMixer {
            rows: rows.map(|row| [row[0], row[1], row[2]].map(truncate_1024)),
            constant16: rows.map(|row| truncate_1024(row[3])),
            constant32: rows.map(|row| truncate_1024(row[3] / 2.0)),
        }
    }

    /// One straight RGB triple in [0, 1], on the ENCODED values, with the
    /// 8/16-bit constant.
    pub fn apply(&self, rgb: [f32; 3]) -> [f32; 3] {
        self.mix(rgb, self.constant16)
    }

    /// The 32-bit float form (`adjust_float`): [`ChannelMixer::apply`]'s
    /// matrix on the stored linear values with the 32-bit constant and no
    /// clamp.
    pub fn apply_float(&self, rgb: [f32; 3]) -> [f32; 3] {
        self.mix(rgb, self.constant32)
    }

    fn mix(&self, rgb: [f32; 3], constant: [f32; 3]) -> [f32; 3] {
        std::array::from_fn(|i| {
            let row = self.rows[i];
            row[0] * rgb[0] + row[1] * rgb[1] + row[2] * rgb[2] + constant[i]
        })
    }
}

// ------------------------------------------------------ selective color --

const WHITES: usize = 6;
const NEUTRALS: usize = 7;
const BLACKS: usize = 8;
/// The chroma at and above which an Absolute pixel is fully in its hue
/// ranges; below it the membership fades as `(chroma / this)²` to 0 at
/// neutral (the module doc's "Absolute fades the membership out"). A
/// quarter of full scale keeps the published pale-pink example (chroma
/// 0.498) whole, and leaves a pixel 7 levels from neutral about 1 % of
/// the nudge.
const ABSOLUTE_FULL_CHROMA: f32 = 0.25;

/// A parsed `selective_color` op: nine `{c, m, y, k}` nudges and the method.
#[derive(Clone)]
pub struct SelectiveColor {
    ranges: [[f32; 4]; 9],
    absolute: bool,
}

impl SelectiveColor {
    pub fn new(ranges: [[f32; 4]; 9], absolute: bool) -> SelectiveColor {
        SelectiveColor { ranges, absolute }
    }

    /// One straight RGB triple in [0, 1]. All-zero sliders are an exact
    /// identity: every ink delta is 0 and the CMYK round trip is exact.
    pub fn apply(&self, rgb: [f32; 3]) -> [f32; 3] {
        cmyk_to_rgb(self.nudged(rgb_to_cmyk(rgb), self.weights(rgb)))
    }

    /// The nine range memberships of the straight RGB triple `rgb` (the six
    /// hue ranges by [`decompose`], then whites, neutrals and blacks);
    /// Absolute fades the hue ranges out near neutral
    /// ([`ABSOLUTE_FULL_CHROMA`]). A CMYK document reads them off its
    /// `L = 1 − ink` triple (`cmyk_adjust_ink`).
    pub fn weights(&self, rgb: [f32; 3]) -> [f32; 9] {
        let mut weights = [0.0f32; 9];
        let parts = decompose(rgb);
        let mx = rgb[0].max(rgb[1]).max(rgb[2]);
        let mn = rgb[0].min(rgb[1]).min(rgb[2]);
        let chroma = mx - mn;
        if chroma > 0.0 {
            // 1.0 exactly at and above the cap, so a colourful pixel's
            // membership is the bare share bit for bit.
            let fade = if self.absolute {
                (chroma / ABSOLUTE_FULL_CHROMA).min(1.0).powi(2)
            } else {
                1.0
            };
            weights[parts.primary] = parts.primary_amount / chroma * fade;
            weights[parts.secondary] = parts.secondary_amount / chroma * fade;
        }
        weights[WHITES] = ((mn - 0.5) * 2.0).clamp(0.0, 1.0);
        weights[BLACKS] = ((0.5 - mx) * 2.0).clamp(0.0, 1.0);
        weights[NEUTRALS] = (1.0 - weights[WHITES] - weights[BLACKS]).clamp(0.0, 1.0);
        weights
    }

    /// `ink` (C, M, Y, K in [0, 1]) moved by every range's nudge at its
    /// membership `weights`: relative scales each ink by `1 + Σ w·nudge`,
    /// absolute adds it, then clamps. RGB runs it on the naive separation
    /// ([`Self::apply`]); a CMYK document on its stored ink.
    pub fn nudged(&self, ink: [f32; 4], weights: [f32; 9]) -> [f32; 4] {
        let mut delta = [0.0f32; 4];
        for (range, weight) in self.ranges.iter().zip(weights) {
            if weight == 0.0 {
                continue;
            }
            for (slot, nudge) in delta.iter_mut().zip(range) {
                *slot += weight * nudge;
            }
        }
        let mut ink = ink;
        for (value, d) in ink.iter_mut().zip(delta) {
            *value = if self.absolute {
                *value + d
            } else {
                *value * (1.0 + d)
            }
            .clamp(0.0, 1.0);
        }
        ink
    }
}

// ------------------------------------------- brightness/contrast/saturation --

/// The `bcs` op's statements (`adjust::Adjustment::apply_at`'s `Bcs` arm,
/// mirroring `ops::adjust`): brightness, then contrast about 0.5, then
/// luma-anchored saturation. No clamp of its own — `apply_at` clamps the
/// input and the output around it, and the 32-bit float form
/// (`adjust_float`) calls it bare.
pub fn brightness_contrast_saturation(
    rgb: [f32; 3],
    brightness: f32,
    contrast_slope: f32,
    saturation_scale: f32,
) -> [f32; 3] {
    let mut ch = rgb;
    for v in &mut ch {
        *v += brightness;
        *v = (*v - 0.5) * contrast_slope + 0.5;
    }
    saturation_about_luma(ch, saturation_scale)
}

/// The modern (non-legacy) `bcs` statements: a brightness POWER, then
/// a contrast S-curve about 0.5, then the same luma-anchored saturation scale
/// the legacy form ends with ([`saturation_about_luma`]).
///
/// Why this shape: legacy brightness is an offset, so it clips a highlight
/// (or a shadow) as soon as it moves, and legacy contrast is a straight line
/// about 0.5 that clips both ends. The modern form keeps 0 and 1 FIXED at
/// every setting, so neither slider clips anything by itself, and stays
/// monotonic, so it never inverts a tone:
///
/// * brightness `b` is `x^gamma` with `gamma = 2^(-1.5·b)` — `b = 1` lifts
///   the midtone 0.5 to 0.5^(1/2.83) ≈ 0.78, `b = -1` drops it to ≈ 0.14;
/// * contrast `c` is `x < 0.5 ? 0.5·(2x)^k : 1 − 0.5·(2(1−x))^k` with
///   `k = contrast_power = 2^(1.5·c)` — symmetric about (0.5, 0.5) with slope
///   `k` there, so `c = 1` steepens the midtones 2.83× and `c = -1` flattens
///   them to 0.35× without either end leaving its endpoint.
///
/// Each stage is SKIPPED when its slider is 0 (`gamma`, `k` or the
/// saturation scale exactly 1), so the identity is bit-exact rather than a
/// pow or `a + (v − a)` round trip. A channel value
/// outside [0, 1] — only a 32-bit float document hands one in; `apply_at`
/// clamps first — passes both power stages UNCHANGED: 0 and 1 are fixed
/// points of each stage, so the map stays continuous and monotonic across
/// them, and extended range survives the edit. The saturation stage is
/// unclamped, as legacy's is.
pub fn brightness_contrast_modern(
    rgb: [f32; 3],
    gamma: f32,
    contrast_power: f32,
    saturation_scale: f32,
) -> [f32; 3] {
    let mut ch = rgb;
    for v in &mut ch {
        if !(0.0..=1.0).contains(v) {
            continue;
        }
        if gamma != 1.0 {
            *v = v.powf(gamma);
        }
        if contrast_power != 1.0 {
            *v = if *v < 0.5 {
                0.5 * (2.0 * *v).powf(contrast_power)
            } else {
                1.0 - 0.5 * (2.0 * (1.0 - *v)).powf(contrast_power)
            };
        }
    }
    if saturation_scale == 1.0 {
        return ch;
    }
    saturation_about_luma(ch, saturation_scale)
}

/// The luma-anchored saturation scale both `bcs` forms end with: each
/// channel's distance from the Rec. 709 luma times `scale`, unclamped.
fn saturation_about_luma(rgb: [f32; 3], scale: f32) -> [f32; 3] {
    let anchor = luma(rgb);
    rgb.map(|v| anchor + (v - anchor) * scale)
}
