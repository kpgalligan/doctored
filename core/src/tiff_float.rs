//! Floating-point TIFF: the pure decode/encode SEAM (Phase 11D).
//!
//! # The boundary, stated first
//!
//! This module has no FFI export of its own. The app reaches it through
//! Phase 11F's `float_io`, which `precision_io::open_preserving` routes a
//! genuine float TIFF to. A float TIFF is an HDR/scene-referred interchange
//! file, and deciding what a value above 1.0 or below 0.0 MEANS — tone
//! mapping, clipping, an HDR readout, a delivery transform — is the policy
//! `float_io` owns. This module answers only the question "can this crate
//! read and write the container exactly", which is answerable on its own. NaN and infinity
//! are therefore COUNTED ([`FloatTiff::non_finite`]) and passed through
//! unchanged rather than repaired: repairing them would be the policy this
//! slice does not have.
//!
//! # What is supported
//!
//! Decode: classic TIFF or BigTIFF, `SampleFormat = 3` (IEEE floating
//! point) at 16 or 32 bits, 1 to 4 samples per pixel, chunky, strips or
//! tiles, predictor 1 (none) or 3 (the
//! floating-point predictor), and whatever compression the `tiff` crate
//! decodes (None, Deflate, LZW, PackBits). Half samples are widened to f32 on
//! the way in, which is exact — every f16 is an f32.
//!
//! Encode: f32, or half through this module's own 16-bit colour types
//! (`half::f16::from_f32`: the nearest half, ties to even), predictor NONE,
//! 1 to 4 samples (gray + alpha, #1 phase 3c, through this module's own
//! `GrayA32Float` / `GrayA16Float`), optionally Deflate, with the sidecar's
//! tags (profile, EXIF, XMP, the 8BIM run and its paths, resolution)
//! written by `tiff_encode`'s one sidecar writer.
//! The `tiff` crate has no float-predictor ENCODER, so writing predictor 3
//! would mean writing the byte shuffle here; the acceptance criterion for
//! that (an owned writer checked against `tiffinfo`) is recorded in the 11D
//! status doc rather than guessed at now. F64 is refused in both directions:
//! a double-precision image is a scientific product, not a photograph.
//!
//! # Why the plan is separate from the decode
//!
//! [`inspect`] reads the header only and reports what a decode would cost, so
//! a caller admits the allocation before it happens — the same split
//! `precision_codec::inspect` / `decode` uses, for the same reason.
//!
//! **Phase 11F's `float_io.rs` is now its only in-crate caller and owns what a value above 1.0
//! MEANS** (the finite rule, the alpha convention and the profile requirement). Decodes
//! `SampleFormat = 3` at 16 or 32 bits (f16 widened to f32, which is exact), 1–4 samples, chunky,
//! strips or tiles, predictor 1 or 3, any compression the `tiff` crate reads; encodes f32 or half at 1 to
//! 4 samples with optional Deflate and predictor NONE (the crate has no float-predictor
//! ENCODER). NaN and infinity are COUNTED in `non_finite` and passed through unchanged — a
//! finite-value policy is 11F's. Every refusal names its element: SampleFormat ≠ 3, bits ∉ {16,
//! 32}, planar, > 4 samples, mixed widths, multipage, a bad `ExtraSamples`. The file open never
//! meets the multipage refusal: it hands this seam one page at a time (`tiff_pages::with_page`).
//!
//! What a header must say, the plan, the halves and the sizes checked around the codec are Blood's (`blood/tiff_float.blood`). The
//! `tiff` crate reads the header's tags and both reads and writes the samples, so what is asked of it is here, with the refusals of
//! its own answers.

use std::io::{Read, Seek, Write};

use half::slice::HalfFloatSliceExt;
use tiff::decoder::{Decoder, DecodingResult};
use tiff::encoder::{colortype, Compression, TiffEncoder};
use tiff::tags::{PhotometricInterpretation, SampleFormat, Tag};

use crate::blood;
use crate::blood_host::{reading, refusable};
use crate::metadata::{Metadata, Resolution};
use crate::metadata_write::EncodeSidecar;
use crate::precision_image::{filled, pixel_count, reserved_vec};

/// The two float widths this seam admits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FloatSampleType {
    F16,
    F32,
}

impl FloatSampleType {
    pub fn bits(self) -> u8 {
        match self {
            Self::F16 => 16,
            Self::F32 => 32,
        }
    }
}

/// What a float TIFF's header says, before a sample is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FloatTiffPlan {
    pub width: u32,
    pub height: u32,
    /// 1 (gray), 2 (gray + alpha), 3 (RGB) or 4 (RGBA).
    pub channels: u8,
    pub sample_type: FloatSampleType,
    /// `Some(premultiplied)` when the file declares an alpha sample through
    /// `ExtraSamples`, `None` when it declares none. 1 is associated
    /// (premultiplied) alpha and 2 is unassociated (straight), which is the
    /// same mapping the integer path reads.
    pub alpha: Option<bool>,
    pub compression: u16,
    pub predictor: u16,
    /// The decoded plane plus the codec's own working copy.
    pub scratch_bytes: u64,
}

/// One decoded float image: the samples as f32, interleaved, row 0 = top,
/// plus everything the container carried beside them.
#[derive(Clone, Debug)]
pub struct FloatTiff {
    pub width: u32,
    pub height: u32,
    pub channels: u8,
    pub alpha: Option<bool>,
    pub samples: Vec<f32>,
    pub icc: Option<Vec<u8>>,
    pub resolution: Option<Resolution>,
    pub metadata: Metadata,
    /// How many samples were NaN or infinite. They are in `samples`
    /// unchanged; this is the disclosure, not a repair.
    pub non_finite: u64,
}

/// A plan as Blood answers it (`Plan` in `blood/tiff_float.blood`).
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct PlanRecord {
    scratch_bytes: u64,
    channels: u32,
    bits: u32,
    /// 0 for no alpha sample, 1 for an associated one, 2 for a straight one.
    alpha: u32,
    compression: u32,
    predictor: u32,
    unused: u32,
}

fn problem(category: &str, label: &str, error: impl std::fmt::Display) -> String {
    format!("float TIFF {category} for {label}: {error}")
}

/// Header-only inspection. Allocates no pixels.
pub fn inspect(bytes: &[u8], label: &str) -> Result<FloatTiffPlan, String> {
    Ok(plan_of(bytes, label)?.0)
}

/// The plan plus the decoder that produced it, so `decode` reads the header
/// once.
type Planned<'a> = (FloatTiffPlan, Decoder<std::io::Cursor<&'a [u8]>>);

fn plan_of<'a>(bytes: &'a [u8], label: &str) -> Result<Planned<'a>, String> {
    refusable(|refusal| blood::float_tiff_admitted(bytes, label.as_bytes(), refusal))?;
    let mut decoder =
        Decoder::new(std::io::Cursor::new(bytes)).map_err(|e| problem("decode", label, e))?;
    let (width, height) = decoder
        .dimensions()
        .map_err(|e| problem("decode", label, e))?;
    let count = pixel_count(width, height).map_err(|e| problem("capacity", label, e))? as u64;

    let mut made = PlanRecord::default();
    asked(
        |tag, all| {
            numbers(&mut decoder, tag, all).map_err(|(category, e)| problem(category, label, e))
        },
        |context, refusal| {
            let out = std::slice::from_mut(&mut made);
            blood::float_tiff_plan(count, label.as_bytes(), out, context, refusal)
        },
    )?;
    let plan = FloatTiffPlan {
        width,
        height,
        channels: made.channels as u8,
        sample_type: if made.bits == 16 {
            FloatSampleType::F16
        } else {
            FloatSampleType::F32
        },
        alpha: (made.alpha != 0).then_some(made.alpha == 1),
        compression: made.compression as u16,
        predictor: made.predictor as u16,
        scratch_bytes: made.scratch_bytes,
    };
    Ok((plan, decoder))
}

/// What `kernel` answers of a header whose tags it asks for (`asked` in `blood/tiff_float.blood`) and `numbers` reads: its refusal, or
/// why a tag could not be read, where it stops.
pub(crate) fn asked(
    mut numbers: impl FnMut(u16, bool) -> Result<Vec<u16>, String>,
    kernel: impl FnOnce(u64, u64) -> i32,
) -> Result<(), String> {
    let (mut kept, mut failed) = (Vec::new(), None);
    let mut read = |offset: u64, _: usize| match offset {
        KEPT => Some(std::mem::take(&mut kept)),
        _ => match numbers(offset as u16, offset & ALL != 0) {
            Ok(values) => {
                kept = values.iter().flat_map(|v| v.to_le_bytes()).collect();
                Some((values.len() as u64).to_le_bytes().to_vec())
            }
            Err(why) => {
                failed = Some(why);
                None
            }
        },
    };
    refusable(|refusal| reading(&mut read, |context| kernel(context, refusal)))
        .map(|_| ())
        .map_err(|why| failed.unwrap_or(why))
}

/// The questions of `asked` in `blood/tiff_float.blood` that are no tag's: every value of the tag, and the values last counted.
const ALL: u64 = 1 << 16;
const KEPT: u64 = 1 << 17;

/// What the decoder reads of `tag`, `all` its values or its one value, and nothing for one that is absent; for tag 0, one number
/// when another image follows. A failure comes with the sentence's category.
pub(crate) fn numbers<R: Read + Seek>(
    decoder: &mut Decoder<R>,
    tag: u16,
    all: bool,
) -> Result<Vec<u16>, (&'static str, tiff::TiffError)> {
    let tag = match tag {
        0 => return Ok(vec![1; usize::from(decoder.more_images())]),
        tag => Tag::from_u16_exhaustive(tag),
    };
    let category = match tag {
        Tag::SampleFormat | Tag::BitsPerSample => "depth",
        Tag::ExtraSamples => "alpha",
        _ => "format",
    };
    let read = if all {
        decoder.find_tag_unsigned_vec(tag)
    } else {
        let one = decoder.find_tag_unsigned(tag);
        one.map(|v| v.map(|v| vec![v]))
    };
    read.map(Option::unwrap_or_default)
        .map_err(|e| (category, e))
}

/// Decodes a float TIFF whose plan costs at most `limit` scratch bytes.
pub fn decode(bytes: &[u8], label: &str, limit: u64) -> Result<FloatTiff, String> {
    let (plan, mut decoder) = plan_of(bytes, label)?;
    let name = label.as_bytes();
    refusable(|refusal| blood::float_tiff_fits(plan.scratch_bytes, limit, name, refusal))?;
    let mut limits = tiff::decoder::Limits::default();
    limits.decoding_buffer_size = plan.scratch_bytes as usize;
    limits.ifd_value_size = crate::drdc::MAX_DRDC_BLOB_LEN as usize;
    decoder = decoder.with_limits(limits);
    let samples = match decoder
        .read_image()
        .map_err(|e| problem("decode", label, e))?
    {
        DecodingResult::F32(values) => values,
        // Widening a half to a float is exact, so this is the ONE
        // representation change the seam makes and it loses nothing.
        DecodingResult::F16(values) => {
            let mut out = filled(values.len(), 0.0)?;
            blood::halves_widened(values.reinterpret_cast(), &mut out);
            out
        }
        _ => {
            return Err(problem(
                "depth",
                label,
                "decoder changed sample representation",
            ))
        }
    };
    let size = [plan.width, plan.height, plan.channels.into()];
    refusable(|refusal| blood::float_tiff_decoded(&size, samples.len(), name, refusal))?;
    let mut non_finite = 0;
    blood::non_finite(&samples, &mut non_finite);

    let mut ifd = decoder.image_ifd();
    let icc = if let Some(entry) = ifd.find_entry(Tag::IccProfile) {
        if !matches!(
            entry.field_type(),
            tiff::tags::Type::BYTE | tiff::tags::Type::UNDEFINED
        ) || entry.count() > u64::from(crate::drdc::MAX_DRDC_BLOB_LEN)
        {
            return Err(problem("profile", label, "invalid or oversized ICC tag"));
        }
        let mut icc = reserved_vec(entry.count() as usize)?;
        icc.resize(entry.count() as usize, 0);
        let read = ifd
            .find_tag_bytes(Tag::IccProfile, &mut icc, 0)
            .map_err(|e| problem("profile", label, e))?;
        if read != Some(icc.len()) {
            return Err(problem("profile", label, "incomplete ICC tag"));
        }
        Some(icc)
    } else {
        None
    };
    // The packets and the density come from the SHARED container scanner, so
    // a float TIFF's metadata is read by exactly the code every other TIFF's
    // is.
    let (scan, _) = crate::metadata::scan_report(bytes);
    Ok(FloatTiff {
        width: plan.width,
        height: plan.height,
        channels: plan.channels,
        alpha: plan.alpha,
        samples,
        icc,
        resolution: scan.resolution,
        metadata: scan.metadata,
        non_finite,
    })
}

/// [`encode`] into a fresh buffer with no sidecar — the form a caller that
/// only wants the bytes (a test, and 11F's first wiring) asks for. The
/// sidecar-carrying entry point stays crate-internal because
/// `EncodeSidecar` is.
pub fn encode_to_vec(image: &FloatTiff, deflate: bool) -> Result<Vec<u8>, String> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    encode(
        image,
        &mut bytes,
        deflate,
        FloatSampleType::F32,
        &EncodeSidecar::NONE,
    )?;
    Ok(bytes.into_inner())
}

/// [`encode_to_vec`] at HALF width: each sample is the nearest IEEE half to
/// its f32 (ties to even, a magnitude past 65504 becoming infinity), which is
/// what `half::f16::from_f32` computes.
pub fn encode_half_to_vec(image: &FloatTiff, deflate: bool) -> Result<Vec<u8>, String> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    encode(
        image,
        &mut bytes,
        deflate,
        FloatSampleType::F16,
        &EncodeSidecar::NONE,
    )?;
    Ok(bytes.into_inner())
}

/// The half-float colour types the `tiff` crate does not ship: `Inner` is the
/// half's 16 BITS, declared `SampleFormat = 3` at 16 bits a sample, so the
/// encoder writes the words as they are and a reader sees IEEE halves.
/// Predictor NONE, as at 32 bits (module doc), so `horizontal_predict` is
/// never called.
macro_rules! half_color_type {
    ($name:ident, $photometric:ident, $count:expr) => {
        struct $name;
        impl colortype::ColorType for $name {
            type Inner = u16;
            const TIFF_VALUE: PhotometricInterpretation = PhotometricInterpretation::$photometric;
            const BITS_PER_SAMPLE: &'static [u16] = &[16; $count];
            const SAMPLE_FORMAT: &'static [SampleFormat] = &[SampleFormat::IEEEFP; $count];
            fn horizontal_predict(_: &[u16], _: &mut Vec<u16>) {
                unreachable!()
            }
        }
    };
}
half_color_type!(Gray16Float, BlackIsZero, 1);
half_color_type!(GrayA16Float, BlackIsZero, 2);
half_color_type!(Rgb16Float, RGB, 3);
half_color_type!(Rgba16Float, RGB, 4);

/// Gray + alpha at 32 bits a sample (#1 phase 3c), which the `tiff` crate
/// does not ship: BlackIsZero, two IEEE floats, predictor NONE as at every
/// width here, so `horizontal_predict` is never called.
struct GrayA32Float;
impl colortype::ColorType for GrayA32Float {
    type Inner = f32;
    const TIFF_VALUE: PhotometricInterpretation = PhotometricInterpretation::BlackIsZero;
    const BITS_PER_SAMPLE: &'static [u16] = &[32; 2];
    const SAMPLE_FORMAT: &'static [SampleFormat] = &[SampleFormat::IEEEFP; 2];
    fn horizontal_predict(_: &[f32], _: &mut Vec<f32>) {
        unreachable!()
    }
}

/// Writes `image` as a float TIFF at `samples` width, optionally
/// Deflate-compressed.
/// Predictor NONE: there is no float-predictor encoder in the `tiff` crate
/// and this module does not grow one (see the module doc).
pub(crate) fn encode<W: Write + Seek>(
    image: &FloatTiff,
    writer: &mut W,
    deflate: bool,
    samples: FloatSampleType,
    side: &EncodeSidecar<'_>,
) -> Result<(), String> {
    let size = [image.width, image.height, image.channels.into()];
    refusable(|refusal| blood::float_tiff_encodes(&size, image.samples.len(), refusal))?;
    let halves = match samples {
        FloatSampleType::F32 => None,
        FloatSampleType::F16 => {
            let mut words = filled(image.samples.len(), 0)?;
            blood::halves_of(&image.samples, &mut words);
            Some(words)
        }
    };
    let run = || -> tiff::TiffResult<()> {
        let mut encoder = TiffEncoder::new(writer)?;
        if deflate {
            encoder = encoder.with_compression(Compression::Deflate(Default::default()));
        }
        match (&halves, image.channels) {
            (None, 1) => {
                write_image::<W, colortype::Gray32Float>(encoder, image, side, &image.samples)
            }
            (None, 2) => write_image::<W, GrayA32Float>(encoder, image, side, &image.samples),
            (None, 3) => {
                write_image::<W, colortype::RGB32Float>(encoder, image, side, &image.samples)
            }
            (None, _) => {
                write_image::<W, colortype::RGBA32Float>(encoder, image, side, &image.samples)
            }
            (Some(words), 1) => write_image::<W, Gray16Float>(encoder, image, side, words),
            (Some(words), 2) => write_image::<W, GrayA16Float>(encoder, image, side, words),
            (Some(words), 3) => write_image::<W, Rgb16Float>(encoder, image, side, words),
            (Some(words), _) => write_image::<W, Rgba16Float>(encoder, image, side, words),
        }
    };
    run().map_err(|e| format!("float TIFF encode failed: {e}"))
}

/// `image`'s samples (`data`, at the colour type's width) with the
/// sidecar's tags — the profile, the EXIF, XMP and 8BIM run with the paths,
/// the resolution and Orientation 1 — through the integer writer's one
/// sidecar writer (`tiff_encode::write_image`), and an alpha sample's
/// meaning in ExtraSamples, as the integer encoder states it.
fn write_image<W: Write + Seek, C: colortype::ColorType>(
    encoder: TiffEncoder<&mut W>,
    image: &FloatTiff,
    side: &EncodeSidecar<'_>,
    data: &[C::Inner],
) -> tiff::TiffResult<()>
where
    [C::Inner]: tiff::encoder::TiffValue,
{
    let alpha =
        matches!(image.channels, 2 | 4).then_some(if image.alpha == Some(true) { 1 } else { 2 });
    crate::tiff_encode::write_image::<_, C>(
        encoder,
        data,
        (image.width, image.height),
        side,
        alpha,
        None,
    )
}
