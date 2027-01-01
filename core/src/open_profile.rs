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
use std::io::Cursor;
use std::sync::Arc;

use image::{DynamicImage, ImageDecoder};
use tiff::decoder::Decoder;
use tiff::tags::Tag;
use tiff::ColorType;

use crate::blood;
use crate::blood_host::{reading, refusable};
use crate::cmyk_color::{CmykToRgb, ConversionOptions};
use crate::cmyk_jpeg;
use crate::cmyk_tiff_read::{AlphaKind, CmykTiffLayout};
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
    pub(crate) fn of(decoder: &impl ImageDecoder, bytes: &[u8]) -> SourceSamples {
        use image::ColorType::{La16, La8, L16, L8};
        if let Some(container) = cmyk_container(bytes) {
            SourceSamples::Cmyk(container)
        } else if matches!(decoder.color_type(), L8 | La8 | L16 | La16) {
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
    let mut decoder = Decoder::new(Cursor::new(bytes)).ok()?;
    matches!(
        decoder.colortype().ok()?,
        ColorType::CMYK(_) | ColorType::CMYKA(_)
    )
    .then_some(CmykContainer::Tiff)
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

const READ_AS_SRGB: &str = "so it was ignored and the image's colour numbers were read as sRGB.";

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
    let Some(view) = IccBytes::new(icc) else {
        return not_icc();
    };
    let name = view.name();
    match kind {
        Inspect::NotIcc => not_icc(),
        Inspect::NotImageProfile => ignore(format!(
            "The embedded colour profile “{name}” is a device link, an abstract profile or a \
             named-colour list, not a colour space, {READ_AS_SRGB}"
        )),
        Inspect::RgbMatrix | Inspect::RgbLut | Inspect::RgbUnconvertible => ignore(format!(
            "The embedded colour profile “{name}” is {} bytes, over the 16 MiB a Doctored \
             document can carry, {READ_AS_SRGB}",
            view.declared_len()
        )),
        Inspect::NotRgb => {
            let converted = |kind: &str| Some(converted_sentence(&name, kind));
            match ProofProfile::parse(icc) {
                Ok(profile)
                    if profile.device() == DeviceSpace::Gray && source == SourceSamples::Gray =>
                {
                    match profile.gray_curve() {
                        Some(curve) => OpenProfile {
                            action: ProfileAction::ConvertGray(curve.clone()),
                            sentence: converted("Gray"),
                        },
                        None => cannot_convert(&view, &name),
                    }
                }
                Ok(profile)
                    if profile.device() == DeviceSpace::Cmyk
                        && profile
                            .to_pcs(RenderingIntent::RelativeColorimetric)
                            .is_some() =>
                {
                    match source {
                        SourceSamples::Cmyk(container) => OpenProfile {
                            action: ProfileAction::ConvertCmyk(Arc::new(profile), container),
                            sentence: converted("CMYK"),
                        },
                        _ => cannot_convert(&view, &name),
                    }
                }
                _ => cannot_convert(&view, &name),
            }
        }
    }
}

/// S1/S2: the sentence for a profile the image was converted FROM. The typed
/// 16-bit open's Gray conversion (`precision_codec::gray_interpretation`)
/// words its warning through this too, so both opens of one file say the same
/// thing and the Assign Profile sheet can show it verbatim.
pub(crate) fn converted_sentence(name: &str, kind: &str) -> String {
    format!(
        "The embedded colour profile “{name}” is a {kind} profile, so the image was converted \
         from it to sRGB as it was read."
    )
}

/// The sentence for an untagged CMYK image — converted from the
/// working CMYK profile named `working`, or, with none set, read without
/// colour management.
pub(crate) fn untagged_cmyk_sentence(working: Option<&str>) -> String {
    match working {
        Some(name) => format!(
            "The image is CMYK with no embedded colour profile, so it was converted to sRGB from \
             the working CMYK profile “{name}” as it was read."
        ),
        None => "The image is CMYK with no embedded colour profile and no working CMYK profile \
                 is set, so its colours were converted to sRGB without colour management as it \
                 was read."
            .to_string(),
    }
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

    fn name(self) -> &'static str {
        match self {
            PlatformSource::Gray => "Gray",
            PlatformSource::Cmyk => "CMYK",
            PlatformSource::Lab => "Lab",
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
    format!(
        "The image is {}, with no embedded colour profile Doctored can convert from, so it was \
         converted to sRGB as it was read.",
        source.name()
    )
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
    ignore(format!("{opening}{}, {READ_AS_SRGB}", letters.as_str()))
}

/// S6.
fn not_icc() -> OpenProfile {
    ignore(format!(
        "The embedded colour profile is not an ICC profile Doctored can read, {READ_AS_SRGB}"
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

/// S3: a profile of a space this open cannot convert THIS image from.
fn cannot_convert(view: &IccBytes, name: &str) -> OpenProfile {
    let space = match view.data_space() {
        b"GRAY" => "Gray".to_string(),
        _ => view.space_name(),
    };
    ignore(format!(
        "The embedded colour profile “{name}” is a {space} profile that Doctored cannot convert \
         this image from, {READ_AS_SRGB}"
    ))
}

/// Converts a decoded (and already oriented) grayscale image through a Gray
/// profile's `curve` to sRGB RGBA8. Alpha is `to_rgba8`'s, exactly today's;
/// R = G = B is overwritten from the ORIGINAL luma sample — 8-bit through a
/// 256-entry table, 16-bit through a 65536-entry one, so a 16-bit file opened
/// in 8 bits converts from its 16-bit samples — each entry
/// `round(255 · clamp(encoded_gray(x)))`, the typed import's rule.
pub(crate) fn gray_to_srgb8(
    image: &DynamicImage,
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
    let mut out = RgbaImage::from(image.to_rgba8());
    let pixels = out.samples_mut().as_chunks_mut::<4>().0;
    match image {
        DynamicImage::ImageLuma8(g) => blood::gray_open_u8(g, 1, &table(256), pixels),
        DynamicImage::ImageLumaA8(g) => blood::gray_open_u8(g, 2, &table(256), pixels),
        DynamicImage::ImageLuma16(g) => blood::gray_open_u16(g, 1, &table(65536), pixels),
        DynamicImage::ImageLumaA16(g) => blood::gray_open_u16(g, 2, &table(65536), pixels),
        _ => {
            return Err(format!(
                "failed to decode {path}: grayscale samples changed representation"
            ))
        }
    };
    Ok(out)
}

/// The `tiff` crate's limits exactly as `image` 0.25 derives them for its own
/// TIFF decode (`TiffDecoder::set_limits` under `image::Limits::default()`,
/// which `ImageReader::into_decoder` applies): the output buffer is what it
/// is, and the intermediate buffer — which bounds one strip or tile — is the
/// allowance left beside it. Copying the precision codec's limits instead
/// would leave the intermediate at `tiff`'s 128 MiB default and refuse a
/// large single-strip CMYK TIFF that `image` itself admits.
pub(crate) fn image_tiff_limits(output_bytes: u64) -> tiff::decoder::Limits {
    let mut allowed = [0; 2];
    blood::image_tiff_limits(image_allowance(), output_bytes, &mut allowed);
    let [output, intermediate] = allowed;
    let mut limits = tiff::decoder::Limits::default();
    limits.decoding_buffer_size = usize::try_from(output).unwrap_or(usize::MAX);
    limits.intermediate_buffer_size = usize::try_from(intermediate).unwrap_or(usize::MAX);
    limits.ifd_value_size = limits.intermediate_buffer_size;
    limits
}

/// What `image`'s own decode may allocate.
fn image_allowance() -> u64 {
    image::Limits::default().max_alloc.unwrap_or(u64::MAX)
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

/// What `blood/open_profile.blood` asks of the decoder, 32 bits of a tag, how many bits its numbers may take (0 for 16, 1 for 32, 2 for 64) and
/// the question: its one number, the first of its list, how many its list has, which is then `held`, or the colour type, as its bytes a sample
/// and 256 for a transparency. Nothing for an absent tag.
fn answered<R: std::io::Read + std::io::Seek>(
    decoder: &mut Decoder<R>,
    asked: u32,
    held: &mut Vec<u64>,
) -> Result<Option<u64>, String> {
    let tag = Tag::from_u16_exhaustive(asked as u16);
    match (asked >> 24, asked >> 16 & 0xFF) {
        (0, 0) => decoder
            .find_tag_unsigned::<u16>(tag)
            .map(|v| v.map(u64::from)),
        (0, _) => decoder
            .find_tag_unsigned::<u32>(tag)
            .map(|v| v.map(u64::from)),
        (1, _) => decoder
            .find_tag_unsigned_vec::<u16>(tag)
            .map(|v| v?.first().copied().map(u64::from)),
        (2, _) => {
            *held = Vec::new();
            decoder.find_tag_unsigned_vec::<u64>(tag).map(|v| {
                *held = v?;
                Some(held.len() as u64)
            })
        }
        _ => {
            return match decoder.colortype().map_err(|e| e.to_string())? {
                ColorType::CMYK(8) => Ok(Some(1)),
                ColorType::CMYK(16) => Ok(Some(2)),
                ColorType::CMYKA(8) => Ok(Some(256 + 1)),
                ColorType::CMYKA(16) => Ok(Some(256 + 2)),
                other => Err(format!(
                    "{other:?} is not 8- or 16-bit CMYK this open converts"
                )),
            }
        }
    }
    .map_err(|e| e.to_string())
}

/// The question for numbers of the list held, from a place in the high 32 bits.
const HELD: u32 = 4 << 24;

/// The TIFF arm of [`cmyk_gate`], header only: the [`CmykTiffLayout`] when
/// the TIFF is 8/16-bit CMYK (or CMYK with transparency) with 4 to 56
/// SamplesPerPixel, chunky or planar (a planar file one strip or tile set per
/// sample), inside `MAX_PIXELS`, and its decode fits the two buffers
/// [`image_tiff_limits`] gives `tiff` — the output (`decoding_buffer_size`,
/// the whole image's kept samples, reachable at 16 bits past 67,108,864
/// pixels) and every strip or tile (`intermediate_buffer_size`) — else the
/// reason this open does not convert it.
pub(crate) fn cmyk_tiff_layout<R: std::io::Read + std::io::Seek>(
    decoder: &mut Decoder<R>,
    path: &str,
) -> Result<CmykTiffLayout, String> {
    let fail = |what: String| format!("failed to decode {path}: {what}");
    let (w, h) = decoder.dimensions().map_err(|e| fail(e.to_string()))?;
    let (mut record, mut failed, mut held) = ([LayoutRecord::default()], None, Vec::new());
    let mut read = |offset: u64, length: usize| {
        if offset as u32 == HELD {
            let at = (offset >> 32) as usize;
            let numbers = held.get(at..at + length / 8)?;
            return Some(numbers.iter().flat_map(|n: &u64| n.to_le_bytes()).collect());
        }
        match answered(decoder, offset as u32, &mut held) {
            Ok(value) => {
                let words = [u64::from(value.is_some()), value.unwrap_or(0)];
                Some(words.iter().flat_map(|n| n.to_le_bytes()).collect())
            }
            Err(why) => {
                failed = Some(why);
                None
            }
        }
    };
    let answer = refusable(|refusal| {
        reading(&mut read, |context| {
            let most = image_allowance();
            blood::cmyk_tiff_layout(&[w, h], most, &mut record, context, refusal)
        })
    })
    .map_err(|why| fail(failed.unwrap_or(why)))?;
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
    let Ok(mut decoder) = Decoder::new(Cursor::new(bytes)) else {
        return false;
    };
    cmyk_tiff_layout(&mut decoder, "the file")
        .is_ok_and(|layout| layout.planar || layout.samples != 4)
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
            let mut decoder = Decoder::new(Cursor::new(bytes)).map_err(|e| fail(e.to_string()))?;
            cmyk_tiff_layout(&mut decoder, path).map(|_| ())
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
    let mut decoder = Decoder::new(Cursor::new(bytes)).map_err(|e| fail(e.to_string()))?;
    let layout = cmyk_tiff_layout(&mut decoder, path)?;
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
