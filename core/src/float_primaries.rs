//! Chromaticities for the float interchange containers: the xy primaries an
//! OpenEXR `chromaticities` attribute and a Radiance `PRIMARIES=` line state,
//! against the primaries of a matrix profile.
//!
//! A float document holds LINEAR light in its profile's primaries, and neither
//! container carries an ICC profile, so the two directions are:
//!
//! * **Out** — the file declares the document profile's primaries
//!   ([`of_model`], or the published constants for the two built-ins) and no
//!   sample is converted.
//! * **In** — a file within [`MATCH_TOLERANCE`] of [`REC709`] or
//!   [`DISPLAY_P3`] takes that built-in profile unchanged; any other set is
//!   converted once, in linear light, to sRGB primaries
//!   ([`conversion`]`(file, &REC709)`). An HDR still in [`BT2020`] takes the
//!   same conversion (`float_host_intake`), and its HLG luminance comes from
//!   [`luminance_row`].
//!
//! # Why the constants and not a derivation
//!
//! [`REC709`] and [`DISPLAY_P3`] are the published xy pairs (ITU-R BT.709-6
//! and SMPTE EG 432-1, both with the D65 white 0.3127, 0.3290). OpenEXR's own
//! default — the primaries a file without the attribute is in — is exactly
//! [`REC709`], so writing the constants makes a round trip through another
//! tool compare equal; primaries derived from a profile's D50-adapted columns
//! land within about 1e-4 of them and would not.
//!
//! # Why 0.002
//!
//! The same primaries reach a file through different roads (an ICC profile's
//! s15Fixed16 columns, a D50 adaptation and its inverse, a renderer's own
//! four-decimal table), and those differ in the fourth decimal. The nearest
//! distinct space a file is likely to declare is far outside that: Display P3
//! against Rec.709 differs by 0.04 in red x, and Adobe RGB against Rec.709 by
//! 0.09 in green x. 0.002 admits every rounding and none of the spaces.
//!
//! # The conversion
//!
//! `M_file` is the usual primaries matrix (each primary's XYZ at Y = 1,
//! scaled so their sum is the white), `M_srgb` the same construction over
//! [`REC709`], and the result is `M_srgb⁻¹ · B · M_file` with `B` the
//! Bradford adaptation between the two whites
//! (`adjust_white_balance::bradford`, the crate's one copy). It is applied to
//! linear samples as they are, so a negative component stays a negative
//! component.
//!
//! The arithmetic is Blood's (`blood/float_primaries.blood`); the published constants are here.

use crate::blood;
use crate::exr_float::Chromaticities;
use crate::icc_transform::MatrixTrc;

/// ITU-R BT.709 / sRGB primaries with D65: red, green, blue, white.
pub const REC709: Chromaticities = [[0.64, 0.33], [0.30, 0.60], [0.15, 0.06], [0.3127, 0.3290]];

/// Display P3 (SMPTE EG 432-1 primaries, D65 white).
pub const DISPLAY_P3: Chromaticities = [
    [0.680, 0.320],
    [0.265, 0.690],
    [0.150, 0.060],
    [0.3127, 0.3290],
];

/// ITU-R BT.2020 / BT.2100 primaries with D65.
pub const BT2020: Chromaticities = [
    [0.708, 0.292],
    [0.170, 0.797],
    [0.131, 0.046],
    [0.3127, 0.3290],
];

/// How far apart two xy coordinates may be and still name the same space
/// (module doc).
pub const MATCH_TOLERANCE: f32 = 0.002;

/// True when every coordinate of `a` is within [`MATCH_TOLERANCE`] of `b`'s.
/// A non-finite coordinate matches nothing.
pub fn matches(a: &Chromaticities, b: &Chromaticities) -> bool {
    let mut out = false;
    blood::primaries_match(a, b, MATCH_TOLERANCE, &mut out);
    out
}

/// The NATIVE primaries and white of a matrix profile: its D50-adapted
/// columns through the inverse of `native_to_d50`
/// (`adjust_white_balance::native_adaptation` of the profile's `chad` and
/// media white). An adaptation that cannot be inverted is treated as the
/// identity, which states the D50-adapted primaries.
pub fn of_model(model: &MatrixTrc, native_to_d50: [[f64; 3]; 3]) -> Chromaticities {
    let mut out = [[0.0; 2]; 4];
    blood::primaries_of_model(model.pcs_columns(), &native_to_d50, &mut out);
    out
}

/// The linear RGB → XYZ matrix of a set of primaries, row-major, and its
/// white as XYZ. `None` when the primaries are not a basis. A PNG's `cHRM`
/// reaches its profile through it too (`png_declared`).
pub(crate) fn rgb_to_xyz(c: &Chromaticities) -> Option<([[f64; 3]; 3], [f64; 3])> {
    let (mut matrix, mut white, mut found) = ([[0.0; 3]; 3], [0.0; 3], false);
    blood::primaries_to_xyz(c, &mut matrix, &mut white, &mut found);
    found.then_some((matrix, white))
}

/// The matrix that takes linear RGB in `from`'s primaries to linear RGB in
/// `to`'s primaries, row-major (module doc, "The conversion", with `to` in
/// place of sRGB). `None` for a singular basis on either side: a zero `y`,
/// collinear primaries or a non-finite coordinate.
pub fn conversion(from: &Chromaticities, to: &Chromaticities) -> Option<[[f64; 3]; 3]> {
    let (mut out, mut found) = ([[0.0; 3]; 3], false);
    blood::primaries_conversion(from, to, &mut out, &mut found);
    found.then_some(out)
}

/// The luminance (Y) row of `primaries`' RGB → XYZ matrix: the weights that
/// make linear RGB's luminance, summing to 1 at the white. `None` for a
/// singular basis.
pub fn luminance_row(primaries: &Chromaticities) -> Option<[f64; 3]> {
    rgb_to_xyz(primaries).map(|(m, _)| m[1])
}
