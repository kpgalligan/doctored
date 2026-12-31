//! Black points: the darkest colour a profile can reproduce, which ISO
//! 18619's black-point compensation maps one onto the other
//! (`icc_intent::bpc_terms`). Little CMS is the reference CMM, so a
//! conversion here lands where lcms lands.
//!
//! # The source black (`cmsDetectBlackPoint`)
//!
//! * matrix/TRC and Gray — the profile's own device zero, pushed FORWARD
//!   through the profile (which is exactly what this crate can do; there is
//!   no curve inverter here);
//! * absolute colorimetric is asked as relative — lcms never runs BPC at
//!   absolute, and the two share one table pair;
//! * a LUT **v4** profile at perceptual or saturation — the fixed
//!   perceptual-reference-medium black, lcms's `cmsPERCEPTUAL_BLACK_X/Y/Z`
//!   (ICC.1:2010 Annex A's Y = 0.0034731);
//! * an OUTPUT-class (`prtr`) CMYK profile at relative colorimetric — the
//!   PERCEPTUAL black: Lab(0, 0, 0) through `B2A0`, then back through the
//!   relative `A2B1`. That discounts the press's ink limit, which a
//!   relative `B2A1` would otherwise bake into the black;
//! * every other LUT case — the DARKER COLORANT at the asked intent's own
//!   table: full ink for CMYK, device zero for RGB, through `A2B0` for
//!   perceptual (a v2 perceptual table has no fixed reference medium),
//!   `A2B1` for relative, `A2B2` for saturation, each with `icc_intent`'s
//!   table-0 fallback.
//!
//! Every measured black is then made NEUTRAL (a* = b* = 0 in Lab, then back
//! to XYZ) and its L* clipped, as lcms does: a press black has a cast that
//! BPC must not spread over the shadows, and a black lighter than mid grey
//! is a broken table, not a medium. The perceptual black is clipped to
//! L* ≤ 50. Every other measured black — a matrix/TRC or Gray device zero
//! and a LUT darker colorant alike — goes through lcms's
//! `BlackPointAsDarkerColorant` (`darker_colorant`): clipped to L* ≤ 50,
//! and `[0, 0, 0]` when its L* is above 95 (a synthetic negative profile)
//! or below 0. lcms's matrix-shaper and Gray paths ARE that function, which
//! is why a lifted, tinted TRC toe is neutralized here too rather than
//! spread over the shadows with its cast. A well-formed matrix profile's
//! device zero is exactly `[0, 0, 0]`, whose L* is exactly 0, which comes
//! back as exactly `[0, 0, 0]`: no shipped matrix conversion moves. A
//! missing table answers `[0, 0, 0]` — lcms's answer for a profile it
//! cannot read in that direction — and BPC against sRGB's own zero black is
//! then the identity, so such a conversion runs relative colorimetric
//! uncompensated.
//!
//! # The destination black (`cmsDetectDestinationBlackPoint`)
//!
//! lcms's `cmscnvrt.c` (`ComputeConversion`) asks the DESTINATION side of
//! every black-point-compensated step a different question: not "what does
//! the darkest colorant measure" but "where does the profile's own round
//! trip actually bottom out" — Adobe's published algorithm, which lcms
//! ports. [`destination_black_point`] answers it for a document or
//! conversion destination, [`proof_destination_black_point`] for a proof
//! profile. A matrix/TRC profile has no table to round-trip through and
//! answers its source black, so a matrix destination is unchanged by
//! construction. For a LUT profile (lcms master `src/cmssamp.c`):
//!
//! 1. Absolute is asked as relative. A Gray `kTRC` profile, a v4 profile at
//!    perceptual or saturation, or one with no PCS → device table at all
//!    (after the table-0 fallback) answers the source black — lcms's own
//!    "handle as input" exits.
//! 2. The initial guess is the source black's Lab at relative colorimetric,
//!    Lab 0 at perceptual and saturation.
//! 3. A 256-point L* ramp at the guess's a*/b* (each clamped to ±50) runs
//!    Lab → device at the intent → Lab at relative, the round trip a print
//!    actually takes; the output ramp is made monotone from the top down.
//! 4. At relative, a round trip that is straight (within 4 L*) everywhere
//!    above the lowest fifth of its range answers the guess unchanged.
//! 5. Otherwise the shadow section — normalized output in [0.1, 0.5) at
//!    relative, [0.03, 0.25) at perceptual and saturation — is fitted with a
//!    least-squares quadratic, and its root (clamped to [0, 50], and to 0
//!    below) is the black's L*, at the guess's a*/b*.
//!
//! Any failure on the way — a table that cannot answer, an output ramp that
//! does not rise, fewer than three shadow points — is lcms's `FALSE` with a
//! zero black: `[0, 0, 0]`.
//!
//! SOURCE (`black_point` / `proof_black_point`, `cmsDetectBlackPoint`): matrix/Gray device
//! zero forward and every LUT darker colorant through `darker_colorant` (lcms's
//! `BlackPointAsDarkerColorant`: neutral, L* ≤ 50, `[0, 0, 0]` outside 0…95 — a lifted, tinted TRC
//! toe included, while a well-formed matrix black stays exactly zero); absolute asked as
//! relative; v4 perceptual/saturation the fixed `PERCEPTUAL_BLACK`. DESTINATION
//! (`destination_black_point` / `proof_destination_black_point`, `cmsDetectDestinationBlackPoint`
//! from lcms master `src/cmssamp.c`): a matrix profile is its source black; a LUT profile's
//! 256-point Lab → device → Lab ramp at the intent, made monotone, keeps the source black when
//! straight above its shadows (relative only) and is otherwise fitted with lcms's least-squares
//! quadratic (`icc_transform::invert`, the crate's one 3×3 inverse), Gray `kTRC` / v4
//! perceptual-saturation / no B2A answering the source black. Every BPC DESTINATION argument comes
//! from a destination function (`ColorPipeline`, both soft-proof legs, the flat open's sRGB);
//! sources are unchanged.
//!
//! Both rules are Blood's (`blood/icc_black_point.blood`); which model of a profile answers is chosen here.

use crate::blood;
use crate::icc::IccProfile;
use crate::icc_intent::RenderingIntent;
use crate::icc_lut::ProofProfile;
use crate::icc_transform::MatrixTrc;

/// The XYZ of a profile's darkest reproducible colour, under `intent`
/// (module doc, "The source black"). `None` when the profile is neither
/// matrix/TRC nor a LUT profile this build reads.
pub fn black_point(profile: &IccProfile, intent: RenderingIntent) -> Option<[f64; 3]> {
    if let Some(model) = profile.model() {
        return Some(matrix_black(model));
    }
    profile.lut().map(|lut| lut_black(lut, intent, false))
}

/// The same question asked of a [`ProofProfile`] — the proof side, which is
/// not an `IccProfile` because a document may not carry Gray or CMYK.
/// `[0, 0, 0]` when the table the rule reads is missing (module doc).
pub fn proof_black_point(profile: &ProofProfile, intent: RenderingIntent) -> [f64; 3] {
    lut_black(profile, intent, false)
}

/// The black a conversion INTO `profile` compensates onto (module doc, "The
/// destination black"). A matrix/TRC profile answers [`black_point`];
/// `None` exactly when [`black_point`] is `None`.
pub fn destination_black_point(profile: &IccProfile, intent: RenderingIntent) -> Option<[f64; 3]> {
    if profile.model().is_some() {
        return black_point(profile, intent);
    }
    profile.lut().map(|lut| lut_black(lut, intent, true))
}

/// [`destination_black_point`] asked of a [`ProofProfile`] — the soft
/// proof's simulated medium, which is the destination of the proof's first
/// leg.
pub fn proof_destination_black_point(profile: &ProofProfile, intent: RenderingIntent) -> [f64; 3] {
    lut_black(profile, intent, true)
}

fn matrix_black(model: &MatrixTrc) -> [f64; 3] {
    // Device zero pushed forward: for a well-formed profile this is
    // [0, 0, 0], and for one whose TRC has a lifted toe it is not — and is
    // then neutralized and clipped like every other darker colorant.
    let mut out = [0.0; 3];
    blood::icc_darker_colorant(&model.to_pcs_xyz64([0.0, 0.0, 0.0]), &mut out);
    out
}

/// A LUT (or Gray) profile's black: `cmsDetectBlackPoint`, or for a `destination` `cmsDetectDestinationBlackPoint`.
fn lut_black(profile: &ProofProfile, intent: RenderingIntent, destination: bool) -> [f64; 3] {
    let p = profile.lent();
    let mut out = [0.0; 3];
    blood::icc_lut_black(
        p.facts,
        p.stages,
        p.curves,
        p.tones,
        p.samples,
        intent as u32,
        destination,
        &mut out,
    );
    out
}
