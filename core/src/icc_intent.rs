//! Rendering intents, black-point compensation, and the general source →
//! destination [`ColorPipeline`] every Phase 11C conversion and proof runs
//! through. The profile models are `icc`/`icc_transform` (matrix/TRC) and
//! `icc_lut` (A2B/B2A); this module is the ARITHMETIC that joins two of them.
//!
//! # Which table an intent uses, and what happens when it is absent
//!
//! | intent | table | fallback |
//! |---|---|---|
//! | perceptual | `A2B0` / `B2A0` | — (table 0 is the required one) |
//! | relative colorimetric | `A2B1` / `B2A1` | `A2B0` / `B2A0` |
//! | saturation | `A2B2` / `B2A2` | `A2B0` / `B2A0` |
//! | absolute colorimetric | the RELATIVE pair | plus media-white scaling |
//!
//! Falling back to table 0 rather than refusing is what every shipping CMM
//! does and what ICC requires of a reader: `A2B0` is the only table a
//! profile MUST carry, and a profile that ships one table means it for every
//! intent. A matrix/TRC profile has no tables at all: every intent is the
//! matrix path, and absolute is the matrix path plus the scaling.
//!
//! **Absolute colorimetric** is relative colorimetric with the media white
//! put back: the source's PCS values are un-normalized by its own media
//! white and re-normalized by the destination's, componentwise in XYZ
//! (`XYZ' = XYZ · MW_src / MW_dst`). That is the ICC v2/v4 equation, and it
//! is why an absolute proof shows the paper's cast instead of pretending the
//! paper is white.
//!
//! # Black-point compensation
//!
//! ISO 18619's affine map in XYZ, per component:
//!
//! ```text
//! XYZ' = a · XYZ + b
//! a = (D50 − BP_dst) / (D50 − BP_src)
//! b = D50 · (BP_dst − BP_src) / (D50 − BP_src)
//! ```
//!
//! so `BP_src ↦ BP_dst` and `D50 ↦ D50`: the darkest colour the source can
//! show lands on the darkest colour the destination can show, and white does
//! not move. Without it, every tone below the destination's own black
//! collapses onto it — the blocked shadows that make an uncompensated
//! print-space conversion obvious.
//!
//! The black points themselves are `icc_black_point`'s: the SOURCE side
//! follows Little CMS's `cmsDetectBlackPoint` and the
//! DESTINATION side its `cmsDetectDestinationBlackPoint`, the pair
//! lcms's `ComputeConversion` asks of every compensated step.

//! # The fast path is the shipped path
//!
//! When both sides are matrix/TRC, the intent is not absolute and BPC is
//! off, [`ColorPipeline`] holds the EXISTING [`Transform`] and
//! [`PrecisionTransform`] and calls them. That is not an optimization, it is
//! the byte-identity guarantee: today's conversions run today's code, and
//! `conversion_policy_tests` measures it rather than assuming it.
//!
//! `icc_intent` owns `RenderingIntent`, the per-intent table selection and its A2B0/B2A0 fallback,
//! absolute's componentwise media-white scaling, ISO 18619's BPC arithmetic (`bpc_terms`; the black
//! points are `icc_black_point`'s) — and `ColorPipeline`. **`ColorPipeline`'s fast path IS the
//! shipped path**: two matrix/TRC profiles at a non-absolute intent with BPC off hold the existing
//! `Transform`/`PrecisionTransform` and call them, which is what makes "the default conversion is
//! byte-identical" a measured claim (`color_intent_tests`).
//!
//! Blood has (`blood/icc_intent.blood`) which conversions run the shipped path, the refusals, the terms, the whites' scale and
//! the way to the moved XYZ. Here are the profiles and what a prepared conversion holds.

use std::sync::Arc;

use crate::blood;
use crate::blood_host::refusable;
use crate::icc::IccProfile;
use crate::icc_black_point::{black_point, destination_black_point};
use crate::icc_lut::{Facts, LutPipeline, PcsEncoding, ProofProfile, D50};
use crate::icc_transform::{MatrixTrc, PrecisionToneEncoder, PrecisionTransform, Transform};

/// The four ICC rendering intents, which cross to Blood by their places here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderingIntent {
    Perceptual,
    RelativeColorimetric,
    Saturation,
    AbsoluteColorimetric,
}

impl RenderingIntent {
    /// The JSON/MCP spelling.
    pub fn name(self) -> &'static str {
        match self {
            RenderingIntent::Perceptual => "perceptual",
            RenderingIntent::RelativeColorimetric => "relative",
            RenderingIntent::Saturation => "saturation",
            RenderingIntent::AbsoluteColorimetric => "absolute",
        }
    }

    /// `None` for a spelling outside the four.
    pub fn parse(text: &str) -> Option<RenderingIntent> {
        match text {
            "perceptual" => Some(RenderingIntent::Perceptual),
            "relative" => Some(RenderingIntent::RelativeColorimetric),
            "saturation" => Some(RenderingIntent::Saturation),
            "absolute" => Some(RenderingIntent::AbsoluteColorimetric),
            _ => None,
        }
    }

    /// The `DR_INTENT_*` discriminant; mapped, never transmuted.
    pub fn from_c(value: i32) -> Option<RenderingIntent> {
        match value {
            0 => Some(RenderingIntent::Perceptual),
            1 => Some(RenderingIntent::RelativeColorimetric),
            2 => Some(RenderingIntent::Saturation),
            3 => Some(RenderingIntent::AbsoluteColorimetric),
            _ => None,
        }
    }

    pub fn to_c(self) -> i32 {
        match self {
            RenderingIntent::Perceptual => 0,
            RenderingIntent::RelativeColorimetric => 1,
            RenderingIntent::Saturation => 2,
            RenderingIntent::AbsoluteColorimetric => 3,
        }
    }

    /// Which of the three table slots this intent asks for first (the module
    /// doc's table). Absolute shares relative's.
    pub fn table(self) -> usize {
        let mut out = 0;
        blood::icc_intent_table(self as u32, &mut out);
        out
    }

    /// True for the one intent that also scales by the two media whites.
    pub fn is_absolute(self) -> bool {
        self == RenderingIntent::AbsoluteColorimetric
    }
}

impl Default for RenderingIntent {
    /// Relative colorimetric — today's behaviour, and every default in this
    /// phase.
    fn default() -> Self {
        RenderingIntent::RelativeColorimetric
    }
}

// ------------------------------------------------------------------ BPC --

/// The ISO 18619 coefficients for one component pair (module doc).
pub fn bpc_terms(source: [f64; 3], destination: [f64; 3]) -> [(f64, f64); 3] {
    let mut out = [[0.0; 2]; 3];
    blood::icc_bpc_terms(&source, &destination, &mut out);
    out.map(|[a, b]| (a, b))
}

// ---------------------------------------------------------- the pipeline --

/// How one side turns pixels into PCS XYZ, or PCS XYZ back into pixels.
enum Side {
    Matrix(Box<MatrixTrc>),
    Lut(Arc<ProofProfile>),
}

/// The general path: decode with the source, move the XYZ, encode with the
/// destination.
struct General {
    source: Side,
    destination: Side,
    intent: RenderingIntent,
    /// Componentwise `MW_src / MW_dst`, `[1, 1, 1]` for every intent but
    /// absolute.
    white: [f64; 3],
    /// The ISO 18619 `[a, b]` per component, `None` when BPC is off.
    bpc: Option<[[f64; 2]; 3]>,
    /// The destination's CONTINUOUS encoder, present only on the matrix
    /// destination. There is deliberately no byte twin: the general path
    /// encodes continuously at BOTH depths, because a `PrecisionToneEncoder`
    /// exists for exactly the destinations that have a matrix model, so a
    /// threshold `ToneEncoder` beside it could never be selected. The
    /// shipped byte thresholds still own every 8-bit matrix->matrix
    /// conversion: those take the fast path and never reach here.
    typed_encoder: Option<PrecisionToneEncoder>,
}

/// A prepared conversion from one profile to another under an intent and a
/// BPC flag. See the module doc for the fast path.
pub struct ColorPipeline {
    fast: Option<(Option<Transform>, PrecisionTransform)>,
    general: Option<General>,
    identity: bool,
    scratch: u64,
}

impl ColorPipeline {
    /// Prepares the conversion. `Err` names what made it impossible — an
    /// unreadable source, a destination that cannot be encoded into, or a
    /// destination that is not RGB.
    pub fn new(
        src: &IccProfile,
        dst: &IccProfile,
        intent: RenderingIntent,
        bpc: bool,
    ) -> Result<Self, String> {
        let (matrices, mut fast) = (
            u32::from(src.model().is_some()) | u32::from(dst.model().is_some()) << 1,
            0,
        );
        refusable(|refusal| {
            blood::icc_conversion(
                matrices,
                table_facts(src),
                table_facts(dst),
                src.name().as_bytes(),
                dst.name().as_bytes(),
                intent as u32,
                bpc,
                &mut fast,
                refusal,
            )
        })?;
        // The fast path IS the shipped path: same inputs, same code, same
        // bytes.
        if let (1, Some(source), Some(destination)) = (fast, src.model(), dst.model()) {
            let byte = Transform::between(source, destination);
            let identity = byte.is_none();
            let typed = PrecisionTransform::new(source, destination)?;
            let scratch = PrecisionTransform::prepare_scratch_bytes(source, destination)
                + std::mem::size_of::<Transform>() as u64;
            return Ok(ColorPipeline {
                fast: Some((byte, typed)),
                general: None,
                identity,
                scratch,
            });
        }
        let (source, destination) = (side(src)?, side(dst)?);
        let white = if intent.is_absolute() {
            let mut scale = [0.0; 3];
            blood::icc_white_scale(&media_white(src), &media_white(dst), &mut scale);
            scale
        } else {
            [1.0, 1.0, 1.0]
        };
        let bpc = bpc
            .then(|| {
                let source_black = black_point(src, intent)?;
                let destination_black = destination_black_point(dst, intent)?;
                Some(bpc_terms(source_black, destination_black).map(|(a, b)| [a, b]))
            })
            .flatten();
        let typed_encoder = dst.model().map(PrecisionToneEncoder::new).transpose()?;
        let scratch = side_bytes(&source) + side_bytes(&destination) + 8192;
        Ok(ColorPipeline {
            fast: None,
            general: Some(General {
                source,
                destination,
                intent,
                white,
                bpc,
                typed_encoder,
            }),
            identity: false,
            scratch,
        })
    }

    /// True when running this pipeline would change nothing — the
    /// `MatrixTrc::approx_eq` rule, asked once so a document op can refuse
    /// instead of registering a phantom undo step.
    pub fn is_identity(&self) -> bool {
        self.identity
    }

    /// True when this pipeline runs the SHIPPED transforms (module doc, "The
    /// fast path is the shipped path"): both sides matrix/TRC, not absolute,
    /// no BPC — so its bytes are the default conversion's.
    pub fn is_shipped(&self) -> bool {
        self.fast.is_some()
    }

    /// Conservative bytes the prepared tables hold, for job admission.
    pub fn scratch_bytes(&self) -> u64 {
        self.scratch
    }

    /// The heap the pipeline actually holds, never [`Self::scratch_bytes`]'
    /// reservation: each `Side::Matrix` box and its sampled curves, each
    /// `Side::Lut` Arc (by address, its tables' decoded size), the general
    /// path's typed encoder and the fast path's precision tables. The byte
    /// `Transform` is inline in the pipeline, its owner's to count. A Lab
    /// document's prepared colour adjustment records its two pipelines here
    /// (`adjust_precision`, #1 phase 2c).
    pub(crate) fn record_resources(&self, inventory: &mut crate::resources::Inventory) {
        if let Some((_, typed)) = &self.fast {
            typed.record_resources(inventory);
        }
        let Some(general) = &self.general else {
            return;
        };
        for side in [&general.source, &general.destination] {
            match side {
                Side::Matrix(model) => {
                    inventory.object(&**model, "profile", false);
                    model.record_resources(inventory);
                }
                Side::Lut(lut) => inventory.record(
                    Arc::as_ptr(lut) as usize,
                    lut.bytes() as usize,
                    "profile",
                    false,
                ),
            }
        }
        if let Some(encoder) = &general.typed_encoder {
            encoder.record_resources(inventory);
        }
    }

    /// One straight RGB byte triple converted. Alpha is the caller's.
    pub fn color8(&self, rgb: [u8; 3]) -> [u8; 3] {
        if let Some((byte, _)) = &self.fast {
            return match byte {
                Some(transform) => transform.color(rgb),
                None => rgb,
            };
        }
        let out = self.color(rgb.map(|v| f32::from(v) / 255.0));
        let mut codes = [0; 3];
        blood::icc_codes8(&out, &mut codes);
        codes
    }

    /// One straight RGB triple in [0, 1] converted.
    pub fn color(&self, rgb: [f32; 3]) -> [f32; 3] {
        if let Some((_, typed)) = &self.fast {
            return typed.color(rgb);
        }
        let Some(general) = &self.general else {
            return rgb;
        };
        general.color(rgb)
    }

    /// One straight RGB triple in [0, 1] as the DESTINATION's linear light
    /// (its matrix primaries, no transfer curve, no clamp): the general path's
    /// decode, white scaling and BPC, then `MatrixTrc::from_pcs_linear`.
    /// `None` on the fast (matrix/matrix) path or for a LUT destination.
    pub(crate) fn linear(&self, rgb: [f32; 3]) -> Option<[f64; 3]> {
        let general = self.general.as_ref()?;
        let Side::Matrix(model) = &general.destination else {
            return None;
        };
        // `General::color`'s steps up to its encode, kept
        // in f64 so the caller rounds once. A source table that cannot
        // answer is black, as it is there.
        Some(
            general
                .moved(rgb)
                .map_or([0.0; 3], |xyz| model.from_pcs_linear(xyz)),
        )
    }
}

impl General {
    /// `rgb` as PCS XYZ, scaled by the whites and compensated; `None` when the source has no table for the intent.
    fn moved(&self, rgb: [f32; 3]) -> Option<[f64; 3]> {
        let terms = self.bpc.as_ref().map_or(&[][..], |terms| &terms[..]);
        let mut out = [0.0; 3];
        match &self.source {
            Side::Matrix(model) => {
                let (curves, [r, g, b]) = model.curves();
                blood::icc_matrix_moved(
                    model.pcs_columns(),
                    &curves,
                    r,
                    g,
                    b,
                    &self.white,
                    terms,
                    &rgb,
                    &mut out,
                );
                Some(out)
            }
            Side::Lut(lut) => {
                let p = lut.lent();
                let mut found = false;
                blood::icc_table_moved(
                    p.facts,
                    p.stages,
                    p.curves,
                    p.tones,
                    p.samples,
                    self.intent as u32,
                    &self.white,
                    terms,
                    &rgb,
                    &mut out,
                    &mut found,
                );
                found.then_some(out)
            }
        }
    }

    fn color(&self, rgb: [f32; 3]) -> [f32; 3] {
        let Some(xyz) = self.moved(rgb) else {
            return [0.0, 0.0, 0.0];
        };
        encode(
            &self.destination,
            self.typed_encoder.as_ref(),
            xyz,
            self.intent,
        )
    }
}

/// One side's device values in [0, 1] as PCS XYZ (D50) — the decode half of
/// [`DocumentPcs`]. `None` when a LUT side has no
/// table for `intent`.
fn decode(side: &Side, input: [f64; 3], intent: RenderingIntent) -> Option<[f64; 3]> {
    match side {
        Side::Matrix(model) => Some(model.to_pcs_xyz64(input)),
        Side::Lut(lut) => lut.to_xyz(&input, intent),
    }
}

/// PCS XYZ (D50) as one side's device values — the encode half of
/// [`General::color`] and of [`DocumentPcs`]. `encoder` is the matrix side's
/// continuous encoder; black when a side cannot encode.
fn encode(
    side: &Side,
    encoder: Option<&PrecisionToneEncoder>,
    xyz: [f64; 3],
    intent: RenderingIntent,
) -> [f32; 3] {
    match side {
        Side::Matrix(model) => match encoder {
            Some(encoder) => encoder.encode_pcs(model, xyz),
            None => [0.0, 0.0, 0.0],
        },
        Side::Lut(lut) => match lut.from_xyz(xyz, intent) {
            Some((device, _)) => std::array::from_fn(|c| device[c] as f32),
            None => [0.0, 0.0, 0.0],
        },
    }
}

/// A DOCUMENT profile as a two-way bridge to PCS XYZ, relative colorimetric:
/// the same decode and encode [`General::color`] runs, with no second
/// profile on the other side. The Color Lookup profile reader
/// (`icc_lookup`) runs an ABSTRACT profile's Lab→Lab table between the two
/// halves — RGB → PCS → abstract → PCS → RGB.
pub(crate) struct DocumentPcs {
    side: Side,
    encoder: Option<PrecisionToneEncoder>,
}

impl DocumentPcs {
    /// `Err` names why the profile cannot go both ways: neither matrix/TRC
    /// nor a LUT profile this build reads, or a LUT without one direction.
    pub(crate) fn new(profile: &IccProfile) -> Result<Self, String> {
        refusable(|refusal| {
            let (matrix, name) = (profile.model().is_some(), profile.name().as_bytes());
            blood::icc_bridge(matrix, table_facts(profile), name, refusal)
        })?;
        let side = side(profile)?;
        let encoder = profile.model().map(PrecisionToneEncoder::new).transpose()?;
        Ok(DocumentPcs { side, encoder })
    }

    /// Document RGB in [0, 1] as PCS XYZ (D50); black when the profile's
    /// table cannot answer.
    pub(crate) fn to_xyz(&self, rgb: [f64; 3]) -> [f64; 3] {
        // Both sides' evaluators clamp each component to [0, 1], and take one that is not finite as 0.
        decode(&self.side, rgb, RenderingIntent::RelativeColorimetric).unwrap_or([0.0; 3])
    }

    /// PCS XYZ (D50) as document RGB in [0, 1]. Named as the twin of
    /// `ProofProfile::from_xyz`, a conversion OUT of this profile's space.
    #[allow(clippy::wrong_self_convention)]
    pub(crate) fn from_xyz(&self, xyz: [f64; 3]) -> [f32; 3] {
        encode(
            &self.side,
            self.encoder.as_ref(),
            xyz,
            RenderingIntent::RelativeColorimetric,
        )
    }

    /// The `size`³ nodes of an abstract profile's `table`, whose input side `input` encodes, between the two halves
    /// (`blood/icc_lookup.blood`).
    pub(crate) fn bake(
        &self,
        table: &LutPipeline,
        input: PcsEncoding,
        size: usize,
        out: &mut [[f32; 3]],
    ) {
        let (record, held) = (std::slice::from_ref(table.table()), table.held());
        let (stages, curves) = (&held.stages, &held.curves);
        let (tones, samples) = (&held.tones, &held.samples);
        match (&self.side, &self.encoder) {
            (Side::Matrix(model), Some(encoder)) => {
                let (trc, [r, g, b]) = model.curves();
                let ([r_table, g_table, b_table], [r_starts, g_starts, b_starts]) = encoder.lent();
                blood::icc_bake_matrix(
                    record,
                    stages,
                    curves,
                    tones,
                    samples,
                    input as u32,
                    model.pcs_columns(),
                    model.pcs_rows(),
                    &trc,
                    r,
                    g,
                    b,
                    r_table,
                    g_table,
                    b_table,
                    r_starts,
                    g_starts,
                    b_starts,
                    size,
                    out,
                );
            }
            // A matrix side always has its encoder.
            (Side::Matrix(_), None) => {}
            (Side::Lut(lut), _) => {
                let p = lut.lent();
                blood::icc_bake_tables(
                    record,
                    stages,
                    curves,
                    tones,
                    samples,
                    input as u32,
                    p.facts,
                    p.stages,
                    p.curves,
                    p.tones,
                    p.samples,
                    size,
                    out,
                );
            }
        }
    }
}

/// What a profile read by its tables states, as it crosses; nothing for another.
fn table_facts(profile: &IccProfile) -> &[Facts] {
    profile.lut().map_or(&[], |lut| lut.lent().facts)
}

/// `profile`'s one side, for one Blood has not refused.
fn side(profile: &IccProfile) -> Result<Side, String> {
    match (profile.model(), profile.lut()) {
        (Some(model), _) => Ok(Side::Matrix(Box::new(model.clone()))),
        (None, Some(lut)) => Ok(Side::Lut(lut.clone())),
        (None, None) => Err("internal error: a profile with no model was not refused".into()),
    }
}

fn side_bytes(side: &Side) -> u64 {
    match side {
        Side::Matrix(_) => PrecisionToneEncoder::scratch_bytes(),
        Side::Lut(lut) => lut.bytes(),
    }
}

/// A profile's media white: the LUT model's `wtpt`, or D50 for a matrix/TRC
/// profile, whose PCS white is D50 by definition (`icc`'s PCS white rule).
pub fn media_white(profile: &IccProfile) -> [f64; 3] {
    match profile.lut() {
        Some(lut) => lut.media_white(),
        None => profile.model().map(MatrixTrc::media_white).unwrap_or(D50),
    }
}
