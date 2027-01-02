//! What the FLAT open (`DrImage::open_bytes`) does with an embedded colour
//! profile a document cannot store:
//! a Gray-profiled grayscale image and a CMYK-profiled CMYK TIFF or JPEG are
//! CONVERTED from that profile to sRGB as they are read, and every embedded
//! profile the open does not keep is NAMED in one sentence, which the import
//! report carries (`ffi_metadata_report`, key `profile_refusal`).
//!
//! # The decision, in order ([`decide`])
//!
//! 1. No profile over CMYK samples: converted from the WORKING CMYK
//!    profile (`working_cmyk`, set by the host) exactly as an embedded CMYK
//!    profile converts, under [`untagged_cmyk_sentence`] naming it. With none
//!    set, the naive numbers are read as sRGB ([`ProfileAction::Ignore`])
//!    under the sentence saying so.
//! 2. No profile over any other samples, or one [`IccProfile::parse`]
//!    accepts: [`ProfileAction::Keep`] with no sentence. That is the
//!    untouched path — `IccProfile::parse` stays the ONE storable-profile
//!    rule, so every file that opened with a kept or absent profile decodes
//!    exactly as before.
//! 3. Otherwise the bytes are classified by `icc::inspect`:
//!    * not ICC at all — ignored (S6);
//!    * a device link, abstract or named-colour class — ignored (S5);
//!    * an RGB profile — which `IccProfile::parse` refused on SIZE alone, the
//!      16 MiB a document can carry — ignored (S4); converting through a
//!      profile the document then cannot hold is not planned;
//!    * any other data space: read with `ProofProfile::parse`. A Gray device
//!      over gray samples converts (S1); a CMYK device over CMYK samples —
//!      a TIFF's, or a CMYK/YCCK JPEG's raw planes (`cmyk_jpeg`) —
//!      with a relative-colorimetric device-to-PCS table converts (S2);
//!      anything else — a Gray profile on RGB samples, a CMYK one on gray
//!      samples, a Lab profile, a parse error — is ignored (S3).
//!
//! "Ignored" means today's pixels, labelled sRGB — now with a sentence.
//!
//! A PNG with no `iCCP` and no `sRGB` reaches [`decide`] with the profile its
//! bare `gAMA`/`cHRM` describes (`png_declared`, read by
//! `dr_image::embedded_color`) as if an `iCCP` held it; a declaration that
//! profile cannot be built from is ignored under [`declaration_ignored`].
//!
//! # The intent, and why
//!
//! * GRAY runs `gray16_import`'s rule, the typed 16-bit import's master
//!   ([`gray16_import::encoded_gray`]): linearize through the profile's
//!   `kTRC`, re-encode through sRGB's forward curve, round to 8 bits. That is
//!   relative colorimetric between two tone curves, where black-point
//!   compensation has nothing to move, and it keeps the byte and typed
//!   opens of one gray file on one rule.
//! * CMYK is RELATIVE COLORIMETRIC WITH BLACK-POINT COMPENSATION — the only
//!   choice that opens a rich black as black: a press profile's black sits
//!   well above L* = 0, and without BPC every shadow would open as a lifted
//!   grey. The arithmetic is the existing soft-proof chain's, not new pixel
//!   math: `ProofProfile::to_xyz` at the relative table,
//!   `icc_intent::bpc_terms` from the profile's `proof_black_point` — Little
//!   CMS's `cmsDetectBlackPoint` rule — to sRGB's black applied as
//!   `soft_proof` applies it, then `DocumentPcs::from_xyz` into the built-in
//!   sRGB. A profile whose black the rule cannot read (a missing table)
//!   answers lcms's zero black, and BPC onto sRGB's zero black is then the
//!   identity: the conversion runs relative colorimetric uncompensated, under
//!   the same sentence.
//!
//! # One gate for every CMYK source
//!
//! Only 8/16-bit CMYK TIFF — chunky or planar, four to 56 samples a pixel, the
//! first extra sample read as its transparency when it is one (#1 phase 3,
//! `cmyk_tiff_read`) — and a four-component CMYK/YCCK JPEG, inside
//! `MAX_PIXELS` — and, for the TIFF, inside the two buffers `image`'s own
//! decode leaves `tiff` ([`image_tiff_limits`]) — is read here. That gate is ONE function,
//! [`cmyk_gate`], and the open asks it for EVERY CMYK source, whatever
//! [`decide`] answered: a CMYK file it refuses fails the core open,
//! so the host's platform fallback reads it, and the header-only report
//! (`dr_image::embedded_profile_report`, through [`cmyk_convertible`]) gives
//! it no `profile_refusal` — there is no core open to describe. The
//! converted sentence is ONE function, [`converted_sentence`], which the
//! typed 16-bit open's Gray conversion also words its warning through.
//!
//! # What a platform decode says
//!
//! A Gray, CMYK or Lab image the HOST decodes — the ImageIO fallback after
//! the core open fails, or New from Clipboard — is converted to sRGB by
//! ColorSync as it is read. [`platform_conversion_sentence`] words that
//! (`dr_platform_conversion_sentence`, over `dr_image::embedded_icc`): the
//! converted sentence when [`decide`] would itself convert those samples
//! from the EMBEDDED profile, else one plain sentence naming the colour
//! model — a profile this open cannot convert from is not described as the
//! one the platform used, and a Lab image never is. An untagged image gets
//! the plain sentence even with a working CMYK profile set: the platform
//! converted it from its own Generic CMYK, not from the working profile.
//!
//! No profile over CMYK samples → converted from the working CMYK profile (`working_cmyk`)
//! under `untagged_cmyk_sentence`, or read naively as sRGB under its unset sentence when none is
//! set. `IccProfile::parse` accepts → Keep (the untouched path); a Gray profile over gray samples →
//! converted through `gray16_import::encoded_gray`; a CMYK profile over a CMYK TIFF's or CMYK/YCCK
//! JPEG's own samples → converted relative colorimetric WITH BPC through ONE per-pixel
//! converter (`ProofProfile::to_xyz` + `icc_intent::bpc_terms` from `icc_black_point`'s source and
//! destination blacks + `DocumentPcs::from_xyz`, memoized); anything else ignored (numbers read as
//! sRGB). Every non-kept profile gets one sentence, the import report's `profile_refusal`
//! (`dr_image::embedded_profile_report`, header work only). The CMYK gate is ONE function
//! (`cmyk_gate`: the TIFF arm `cmyk_tiff_layout` — 8/16-bit, chunky or planar, 4–56 samples,
//! `MAX_PIXELS`, and the output/strip limits `image_tiff_limits` derives as `image` 0.25 does; the
//! JPEG arm
//! `cmyk_jpeg::cmyk_dimensions` inside `MAX_PIXELS`), asked by the open for EVERY CMYK source
//! whatever the decision and by the report through `cmyk_convertible`, so a CMYK file the
//! open refuses has no `profile_refusal`. A HOST platform decode of a Gray, CMYK or Lab
//! image (the ImageIO fallback, New from Clipboard) is worded by `platform_conversion_sentence`
//! (`PlatformSource`, `dr_platform_conversion_sentence` over
//! `dr_image::embedded_icc`): `converted_sentence` when `decide` would convert those samples from the
//! embedded profile, else one plain sentence naming the model, always for Lab and an untagged image.

use std::collections::HashMap;
use std::ffi::c_int;
use std::sync::Arc;

use crate::blood;
use crate::blood_host::{refusable, Lists};
use crate::cmyk_color::{CmykToRgb, ConversionOptions};
use crate::cmyk_jpeg;
use crate::cmyk_tiff_read::{AlphaKind, CmykTiffLayout};
use crate::codecs::{self, Tiff, TiffLimits, GRAY, GRAY_ALPHA};
use crate::codecs_picture::{Picture, PictureLimits, U8};
use crate::doc::MAX_PIXELS;
use crate::gray16_import;
use crate::icc::{self, IccBytes, IccProfile, Inspect};
use crate::icc_intent::RenderingIntent;
use crate::icc_lut::{DeviceSpace, ProofProfile};
use crate::icc_transform::Curve;
use crate::pixels::RgbaImage;
use crate::soft_proof::MEMO_CAPACITY;
use crate::working_cmyk::working_cmyk_profile;

/// Which container a CMYK source's own samples are read from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CmykContainer {
    Tiff,
    Jpeg,
}

/// What the file's samples are, before any conversion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SourceSamples {
    Rgb,
    Gray,
    Cmyk(CmykContainer),
}

impl SourceSamples {
    /// Cmyk when [`cmyk_container`] finds CMYK samples in `bytes` (asked
    /// FIRST: `image`'s JPEG decoder has already turned CMYK into RGB, and
    /// a CMYK+alpha TIFF never reaches it); Gray when the decoder's colour
    /// type is L8, La8, L16 or La16; else Rgb.
    pub(crate) fn of(picture: &Picture<'_>, bytes: &[u8]) -> SourceSamples {
        if let Some(container) = cmyk_container(bytes) {
            SourceSamples::Cmyk(container)
        } else if matches!(picture.info().kind, GRAY | GRAY_ALPHA) {
            SourceSamples::Gray
        } else {
            SourceSamples::Rgb
        }
    }
}

/// The container a CMYK file's samples live in, header work only: a TIFF
/// whose colour type is CMYK or CMYK+alpha at any depth, or a JPEG
/// `cmyk_jpeg` reads as four-component CMYK/YCCK. `None` for everything
/// else.
pub(crate) fn cmyk_container(bytes: &[u8]) -> Option<CmykContainer> {
    if bytes.starts_with(&[0xFF, 0xD8]) {
        return cmyk_jpeg::cmyk_dimensions(bytes).map(|_| CmykContainer::Jpeg);
    }
    let colour = Tiff::open(bytes).ok()?.colour().ok()?;
    matches!(colour.kind, codecs::CMYK | codecs::CMYK_ALPHA).then_some(CmykContainer::Tiff)
}

/// What the open does with the pixels.
pub(crate) enum ProfileAction {
    /// Today's path; the profile (if any) becomes the document's.
    Keep,
    /// Convert gray samples through this `kTRC` to sRGB.
    ConvertGray(Curve),
    /// Convert CMYK samples, read again from this container, through this
    /// profile — the embedded one, or the working CMYK profile for an
    /// untagged file — to sRGB.
    ConvertCmyk(Arc<ProofProfile>, CmykContainer),
    /// Today's pixels, labelled sRGB.
    Ignore,
}

/// The decision and, for every action but [`ProfileAction::Keep`], the
/// sentence the import report carries.
pub(crate) struct OpenProfile {
    pub(crate) action: ProfileAction,
    pub(crate) sentence: Option<String>,
}

/// The module doc's decision, from the embedded bytes and the decoder's
/// sample kind. Header work only — nothing here touches pixels.
pub(crate) fn decide(icc: Option<&[u8]>, source: SourceSamples) -> OpenProfile {
    let Some(icc) = icc else {
        return match source {
            SourceSamples::Cmyk(container) => untagged_cmyk(container),
            SourceSamples::Rgb | SourceSamples::Gray => keep(),
        };
    };
    if IccProfile::parse(icc).is_some() {
        return keep();
    }
    // The view exists exactly when `inspect` does not answer NotIcc (both
    // are `header_end`); the sentences read the view.
    let kind = icc::inspect(icc, &mut String::new());
    let view = IccBytes::new(icc);
    let (name, space, length) = view.map_or_else(Default::default, |view| {
        (view.name(), view.space_name(), view.declared_len())
    });
    // What a Gray or a CMYK profile says as one a proof converts through: its
    // device, and whether it has what its conversion needs.
    let profile = match kind {
        Inspect::NotRgb => ProofProfile::parse(icc).ok(),
        _ => None,
    };
    let (device, able) = match &profile {
        Some(p) if p.device() == DeviceSpace::Gray => (1, p.gray_curve().is_some()),
        Some(p) if p.device() == DeviceSpace::Cmyk => {
            (2, p.to_pcs(RenderingIntent::RelativeColorimetric).is_some())
        }
        _ => (0, false),
    };
    let from = match source {
        SourceSamples::Rgb => 0,
        SourceSamples::Gray => 1,
        SourceSamples::Cmyk(_) => 2,
    };
    let (action, sentence) = decided(kind as u32, (&name, &space, length), (device, able), from);
    let curve = profile.as_ref().and_then(|p| p.gray_curve().cloned());
    let action = match (action, source, profile, curve) {
        (1, _, _, Some(curve)) => ProfileAction::ConvertGray(curve),
        (2, SourceSamples::Cmyk(container), Some(profile), _) => {
            ProfileAction::ConvertCmyk(Arc::new(profile), container)
        }
        _ => ProfileAction::Ignore,
    };
    OpenProfile {
        action,
        sentence: Some(sentence),
    }
}

/// The action by `blood/open_profile.blood`'s number and its sentence: of a profile's kind, its name, its space and its
/// stated length, its device (1 Gray, 2 CMYK) and whether it has what its conversion needs, for samples `from` one of those devices or
/// neither.
pub(crate) fn decided(
    kind: u32,
    (name, space, length): (&str, &str, usize),
    (device, able): (u32, bool),
    from: u32,
) -> (u32, String) {
    let (space, mut action) = (space.as_bytes(), 0);
    let out = &mut action;
    let sentence = Lists::naming(name, |context| {
        blood::profile_decided(kind, space, length, device, able, from, out, context)
    });
    (action, sentence)
}

/// S1/S2: the sentence for a profile the image was converted FROM. The typed
/// 16-bit open's Gray conversion (`precision_codec::gray_interpretation`)
/// words its warning through this too, so both opens of one file say the same
/// thing and the Assign Profile sheet can show it verbatim.
pub(crate) fn converted_sentence(name: &str, kind: &str) -> String {
    Lists::naming(name, |context| {
        blood::profile_converted(kind.as_bytes(), context)
    })
}

/// The sentence for an untagged CMYK image — converted from the
/// working CMYK profile named `working`, or, with none set, read without
/// colour management.
pub(crate) fn untagged_cmyk_sentence(working: Option<&str>) -> String {
    Lists::naming(working.unwrap_or_default(), |context| {
        blood::untagged_cmyk(working.is_some(), context)
    })
}

/// [`decide`] for CMYK samples with no embedded profile: through the
/// working CMYK profile when one is set, else today's naive numbers.
fn untagged_cmyk(container: CmykContainer) -> OpenProfile {
    match working_cmyk_profile() {
        Some(working) => OpenProfile {
            sentence: Some(untagged_cmyk_sentence(Some(working.name()))),
            action: ProfileAction::ConvertCmyk(working, container),
        },
        None => ignore(untagged_cmyk_sentence(None)),
    }
}

/// A platform-decoded image's colour model (module doc), `DR_PLATFORM_SOURCE_*`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlatformSource {
    Gray,
    Cmyk,
    Lab,
}

impl PlatformSource {
    /// The `DR_PLATFORM_SOURCE_*` discriminant; mapped, never transmuted.
    pub(crate) fn from_c(value: c_int) -> Option<Self> {
        match value {
            0 => Some(PlatformSource::Gray),
            1 => Some(PlatformSource::Cmyk),
            2 => Some(PlatformSource::Lab),
            _ => None,
        }
    }
}

/// The sentence for a platform decode of `source` samples carrying `icc`:
/// [`decide`]'s converted sentence when it would convert such samples from
/// that EMBEDDED profile itself (S1, S2), else the plain one naming the
/// model — for no profile (even with a working CMYK profile set: the
/// platform did not convert from it), any other profile, and every Lab
/// image.
pub(crate) fn platform_conversion_sentence(icc: Option<&[u8]>, source: PlatformSource) -> String {
    if icc.is_none() {
        return plain_platform_sentence(source);
    }
    let decision = match source {
        PlatformSource::Gray => Some(decide(icc, SourceSamples::Gray)),
        // The container only rides into `ConvertCmyk`'s action, which is
        // never run here: the platform has already decoded the samples.
        PlatformSource::Cmyk => Some(decide(icc, SourceSamples::Cmyk(CmykContainer::Tiff))),
        PlatformSource::Lab => None,
    };
    match decision {
        Some(OpenProfile {
            action: ProfileAction::ConvertGray(_) | ProfileAction::ConvertCmyk(..),
            sentence: Some(sentence),
        }) => sentence,
        _ => plain_platform_sentence(source),
    }
}

fn plain_platform_sentence(source: PlatformSource) -> String {
    Lists::text(|context| blood::platform_sentence(source as u32, context))
}

/// A PNG whose bare `gAMA`/`cHRM` `png_declared` cannot use, `clause` its
/// reason ("the PNG's gAMA chunk is 0, …"): today's numbers, read as sRGB,
/// under a sentence that says so.
pub(crate) fn declaration_ignored(clause: &str) -> OpenProfile {
    let mut letters = clause.chars();
    let opening: String = letters
        .next()
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_default();
    ignore(format!(
        "{opening}{}, so it was ignored and the image's colour numbers were read as sRGB.",
        letters.as_str()
    ))
}

fn keep() -> OpenProfile {
    OpenProfile {
        action: ProfileAction::Keep,
        sentence: None,
    }
}

fn ignore(sentence: String) -> OpenProfile {
    OpenProfile {
        action: ProfileAction::Ignore,
        sentence: Some(sentence),
    }
}

/// Converts a decoded (and already oriented) grayscale image through a Gray
/// profile's `curve` to sRGB RGBA8. Alpha is `to_rgba8`'s, exactly today's;
/// R = G = B is overwritten from the ORIGINAL luma sample — 8-bit through a
/// 256-entry table, 16-bit through a 65536-entry one, so a 16-bit file opened
/// in 8 bits converts from its 16-bit samples — each entry
/// `round(255 · clamp(encoded_gray(x)))`, the typed import's rule. `size` is
/// the picture's as it is turned.
pub(crate) fn gray_to_srgb8(
    picture: &mut Picture<'_>,
    size: (u32, u32),
    curve: &Curve,
    path: &str,
) -> Result<RgbaImage, String> {
    let encoder =
        gray16_import::srgb_encoder().map_err(|e| format!("failed to decode {path}: {e}"))?;
    let table = |levels: usize| -> Vec<u8> {
        let (record, tones) = curve.lent();
        let ([r, g, b], [r_starts, g_starts, b_starts]) = encoder.lent();
        let mut out = vec![0; levels];
        let curve = &[record];
        blood::gray_open_table(
            curve, tones, r, g, b, r_starts, g_starts, b_starts, &mut out,
        );
        out
    };
    let mut out = crate::dr_image::rgba8(picture, size, true)?;
    let levels = if picture.info().sample == U8 {
        256
    } else {
        65536
    };
    let pixels = out.samples_mut().as_chunks_mut().0;
    if picture.walked(|picture| blood::gray_open(picture, &table(levels), pixels)) != blood::DONE {
        return Err(format!(
            "failed to decode {path}: grayscale samples changed representation"
        ));
    }
    Ok(out)
}

/// The `tiff` crate's limits exactly as `image` 0.25 derives them for its own
/// TIFF decode (`TiffDecoder::set_limits` under `image::Limits::default()`,
/// which `ImageReader::into_decoder` applies): the output buffer is what it
/// is, and the intermediate buffer — which bounds one strip or tile — is the
/// allowance left beside it. Copying the precision codec's limits instead
/// would leave the intermediate at `tiff`'s 128 MiB default and refuse a
/// large single-strip CMYK TIFF that `image` itself admits.
pub(crate) fn image_tiff_limits(output_bytes: u64) -> TiffLimits {
    let mut allowed = [0; 2];
    blood::image_tiff_limits(image_allowance(), output_bytes, &mut allowed);
    let [output, intermediate] = allowed;
    let intermediate = usize::try_from(intermediate).unwrap_or(usize::MAX);
    TiffLimits {
        decoding: usize::try_from(output).unwrap_or(usize::MAX),
        intermediate,
        value: intermediate,
    }
}

/// What `image`'s own decode may allocate.
fn image_allowance() -> u64 {
    PictureLimits::default().bytes
}

/// A [`CmykTiffLayout`] as Blood answers it: `alpha` is 0 for none, 1 associated and 2 unassociated.
#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(crate) struct LayoutRecord {
    bytes: u32,
    samples: u32,
    planar: u32,
    alpha: u32,
    extras: u32,
}

/// The answer for a planar file without one strip or tile set a sample.
const PLANAR_STRIPS: i32 = 4;

/// The TIFF arm of [`cmyk_gate`], header only: the [`CmykTiffLayout`] when
/// the TIFF is 8/16-bit CMYK (or CMYK with transparency) with 4 to 56
/// SamplesPerPixel, chunky or planar (a planar file one strip or tile set per
/// sample), inside `MAX_PIXELS`, and its decode fits the two buffers
/// [`image_tiff_limits`] gives `tiff` — the output (`decoding_buffer_size`,
/// the whole image's kept samples, reachable at 16 bits past 67,108,864
/// pixels) and every strip or tile (`intermediate_buffer_size`) — else the
/// reason this open does not convert it.
pub(crate) fn cmyk_tiff_layout(tiff: &mut Tiff<'_>, path: &str) -> Result<CmykTiffLayout, String> {
    let fail = |what: String| format!("failed to decode {path}: {what}");
    let (w, h) = tiff.dimensions().map_err(fail)?;
    let mut record = [LayoutRecord::default()];
    let answer = tiff
        .walked(|tiff| {
            refusable(|refusal| {
                blood::cmyk_tiff_layout(&[w, h], image_allowance(), &mut record, tiff, refusal)
            })
        })
        .map_err(fail)?;
    if answer == PLANAR_STRIPS {
        return Err(fail(crate::cmyk_tiff_read::PLANAR_STRIPS.into()));
    }
    let [record] = record;
    Ok(CmykTiffLayout {
        width: w,
        height: h,
        bytes: record.bytes.into(),
        samples: record.samples as u16,
        planar: record.planar != 0,
        alpha: match record.alpha {
            0 => None,
            1 => Some(AlphaKind::Associated),
            _ => Some(AlphaKind::Unassociated),
        },
        extras: record.extras as u16,
    })
}

/// A CMYK TIFF the gate admits but `image`'s own decoder does not read — a
/// planar one, or one with a transparency or extra samples (#1 phase 3):
/// the flat open reads it through `cmyk_tiff_read` alone, and only when it
/// converts from a CMYK profile; otherwise the platform reads it, as before.
pub(crate) fn cmyk_tiff_beyond_image(bytes: &[u8]) -> bool {
    if cmyk_container(bytes) != Some(CmykContainer::Tiff) {
        return false;
    }
    let Ok(mut tiff) = Tiff::open(bytes) else {
        return false;
    };
    cmyk_tiff_layout(&mut tiff, "the file").is_ok_and(|layout| layout.planar || layout.samples != 4)
}

/// THE CMYK gate (module doc), header only: `Ok` exactly when this open
/// reads the file's own CMYK samples — a TIFF through [`cmyk_tiff_layout`],
/// a JPEG whose CMYK/YCCK header (`cmyk_jpeg::cmyk_dimensions`) is inside
/// `MAX_PIXELS` — else the reason, naming `path`. The open asks it for every
/// CMYK source, so a file it refuses is left to the platform.
pub(crate) fn cmyk_gate(bytes: &[u8], path: &str, container: CmykContainer) -> Result<(), String> {
    let fail = |what: String| format!("failed to decode {path}: {what}");
    match container {
        CmykContainer::Tiff => {
            let mut tiff = Tiff::open(bytes).map_err(fail)?;
            cmyk_tiff_layout(&mut tiff, path).map(|_| ())
        }
        CmykContainer::Jpeg => {
            let (w, h) = cmyk_jpeg::cmyk_dimensions(bytes)
                .ok_or_else(|| fail("the JPEG is not four-component CMYK or YCCK".into()))?;
            let pixels = u64::from(w) * u64::from(h);
            if pixels == 0 || pixels > MAX_PIXELS {
                return Err(fail(format!(
                    "a {w} x {h} image is outside the {MAX_PIXELS}-pixel limit"
                )));
            }
            Ok(())
        }
    }
}

/// Whether [`cmyk_gate`] admits these bytes — header work only, no pixels
/// decoded. The import report's question (`dr_image::embedded_profile_report`).
pub(crate) fn cmyk_convertible(bytes: &[u8], container: CmykContainer) -> bool {
    cmyk_gate(bytes, "the file", container).is_ok()
}

/// Decodes a CMYK TIFF's own samples through THE reader
/// (`cmyk_tiff_read`) and converts them through `profile` to sRGB RGBA8, its
/// transparency (when it has one) as the RGBA8 alpha `round(a / 257)`, in
/// STORED orientation — the caller orients. Only what [`cmyk_tiff_layout`]
/// admits is converted; anything else is an `Err`, so the host's platform
/// fallback keeps reading it.
pub(crate) fn cmyk_tiff_to_srgb8(
    bytes: &[u8],
    path: &str,
    profile: &ProofProfile,
) -> Result<RgbaImage, String> {
    let fail = |what: String| format!("failed to decode {path}: {what}");
    let mut tiff = Tiff::open(bytes).map_err(fail)?;
    let layout = cmyk_tiff_layout(&mut tiff, path)?;
    let samples = crate::cmyk_tiff_read::read_samples(bytes, path, &layout)?;
    let mut convert = srgb8_converter(profile, path)?;
    let mut out = RgbaImage::new(layout.width, layout.height);
    // Keys and device values from the file's own codes, exactly as
    // before the reader was shared: 8-bit codes for an 8-bit file.
    let eight = layout.bytes == 1;
    for (out, samples) in out
        .samples_mut()
        .as_chunks_mut::<4>()
        .0
        .chunks_mut(BATCH)
        .zip(samples.chunks(BATCH))
    {
        let (mut keys, mut device, mut alpha) = ([0; BATCH], [[0.0; 4]; BATCH], [0; BATCH]);
        blood::cmyk_open_inks(samples, eight, &mut keys, &mut device, &mut alpha);
        for (i, dst) in out.iter_mut().enumerate() {
            let [r, g, b] = convert(keys[i], device[i]);
            *dst = [r, g, b, alpha[i]];
        }
    }
    Ok(out)
}

/// Decodes a CMYK or YCCK JPEG's own planes as ink (`cmyk_jpeg::ink_samples`;
/// `adobe` = the file carries an Adobe APP14) and converts them through
/// `profile` exactly as [`cmyk_tiff_to_srgb8`] converts 8-bit samples, in
/// STORED orientation — the caller orients.
pub(crate) fn cmyk_jpeg_to_srgb8(
    bytes: &[u8],
    path: &str,
    profile: &ProofProfile,
    adobe: bool,
) -> Result<RgbaImage, String> {
    let (w, h, ink) = cmyk_jpeg::ink_samples(bytes, path, adobe)?;
    let mut convert = srgb8_converter(profile, path)?;
    let mut out = RgbaImage::new(w, h);
    for (out, ink) in out
        .samples_mut()
        .as_chunks_mut::<4>()
        .0
        .chunks_mut(BATCH)
        .zip(ink.as_chunks::<4>().0.chunks(BATCH))
    {
        let (mut keys, mut device) = ([0; BATCH], [[0.0; 4]; BATCH]);
        blood::cmyk_open_inks8(ink, &mut keys, &mut device);
        for (i, dst) in out.iter_mut().enumerate() {
            let [r, g, b] = convert(keys[i], device[i]);
            *dst = [r, g, b, 255];
        }
    }
    Ok(out)
}

/// The pixels whose keys and device values cross at once.
const BATCH: usize = 64;

/// THE per-pixel CMYK → sRGB8 conversion both containers run: normalized
/// samples through `ProofProfile::to_xyz` at relative colorimetric, the BPC
/// affine (module doc), `DocumentPcs::from_xyz` into the built-in sRGB,
/// `round(255 · clamp)`. Memoized per distinct sample tuple (the caller's
/// `key`), and the memo stops GROWING at `soft_proof`'s `MEMO_CAPACITY`, the
/// `Proofer::pixel` rule — a scan repeats colours heavily, a synthetic
/// gradient must not become a huge table.
fn srgb8_converter<'a>(
    profile: &'a ProofProfile,
    path: &str,
) -> Result<impl FnMut(u64, [f64; 4]) -> [u8; 3] + 'a, String> {
    let srgb = IccProfile::srgb();
    // The CMYK → RGB leg Image ▸ Mode ▸ RGB Color runs too
    // (`cmyk_color::CmykToRgb`), at relative colorimetric with BPC into the
    // built-in sRGB. A profile without a relative table cannot reach here
    // (`decide` asks for one), so a refusal is the PCS bridge's.
    let leg = CmykToRgb::new(profile, &srgb, ConversionOptions::default())
        .map_err(|e| format!("failed to decode {path}: {e}"))?;
    let mut memo: HashMap<u64, [u8; 3]> = HashMap::new();
    Ok(move |key: u64, device: [f64; 4]| -> [u8; 3] {
        if let Some(hit) = memo.get(&key) {
            return *hit;
        }
        let value = leg
            .evaluate(device)
            .map(|c| (255.0 * f64::from(c).clamp(0.0, 1.0)).round() as u8);
        if memo.len() < MEMO_CAPACITY {
            memo.insert(key, value);
        }
        value
    })
}
