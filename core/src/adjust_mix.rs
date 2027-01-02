//! The four DECOMPOSITION and MATRIX adjustments — `black_and_white`,
//! `photo_filter`, `channel_mixer` and `selective_color`. Payload structs,
//! their `parse` and their kernels live here; `adjust` keeps only the schema
//! rows and the dispatch.
//!
//! # The decomposition two of them share
//!
//! Black & White and Selective Color both ask "which hue is this pixel?",
//! and both answer with [`adjust_math::decompose`] — ONE implementation, per
//! `core/CLAUDE.md`: a neutral part plus at most two adjacent hue
//! components, a primary (R/G/B) and a secondary (C/M/Y), on the six-slot
//! wheel `adjust_math::HUE_WHEEL` names.
//!
//! They read it differently, and the difference is the point:
//!
//! * **Black & White multiplies the AMOUNTS.** `gray = neutral +
//!   primary_amount * W[primary] + secondary_amount * W[secondary]`. A grey
//!   pixel has both amounts 0, so `gray = neutral` and no weight can tint a
//!   neutral, whatever the sliders say — the invariant to check first.
//! * **Selective Color needs a MEMBERSHIP**, so it divides the amounts by
//!   the chroma (`max - min`). A pale pink is then fully in Reds exactly as
//!   a saturated red is: `rgb(255, 128, 128)` with Reds magenta +10
//!   relative gives green 115.3, a number the un-normalized amount misses
//!   by six levels.
//!   A pixel with no chroma has no hue and no chromatic membership at all;
//!   the whites / neutrals / blacks ranges are what act on it.
//! * **Absolute fades the membership out near neutral**: the share is
//!   multiplied by `min(1, chroma / 0.25)²` ([`ABSOLUTE_FULL_CHROMA`]), so
//!   a pixel with at least 64 levels of chroma (the pale pink above has
//!   127) is fully in its range and a nearly neutral one is almost out of
//!   it. The share alone does not depend on how MUCH chroma a pixel has, so
//!   a cream white 7 levels from neutral counted as mostly Yellows, and
//!   Absolute, which adds the whole nudge whatever ink the pixel holds,
//!   turned anti-aliased cream edges pink and slightly warm greys purple.
//!   Yellows magenta +40 % absolute moves green 235 → 194 on
//!   `(239, 235, 232)` and 250 → 182 on `(255, 250, 240)` with the bare
//!   share, 235 → 234.5 and 250 → 246.2 with the fade, while the yellow
//!   `(242, 207, 50)` still goes to 127.9. The fade is squared rather than
//!   linear because a hue a few levels from neutral is mostly noise and
//!   compression error: a linear fade still gave that warm white 234, a
//!   visible pink speck. Relative keeps the bare share: the naive
//!   separation's C, M and Y already vanish with the chroma (a grey has
//!   none), so Relative's change fades on its own, and a second fade would
//!   only weaken pale colours. A CMYK document reads the same weights off
//!   its `L` triple, so the rule holds there too. No measured reference
//!   for either method on near-neutral pixels exists; the published
//!   example is the one constraint, and it holds for both methods.
//!
//! Black & White's default mix (reds 40 %, yellows 60 %, greens 40 %,
//! cyans 60 %, blues 20 %, magentas 80 %) is a very different picture from
//! the `grayscale` op's Rec. 709 luma — pure red reads 102 here and 54
//! there.
//!
//! But `grayscale` IS this op's degenerate case, and saying otherwise (an
//! earlier draft of this paragraph did) leads a reader away from the one
//! fact worth knowing. Set the six weights to the LUMA OF EACH WHEEL COLOUR
//! — reds 0.2126, yellows 0.9278, greens 0.7152, cyans 0.7874, blues
//! 0.0722, magentas 0.2848 — and the two agree everywhere. The algebra is
//! exact and short: [`adjust_math::decompose`] partitions the pixel as
//! `neutral*(1,1,1) + primary_amount*P + secondary_amount*S`, Rec. 709 luma
//! is linear with `luma((1,1,1)) = 1`, and each secondary's luma is the sum
//! of its two primaries' — so weighting each wheel slot by the luma of its
//! own colour reproduces luma at every pixel.
//! `adjust_mix_tests::black_and_white_at_luma_weights_is_the_grayscale_op`
//! is that identity as a test.
//!
//! `grayscale` nevertheless stays its own op, for two reasons that have
//! nothing to do with the math: its weights are frozen (it is one of the
//! legacy nine, whose numbers existing oracles pin), and it does its
//! arithmetic in 0..255 rather than 0..1, so on a value falling exactly
//! between two codes it can round one step away from this op.
//!
//! # Photo Filter
//!
//! A density-weighted multiply in XYZ — `x ⊙ (1 - d + d·ratio)`, with
//! `ratio` the filter colour's XYZ over the white
//! ([`PhotoFilter::multiply_xyz`]) — which is what makes a filter
//! SUBTRACTIVE (a warming filter really does remove blue). The basis is the
//! caller's and differs by depth, as Photoshop 26.10.0's does (measured):
//! at 8/16 bits the document profile's D50 PCS
//! (`adjust_photo_filter`), encoded and then — Preserve Luminosity —
//! Photoshop's Luminosity blend against the input on the ENCODED values
//! ([`PhotoFilter::preserve_encoded`]); at 32 bits the profile's native basis
//! with Y held ([`PhotoFilter::filter_native_xyz`], `adjust_float`).
//!
//! # Channel Mixer
//!
//! One 3x4 matrix over the ENCODED values (Photoshop's Channel Mixer is a
//! gamma-space matrix; do not linearize it): `out_i = sum_j M[i][j] * c_j +
//! K[i]`. The stored numbers are FRACTIONS of the dialog's percentages,
//! constant included, and each is TRUNCATED to 1/1024 at parse, as
//! Photoshop stores them (`q(c) = trunc(1024·c)/1024`; the constant is
//! `trunc(1024·K)/1024` at 8/16 bits, so a constant of 0.5 adds 127.5 in
//! 8-bit, and `trunc(512·K)/1024` in a 32-bit float document — measured,
//! take2; the why is on [`ChannelMixer`]). Monochrome is resolved at
//! parse time by copying the gray row into all three outputs, which is
//! precisely what the checkbox means.
//!
//! # Selective Color
//!
//! CMYK ink nudges per hue range, in the naive separation
//! [`adjust_math::rgb_to_cmyk`] defines. The two methods (on 50 % magenta
//! at +10 %, relative gives 55 % and absolute 60 %):
//!
//! ```text
//! total_ink = sum_ranges weight * slider          # weights below
//! relative:  ink' = ink * (1 + total_ink)         # a share of what is there
//! absolute:  ink' = ink + total_ink               # an amount of ink
//! ```
//!
//! The chromatic weights are the membership above; the achromatic three are
//! `whites = clamp((min - 0.5)*2, 0, 1)`, `blacks = clamp((0.5 - max)*2, 0,
//! 1)` and `neutrals = 1 - whites - blacks` (whites and blacks cannot both
//! be non-zero, so neutrals never goes negative). The two families are
//! independent — a pale red pixel is in Reds AND in Neutrals — which is how
//! the dialog behaves.
//!
//! The kernel is Blood's (`blood/adjust_mix.blood`, under the same names); this module is its Rust
//! face.

use serde_json::{Map, Value};

use crate::adjust_math::HUE_WHEEL;
use crate::adjust_parse::{boolean, color, nested, num_in, string_enum};
use crate::blood;

// ----------------------------------------------------- black and white --

/// The default mix, in [`HUE_WHEEL`] order.
const BW_DEFAULTS: [f64; 6] = [0.4, 0.6, 0.4, 0.6, 0.2, 0.8];

/// The sRGB spelling of the default tint (hue 42 deg, saturation
/// 20 %). A sheet writes the DOCUMENT's own spelling of it; this default
/// only has to be right on an sRGB document (see `adjust`'s colour note).
const BW_TINT: [u8; 3] = [0x99, 0x8a, 0x66];

/// A parsed `black_and_white` op. The tint is kept as its colour's NUMBERS
/// over 255: Photoshop sets that colour's luminosity to the computed grey
/// (SetLum with ClipColor), so all three components matter, not only the hue
/// and saturation. The 8-bit form (`eight_bit`, true at parse;
/// derived, never persisted) also keeps the weights in whole percent and the
/// tint's codes, which its integer Tint reads (`adjust_bw8`).
#[derive(Clone)]
#[repr(C)]
pub struct BlackAndWhite {
    weights: [f32; 6],
    tint_color: [f32; 3],
    percents: [i32; 6],
    tint: u32,
    eight_bit: u32,
    /// The fourth is unread.
    tint_codes: [u8; 4],
}

impl BlackAndWhite {
    /// Parses the `black_and_white` params per the schema row in `adjust`.
    pub(crate) fn parse(params: &Map<String, Value>) -> Option<BlackAndWhite> {
        let mut weights = [0.0f32; 6];
        for ((slot, name), default) in weights.iter_mut().zip(HUE_WHEEL).zip(BW_DEFAULTS) {
            *slot = num_in(params, name, -2.0..=3.0, default)?;
        }
        let tint_color = color(params, "tint_color", BW_TINT)?;
        Some(BlackAndWhite::new(
            weights,
            boolean(params, "tint", false)?,
            tint_color,
        ))
    }

    /// The 8-bit form of the six weights and the tint, applied only when `tint`.
    pub fn new(weights: [f32; 6], tint: bool, [r, g, b]: [u8; 3]) -> BlackAndWhite {
        BlackAndWhite {
            weights,
            tint: tint.into(),
            tint_color: [r, g, b].map(|c| f32::from(c) / 255.0),
            percents: weights.map(|w| (f64::from(w) * 100.0).round() as i32),
            tint_codes: [r, g, b, 0],
            eight_bit: 1,
        }
    }

    /// The 16-bit form: the Tint through SetLum ([`BlackAndWhite::apply`]).
    /// `PrecisionAdjustment::parse` calls it; the byte parse keeps the 8-bit
    /// form.
    pub fn use_precision(&mut self) {
        self.eight_bit = 0;
    }

    /// [`Self::apply`] of every colour of a run, in one call.
    pub(crate) fn apply_run(&self, rgb: &mut [[f32; 3]]) {
        blood::black_and_white_apply(std::slice::from_ref(self), false, rgb.as_flattened_mut());
    }

    /// One straight RGB triple in [0, 1], at 8 and 16 bits: the grey,
    /// clamped to [0, 1], and with Tint on the tint's numbers set to that
    /// luminosity (at 8 bits on Photoshop's integer path).
    pub fn apply(&self, rgb: [f32; 3]) -> [f32; 3] {
        let mut rgb = rgb;
        blood::black_and_white_apply(std::slice::from_ref(self), false, &mut rgb);
        rgb
    }

    /// One stored linear triple of a 32-bit float document (`adjust_float`):
    /// `max(0, gray)` with no upper clamp, the grey capped at 16 under a Tint.
    pub fn apply_float(&self, rgb: [f32; 3]) -> [f32; 3] {
        let mut rgb = rgb;
        blood::black_and_white_apply(std::slice::from_ref(self), true, &mut rgb);
        rgb
    }

    /// The weighted grey [`BlackAndWhite::apply`] clamps, before any clamp.
    pub fn gray_unclamped(&self, rgb: [f32; 3]) -> f32 {
        let mut out = 0.0;
        blood::black_and_white_gray(std::slice::from_ref(self), &rgb, &mut out);
        out
    }
}

// --------------------------------------------------------- photo filter --

/// The sRGB spelling of Warming Filter (85), the default. Same
/// caveat as the Black & White tint: a sheet writes the document's numbers.
const WARMING_85: [u8; 3] = [0xec, 0x8a, 0x00];

/// A parsed `photo_filter` op, its colour already normalized.
#[derive(Clone)]
#[repr(C)]
pub struct PhotoFilter {
    color: [f32; 3],
    density: f32,
    preserve_luminosity: u32,
}

impl PhotoFilter {
    /// Parses the `photo_filter` params per the schema row in `adjust`.
    pub(crate) fn parse(params: &Map<String, Value>) -> Option<PhotoFilter> {
        Some(PhotoFilter {
            color: color(params, "color", WARMING_85)?.map(|c| f32::from(c) / 255.0),
            density: num_in(params, "density", 0.0..=1.0, 0.25)?,
            preserve_luminosity: boolean(params, "preserve_luminosity", true)?.into(),
        })
    }

    /// The op of its three numbers.
    pub fn new(color: [f32; 3], density: f32, preserve_luminosity: bool) -> PhotoFilter {
        PhotoFilter {
            color,
            density,
            preserve_luminosity: preserve_luminosity.into(),
        }
    }

    /// The filter colour, each component `code / 255` of the stored hex —
    /// the document's ENCODED numbers (`adjust`'s colour note).
    pub(crate) fn color(&self) -> [f32; 3] {
        self.color
    }

    /// THE density-weighted multiply, `x ⊙ (1 - d + d·ratio)`, on an XYZ
    /// triple with the filter colour's white-normalized XYZ `ratio`; the caller owns the basis.
    pub fn multiply_xyz(&self, mut xyz: [f64; 3], ratio: [f64; 3]) -> [f64; 3] {
        blood::photo_filter_xyz(std::slice::from_ref(self), false, &mut xyz, &ratio);
        xyz
    }

    /// Preserve Luminosity at 8/16 bits: Photoshop's Luminosity blend of the
    /// ENCODED `filtered` result over the encoded `original`;
    /// `filtered` unchanged when the option is off.
    pub fn preserve_encoded(&self, original: [f32; 3], mut filtered: [f32; 3]) -> [f32; 3] {
        blood::photo_filter_preserve_encoded(std::slice::from_ref(self), &original, &mut filtered);
        filtered
    }

    /// Preserve Luminosity at 8 bits, on codes: the integer SetLum
    /// of the `filtered` codes to the `original` codes'
    /// luminosity; `filtered` unchanged when the option is off.
    pub fn preserve_codes(&self, original: [u8; 3], mut filtered: [u8; 3]) -> [u8; 3] {
        blood::photo_filter_preserve_codes(std::slice::from_ref(self), &original, &mut filtered);
        filtered
    }

    /// The 32-bit float form: [`PhotoFilter::multiply_xyz`] on XYZ in the
    /// profile's NATIVE (unadapted) basis with the filter's white-normalized
    /// XYZ `ratio`, then — Preserve Luminosity — the result scaled so its Y
    /// is the input's; the caller (`adjust_float`) owns the basis.
    pub fn filter_native_xyz(&self, mut xyz: [f64; 3], ratio: [f64; 3]) -> [f64; 3] {
        blood::photo_filter_xyz(std::slice::from_ref(self), true, &mut xyz, &ratio);
        xyz
    }
}

// -------------------------------------------------------- channel mixer --

/// The four keys of one mixer row, and the identity/gray defaults.
pub(crate) const MIXER_KEYS: [&str; 4] = ["r", "g", "b", "constant"];
pub(crate) const MIXER_ROWS: [(&str, [f64; 4]); 3] = [
    ("red", [1.0, 0.0, 0.0, 0.0]),
    ("green", [0.0, 1.0, 0.0, 0.0]),
    ("blue", [0.0, 0.0, 1.0, 0.0]),
];
pub(crate) const MIXER_GRAY: [f64; 4] = [0.4, 0.4, 0.2, 0.0];

/// A parsed `channel_mixer` op: the 3x3 matrix in Photoshop's 1/1024 steps,
/// with Monochrome already resolved into it, and the constant column at its
/// two depths (`trunc(1024·K)/1024` at 8 and 16 bits, half of it at 32).
#[derive(Clone)]
#[repr(C)]
pub struct ChannelMixer {
    rows: [[f32; 3]; 3],
    constant16: [f32; 3],
    constant32: [f32; 3],
}

/// `trunc(1024·value)/1024`, rounding toward zero: one mixer coefficient as
/// Photoshop stores it (see [`ChannelMixer`]).
pub fn truncate_1024(value: f64) -> f32 {
    let mut out = 0.0;
    blood::truncate_1024(value, &mut out);
    out
}

/// One mixer row's four numbers as the JSON f64s, before any f32 narrowing,
/// so a coefficient truncates from the number the description holds.
/// `nested` validates the row first (types, ranges, the f32 narrowing) with
/// the schema's own rules; this reads the same keys again only to keep f64.
fn mixer_row(params: &Map<String, Value>, name: &str, defaults: [f64; 4]) -> Option<[f64; 4]> {
    nested(params, name, MIXER_KEYS, -2.0..=2.0, defaults)?;
    let Some(sub) = params.get(name).and_then(Value::as_object) else {
        return Some(defaults);
    };
    Some(std::array::from_fn(|k| {
        sub.get(MIXER_KEYS[k])
            .and_then(Value::as_f64)
            .unwrap_or(defaults[k])
    }))
}

impl ChannelMixer {
    /// Parses the `channel_mixer` params per the schema row in `adjust`.
    /// The `gray` row is read whether or not Monochrome is on, so a host can
    /// keep both settings in the layer and toggle the checkbox without
    /// losing either — exactly what the dialog does. Every coefficient is
    /// truncated to 1/1024 and the constant `K` kept as `trunc(1024·K)/1024`
    /// (8/16 bits) and `trunc(512·K)/1024` (32 bits), as Photoshop keeps
    /// them (see [`ChannelMixer`]).
    pub(crate) fn parse(params: &Map<String, Value>) -> Option<ChannelMixer> {
        let mut rows = [[0.0f64; 4]; 3];
        for (row, (name, defaults)) in rows.iter_mut().zip(MIXER_ROWS) {
            *row = mixer_row(params, name, defaults)?;
        }
        let gray = mixer_row(params, "gray", MIXER_GRAY)?;
        if boolean(params, "monochrome", false)? {
            rows = [gray; 3];
        }
        Some(ChannelMixer::new(rows))
    }

    /// The op of three rows, each its R, G and B coefficients and its constant.
    pub fn new(rows: [[f64; 4]; 3]) -> ChannelMixer {
        ChannelMixer {
            rows: rows.map(|row| [row[0], row[1], row[2]].map(truncate_1024)),
            constant16: rows.map(|row| truncate_1024(row[3])),
            constant32: rows.map(|row| truncate_1024(row[3] / 2.0)),
        }
    }

    /// [`Self::apply`] of every colour of a run, in one call.
    pub(crate) fn apply_run(&self, rgb: &mut [[f32; 3]]) {
        blood::channel_mixer_apply(std::slice::from_ref(self), false, rgb.as_flattened_mut());
    }

    /// One straight RGB triple in [0, 1], on the ENCODED values, with the
    /// 8/16-bit constant.
    pub fn apply(&self, rgb: [f32; 3]) -> [f32; 3] {
        let mut rgb = rgb;
        blood::channel_mixer_apply(std::slice::from_ref(self), false, &mut rgb);
        rgb
    }

    /// The 32-bit float form (`adjust_float`): [`ChannelMixer::apply`]'s
    /// matrix on the stored linear values with the 32-bit constant and no
    /// clamp.
    pub fn apply_float(&self, rgb: [f32; 3]) -> [f32; 3] {
        let mut rgb = rgb;
        blood::channel_mixer_apply(std::slice::from_ref(self), true, &mut rgb);
        rgb
    }
}

// ------------------------------------------------------ selective color --

/// The three achromatic ranges. They are read AFTER [`HUE_WHEEL`]'s six, so
/// a chromatic range's index IS the wheel slot `adjust_math::decompose` reports — an
/// ordering the parse loop chains rather than restates, since a second copy
/// of those six names could drift out of step with the decomposition.
const ACHROMATIC_NAMES: [&str; 3] = ["whites", "neutrals", "blacks"];
const INK_KEYS: [&str; 4] = ["c", "m", "y", "k"];
/// A parsed `selective_color` op: nine `{c, m, y, k}` nudges and the method.
#[derive(Clone)]
#[repr(C)]
pub struct SelectiveColor {
    ranges: [[f32; 4]; 9],
    absolute: u32,
}

impl SelectiveColor {
    /// Parses the `selective_color` params per the schema row in `adjust`.
    pub(crate) fn parse(params: &Map<String, Value>) -> Option<SelectiveColor> {
        let mut ranges = [[0.0f32; 4]; 9];
        for (slot, name) in ranges
            .iter_mut()
            .zip(HUE_WHEEL.iter().chain(&ACHROMATIC_NAMES))
        {
            *slot = nested(params, name, INK_KEYS, -1.0..=1.0, [0.0; 4])?;
        }
        let method = string_enum(params, "method", &["relative", "absolute"], Some(0))?;
        Some(SelectiveColor::new(ranges, method == 1))
    }

    /// The op of its nine nudges (the hue wheel's six ranges, whites, neutrals and blacks).
    pub fn new(ranges: [[f32; 4]; 9], absolute: bool) -> SelectiveColor {
        SelectiveColor {
            ranges,
            absolute: absolute.into(),
        }
    }

    /// [`Self::apply`] of every colour of a run, in one call.
    pub(crate) fn apply_run(&self, rgb: &mut [[f32; 3]]) {
        blood::selective_color_apply(std::slice::from_ref(self), rgb.as_flattened_mut());
    }

    /// One straight RGB triple in [0, 1]. All-zero sliders are an exact
    /// identity: every ink delta is 0 and the CMYK round trip is exact.
    pub fn apply(&self, rgb: [f32; 3]) -> [f32; 3] {
        let mut rgb = rgb;
        blood::selective_color_apply(std::slice::from_ref(self), &mut rgb);
        rgb
    }

    /// The nine range memberships of the straight RGB triple `rgb` (the six
    /// hue ranges by `adjust_math::decompose`, then whites, neutrals and blacks);
    /// Absolute fades the hue ranges out near neutral. A CMYK document reads them off its
    /// `L = 1 − ink` triple (`cmyk_adjust_ink`).
    pub fn weights(&self, rgb: [f32; 3]) -> [f32; 9] {
        let mut out = [0.0; 9];
        blood::selective_color_weights(std::slice::from_ref(self), &rgb, &mut out);
        out
    }

    /// `ink` (C, M, Y, K in [0, 1]) moved by every range's nudge at its
    /// membership `weights`: relative scales each ink by `1 + Σ w·nudge`,
    /// absolute adds it, then clamps. RGB runs it on the naive separation
    /// ([`Self::apply`]); a CMYK document on its stored ink.
    pub fn nudged(&self, ink: [f32; 4], weights: [f32; 9]) -> [f32; 4] {
        let mut ink = ink;
        blood::selective_color_nudged(std::slice::from_ref(self), &mut ink, &weights);
        ink
    }
}

impl PhotoFilter {
    pub fn is_identity(&self) -> bool {
        self.density == 0.0
    }
}
impl ChannelMixer {
    pub fn is_identity(&self) -> bool {
        self.rows == [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
            && self.constant16 == [0.0; 3]
            && self.constant32 == [0.0; 3]
    }
}
impl SelectiveColor {
    pub fn is_identity(&self) -> bool {
        self.ranges == [[0.0; 4]; 9]
    }
}

// ------------------------------------------- brightness/contrast/saturation --

/// The `bcs` op's statements (`adjust::Adjustment::apply_at`'s `Bcs` arm,
/// mirroring `ops::adjust`): brightness, then contrast about 0.5, then
/// luma-anchored saturation. No clamp of its own — `apply_at` clamps the
/// input and the output around it, and the 32-bit float form
/// (`adjust_float`) calls it bare.
pub fn brightness_contrast_saturation(
    mut rgb: [f32; 3],
    brightness: f32,
    contrast_slope: f32,
    saturation_scale: f32,
) -> [f32; 3] {
    blood::brightness_contrast(
        &mut rgb,
        false,
        brightness,
        contrast_slope,
        saturation_scale,
    );
    rgb
}

/// [`brightness_contrast_saturation`] of every colour of a run, in one call.
pub(crate) fn brightness_contrast_saturation_run(
    rgb: &mut [[f32; 3]],
    brightness: f32,
    contrast_slope: f32,
    saturation_scale: f32,
) {
    let rgb = rgb.as_flattened_mut();
    blood::brightness_contrast(rgb, false, brightness, contrast_slope, saturation_scale);
}

/// [`brightness_contrast_modern`] of every colour of a run, in one call.
pub(crate) fn brightness_contrast_modern_run(
    rgb: &mut [[f32; 3]],
    gamma: f32,
    contrast_power: f32,
    saturation_scale: f32,
) {
    let rgb = rgb.as_flattened_mut();
    blood::brightness_contrast(rgb, true, gamma, contrast_power, saturation_scale);
}

/// The modern (non-legacy) `bcs` statements: a brightness POWER, then
/// a contrast S-curve about 0.5, then the same luma-anchored saturation scale
/// the legacy form ends with. 0 and 1 stay fixed at every setting, and a value outside them
/// passes both power stages unchanged.
pub fn brightness_contrast_modern(
    mut rgb: [f32; 3],
    gamma: f32,
    contrast_power: f32,
    saturation_scale: f32,
) -> [f32; 3] {
    blood::brightness_contrast(&mut rgb, true, gamma, contrast_power, saturation_scale);
    rgb
}
