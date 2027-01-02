//! The ICC matrix/TRC NUMERICS: the tone-curve model, the profile→PCS
//! matrix, the equivalence test two profiles are compared with, and the
//! 8-bit-in/8-bit-out [`Transform`] between two of them. The parser that
//! builds these values from profile bytes is `icc`; the four profiles this
//! build writes are `icc_builtin`.
//!
//! # The pipeline, and why it is shaped this way
//!
//! Straight (non-premultiplied) RGBA8 in, straight RGBA8 out, with the
//! **alpha byte copied untouched** — alpha is coverage, not colour.
//!
//! **Decode is a 256-entry table per channel and it is exact.** The input is
//! 8-bit, so every byte's linear contribution is known up front; the columns
//! of the combined matrix are folded into that table, which makes the
//! per-pixel path nine adds with no multiplies and no interpolation error on
//! the source side.
//!
//! **Encode is a binary search over 255 forward-evaluated thresholds, and
//! there is no curve inverter in this crate.** `thresh[c][k]` is the linear
//! value at which the destination's 8-bit code rounds up from `k` to `k + 1`,
//! obtained by evaluating the destination curve FORWARD at `(k + 0.5) / 255`;
//! `partition_point` then counts the thresholds strictly below the pixel's
//! linear value, which is exactly `round(inverse(lin) * 255)` for a strictly
//! increasing curve and picks the lowest pre-image on a plateau. Adding an
//! inverter back is a regression, for two independent reasons measured
//! before this module was written:
//!
//! * a table indexed uniformly in LINEAR value loses two 8-bit codes in the
//!   shadows of any gamma-2.2 destination (code 3 came back as 1 at
//!   γ = 2.2 and γ = 2.4 — Adobe RGB (1998) and ProPhoto are exactly the
//!   profiles a photographer's files carry after sRGB and Display P3), and
//! * indexing a 4096-entry table by `floor(lin * 4095) + 1` reads one past
//!   the end at `lin == 1.0`. The search below indexes no table with a
//!   computed float at all: its result is a count in `0..=255`, so that
//!   class of bug is structurally impossible rather than merely guarded.
//!
//! Round-tripping all 256 byte values through `eval` and back through the
//! search is byte-exact (max |Δ| = 0) for the sRGB `para` curve, for
//! `Gamma(1.0 / 1.8 / 2.19921875 / 2.2 / 2.4)` and for a 1024-entry
//! `Sampled` sRGB curve; `color_tests::identity_is_exact_for_every_curve_kind`
//! is that measurement as a committed test.
//!
//! **Out of gamut** is the destination's own black and white: the linear
//! value is clamped to [0, 1] before the search, never reported as an error.
//!
//! Cost is three 8-step binary searches per pixel. A conversion is a one-shot
//! user command, so this is not a hot path and there is deliberately no
//! transform cache.
//!
//! The arithmetic is Blood's (`blood/icc_transform.blood`), and so are the tolerances and the two offset-curve exponents. The
//! models here own the curves, and a curve crosses as a [`CurveRecord`] beside its samples.

use crate::blood;
use crate::pixels::RgbaImage;

#[path = "icc_precision.rs"]
mod precision;
pub(crate) use precision::LinearInk;
pub use precision::{PrecisionToneEncoder, PrecisionTransform};

/// One tone reproduction curve, in the four shapes ICC `curv` and `para`
/// tags express. Every variant maps [0, 1] → [0, 1] through
/// [`Curve::eval`], which is the ONE evaluator: nothing in this crate
/// inverts a curve (see the module doc).
#[derive(Clone, Debug, PartialEq)]
pub enum Curve {
    /// `curv` with a count of 0 — the linear curve.
    Identity,
    /// `curv` with a count of 1: the single u8Fixed8 entry is a gamma
    /// exponent (`raw / 256`). A non-positive exponent is degraded to
    /// [`Curve::Identity`] at parse time.
    Gamma(f64),
    /// `curv` with a count above 1: a table sampled uniformly over [0, 1]
    /// with 16-bit outputs, linearly interpolated over `n - 1` intervals.
    /// Monotonized by a running maximum at parse time, so the threshold
    /// search's precondition holds for any input file.
    Sampled(Vec<u16>),
    /// `para`, function types 0 to 4, with the unused parameters zero.
    Para {
        kind: u8,
        g: f64,
        a: f64,
        b: f64,
        c: f64,
        d: f64,
        e: f64,
        f: f64,
    },
}

/// A [`Curve`] as it crosses to Blood (`blood/icc_transform.blood` has each field), its samples in a slice beside it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CurveRecord {
    /// The variant's place in [`Curve`].
    pub kind: u32,
    pub function: u32,
    pub p: [f64; 7],
    pub at: u64,
    pub len: u64,
    pub from: u64,
    pub width: u32,
    pub rising: u32,
}

/// A model as it crosses (`blood/icc.blood` has each field), a sampled curve's samples still in the file.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ModelRecord {
    pub to_pcs: [[f64; 3]; 3],
    pub from_pcs: [[f64; 3]; 3],
    pub curves: [CurveRecord; 3],
    pub compatible: u32,
    pub unused: u32,
}

impl Curve {
    /// The curve as it crosses.
    pub(crate) fn lent(&self) -> (CurveRecord, &[u16]) {
        let none = CurveRecord::default();
        match self {
            Curve::Identity => (none, &[]),
            Curve::Gamma(g) => (
                CurveRecord {
                    kind: 1,
                    p: [*g, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
                    ..none
                },
                &[],
            ),
            Curve::Sampled(table) => (
                CurveRecord {
                    kind: 2,
                    len: table.len() as u64,
                    ..none
                },
                table,
            ),
            Curve::Para {
                kind,
                g,
                a,
                b,
                c,
                d,
                e,
                f,
            } => (
                CurveRecord {
                    kind: 3,
                    function: u32::from(*kind),
                    p: [*g, *a, *b, *c, *d, *e, *f],
                    ..none
                },
                &[],
            ),
        }
    }

    /// The curve a record tells, `table` its samples.
    pub(crate) fn of(record: &CurveRecord, table: Vec<u16>) -> Curve {
        let [g, a, b, c, d, e, f] = record.p;
        match record.kind {
            0 => Curve::Identity,
            1 => Curve::Gamma(g),
            2 => Curve::Sampled(table),
            _ => Curve::Para {
                kind: record.function as u8,
                g,
                a,
                b,
                c,
                d,
                e,
                f,
            },
        }
    }

    /// The curve at `x`, clamped into [0, 1] on both sides, and 0 where its parameters produce no finite value.
    pub(crate) fn eval(&self, x: f64) -> f64 {
        let (record, table) = self.lent();
        let mut out = 0.0;
        blood::icc_curve(&[record], table, x, false, &mut out);
        out
    }
}

/// A profile we can actually transform with: the three D50-adapted matrix
/// columns and the three tone curves.
///
/// **The PCS white is always D50 and `wtpt`/`chad` are advisory.** For a
/// matrix/TRC profile the ICC spec requires `rXYZ`/`gXYZ`/`bXYZ` to be
/// already D50-adapted; `chad` merely RECORDS the adaptation that was
/// applied so a CMM can recover the native white. Adapting again with
/// either tag double-adapts. The proof ships with macOS: `sRGB Profile.icc`
/// has D50-adapted columns, no `chad` tag at all, and a `wtpt` holding the
/// unadapted D65 (0.950455, 1.0, 1.089050) — a reader that trusts `wtpt` as
/// the PCS white gets sRGB visibly wrong.
#[derive(Clone, Debug)]
pub struct MatrixTrc {
    /// COLUMNS of the profile→PCS matrix: `to_pcs[c]` is the D50-adapted
    /// XYZ of channel `c` at full intensity (r, g, b in that order), so
    /// `XYZ = Σ_c to_pcs[c] · linear[c]`.
    to_pcs: [[f64; 3]; 3],
    /// ROWS of its inverse, the PCS→profile matrix:
    /// `linear[i] = Σ_k from_pcs[i][k] · XYZ[k]`. Computed once at
    /// construction, which is also where a singular matrix is refused.
    from_pcs: [[f64; 3]; 3],
    /// rTRC, gTRC, bTRC.
    trc: [Curve; 3],
    // The byte parser repairs decreasing sampled curves. Preserve that legacy
    // behavior while preventing a typed conversion from silently ENCODING
    // through repairs; decoding a source through them is allowed.
    precision_compatible: bool,
}

impl MatrixTrc {
    /// Sampled curves are the model's only out-of-line allocations.
    pub(crate) fn record_resources(&self, inventory: &mut crate::resources::Inventory) {
        self.record_resources_with_cache(inventory, false);
    }
    pub(crate) fn record_resources_with_cache(
        &self,
        inventory: &mut crate::resources::Inventory,
        cache: bool,
    ) {
        for curve in &self.trc {
            if let Curve::Sampled(samples) = curve {
                inventory.vec(samples, "profile", cache);
            }
        }
    }

    /// The three curves as they cross: their records, and each one's samples.
    pub(crate) fn curves(&self) -> ([CurveRecord; 3], [&[u16]; 3]) {
        let [r, g, b] = self.trc.each_ref().map(Curve::lent);
        ([r.0, g.0, b.0], [r.1, g.1, b.1])
    }

    /// The model a record tells, `table` answering each sampled curve's samples.
    pub(crate) fn of(record: &ModelRecord, table: impl Fn(&CurveRecord) -> Vec<u16>) -> MatrixTrc {
        MatrixTrc {
            to_pcs: record.to_pcs,
            from_pcs: record.from_pcs,
            trc: record.curves.each_ref().map(|c| Curve::of(c, table(c))),
            precision_compatible: record.compatible == 1,
        }
    }

    /// Builds the model from the three matrix columns and the three curves.
    /// `None` when the columns are not an invertible basis (collinear
    /// primaries, or all-zero tags) — that profile describes no colour space
    /// this crate can convert through, and is reported as unmodellable
    /// rather than as an error.
    pub fn new(to_pcs: [[f64; 3]; 3], trc: [Curve; 3]) -> Option<MatrixTrc> {
        if !to_pcs.iter().all(|col| col.iter().all(|v| v.is_finite())) {
            return None;
        }
        let from_pcs = invert(to_pcs)?;
        Some(MatrixTrc {
            to_pcs,
            from_pcs,
            trc,
            precision_compatible: true,
        })
    }

    /// True when converting between the two would change nothing: the
    /// COMBINED matrix `inv(other.to_pcs) · self.to_pcs` is within
    /// `MATRIX_TOL` of the identity in every entry AND the three curve
    /// pairs agree within `TRC_TOL` at 256 evenly spaced inputs. See
    /// `MATRIX_TOL` (`blood/icc_transform.blood`) for why the combination is compared and not the
    /// entries.
    pub fn approx_eq(&self, other: &MatrixTrc) -> bool {
        let mut same = false;
        blood::icc_near_identity(&self.combined_with(other), &mut same);
        same && self.trc.iter().zip(&other.trc).all(|(mine, theirs)| {
            let ((a, mine), (b, theirs)) = (mine.lent(), theirs.lent());
            let mut agree = false;
            blood::icc_curves_agree(&[a, b], mine, theirs, &mut agree);
            agree
        })
    }

    /// One ENCODED straight RGB triple in [0, 1] as PCS XYZ: linearized
    /// with this profile's own three TRCs, then through its own matrix
    /// columns. The result is ALREADY D50-adapted — that is what the three
    /// XYZ tags mean (module doc) — so nothing downstream adapts again.
    ///
    /// Forward direction only. There is deliberately no `from_pcs_xyz`
    /// twin: coming back would need a curve INVERTER, and this crate not
    /// having one is a documented decision, not an omission.
    pub(crate) fn to_pcs_xyz(&self, rgb: [f32; 3]) -> [f32; 3] {
        self.to_pcs_xyz64(rgb.map(f64::from)).map(|v| v as f32)
    }

    /// [`MatrixTrc::to_pcs_xyz`] in full f64 — the same nine multiplies and
    /// the same curve evaluator, without the f32 round trip on either side.
    /// `icc_intent`'s general pipeline needs it because a BPC or absolute
    /// step then moves the result and re-encodes it, and rounding to f32
    /// twice inside one conversion is a measurable drift. The existing f32
    /// entry point is untouched.
    /// `pub` because `soft_proof_tests`' independent gamut oracle must ask
    /// the DOCUMENT's own model for the pixel's PCS colour: the rule being
    /// measured is the round trip, the Lab distance and the threshold, not
    /// the decode, and a second decode here would compare two different
    /// questions at a hard threshold.
    pub fn to_pcs_xyz64(&self, rgb: [f64; 3]) -> [f64; 3] {
        let (curves, [r, g, b]) = self.curves();
        let mut xyz = [0.0; 3];
        blood::icc_to_pcs_xyz(&self.to_pcs, &curves, r, g, b, &rgb, &mut xyz);
        xyz
    }

    /// LINEAR components through this profile's own matrix columns to PCS
    /// XYZ: [`MatrixTrc::to_pcs_xyz64`] with no curve, for values that are
    /// already linear (a 32-bit float document's samples, any sign or
    /// magnitude).
    pub(crate) fn linear_to_pcs(&self, rgb: [f64; 3]) -> [f64; 3] {
        let mut out = [0.0; 3];
        blood::linear_to_pcs(&self.to_pcs, &rgb, &mut out);
        out
    }

    /// The PCS→profile matrix applied to `xyz`, under the name `icc_intent`
    /// reads it by. Matrix only: the caller encodes the linear result
    /// itself, because there is still no curve inverter in this crate.
    #[allow(clippy::wrong_self_convention)]
    pub(crate) fn from_pcs_linear(&self, xyz: [f64; 3]) -> [f64; 3] {
        self.pcs_to_linear(xyz)
    }

    /// A matrix/TRC profile's media white is D50, always — the module doc's
    /// PCS white rule. Named as a function so `icc_intent` can ask both
    /// kinds of profile the same question.
    pub(crate) fn media_white(&self) -> [f64; 3] {
        crate::icc_lut::D50
    }

    /// One PCS XYZ triple as this profile's LINEAR components: the
    /// [`MatrixTrc::from_pcs`] rows applied to `xyz`. Matrix only — there is
    /// still no curve inverter in this crate (module doc), so the caller
    /// encodes the result itself. `lab.rs` is the one caller: a Photoshop Lab
    /// colour comes back through the built-in sRGB model's inverse matrix and
    /// `adjust_math::linear_to_srgb`.
    pub(crate) fn pcs_to_linear(&self, xyz: [f64; 3]) -> [f64; 3] {
        let mut out = [0.0; 3];
        blood::pcs_to_linear(&self.from_pcs, &xyz, &mut out);
        out
    }

    /// The rows [`Self::pcs_to_linear`] applies, for a kernel that applies them itself.
    pub(crate) fn pcs_rows(&self) -> &[[f64; 3]; 3] {
        &self.from_pcs
    }

    /// The columns [`Self::linear_to_pcs`] applies, for a kernel that applies them itself.
    pub(crate) fn pcs_columns(&self) -> &[[f64; 3]; 3] {
        &self.to_pcs
    }

    /// The three channels' rule-Γ exponents (`effective_gamma` in `blood/icc_transform.blood`),
    /// in r, g, b order: the per-channel domain of `document_v2` Exposure.
    pub(crate) fn effective_gammas(&self) -> [f64; 3] {
        let mut out = [0.0; 3];
        blood::icc_gammas(&self.curves().0, false, &mut out);
        out
    }

    /// The per-channel exponents `document_v2` Exposure evaluates in (#2),
    /// or `None` where it cannot (`exposure_domain`, `blood/icc_precision.blood`).
    pub(crate) fn exposure_domain(&self) -> Option<[f64; 3]> {
        let (curves, [r, g, b]) = self.curves();
        let (mut out, mut has) = ([0.0; 3], 0);
        blood::icc_exposure_domain(
            &curves,
            r,
            g,
            b,
            self.precision_compatible,
            &mut out,
            &mut has,
        );
        (has == 1).then_some(out)
    }

    /// Decode continuous encoded components for calibrated operations. This
    /// shares the profile's forward curve evaluator with the conversion tables.
    pub(crate) fn decode_rgb(&self, rgb: [f32; 3]) -> [f64; 3] {
        let (curves, [r, g, b]) = self.curves();
        let mut out = [0.0; 3];
        blood::icc_decode_rgb(&curves, r, g, b, &rgb.map(f64::from), &mut out);
        out
    }

    /// [`Self::decode_rgb`] of each of `rgb`, in one call.
    pub(crate) fn decode_run(&self, rgb: &[[f64; 3]], out: &mut [[f64; 3]]) {
        let (curves, [r, g, b]) = self.curves();
        let (rgb, out) = (rgb.as_flattened(), out.as_flattened_mut());
        blood::icc_decode_rgb(&curves, r, g, b, rgb, out);
    }

    /// `inv(dst.to_pcs) · self.to_pcs`, row-major: the matrix a conversion
    /// from `self` to `dst` applies to linear RGB.
    pub(crate) fn combined_with(&self, dst: &MatrixTrc) -> [[f64; 3]; 3] {
        let mut out = [[0.0; 3]; 3];
        blood::icc_combined(&self.to_pcs, &dst.from_pcs, &mut out);
        out
    }
}

/// Inverts a matrix given by its COLUMNS, returning ROWS of the inverse.
/// `None` for a determinant too small to trust (`MIN_DET`, `blood/icc_transform.blood`).
pub(crate) fn invert(cols: [[f64; 3]; 3]) -> Option<[[f64; 3]; 3]> {
    let (mut out, mut found) = ([[0.0; 3]; 3], false);
    blood::icc_invert(&cols, &mut out, &mut found);
    found.then_some(out)
}

/// A prepared source→destination conversion. See the module doc for the
/// decode table and the threshold encode.
pub struct Transform {
    /// `col[c][v]` is source channel `c`'s contribution, for input byte `v`,
    /// to the three DESTINATION linear channels — the combined matrix's
    /// column `c` scaled by the source curve at `v / 255`.
    col: [[[f32; 3]; 256]; 3],
    /// `thresh[c][k]` is the destination linear value at which output code
    /// `k` rounds up to `k + 1`: the destination curve evaluated FORWARD at
    /// `(k + 0.5) / 255`, made monotone by a running maximum.
    encoder: ToneEncoder,
}

impl Transform {
    /// Prepares the conversion from `src` to `dst`.
    pub fn new(src: &MatrixTrc, dst: &MatrixTrc) -> Transform {
        let (curves, [r, g, b]) = src.curves();
        let mut col = [[[0.0f32; 3]; 256]; 3];
        let columns = col.as_flattened_mut();
        blood::icc_transform_columns(&src.combined_with(dst), &curves, r, g, b, columns);
        Transform {
            col,
            encoder: ToneEncoder::new(dst),
        }
    }

    /// The transform from `src` to `dst`, or `None` when the two describe
    /// the SAME space — the [`MatrixTrc::approx_eq`] rule, asked once here
    /// so "there is nothing to convert" has one spelling: a document op
    /// refuses (no phantom undo step) and a compositing caller leaves its
    /// colours exactly as authored (no requantization of an sRGB colour on
    /// an sRGB document).
    pub(crate) fn between(src: &MatrixTrc, dst: &MatrixTrc) -> Option<Transform> {
        (!src.approx_eq(dst)).then(|| Transform::new(src, dst))
    }

    /// One straight RGB triple converted — the ONE per-colour step, run by
    /// [`Transform::apply`] over a buffer and by `style_composite` over an
    /// authored layer-style colour.
    pub(crate) fn color(&self, rgb: [u8; 3]) -> [u8; 3] {
        let mut pixel = [[rgb[0], rgb[1], rgb[2], 0]];
        self.run(&mut pixel);
        let [[r, g, b, _]] = pixel;
        [r, g, b]
    }

    fn run(&self, pixels: &mut [[u8; 4]]) {
        let (col, thresh) = (self.col.as_flattened(), self.encoder.thresh.as_flattened());
        blood::icc_transform(col, thresh, pixels);
    }

    /// Converts straight (non-premultiplied) RGBA8 pixels in place. Alpha is
    /// copied untouched.
    pub fn apply(&self, pixels: &mut RgbaImage) {
        self.run(pixels.samples_mut().as_chunks_mut::<4>().0);
    }
}

/// The ONE forward-threshold encoder, shared by ICC conversions and
/// document-context adjustments. No curve inversion or uniform-linear LUT.
#[derive(Clone)]
pub(crate) struct ToneEncoder {
    thresh: [[f32; 255]; 3],
}

impl ToneEncoder {
    /// Each channel's 255 thresholds, one channel after another.
    pub(crate) fn thresholds(&self) -> &[f32] {
        self.thresh.as_flattened()
    }

    pub(crate) fn new(dst: &MatrixTrc) -> Self {
        let mut thresh = [[0.0f32; 255]; 3];
        for (channel, curve) in thresh.iter_mut().zip(&dst.trc) {
            let (record, table) = curve.lent();
            blood::icc_thresholds(&[record], table, channel);
        }
        Self { thresh }
    }

    pub(crate) fn channel(&self, channel: usize, linear: f32) -> u8 {
        let mut out = 0;
        blood::icc_tone_code(&self.thresh[channel], linear, &mut out);
        out
    }

    pub(crate) fn rgb(&self, linear: [f64; 3]) -> [f32; 3] {
        let mut out = [0.0; 3];
        blood::icc_tone_rgb(self.thresh.as_flattened(), &linear, &mut out);
        out
    }

    /// [`Self::rgb`] of each of `linear`, in one call.
    pub(crate) fn rgb_run(&self, linear: &[[f64; 3]], out: &mut [[f32; 3]]) {
        let thresh = self.thresh.as_flattened();
        blood::icc_tone_rgb(thresh, linear.as_flattened(), out.as_flattened_mut());
    }
}
