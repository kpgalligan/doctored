//! `core/src/precision_codec.rs` as it was before `blood/precision_codec.blood`, over an image's plain pixels. What it calls that this
//! batch did not change is the crate's own.

use std::io::{self, BufRead, Cursor, Read, Seek, SeekFrom, Write};
use std::sync::Arc;

use doctored_core::blood::probe_codecs as live;
use doctored_core::blood::probe_files::declared_profile;
use doctored_core::gray16_import::GrayInterpretation;
use doctored_core::icc::IccProfile;
use doctored_core::metadata::{Metadata, Resolution};
use doctored_core::precision_codec::PrecisionFormat;
use image::codecs::png::{CompressionType, FilterType, PngDecoder, PngEncoder};
use image::{ColorType, ExtendedColorType, ImageDecoder, ImageEncoder};
use tiff::decoder::{Decoder as TiffDecoder, DecodingResult};
use tiff::tags::Tag;

use crate::gray16_import_oracle as gray16_import;
use crate::job_oracle::{reserved_vec, JobContext};
use crate::metadata_oracle as metadata;
use crate::metadata_tiff_oracle as metadata_tiff;
use crate::metadata_write_oracle::EncodeSidecar;
use crate::pixel_orientation_oracle as pixel_orientation;
use crate::precision_png_oracle::{pixel_count, png_header, png_profile_contract};
use crate::tiff_encode_oracle as tiff_encode;
use crate::unpremultiply_oracle as unpremultiply;

const MAX_PIXELS: u64 = 100_000_000;
const MAX_DRDC_BLOB_LEN: u32 = 16 * 1024 * 1024;
const PNG_SIGNATURE: [u8; 8] = *b"\x89PNG\r\n\x1a\n";
const POLL_BYTES: usize = 64 * 1024;
const CANCELLED: &str = "operation cancelled";

/// `cancel_io::Polled` under a control.
pub struct Polled<'a, T> {
    inner: T,
    job: JobContext<'a>,
    moved: usize,
}

impl<'a, T> Polled<'a, T> {
    pub fn new(inner: T, job: JobContext<'a>) -> Self {
        Polled {
            inner,
            job,
            moved: 0,
        }
    }

    fn poll(&mut self) -> io::Result<()> {
        if self.moved >= POLL_BYTES {
            self.moved = 0;
            self.job.check().map_err(io::Error::other)?;
        }
        Ok(())
    }
}

impl<T: Write> Write for Polled<'_, T> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.poll()?;
        let written = self.inner.write(&buf[..buf.len().min(POLL_BYTES)])?;
        self.moved += written;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

impl<T: Read> Read for Polled<'_, T> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.poll()?;
        let len = buf.len().min(POLL_BYTES);
        let read = self.inner.read(&mut buf[..len])?;
        self.moved += read;
        Ok(read)
    }
}

impl<T: BufRead> BufRead for Polled<'_, T> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        self.poll()?;
        let buffered = self.inner.fill_buf()?;
        Ok(&buffered[..buffered.len().min(POLL_BYTES)])
    }

    fn consume(&mut self, amount: usize) {
        self.moved += amount;
        self.inner.consume(amount);
    }
}

impl<T: Seek> Seek for Polled<'_, T> {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.inner.seek(position)
    }
}

/// `Resolution::transposed_if`.
fn transposed(r: Resolution, swap: bool) -> Resolution {
    if swap {
        Resolution { x: r.y, y: r.x }
    } else {
        r
    }
}

pub fn settle<T>(job: JobContext<'_>, result: Result<T, String>) -> Result<T, String> {
    match result {
        Err(_) if job.cancelled() => Err(CANCELLED.into()),
        other => other,
    }
}

/// A bounded input container, independently of its decoded sample size.
pub const MAX_ENCODED_BYTES: u64 = 1024 * 1024 * 1024;
const DECODE_FIXED: u64 = 256 * 1024 * 1024;
const ENCODE_FIXED: u64 = 128 * 1024 * 1024;
pub const NATIVE_FIXED: u64 = 4 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct PrecisionDecodePlan {
    pub width: u32,
    pub height: u32,
    pub format: PrecisionFormat,
    pub source_channels: u8,
    /// True when the SOURCE is grayscale (1 or 2 samples per pixel). The
    /// decoded document is RGB either way — `gray16_import` interprets the
    /// samples — but a host that wants to say what the file was reads this.
    pub gray: bool,
    pub orientation: u8,
    /// Codec scratch plus returned typed pixels; encoded input is separate.
    pub scratch_bytes: u64,
}

/// A decoded image: its size, its pixels and what the file said of them.
#[derive(Clone, Debug, PartialEq)]
pub struct Decoded {
    pub size: (u32, u32),
    pub pixels: Vec<[u16; 4]>,
    pub profile: Vec<u8>,
    pub metadata: Metadata,
    pub resolution: Resolution,
    pub warnings: Vec<String>,
}

/// The encoded input as a decoder reads it: polled as it moves (`cancel_io`).
type Source<'a> = Polled<'a, Cursor<&'a [u8]>>;

// Exactly one decoder lives per call. Its sub-KiB stack state is included in
// the fixed header reservation; boxing either variant adds no useful bound.
#[allow(clippy::large_enum_variant)]
enum Decoder<'a> {
    Png(PngDecoder<Source<'a>>),
    Tiff(TiffDecoder<Source<'a>>),
}

struct Header<'a> {
    decoder: Decoder<'a>,
    stored: (u32, u32),
    plan: PrecisionDecodePlan,
    /// Present exactly when `plan.gray`: how the samples are to be read, and
    /// the sentence that discloses it.
    gray: Option<(GrayInterpretation, String)>,
    /// A TIFF whose alpha is ExtraSamples 1: its colour samples are stored
    /// multiplied by alpha and are divided out before anything reads them.
    associated: bool,
    profile: Arc<IccProfile>,
    metadata: Metadata,
    resolution: Resolution,
    warnings: Vec<String>,
}

fn problem(category: &str, label: &str, error: impl std::fmt::Display) -> String {
    format!("high-depth {category} for {label}: {error}")
}

fn bounded_input(bytes: &[u8], label: &str) -> Result<(), String> {
    if bytes.len() as u64 > MAX_ENCODED_BYTES {
        Err(problem("capacity", label, "encoded input exceeds 1 GiB"))
    } else {
        Ok(())
    }
}

pub fn png_limits(bytes: u64) -> image::Limits {
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(bytes);
    limits.max_image_width = Some(MAX_PIXELS as u32);
    limits.max_image_height = Some(MAX_PIXELS as u32);
    limits
}

/// Header-only inspection.
pub fn inspect(
    bytes: &[u8],
    label: &str,
    job: JobContext<'_>,
) -> Result<PrecisionDecodePlan, String> {
    Ok(header(bytes, label, job)?.plan)
}

/// Parses the container's header with a decoder that reads `bytes` polled
/// under `job`.
fn header<'a>(bytes: &'a [u8], label: &str, job: JobContext<'a>) -> Result<Header<'a>, String> {
    bounded_input(bytes, label)?;
    let source = || Polled::new(Cursor::new(bytes), job);
    // Set by the TIFF arm alone: a PNG's alpha is straight by definition.
    let mut associated = false;
    let (decoder, stored, channels, format, profile_bytes, fallback_orientation, interpretation) =
        if bytes.starts_with(&PNG_SIGNATURE) {
            let ((w, h), source_channels) = png_header(bytes, false)?;
            pixel_count(w, h).map_err(|e| problem("capacity", label, e))?;
            let mut decoder = PngDecoder::with_limits(source(), png_limits(32 * 1024 * 1024))
                .map_err(|e| problem("decode", label, e))?;
            if decoder.is_apng().map_err(|e| problem("format", label, e))? {
                return Err(problem("format", label, "animated PNG is unavailable"));
            }
            let gray = source_channels == 1 || source_channels == 2;
            // The `iCCP`, else the profile a bare `gAMA`/`cHRM` describes
            // (`png_declared`), read exactly as an `iCCP` holding it.
            let icc = match decoder
                .icc_profile()
                .map_err(|e| problem("profile", label, e))?
            {
                Some(icc) => Some(icc),
                None => declared_profile(bytes, gray),
            };
            // The GRAY branch is taken BEFORE the shared `IccProfile::parse`
            // step below, which gray never reaches: a Gray ICC has no primaries
            // and `IccProfile::parse` would refuse it, so the profile is read
            // through `ProofProfile` here and the document's own profile is
            // sRGB (`gray16_import`'s module doc says why).
            let interpretation = if gray {
                Some(live::gray_interpretation(icc.as_deref(), label)?)
            } else {
                None
            };
            let parsed = match &interpretation {
                Some((interpretation, _)) => {
                    matches!(interpretation, GrayInterpretation::GrayProfile(_))
                }
                None => icc.is_some(),
            };
            png_profile_contract(bytes, parsed, gray)?;
            let orientation = decoder
                .orientation()
                .map_err(|e| problem("orientation", label, e))?
                .to_exif();
            let channels = match decoder.color_type() {
                ColorType::L16 => 1,
                ColorType::La16 => 2,
                ColorType::Rgb16 => 3,
                ColorType::Rgba16 => 4,
                _ => {
                    return Err(problem(
                        "depth",
                        label,
                        "genuine unsigned Gray/GrayA/RGB/RGBA16 input is required",
                    ))
                }
            };
            // `>=` for RGB: the decoder may widen a tRNS-bearing Rgb16 IHDR to
            // Rgba16, reporting one channel more than the header declared.
            // Gray is never widened, so there the two must agree.
            debug_assert!(channels >= source_channels);
            debug_assert!(!gray || channels == source_channels);
            (
                Decoder::Png(decoder),
                (w, h),
                channels,
                PrecisionFormat::Png,
                icc,
                orientation,
                interpretation,
            )
        } else if metadata_tiff::is_tiff(bytes) {
            let mut decoder =
                TiffDecoder::new(source()).map_err(|e| problem("decode", label, e))?;
            let stored = decoder
                .dimensions()
                .map_err(|e| problem("decode", label, e))?;
            pixel_count(stored.0, stored.1).map_err(|e| problem("capacity", label, e))?;
            let mut limits = tiff::decoder::Limits::default();
            // TIFF also charges tag Value arrays against this limit. Tiny
            // images still need room for SampleFormat and capture metadata.
            limits.decoding_buffer_size = ((u64::from(stored.0) * u64::from(stored.1) * 8)
                as usize)
                .max(MAX_DRDC_BLOB_LEN as usize);
            limits.ifd_value_size = MAX_DRDC_BLOB_LEN as usize;
            decoder = decoder.with_limits(limits);
            let channels = match decoder
                .colortype()
                .map_err(|e| problem("depth", label, e))?
            {
                tiff::ColorType::Gray(16) => 1,
                // The `tiff` crate reports a two-sample BlackIsZero image as
                // Multiband rather than GrayA (its own comment says so); the
                // ExtraSamples rule below is what makes the second sample an
                // alpha rather than an unnamed band.
                tiff::ColorType::Multiband {
                    bit_depth: 16,
                    num_samples: 2,
                } => 2,
                tiff::ColorType::RGB(16) => 3,
                tiff::ColorType::RGBA(16) => 4,
                _ => {
                    return Err(problem(
                        "depth",
                        label,
                        "genuine unsigned Gray/GrayA/RGB/RGBA16 input is required",
                    ))
                }
            };
            let formats = decoder
                .find_tag_unsigned_vec::<u16>(Tag::SampleFormat)
                .map_err(|e| problem("depth", label, e))?;
            if formats.is_some_and(|v| v.iter().any(|&f| f != 1)) {
                return Err(problem(
                    "depth",
                    label,
                    "only unsigned integer samples are supported",
                ));
            }
            let planar = decoder
                .find_tag_unsigned::<u16>(Tag::PlanarConfiguration)
                .map_err(|e| problem("format", label, e))?
                .unwrap_or(1);
            if planar != 1 || decoder.more_images() {
                return Err(problem(
                    "format",
                    label,
                    "planar or multipage TIFF is unavailable",
                ));
            }
            let extras = decoder
                .find_tag_unsigned_vec::<u16>(Tag::ExtraSamples)
                .map_err(|e| problem("alpha", label, e))?;
            // The one alpha sample: ExtraSamples 1 (associated, the colour
            // stored multiplied by it, divided out in the decode) or 2
            // (unassociated, straight).
            let one_alpha = matches!(extras.as_deref(), Some([1 | 2]));
            // Spot channels (#1 1c-2a): trailing extra samples of 0 after
            // the colour and its alpha, admitted only when every one is a
            // kept spot channel (`tiff_spot`).
            let spot_extras = || {
                let tail = |v: &[u16]| !v.is_empty() && v.iter().all(|&e| e == 0);
                let shape = match (channels, extras.as_deref()) {
                    (3, Some(v)) => tail(v),
                    (4, Some([1 | 2, rest @ ..])) => tail(rest),
                    _ => false,
                };
                shape && live::spots_accounted(bytes)
            };
            if ((channels == 4 && !one_alpha)
                || (channels == 3 && extras.as_ref().is_some_and(|v| !v.is_empty())))
                && !spot_extras()
            {
                return Err(problem(
                    "alpha",
                    label,
                    "RGBA TIFF must declare one associated or unassociated alpha sample",
                ));
            }
            // The same rule one channel down (Phase 11D).
            if (channels == 2 && !one_alpha)
                || (channels == 1 && extras.as_ref().is_some_and(|v| !v.is_empty()))
            {
                return Err(problem(
                    "alpha",
                    label,
                    "GrayA TIFF must declare one associated or unassociated alpha sample",
                ));
            }
            associated =
                matches!(channels, 2 | 4) && extras.as_deref().and_then(<[u16]>::first) == Some(&1);
            // Read profile bytes directly: find_tag builds a Value enum per
            // byte and would multiply a valid 16 MiB profile into hundreds of MB.
            let mut ifd = decoder.image_ifd();
            let icc = if let Some(entry) = ifd.find_entry(Tag::IccProfile) {
                if !matches!(
                    entry.field_type(),
                    tiff::tags::Type::BYTE | tiff::tags::Type::UNDEFINED
                ) || entry.count() > u64::from(MAX_DRDC_BLOB_LEN)
                {
                    return Err(problem("profile", label, "invalid or oversized ICC tag"));
                }
                let mut bytes = reserved_vec(entry.count() as usize)?;
                bytes.resize(entry.count() as usize, 0);
                let read = ifd
                    .find_tag_bytes(Tag::IccProfile, &mut bytes, 0)
                    .map_err(|e| problem("profile", label, e))?;
                if read != Some(bytes.len()) {
                    return Err(problem("profile", label, "incomplete ICC tag"));
                }
                Some(bytes)
            } else {
                None
            };
            let interpretation = if channels == 1 || channels == 2 {
                // Same order as the PNG branch: gray reads its profile through
                // `ProofProfile` and never reaches `IccProfile::parse`.
                Some(live::gray_interpretation(icc.as_deref(), label)?)
            } else {
                None
            };
            (
                Decoder::Tiff(decoder),
                stored,
                channels,
                PrecisionFormat::Tiff,
                icc,
                1,
                interpretation,
            )
        } else {
            return Err(problem(
                "format",
                label,
                "only 16-bit PNG and TIFF are supported; no byte fallback is permitted",
            ));
        };
    let (scan, warnings) = metadata::scan_report(bytes);
    let mut warnings: Vec<String> = warnings.into_iter().map(String::from).collect();
    let profile = if let Some((_, warning)) = &interpretation {
        // Gray never reaches the RGB profile step: the document is sRGB and
        // the file's own curve is what `gray16_import` reads.
        warnings.push(warning.clone());
        IccProfile::srgb()
    } else if let Some(icc) = scan.icc.or(profile_bytes) {
        Arc::new(
            IccProfile::parse(&icc).ok_or_else(|| {
                problem("profile", label, "invalid or unsupported RGB image profile")
            })?,
        )
    } else {
        warnings.push(
            "RGB input without an ICC profile is interpreted as sRGB; no pixel conversion was performed".into(),
        );
        IccProfile::srgb()
    };
    let orientation = metadata_tiff::orientation_of_file(bytes)
        .or_else(|| {
            scan.metadata
                .exif
                .as_deref()
                .and_then(metadata_tiff::orientation)
        })
        .map_or(fallback_orientation, |o| o.to_exif());
    let swap = (5..=8).contains(&orientation);
    let (width, height) = if swap { (stored.1, stored.0) } else { stored };
    let resolution = transposed(scan.resolution.unwrap_or_default(), swap);
    let count = u64::from(width) * u64::from(height);
    let plan = PrecisionDecodePlan {
        width,
        height,
        format,
        source_channels: channels,
        gray: interpretation.is_some(),
        orientation,
        // 34 B/px (formerly 32): the least per-pixel figure with
        // which `encoded + this` — the preserving open's one up-front
        // admission — is at least 1.25× the measured whole-open peak of a
        // 16-bit PNG at 12, 48, 67, 96 and 100 MP (binding at 96 and 100 MP;
        // the rows sit beside `HostStillDecoder.scratchFixedWide` in the
        // app). PNG and TIFF share it.
        scratch_bytes: 34 * count + DECODE_FIXED,
    };
    Ok(Header {
        decoder,
        stored,
        plan,
        gray: interpretation,
        associated,
        profile,
        metadata: scan.metadata,
        resolution,
        warnings,
    })
}

pub fn decode_with_context(
    bytes: &[u8],
    label: &str,
    limit: u64,
    other: u64,
    owned_input_bytes: u64,
    job: JobContext<'_>,
) -> Result<Decoded, String> {
    job.check()?;
    live::admit(bytes.len() as u64, DECODE_FIXED, other, limit)
        .map_err(|e| problem("capacity", label, e))?;
    job.reserve(DECODE_FIXED + owned_input_bytes)?;
    let mut header = settle(job, header(bytes, label, job))?;
    // One image too large to keep at 16 bits refuses in its own sentence
    // before the scratch admission and the decode.
    live::single_image_capacity((header.plan.width, header.plan.height))?;
    live::admit(bytes.len() as u64, header.plan.scratch_bytes, other, limit)
        .map_err(|e| problem("capacity", label, e))?;
    job.reserve(header.plan.scratch_bytes + owned_input_bytes)?;
    job.report(0.1, 1)?;
    let pixels = match header.decoder {
        Decoder::Png(mut decoder) => {
            decoder
                .set_limits(png_limits(header.plan.scratch_bytes))
                .map_err(|e| problem("capacity", label, e))?;
            let mut raw = reserved_vec(decoder.total_bytes() as usize)?;
            raw.resize(decoder.total_bytes() as usize, 0);
            job.check()?;
            let read = decoder
                .read_image(&mut raw)
                .map_err(|e| problem("decode", label, e));
            settle(job, read)?;
            job.report(0.75, 1)?;
            let mut samples = reserved_vec(raw.len() / 2)?;
            for (i, b) in raw.as_chunks::<2>().0.iter().enumerate() {
                job.every(i)?;
                samples.push(u16::from_ne_bytes([b[0], b[1]]));
            }
            drop(raw);
            let (samples, channels) = degrayed(samples, &header.gray, &header.plan, job)?;
            upright(
                &samples,
                header.stored,
                channels,
                header.plan.orientation,
                job,
            )?
        }
        Decoder::Tiff(ref mut decoder) => {
            let read = decoder
                .read_image()
                .map_err(|e| problem("decode", label, e));
            let raw = settle(job, read)?;
            job.report(0.75, 1)?;
            let DecodingResult::U16(mut samples) = raw else {
                return Err(problem(
                    "depth",
                    label,
                    "decoder changed sample representation",
                ));
            };
            // Before `degrayed`: an associated gray sample is the encoded
            // code times alpha, which no gray curve reads.
            if header.associated {
                let channels = usize::from(header.plan.source_channels);
                for (i, pixel) in samples.chunks_exact_mut(channels).enumerate() {
                    job.every(i)?;
                    unpremultiply::straighten_u16(pixel);
                }
            }
            let (samples, channels) = degrayed(samples, &header.gray, &header.plan, job)?;
            upright(
                &samples,
                header.stored,
                channels,
                header.plan.orientation,
                job,
            )?
        }
    };
    job.check()?;
    job.report(1.0, 5)?;
    Ok(Decoded {
        size: (header.plan.width, header.plan.height),
        pixels,
        profile: header.profile.bytes().to_vec(),
        metadata: header.metadata,
        resolution: header.resolution,
        warnings: header.warnings,
    })
}

/// Gray in, RGB out — the ONE place `gray16_import` is reached from the
/// codec. An RGB source passes straight through, so the RGB path's samples
/// and its allocations are exactly what they were. The conversion runs
/// BEFORE `upright` because the interpretation is per sample and the
/// orientation permutation is per pixel: doing it the other way round would
/// mean writing a second permutation that knows about gray strides.
fn degrayed(
    samples: Vec<u16>,
    interpretation: &Option<(GrayInterpretation, String)>,
    plan: &PrecisionDecodePlan,
    job: JobContext<'_>,
) -> Result<(Vec<u16>, u8), String> {
    let Some((interpretation, _)) = interpretation else {
        return Ok((samples, plan.source_channels));
    };
    let encoder = gray16_import::srgb_encoder()?;
    let pixels = gray16_import::gray_to_rgba16(
        &samples,
        plan.source_channels,
        interpretation,
        &encoder,
        job,
    )?;
    drop(samples);
    let mut flat = reserved_vec(pixels.len() * 4)?;
    for (i, pixel) in pixels.iter().enumerate() {
        job.every(i)?;
        flat.extend_from_slice(pixel);
    }
    Ok((flat, 4))
}

fn upright(
    samples: &[u16],
    stored: (u32, u32),
    channels: u8,
    orientation: u8,
    job: JobContext<'_>,
) -> Result<Vec<[u16; 4]>, String> {
    let (w, h) = (stored.0 as usize, stored.1 as usize);
    if samples.len() != w * h * usize::from(channels) {
        return Err("high-depth decode: sample count differs from dimensions".into());
    }
    let (ow, oh) = pixel_orientation::dimensions(w, h, orientation);
    let mut output = reserved_vec(w * h)?;
    // Exact EXIF permutation, equivalent to DynamicImage::apply_orientation;
    // directly assembles typed pixels instead of adding an intermediate image.
    for y in 0..oh {
        for x in 0..ow {
            job.every(y * ow + x)?;
            let (sx, sy) = pixel_orientation::source(x, y, w, h, orientation);
            let at = (sy * w + sx) * usize::from(channels);
            output.push([
                samples[at],
                samples[at + 1],
                samples[at + 2],
                if channels == 4 {
                    samples[at + 3]
                } else {
                    65535
                },
            ]);
        }
    }
    job.check()?;
    Ok(output)
}

/// Metadata-only export admission, before rendering its authoritative image.
pub fn encode_dimensions_scratch(dimensions: (u32, u32)) -> Result<u64, String> {
    let count = pixel_count(dimensions.0, dimensions.1)? as u64;
    Ok(48 * count + 16 * u64::from(dimensions.0) + ENCODE_FIXED)
}

/// Encodes `image` into `writer`; the dependency encoder writes through
/// `cancel_io::Polled`, so `job` is polled as its bytes move, and a cancel
/// anywhere in here answers exactly `operation cancelled`.
pub fn encode<W: Write + Seek>(
    (dimensions, pixels): ((u32, u32), &[[u16; 4]]),
    writer: &mut W,
    format: PrecisionFormat,
    side: &EncodeSidecar<'_>,
    job: JobContext<'_>,
) -> Result<(), String> {
    let mut sink = Polled::new(writer, job);
    settle(
        job,
        encode_polled((dimensions, pixels), &mut sink, format, side, job),
    )
}

fn encode_polled<W: Write + Seek>(
    (dimensions, pixels): ((u32, u32), &[[u16; 4]]),
    writer: &mut W,
    format: PrecisionFormat,
    side: &EncodeSidecar<'_>,
    job: JobContext<'_>,
) -> Result<(), String> {
    job.report(0.1, 1)?;
    let (width, height) = dimensions;
    let count = width as usize * height as usize;
    let mut i = 0;
    match format {
        PrecisionFormat::Png => {
            let mut bytes = reserved_vec(count * 8)?;
            {
                for pixel in pixels {
                    job.every(i)?;
                    i += 1;
                    for value in pixel {
                        bytes.extend_from_slice(&value.to_ne_bytes());
                    }
                }
            }
            let mut encoder = PngEncoder::new_with_quality(
                writer,
                CompressionType::Uncompressed,
                FilterType::NoFilter,
            );
            if let Some(icc) = side.icc {
                encoder
                    .set_icc_profile(icc.to_vec())
                    .map_err(|e| e.to_string())?;
            }
            if let Some(exif) = &side.exif {
                encoder
                    .set_exif_metadata(exif.clone())
                    .map_err(|e| e.to_string())?;
            }
            job.report(0.3, 1)?;
            encoder
                .write_image(
                    &bytes,
                    dimensions.0,
                    dimensions.1,
                    ExtendedColorType::Rgba16,
                )
                .map_err(|e| format!("high-depth PNG encoding failed: {e}"))?;
        }
        PrecisionFormat::Tiff => {
            let mut samples = reserved_vec(count * 4)?;
            {
                for pixel in pixels {
                    job.every(i)?;
                    i += 1;
                    samples.extend_from_slice(pixel);
                }
            }
            job.report(0.3, 1)?;
            tiff_encode::encode_rgba16(&samples, dimensions, writer, side)?;
        }
    }
    job.check()
}
