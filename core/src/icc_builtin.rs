//! The four ICC profiles this build WRITES: sRGB IEC61966-2.1, Display P3,
//! Adobe RGB (1998) and ProPhoto RGB, emitted as real, conformant ICC v2.1.0
//! matrix/TRC blobs so an exported file carries a profile any other
//! application can read; and (#1) the eight built-in Gray profiles
//! ([`gray_blob`]) and the RGB twin of any Gray profile ([`twin_blob`]).
//! `icc` parses; this module builds; `icc_transform` does the numerics. It
//! also builds [`linear_twin`], the gamma-1.0 twin of a document's own
//! profile that a 32-bit PSD embeds, as Photoshop's does, and its
//! inverse [`linear_twin_source`], which names the built-in a reopened twin
//! was made from, and their Gray pair [`gray_linear_twin`] /
//! [`gray_linear_twin_source`] for a 32-bit Gray PSD (#1 phase 3c).
//!
//! # Where the two wide profiles come from
//!
//! Adobe RGB (1998) and ProPhoto RGB are built HERE, from the published xy
//! primaries. No system or Adobe profile file is read. Both tone curves are
//! a `curv` with a count of 1, whose single u8Fixed8 entry is a gamma
//! exponent. `curv` is a v2 type, so the "no `para` in a v2 profile" rule
//! below holds for all four.
//!
//! **Adobe RGB (1998)** carries `0x0233` = 563/256 = 2.19921875, the
//! value in Adobe's `AdobeRGB1998.icc` (2.2 itself is not representable).
//! It is kept because it is what other applications recognise as Adobe RGB.
//! Core Image, which encodes a Camera RAW master into this profile, uses 2.2
//! exactly: against the 563/256 this profile declares, the worst of the
//! interior lattice points of a real development is 1.65e-4 in linear sRGB
//! light, about 0.04 of an 8-bit level (`worst_interior_linear` of the
//! `oracle adobe_rgb` case, `python3 scripts/verify_v1_raw_output.py`). No
//! pixel conversion is added to close it.
//!
//! **ProPhoto RGB** carries `0x01CD` = 461/256 = 1.80078125, the value in
//! Kodak's `ProPhoto.icm` (1.8 itself is not representable either). It is
//! ProPhoto RGB at gamma 1.8, the pure power photo applications ship and
//! exchange under that name, NOT the ROMM RGB encoding of ISO 22028-2, whose
//! curve has a slope-16 linear toe below linear 1/512. The toe matters to
//! whoever encodes the pixels. Handed THIS profile, Core Image encodes a
//! Camera RAW master with the toe, which a pure power then decodes up to 1.6
//! 8-bit levels too dark in the deep shadows; handed a sampled table of the
//! ROMM curve, it encodes with an approximation of the table that is 7.4e-4
//! linear off at a midtone (both measured by the `oracle prophoto_rgb` case
//! of the drive named below, on those two forms). So the app does not render a
//! ProPhoto master into this profile's colour space at all: it renders into
//! the system's named ROMM RGB space, which Core Image encodes as a pure 1.8
//! power, and tags the result with this profile (`RawOutputSpace.cgSpace`).
//! Against the 461/256 this profile declares, the worst of the interior
//! lattice points of a real development is 1.94e-4 in linear sRGB light,
//! about 0.05 of an 8-bit level (`worst_interior_linear` of the
//! `oracle prophoto_rgb` case, `python3 scripts/verify_v1_raw_output.py`).
//! No pixel conversion is added to close it.
//!
//! ProPhoto's native white is the PCS D50 itself, so its columns are not
//! adapted and its `chad` is the identity; Adobe RGB's native white is D65,
//! Bradford-adapted to D50 like sRGB's and Display P3's.
//!
//! # Why v2.1.0 with a 1024-entry `curv`, and not a `para` curve
//!
//! `parametricCurveType` (`para`) is an ICC **v4** tag type and is not
//! defined in v2, so a v2 header carrying one is a hybrid strict validators
//! (Java's `ICC_Profile`, some Windows ICM paths) may reject. Writing a
//! `curv` table removes the question, and it costs nothing:
//!
//! * **The shape is Apple's own.** `/System/Library/ColorSync/Profiles/sRGB
//!   Profile.icc` is version `02 10 00 00` with a `desc` and a 1024-entry
//!   `curv` — exactly what this module writes.
//! * **The bytes are Apple's own.** The generation rule below,
//!   `tab[i] = round(srgb_transfer(i / 1023) * 65535)`, reproduces that
//!   shipped file's 1024-entry rTRC table byte-for-byte, all 1024 entries
//!   (`color_tests::builtin_trc_is_the_iec_curve` recomputes it here).
//! * **The numbers do not move.** Every conversion anchor is identical
//!   whether the built-in TRC is the analytic sRGB `para` curve or this
//!   table.
//!
//! Cost: one 2060-byte `curv` blob, shared by all three TRC tags, so the
//! sRGB and Display P3 built-ins are ~2.5 KB rather than ~540 bytes.
//! Irrelevant next to a JPEG. Adobe RGB's and ProPhoto's three TRC tags
//! share one 14-byte gamma `curv` each, the same way.
//!
//! # Determinism
//!
//! The creation date in the header is a CONSTANT, never `now()`: a save must
//! produce the same bytes every run, or the "resaving a document reproduces
//! the file byte-for-byte" property the DRDC tests rely on would break the
//! moment a profile is embedded.
//!
//! Both the blob and the [`MatrixTrc`] model come from the SAME constants
//! (`blood/icc_builtin.blood`), so `parse(blob(w))` and `model(w)` describe one colour space and
//! `IccProfile::srgb()` never has to unwrap a parse.
//!
//! The numbers, the tags, their assembly and the twins are Blood's (`blood/icc_builtin.blood`), byte for byte what this module
//! wrote; what is built once is kept here.

use std::sync::OnceLock;

use crate::blood;
use crate::blood_host::{refusable, Lists};
use crate::gray_working::GrayWorkingSpace;
use crate::icc::IccProfile;
use crate::icc_transform::{MatrixTrc, ModelRecord};

/// Which of the four profiles this build can write; it crosses to Blood by its place here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Builtin {
    Srgb,
    DisplayP3,
    AdobeRgb,
    ProPhotoRgb,
}

impl Builtin {
    /// Maps a raw `DrBuiltinProfile` value coming across the FFI. Mapped,
    /// never transmuted: an out-of-range discriminant is a caller error, and
    /// materializing an enum from one would be undefined behaviour.
    pub(crate) fn from_c(value: i32) -> Option<Self> {
        match value {
            0 => Some(Builtin::Srgb),
            1 => Some(Builtin::DisplayP3),
            2 => Some(Builtin::AdobeRgb),
            3 => Some(Builtin::ProPhotoRgb),
            _ => None,
        }
    }
}

/// Entries in the `curv` TRC table sRGB and Display P3 share.
const TRC_ENTRIES: usize = 1024;

/// The profile's canonical bytes, built once per built-in and byte-identical
/// on every call and every run.
pub(crate) fn blob(which: Builtin) -> &'static [u8] {
    static BLOBS: [OnceLock<Vec<u8>>; 4] = [const { OnceLock::new() }; 4];
    BLOBS[which as usize]
        .get_or_init(|| Lists::bytes(|context| blood::icc_builtin(which as u32, context)))
}

/// The transformable model, built from the SAME constants as [`blob`], so
/// there is one source of truth for what each built-in means.
pub(crate) fn model(which: Builtin) -> MatrixTrc {
    let (mut model, mut found) = ([ModelRecord::default()], false);
    blood::icc_builtin_model(which as u32, &mut model, &mut found);
    assert!(found, "the built-in primaries are an invertible basis");
    MatrixTrc::of(&model[0], |curve| {
        let mut table = vec![0; curve.len as usize];
        if curve.len as usize == TRC_ENTRIES {
            blood::icc_trc_table(&mut table);
        }
        table
    })
}

/// The built-in Gray profile of `space` (#1's Grayscale mode): a v2.1.0
/// `mntr` GRAY profile with an XYZ PCS whose tags are `desc` (the space's
/// `display_name`), `cprt`, `wtpt` (D50) and `kTRC`, a 4096-entry `curv` of
/// `space.linear` — except sGray, whose `kTRC` is sRGB's own 1024-entry IEC
/// table (`trc_table`). Built once per space and byte-identical every run.
pub(crate) fn gray_blob(space: GrayWorkingSpace) -> &'static [u8] {
    static BLOBS: [OnceLock<Vec<u8>>; GrayWorkingSpace::ALL.len()] =
        [const { OnceLock::new() }; GrayWorkingSpace::ALL.len()];
    BLOBS[space as usize]
        .get_or_init(|| Lists::bytes(|context| blood::icc_gray_builtin(space as u32, context)))
}

/// The RGB TWIN of a Gray profile (#1): the RGB matrix/TRC profile a Gray
/// document's storage and view are in — sRGB's D50 columns and `chad`, the
/// Gray profile's `desc` and `kTRC` tag bytes verbatim as its `desc` and its
/// three TRCs, and the Gray profile's header version — so an R = G = B
/// pixel in it is neutral and its luminance is the Gray profile's
/// `kTRC(code)`. `Err` when `gray_icc` is not a profile or has no `kTRC`.
pub(crate) fn twin_blob(gray_icc: &[u8]) -> Result<Vec<u8>, String> {
    let mut twin = Vec::new();
    refusable(|refusal| {
        twin = Lists::bytes(|context| blood::icc_gray_twin(gray_icc, context, refusal));
        blood::DONE
    })?;
    Ok(twin)
}

/// The Lab TWIN (#1's Lab Color mode): the profile a Lab document's storage
/// and view are in. A v4.3 `mntr` profile whose data colour space is `RGB `
/// and whose PCS is `Lab `, with tags `desc` (mluc "Lab Color"), `cprt`
/// (mluc, the built-ins' text), `wtpt` D50, and `A2B0` (`mAB `) and `B2A0`
/// (`mBA `), each 3 in / 3 out with three `curv` count-0 (identity) B curves
/// and every other element offset 0. A device value IS therefore the ICC v4
/// Lab encoding (L\* = 100·v, a\*/b\* = 255·v − 128; an 8-bit code c is the
/// 16-bit c×257, and a\* = b\* = 0 is 0x8080), so the RGB compositor's linear
/// mix of R, G, B mixes L\*, a\*, b\*, while `IccProfile::parse` keeps the
/// profile as `RgbLut`. The host draws the core's Display P3 view of it
/// (`lab_convert::lab_display`), never the twin itself. Built once,
/// byte-identical every run.
pub(crate) fn lab_twin_blob() -> &'static [u8] {
    static BLOB: OnceLock<Vec<u8>> = OnceLock::new();
    BLOB.get_or_init(|| Lists::bytes(blood::icc_lab_twin))
}

/// The linear-light twin of a matrix/TRC `profile`, the profile Photoshop
/// embeds in a 32-bit document: the same colour space with every tone
/// curve a `curv` gamma of exactly 1.0 (`0x0100`), because a 32-bit file's
/// samples are linear light. Built the way Photoshop's own twin is, tag by
/// tag (take1's `ps32.psd`, 520 bytes): `cprt`, `desc` (the source's name plus
/// `LINEAR_TWIN_SUFFIX`), `rXYZ`, `gXYZ`, `bXYZ`, `wtpt`, and the three TRC
/// tags sharing one 14-byte gamma `curv`. Where it differs from
/// Photoshop's: the colorant and `wtpt` tags are the SOURCE's own bytes
/// (Photoshop recomputes them: against macOS sRGB's, its columns and white
/// differ by up to 12/65536, `bXYZ` Z); `cprt` is the source's `text`
/// copyright (else "Public Domain") rather than Adobe's; a source `chad` is
/// carried after the TRC tags (take1's source had none); and the header is
/// this module's deterministic v2.1.0 one, not Photoshop's v2.4.0 with an
/// `ADBE` creator and the save's date.
///
/// A profile whose three TRC tags are already the identity (`curv` with a
/// count of 0, or 1 and `0x0100`) — Photoshop's own twin, read back — is
/// returned unchanged, and so is a profile with no matrix/TRC model (a float
/// document refuses one before any save gets here).
pub(crate) fn linear_twin(profile: &IccProfile) -> Vec<u8> {
    let (bytes, modelled) = (&profile.bytes()[..], profile.model().is_some());
    or_itself(bytes, |context| {
        blood::icc_linear_twin(bytes, modelled, context)
    })
}

/// What `twin` hands over, or `bytes` when it hands over nothing.
fn or_itself(bytes: &[u8], twin: impl FnOnce(u64) -> i32) -> Vec<u8> {
    let made = Lists::bytes(twin);
    if made.is_empty() {
        bytes.to_vec()
    } else {
        made
    }
}

/// The built-in whose linear twin `profile` is, or None — the inverse of
/// [`linear_twin`] for the four built-ins, so a reopened 32-bit PSD can take
/// back the gamma profile its twin was made from.
///
/// Both the NAME and the SPACE must match, and either alone is not enough.
/// The space alone (the source's matrix with three identity curves) would
/// also claim a profile someone authored as a genuinely linear working space
/// under its own name, and relabelling that as, say, sRGB would change what
/// an 8-bit export of it encodes. The name alone would claim a profile that
/// only says it is a twin: a hand-edited or foreign file whose colorants are
/// another space's, which the built-in would then misdescribe. Requiring the
/// source's name plus `LINEAR_TWIN_SUFFIX` AND a model within
/// `MatrixTrc::approx_eq` of the built-in's matrix over identity curves
/// accepts exactly the twins this module and Photoshop write: Doctored's
/// twin of a built-in, its twin of macOS's sRGB (the same name, colorants
/// about 2.6e-4 apart combined) and Photoshop's recomputed twin (columns up to
/// 12/65536 off). Anything else returns `None`; no bytes can panic here.
pub(crate) fn linear_twin_source(profile: &IccProfile) -> Option<Builtin> {
    let model = profile.model()?;
    let (curves, [r, g, b]) = model.curves();
    let (name, mut which) = (profile.name().as_bytes(), 0);
    blood::icc_linear_twin_source(name, model.pcs_columns(), &curves, r, g, b, &mut which);
    Builtin::from_c(which as i32)
}

/// The linear-light twin of a Gray profile, the profile a 32-bit Gray PSD
/// embeds (#1 phase 3c), as [`linear_twin`] is for RGB: a 32-bit file's
/// samples are linear `Y`, so its profile's `kTRC` is a `curv` gamma of
/// exactly 1.0. A v2.1.0 `mntr` GRAY/XYZ profile with the tags `desc` (the
/// source's name plus `GRAY_LINEAR_TWIN_SUFFIX`, non-ASCII as '?'), `cprt`
/// (the source's `text` copyright, else "Public Domain"), `wtpt` (the
/// source's, else D50) and `kTRC` (`curv` count 1, `0x0100`). A profile whose
/// `kTRC` is already the identity (Photoshop's 384-byte "Linear Grayscale
/// Profile") is returned unchanged, and so are bytes that are not a Gray
/// profile with a `kTRC`.
pub(crate) fn gray_linear_twin(gray_icc: &[u8]) -> Vec<u8> {
    or_itself(gray_icc, |context| {
        blood::icc_gray_linear_twin(gray_icc, context)
    })
}

/// The built-in Gray working space whose linear twin `gray_icc` is, or None
/// — the inverse of [`gray_linear_twin`] for the eight built-ins, so a
/// reopened 32-bit Gray PSD of ours takes back the profile its twin was made
/// from. As for [`linear_twin_source`], the NAME (the space's
/// `display_name` plus `GRAY_LINEAR_TWIN_SUFFIX`) AND the curve (an
/// identity `kTRC`) must both match: Photoshop's own "Linear Grayscale
/// Profile" names no built-in and is kept verbatim. No bytes can panic here.
pub(crate) fn gray_linear_twin_source(gray_icc: &[u8]) -> Option<GrayWorkingSpace> {
    let mut space = 0;
    blood::icc_gray_linear_twin_source(gray_icc, &mut space);
    GrayWorkingSpace::ALL.get(space as usize).copied()
}
