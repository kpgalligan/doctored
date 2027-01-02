//! The `white_balance` adjustment: a temperature and a tint describing the
//! ILLUMINANT the pixels were shot under, Bradford-adapted to D65.
//!
//! # The direction, stated once
//!
//! **The two parameters describe the light the picture was taken in; the op
//! adapts THAT white to D65.** Everything follows from that sentence:
//!
//! * a HIGHER kelvin means "the light was bluer than I assumed", so removing
//!   it WARMS the image;
//! * a POSITIVE tint means "the light was greener", so removing it pushes
//!   the image toward MAGENTA.
//!
//! Both are what a photographer's hand expects from the two sliders.
//!
//! # Tint runs along the ISOTHERM, not along `+v`
//!
//! The two sliders must be independent: moving Tint may not change the
//! correlated colour temperature of the white it describes, or a
//! photographer killing a fluorescent green cast would silently re-warm the
//! picture and could not undo it with Temperature.
//!
//! In the CIE 1960 UCS the line of constant CCT through a locus point is the
//! locus NORMAL (that is what "correlated" means — Robertson's isotherms are
//! perpendicular to the locus in exactly this diagram, which is why the UCS
//! is the space CCT is defined in). So the tint offset is taken along that
//! normal. Offsetting `v` alone — the obvious spelling, and the one this
//! module used to carry — is wrong wherever the locus is not horizontal, and
//! it is nearly vertical over the whole daylight range: at 6504 K the unit
//! tangent is `(-0.580, -0.815)`, so a pure `+v` step spends 81 % of itself
//! running ALONG the locus (a CCT change: +50 tint dropped the implied white
//! from 6504 K to about 5360 K, a blue cast 2.2x the magenta correction) and
//! only 58 % on the green-magenta axis it advertises.
//!
//! With the tangent `(du, dv)` pointing toward rising temperature — `u` and
//! `v` both fall over the whole 1667..25000 K range, so this direction is
//! toward blue — the GREEN half of the normal is `(dv, -du)`, whose `v`
//! component `-du` is positive everywhere. A positive tint (a greener source
//! white) therefore steps `k * (dv, -du)` with `k = tint/3000`.
//!
//! The `/3000` divisor is ours and is unchanged by the correction: it used
//! to scale a pure `+v` step and now scales a UNIT step along the normal, so
//! the offset keeps its old LENGTH and only turns. Measured on a mid-grey,
//! tint +150 moves Lab a* by about +29 and tint -150 by about -35, against
//! the temperature slider's own b* span of -62 (1667 K) to +22 (25000 K) —
//! the "roughly the same visual range" the two sliders are meant to have,
//! now without the cross-talk. It is published in the schema row.
//!
//! # The pipeline, and why it collapses to one matrix
//!
//! ```text
//! encoded RGB -> sRGB EOTF -> linear RGB -> sRGB(D65) primaries -> XYZ
//!             -> Bradford(W_source -> D65) -> XYZ
//!             -> sRGB(D65) primaries inverse -> linear RGB -> sRGB OETF
//! ```
//!
//! Every stage but the middle one is a constant matrix, so the adaptation
//! is precomputed at parse time as ONE 3x3 on linear reference sRGB. Legacy
//! evaluation uses the encoded pipeline above byte-exactly. `document_v2`
//! first converts from the document's matrix/TRC profile into that same
//! unclipped reference basis and encodes back into the document afterwards
//! (`adjust_calibrated`), reusing this module's one illuminant derivation.
//!
//! # The identity is snapped, not merely close
//!
//! The CCT -> chromaticity fits below are accurate to about 1e-4, so the
//! white they return for 6504 K is `(0.95015, 1, 1.08826)` against D65's
//! published `(0.95047, 1, 1.08883)` — a matrix a hair off the identity that
//! would move a few 8-bit codes and make "the default does nothing" false.
//! The default is therefore snapped to the exact identity, and so is any
//! (temperature, tint) whose computed white lands within 1e-6 of D65.
//!
//! # Provenance of the numbers
//!
//! Bradford `M_A` and its published inverse; the CIE D-series daylight locus
//! cubics for 4000 K and above (two branches, split at 7000 K) with
//! `y = -3x^2 + 2.87x - 0.275`; Kim et al.'s Planckian cubics below 4000 K
//! (two `y` branches, split at 2222 K); the CIE 1960 UCS `uv` round trip and
//! Robertson's normal-to-the-locus isotherms for the tint; and Lindbloom's
//! sRGB/XYZ matrix pair. Sanity values the tests
//! reproduce independently: 5000 K -> xy (0.34574, 0.35867) against the
//! published D50 (0.34567, 0.35850), and 6504 K -> (0.31271, 0.32912)
//! against D65's (0.31270, 0.32900) — both within the fits' own 1e-4.
//!
//! The kernel is Blood's (`blood/adjust_white_balance.blood`, under the same names); this module is its Rust
//! face.

use serde_json::{Map, Value};

use crate::adjust_parse::num_in;
use crate::blood;

const IDENTITY: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// A parsed `white_balance` op: the derived 3x3 on LINEAR sRGB.
#[derive(Clone)]
#[repr(C)]
pub struct WhiteBalance {
    matrix: [[f32; 3]; 3],
}

impl WhiteBalance {
    /// The op that changes nothing.
    pub(crate) const IDENTITY: WhiteBalance = WhiteBalance { matrix: IDENTITY };

    /// Parses the `white_balance` params per the schema row in `adjust`.
    pub(crate) fn parse(params: &Map<String, Value>) -> Option<WhiteBalance> {
        let temperature = num_in(params, "temperature", 1667.0..=25000.0, 6504.0)?;
        let tint = num_in(params, "tint", -150.0..=150.0, 0.0)?;
        Some(WhiteBalance::new(temperature, tint))
    }

    /// The op for one (temperature, tint) pair, with the exact
    /// identity at the default and at any pair whose white IS D65.
    pub fn new(temperature: f32, tint: f32) -> WhiteBalance {
        let mut matrix = IDENTITY;
        blood::white_balance_matrix(temperature, tint, &mut matrix);
        WhiteBalance { matrix }
    }

    /// Same Bradford matrix in unclipped reference linear RGB, used by the
    /// document-context pipeline. The illuminant fit has exactly one home.
    pub fn apply_linear(&self, rgb: [f64; 3]) -> [f64; 3] {
        let mut rgb = [rgb];
        self.apply_linear_run(&mut rgb);
        rgb[0]
    }

    /// [`Self::apply_linear`] of every colour of a run, in one call.
    pub(crate) fn apply_linear_run(&self, rgb: &mut [[f64; 3]]) {
        blood::white_balance_apply_linear(&self.matrix, rgb.as_flattened_mut());
    }

    pub fn is_identity(&self) -> bool {
        self.matrix == IDENTITY
    }

    /// [`Self::apply`] of every colour of a run, in one call.
    pub(crate) fn apply_run(&self, rgb: &mut [[f32; 3]]) {
        blood::white_balance_apply(&self.matrix, rgb.as_flattened_mut());
    }

    /// One straight RGB triple in [0, 1], through the linear round trip.
    pub fn apply(&self, mut rgb: [f32; 3]) -> [f32; 3] {
        blood::white_balance_apply(&self.matrix, &mut rgb);
        rgb
    }
}

/// The Bradford chromatic-adaptation matrix from source white to
/// destination white, both XYZ: `M_A^-1 . diag(cone_d / cone_s) . M_A`.
pub fn bradford(source: [f64; 3], dest: [f64; 3]) -> [[f64; 3]; 3] {
    let mut out = [[0.0; 3]; 3];
    blood::bradford(&source, &dest, &mut out);
    out
}

/// A profile's NATIVE→D50 chromatic adaptation, row-major: the `chad` tag
/// when the profile carries one; otherwise [`bradford`] from the media
/// white (`wtpt`) to D50 when that white differs from D50 by more than 1e-4
/// in any component (`sRGB Profile.icc` holds the unadapted D65 there);
/// otherwise the identity (a `wtpt` of D50, or none). The 32-bit Photo
/// Filter (`adjust_float`) undoes it to reach the native basis Photoshop
/// filters in (take2).
pub(crate) fn native_adaptation(
    chad: Option<[[f64; 3]; 3]>,
    media_white: Option<[f64; 3]>,
) -> [[f64; 3]; 3] {
    if let Some(chad) = chad {
        return chad;
    }
    let d50 = crate::icc_lut::D50;
    match media_white {
        Some(white) if white.iter().zip(d50).any(|(w, d)| (w - d).abs() > 1e-4) => {
            bradford(white, d50)
        }
        _ => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
    }
}

/// Row-major 3x3 times 3x3.
pub fn mat_mul(a: [[f64; 3]; 3], b: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let mut out = [[0.0; 3]; 3];
    blood::mat_mul(&a, &b, &mut out);
    out
}

/// Row-major 3x3 times a column vector.
pub fn mat_vec(m: [[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    let mut out = [0.0; 3];
    blood::mat_vec(&m, &v, &mut out);
    out
}
