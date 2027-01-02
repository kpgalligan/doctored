//! The flat image handle behind the `dr_image_*` FFI: [`DrImage`], the
//! `DrFormat` mapping, file open (container sniffing, EXIF normalization,
//! the embedded-profile decision `open_profile` makes, the [`Sidecar`] a
//! document lifts), atomic save, and the per-format encoders. (Named
//! `dr_image`, not `image`, to avoid ambiguity with the `image` crate.)

use std::fs::File;
use std::io::{BufRead, BufWriter, Seek, Write};

use doctored_codecs::DrcBytes;

use crate::blood;
use crate::blood_host::refusable;
use crate::cancel_io::{settle, Polled};
use crate::codecs::{taken, written};
use crate::codecs_picture::{Picture, PictureLimits, BMP, GIF, WEBP};
use crate::doc::MAX_PIXELS;
use crate::job_control::JobContext;
use crate::metadata::{self, Metadata, Resolution};
use crate::metadata_write::{EncodeSidecar, MetadataInjector};
use crate::open_profile::{self, CmykContainer, OpenProfile, ProfileAction, SourceSamples};
use crate::pixels::{oriented, Orientation, RgbaImage};
use crate::precision_image::process_working_limit;

/// Opaque image handle exposed through the FFI. Holds a non-premultiplied
/// RGBA8 buffer (row-major, no row padding).
pub struct DrImage {
    pub(crate) pixels: RgbaImage,
}

/// Everything a decode found BESIDE the pixels: the embedded ICC profile
/// when the open KEPT it (`open_profile`'s `Keep`; a profile the open
/// converted from or ignored is absent, because the pixels are then sRGB's
/// numbers), the metadata packets and the print resolution.
/// `DrDocument::open` lifts it onto the document; `dr_image_open` discards
/// it, because a bare image handle has nowhere to put it and ~40 pure ops
/// would have to state a per-field carry policy on a type with no place to
/// state one.
///
/// The resolution describes the pixels AS RETURNED — upright, with any
/// camera rotation already baked in — so it is transposed for the four
/// quarter-turn orientations rather than echoing the file's stored pair.
#[derive(Default)]
pub(crate) struct Sidecar {
    pub icc: Option<Vec<u8>>,
    pub metadata: Metadata,
    pub resolution: Option<Resolution>,
}

/// Output format, mirroring `DrFormat` in the C header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Format {
    Png,
    Jpeg,
    Tiff,
    Bmp,
    Gif,
    Webp,
    /// Host-encoded (Phase 11D). No encoder in this crate writes it: the
    /// export workspace produces a TIFF intermediate and the host's ImageIO
    /// encoder transcodes it (`ExportResult::adopt_host_bytes`).
    Heic,
    /// Host-encoded exactly as [`Format::Heic`] is: a TIFF intermediate the
    /// host's ImageIO AVIF encoder transcodes. Export workspace only.
    Avif,
    /// Lossless JPEG XL, encoded here (`jxl_encode`) but only for the export
    /// workspace, which is where its sRGB-only rule is checked. The crate
    /// decodes none, so its preview is the host's.
    Jxl,
    /// OpenEXR, a 32-bit FLOAT deliverable (`exr_float`). Only
    /// the export workspace writes it, from a float document; every flat
    /// writer refuses it, and the flat open refuses its signature so an
    /// OpenEXR file can never arrive clamped to 8 bits.
    Exr,
    /// Radiance RGBE, a 32-bit FLOAT deliverable exactly as [`Format::Exr`]
    /// is (`radiance_hdr`).
    Hdr,
}

impl Format {
    /// Maps a raw `DrFormat` value coming across the FFI.
    pub(crate) fn from_c(value: i32) -> Option<Self> {
        match value {
            0 => Some(Format::Png),
            1 => Some(Format::Jpeg),
            2 => Some(Format::Tiff),
            3 => Some(Format::Bmp),
            4 => Some(Format::Gif),
            5 => Some(Format::Webp),
            6 => Some(Format::Heic),
            7 => Some(Format::Avif),
            8 => Some(Format::Jxl),
            9 => Some(Format::Exr),
            10 => Some(Format::Hdr),
            _ => None,
        }
    }
}

impl DrImage {
    /// Wraps a caller-supplied STRAIGHT (non-premultiplied) RGBA8 buffer —
    /// row-major, row 0 = top, exactly `w * h * 4` bytes — as an image: the
    /// in-memory twin of [`DrImage::open`], for pixels this crate cannot
    /// decode itself (a macOS HEIC still, a host-rasterized vector page). None for
    /// a zero dimension, a size past [`MAX_PIXELS`], or a buffer whose length
    /// disagrees with the dimensions.
    pub(crate) fn from_rgba(w: u32, h: u32, data: Vec<u8>) -> Option<Self> {
        if w == 0 || h == 0 || u64::from(w) * u64::from(h) > MAX_PIXELS {
            return None;
        }
        RgbaImage::from_raw(w, h, data).map(|pixels| DrImage { pixels })
    }

    /// Reads and decodes the file at `path`, discarding its [`Sidecar`].
    /// The thin wrapper over [`DrImage::open_bytes`], which is the ONE
    /// decoder — so a Gray- or CMYK-profiled file comes back converted to
    /// sRGB here too, with no report, and a CMYK file the open's gate
    /// refuses is an `Err` here too.
    pub(crate) fn open(path: &str) -> Result<Self, String> {
        let mut bytes = std::fs::read(path).map_err(|e| format!("failed to read {path}: {e}"))?;
        crate::png_rows8_read::mend_flat_png(&mut bytes, JobContext::NONE)?;
        Ok(DrImage::open_bytes(&bytes, path, JobContext::NONE)?.0)
    }

    /// Decodes `bytes` (already read from `path`, which is used only in
    /// error messages) and returns the image plus everything else the file
    /// carried. Buffers starting with the `8BPS` magic are decoded as
    /// Photoshop documents and flattened to their composite image;
    /// everything else goes through content sniffing in the `image` crate.
    ///
    /// PSD composites use the shared compatibility decoder and retain their
    /// RGB ICC/PPI sidecar; capture packets remain outside this import slice.
    ///
    /// Everything else applies `open_profile::decide`: a grayscale
    /// image with a Gray profile and a CMYK TIFF or CMYK/YCCK JPEG with a
    /// CMYK profile are converted from that profile to sRGB as they are read;
    /// an untagged CMYK TIFF or JPEG is converted the same way from the
    /// working CMYK profile (`working_cmyk`), or read naively as sRGB
    /// when none is set; any other profile a document cannot store is
    /// ignored and the numbers read as sRGB, exactly as before. The import
    /// report names all three
    /// ([`embedded_profile_report`]). Every CMYK source must first pass
    /// `open_profile::cmyk_gate`, whatever the decision: a CMYK file
    /// the gate refuses is an `Err`, so the host's platform decode reads it.
    ///
    /// A TIFF whose alpha is associated (ExtraSamples 1) has its colour
    /// divided out at the decoded depth (`straighten` of `blood/dr_image.blood`).
    ///
    /// An OpenEXR or Radiance RGBE signature is refused by name: both are
    /// float containers that open only through `open_preserving`, and
    /// `image`'s own decoders would hand them over clamped to 8 bits.
    ///
    /// A picture whose stated size cannot be held within the process working
    /// limit is refused before its pixels are allocated (`decode` of
    /// `blood/dr_image.blood`).
    ///
    /// The `image` decoder reads through `cancel_io::Polled`, so `job` is
    /// polled as the encoded bytes move, and checked after the decode and
    /// around a CMYK file's second read; a cancel answers exactly
    /// `operation cancelled`.
    pub(crate) fn open_bytes(
        bytes: &[u8],
        path: &str,
        job: JobContext<'_>,
    ) -> Result<(Self, Sidecar), String> {
        settle(job, Self::decode_bytes(bytes, path, job))
    }

    fn decode_bytes(
        bytes: &[u8],
        path: &str,
        job: JobContext<'_>,
    ) -> Result<(Self, Sidecar), String> {
        if crate::exr_float::is_exr(bytes) {
            return Err(format!("failed to decode {path}: {EXR_FLOAT_OPEN}"));
        }
        if crate::radiance_hdr::is_radiance(bytes) {
            return Err(format!("failed to decode {path}: {HDR_FLOAT_OPEN}"));
        }
        if bytes.len() >= 4 && &bytes[..4] == b"8BPS" {
            let container = crate::psd_container::Container::read(bytes)
                .map_err(|e| format!("PSD {path}: {e}"))?;
            let pixels = container
                .composite()
                .map_err(|e| format!("PSD {path}: {e}"))?;
            let profile = container
                .profile()
                .map_err(|e| format!("PSD {path}: {e}"))?;
            let resolution = container
                .resolution()
                .map_err(|e| format!("PSD {path}: {e}"))?;
            return Ok((
                DrImage { pixels },
                Sidecar {
                    icc: profile.map(|p| p.bytes().to_vec()),
                    resolution,
                    metadata: Metadata::default(),
                },
            ));
        }
        // A CMYK TIFF `image` cannot decode — transparency, extra samples,
        // planar (#1 phase 3) — is read by THE CMYK TIFF reader alone.
        if open_profile::cmyk_tiff_beyond_image(bytes) {
            return cmyk_tiff_flat(bytes, path);
        }
        let mut picture = match flat_picture(bytes, path, job) {
            Ok(picture) => picture,
            // `tiff` refuses a planar file short of a strip set a sample
            // before it knows the colour type; the CMYK gate's sentence
            // names it.
            Err(_) if crate::cmyk_tiff_read::planar_shortfall(bytes) => {
                return Err(format!(
                    "failed to decode {path}: {}",
                    crate::cmyk_tiff_read::PLANAR_STRIPS
                ));
            }
            Err(error) => return Err(error),
        };
        // Normalize camera-tagged rotation (EXIF) into the pixels at open
        // time. A preserved EXIF packet therefore CANNOT be written back
        // unchanged — `metadata_write::exif_normalized` resets its
        // Orientation to 1 on every save, which is what keeps this safe.
        let orientation = crate::metadata_tiff::orientation_of_file(bytes).unwrap_or_else(|| {
            picture
                .orientation()
                .ok()
                .and_then(Orientation::from_exif)
                .unwrap_or(Orientation::NoTransforms)
        });
        let mut scan = metadata::scan(bytes);
        // The last questions the decoder answers before the picture is decoded:
        // its profile (a corrupt one is absence, not a failure to open the
        // file) and its sample kind, which together decide what the open
        // does with the colour (`open_profile`).
        let (icc, source, decision) = embedded_color(&mut picture, bytes, scan.icc.take());
        if let SourceSamples::Cmyk(container) = source {
            open_profile::cmyk_gate(bytes, path, container)?;
        }
        let associated = crate::metadata_tiff::associated_alpha_of_file(bytes);
        let most = process_working_limit();
        let pixels = match &decision.action {
            ProfileAction::ConvertCmyk(profile, container) => {
                // `image` has already turned CMYK into RGB naively by the
                // time it hands samples over, so the file's own samples are
                // read again — with `tiff`, or with `zune-jpeg` asked for
                // the raw planes.
                drop(picture);
                job.check()?;
                let rgba = match container {
                    CmykContainer::Tiff => open_profile::cmyk_tiff_to_srgb8(bytes, path, profile)?,
                    CmykContainer::Jpeg => open_profile::cmyk_jpeg_to_srgb8(
                        bytes,
                        path,
                        profile,
                        scan.adobe_transform.is_some(),
                    )?,
                };
                job.check()?;
                oriented(rgba, orientation)
            }
            ProfileAction::ConvertGray(curve) => {
                let size = decoded(&mut picture, associated, orientation, most, path, job)?;
                open_profile::gray_to_srgb8(&mut picture, size, curve, path)?
            }
            ProfileAction::Keep | ProfileAction::Ignore => {
                let size = decoded(&mut picture, associated, orientation, most, path, job)?;
                rgba8(&mut picture, size, false)?
            }
        };
        // The file states its resolution for the picture as STORED; the
        // pixels above are the picture as DISPLAYED, so a quarter turn
        // swaps the two axes — a 300 x 150 ppi frame stored sideways is
        // 150 x 300 once it is upright. This is the same rule
        // `DrDocument::exact_geometry_result` applies to `rotate90`, through the same
        // `Resolution::transposed_if`; the two would otherwise disagree
        // about one operation.
        let resolution = scan
            .resolution
            .map(|r| r.transposed_if(quarter_turned(orientation)));
        // A JPEG's 8BIM run keeps no path record through an open that
        // turned it (`tiff_paths::jpeg_opened`; the import report gives the
        // sentence). A TIFF's are `DrDocument::with_tiff_paths`'.
        let metadata = if crate::metadata_tiff::is_tiff(bytes) {
            scan.metadata
        } else {
            crate::tiff_paths::jpeg_opened(scan.metadata, orientation.to_exif()).0
        };
        Ok((
            DrImage { pixels },
            Sidecar {
                // Only a kept profile is lifted: converted pixels are sRGB's
                // numbers, and ignored ones are read as sRGB.
                icc: match decision.action {
                    ProfileAction::Keep => icc,
                    _ => None,
                },
                metadata,
                resolution,
            },
        ))
    }

    /// Encodes the image to `path` in `format`, atomically via
    /// [`save_atomically`], so a failed save never truncates or deletes an
    /// existing destination file. Attaches nothing: a bare image has no
    /// profile and no packets, so this produces exactly the bytes it always
    /// did. The document-level twin is `DrDocument::save_image`.
    pub(crate) fn save(&self, path: &str, format: Format, jpeg_quality: u8) -> Result<(), String> {
        save_flat(
            &self.pixels,
            path,
            format,
            jpeg_quality,
            &EncodeSidecar::NONE,
            JobContext::NONE,
        )
    }
}

/// Decodes an opened picture, makes it straight and turns it upright (`blood/dr_image.blood`), and answers its size. One that takes
/// more than `most` bytes, decoded and as RGBA8, is refused before its buffer is made.
pub(crate) fn decoded(
    picture: &mut Picture<'_>,
    associated: bool,
    orientation: Orientation,
    most: u64,
    path: &str,
    job: JobContext<'_>,
) -> Result<(u32, u32), String> {
    let (turn, mut size) = (orientation.to_exif().into(), [0; 2]);
    let answer = picture.walked(|picture| {
        refusable(|refusal| {
            let (path, job) = (path.as_bytes(), blood::host(&job));
            blood::flat_decode(
                picture, associated, turn, most, path, &mut size, job, refusal,
            )
        })
    })?;
    blood::finished(answer)?;
    Ok((size[0], size[1]))
}

/// The decoded picture as RGBA8: itself or its conversion, or with `keep` a copy that leaves it its own samples.
pub(crate) fn rgba8(
    picture: &mut Picture<'_>,
    (w, h): (u32, u32),
    keep: bool,
) -> Result<RgbaImage, String> {
    let mut out = DrcBytes::default();
    picture.walked(|picture| blood::flat_rgba8(picture, keep, &mut out));
    RgbaImage::from_raw(w, h, taken(out)).ok_or_else(|| "a decoded picture lacks samples".into())
}

/// The flat open of a CMYK TIFF `image`'s decoder does not read
/// (`open_profile::cmyk_tiff_beyond_image`): converted from its embedded (or
/// the working) CMYK profile by `open_profile::cmyk_tiff_to_srgb8`, its
/// transparency kept. With no profile to convert from it is an `Err`, so the
/// host's platform decode reads it, as before #1 phase 3.
fn cmyk_tiff_flat(bytes: &[u8], path: &str) -> Result<(DrImage, Sidecar), String> {
    let mut scan = metadata::scan(bytes);
    let icc = scan.icc.take();
    let decision = open_profile::decide(icc.as_deref(), SourceSamples::Cmyk(CmykContainer::Tiff));
    let ProfileAction::ConvertCmyk(profile, _) = &decision.action else {
        return Err(format!("failed to decode {path}: a CMYK TIFF with transparency, extra samples or planes is read here only through a CMYK profile it converts from"));
    };
    let orientation =
        crate::metadata_tiff::orientation_of_file(bytes).unwrap_or(Orientation::NoTransforms);
    let rgba = open_profile::cmyk_tiff_to_srgb8(bytes, path, profile)?;
    let resolution = scan
        .resolution
        .map(|r| r.transposed_if(quarter_turned(orientation)));
    Ok((
        DrImage {
            pixels: oriented(rgba, orientation),
        },
        Sidecar {
            icc: None,
            metadata: scan.metadata,
            resolution,
        },
    ))
}

/// The picture behind every flat open, its format chosen by content sniffing
/// (`open` of `blood/dr_image.blood`), under the library's own limits.
/// It is read through `cancel_io::Polled`, a pass-through under
/// `JobContext::NONE`.
fn flat_picture<'a>(
    bytes: &'a [u8],
    path: &str,
    job: JobContext<'a>,
) -> Result<Picture<'a>, String> {
    let tiff = crate::metadata_tiff::is_tiff(bytes);
    opened(
        Polled::new(std::io::Cursor::new(bytes), job),
        tiff,
        PictureLimits::default(),
        path,
    )
}

/// The same through any reader, which is at the file's start, and under `limits`.
pub(crate) fn opened<'a>(
    reader: impl BufRead + Seek + 'a,
    tiff: bool,
    limits: PictureLimits,
    path: &str,
) -> Result<Picture<'a>, String> {
    let (mut picture, limits) = (Picture::closed(reader), [limits]);
    picture.walked(|picture| {
        refusable(|refusal| blood::flat_open(picture, tiff, &limits, path.as_bytes(), refusal))
    })?;
    Ok(picture)
}

/// What the flat open does with the file's colour (`open_profile::decide`):
/// from the embedded profile — the container walk's (`scan_icc`, TIFF only)
/// ahead of the decoder's, which reassembles JPEG APP2 chunks and inflates
/// PNG `iCCP` — and what kind of samples the file holds
/// (`SourceSamples::of`). `.ok().flatten()`, never `?`: a corrupt profile is
/// absence, not a failure to open the file. A PNG with no `iCCP` and no
/// `sRGB` is read through the profile its bare `gAMA`/`cHRM` describes
/// (`png_declared`), exactly as through an `iCCP`; an unusable declaration
/// is ignored under its clause (`open_profile::declaration_ignored`). The
/// profile rides beside the decision for the kept case.
fn embedded_color(
    picture: &mut Picture<'_>,
    bytes: &[u8],
    scan_icc: Option<Vec<u8>>,
) -> (Option<Vec<u8>>, SourceSamples, OpenProfile) {
    let decoded = picture.icc().ok().flatten();
    let source = SourceSamples::of(picture, bytes);
    let mut icc = scan_icc.or(decoded);
    if icc.is_none() && bytes.starts_with(&metadata::PNG_SIGNATURE) {
        let gray = source == SourceSamples::Gray;
        match crate::png_declared::declared(bytes, gray) {
            Ok(Some(_)) => icc = crate::png_declared::profile(bytes, gray),
            Ok(None) => {}
            Err(clause) => {
                return (None, source, open_profile::declaration_ignored(&clause));
            }
        }
    }
    let decision = open_profile::decide(icc.as_deref(), source);
    (icc, source, decision)
}

/// The import report's `profile_refusal` for `bytes`: the sentence for a
/// profile the flat open converts from or ignores (`open_profile::decide`),
/// including an untagged CMYK file's (converted from the working CMYK
/// profile, or read naively when none is set), from HEADERS only — no
/// pixels are decoded. `None` for a `.rz` or PSD file (neither goes through
/// the flat open), for a file the flat decoder cannot read, for a kept
/// profile or an absent one over RGB or gray samples, and for a CMYK file the
/// open's gate refuses — the open fails there, so there is no
/// core open to describe; the host's platform decode words its own
/// conversion (`open_profile::platform_conversion_sentence`). `scan_icc` is
/// the container walk's profile, as [`DrImage::open_bytes`] reads it, ahead
/// of the flat decoder's.
pub(crate) fn embedded_profile_report(bytes: &[u8], scan_icc: Option<Vec<u8>>) -> Option<String> {
    if crate::native_magic::is_native_magic(bytes) || bytes.starts_with(b"8BPS") {
        return None;
    }
    if let Some(container) = open_profile::cmyk_container(bytes) {
        if !open_profile::cmyk_convertible(bytes, container) {
            return None;
        }
    }
    // The CMYK TIFF `image` cannot decode opens through its own reader
    // (`cmyk_tiff_flat`), and only when it converts from a CMYK profile.
    if open_profile::cmyk_tiff_beyond_image(bytes) {
        let decision = open_profile::decide(
            scan_icc.as_deref(),
            SourceSamples::Cmyk(CmykContainer::Tiff),
        );
        return match decision.action {
            ProfileAction::ConvertCmyk(..) => decision.sentence,
            _ => None,
        };
    }
    let mut picture = flat_picture(bytes, "the file", JobContext::NONE).ok()?;
    embedded_color(&mut picture, bytes, scan_icc).2.sentence
}

/// The profile embedded in an encoded flat image, header work only: the
/// container walk's (`metadata::scan`), else the flat decoder's — the
/// order [`DrImage::open_bytes`] reads them in. `None` for a `.rz` or PSD
/// file, an unreadable one and one with no profile. A CMYK+alpha or planar
/// CMYK TIFF never reaches `image`'s decoder, so the walk's is the only
/// profile it has.
pub(crate) fn embedded_icc(bytes: &[u8]) -> Option<Vec<u8>> {
    if crate::native_magic::is_native_magic(bytes) || bytes.starts_with(b"8BPS") {
        return None;
    }
    metadata::scan(bytes).icc.or_else(|| {
        flat_picture(bytes, "the file", JobContext::NONE)
            .ok()
            .and_then(|mut picture| picture.icc().ok().flatten())
    })
}

/// The one sentence every flat writer refuses [`Format::Heic`] with. HEIC
/// has no encoder in this crate: the export workspace encodes a TIFF
/// intermediate and the host transcodes it, so a flat save that reached an
/// encoder here would be a silently wrong file rather than a missing one.
pub(crate) const HEIC_HOST_ONLY: &str =
    "HEIC is encoded by the host through the export workspace (format \"heic\")";

/// The same refusal for [`Format::Avif`], host-encoded the same way.
pub(crate) const AVIF_HOST_ONLY: &str =
    "AVIF is encoded by the host through the export workspace (format \"avif\")";

/// [`encode_into`]'s answer for [`Format::Png`]: its two callers write the
/// 8-bit PNG row by row through `flat_png` (13C-5), so the arm is never
/// reached, and the crate keeps no second 8-bit PNG encoder behind it.
const PNG_ROWS_ONLY: &str = "encoding failed: the 8-bit PNG is written row by row (flat_png)";

/// The flat writers' refusal of [`Format::Jxl`]: a JPEG XL codestream carries
/// no profile, and only the export workspace checks that the pixels are sRGB.
pub(crate) const JXL_EXPORT_ONLY: &str =
    "JPEG XL is written through the export workspace (format \"jxl\")";

/// The flat writers' refusal of [`Format::Exr`]: its samples are a float
/// document's, which no 8-bit writer holds.
pub(crate) const EXR_EXPORT_ONLY: &str =
    "OpenEXR is a 32-bit float deliverable written through the export workspace (format \"exr\")";

/// The same refusal for [`Format::Hdr`].
pub(crate) const HDR_EXPORT_ONLY: &str =
    "Radiance HDR is a 32-bit float deliverable written through the export workspace (format \"hdr\")";

/// The flat open's refusal of an OpenEXR signature.
pub(crate) const EXR_FLOAT_OPEN: &str = "an OpenEXR file opens only as a 32-bit float document";

/// The flat open's refusal of a Radiance RGBE signature.
pub(crate) const HDR_FLOAT_OPEN: &str = "a Radiance HDR file opens only as a 32-bit float document";

/// True for the four EXIF orientations (5-8) that turn the picture a
/// quarter of a turn, so the stored width becomes the displayed height.
fn quarter_turned(orientation: Orientation) -> bool {
    use Orientation::*;
    matches!(
        orientation,
        Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH
    )
}

/// Encodes `pixels` to `path`, splicing in whatever `side` carries. The ONE
/// flat writer: [`DrImage::save`] passes [`EncodeSidecar::NONE`] and
/// `DrDocument::save_image` passes the document's profile, packets and
/// resolution.
///
/// The splice lives INSIDE the [`save_atomically`] closure, so atomicity is
/// preserved and there is no second helper; and there is exactly one
/// `match format` in the crate that dispatches an encoder.
///
/// The encoder writes through `cancel_io::Polled`, exactly as the export
/// workspace's does, so `job` is polled as the bytes move (the 8-bit PNG
/// streams its rows through `flat_png` and polls as it compresses); it is
/// checked once more before the rename, and a cancel answers exactly
/// `operation cancelled` with the previous file kept.
pub(crate) fn save_flat(
    pixels: &RgbaImage,
    path: &str,
    format: Format,
    jpeg_quality: u8,
    side: &EncodeSidecar<'_>,
    job: JobContext<'_>,
) -> Result<(), String> {
    match format {
        Format::Heic => return Err(HEIC_HOST_ONLY.into()),
        Format::Avif => return Err(AVIF_HOST_ONLY.into()),
        Format::Jxl => return Err(JXL_EXPORT_ONLY.into()),
        Format::Exr => return Err(EXR_EXPORT_ONLY.into()),
        Format::Hdr => return Err(HDR_EXPORT_ONLY.into()),
        // The 8-bit PNG streams its rows into the staged file (13C-5,
        // `flat_png`): the same bytes, its sidecar chunks included.
        Format::Png => {
            return save_atomically(path, |tmp_path| {
                let mut out = crate::native_stream::FileSink::create(tmp_path, path)?;
                let encoded = crate::flat_png::encode_png8(pixels, &mut out, side, job);
                settle(job, encoded)?;
                out.finish()?;
                job.check()
            })
        }
        _ => {}
    }
    save_atomically(path, |tmp_path| {
        let file = File::create(tmp_path).map_err(|e| format!("failed to create {path}: {e}"))?;
        let writer = BufWriter::new(file);
        // Only JPEG is spliced here (the PNG wrote its chunks above), and
        // only when there is something to splice: with nothing extra to
        // write the injector is a pass-through, which is also the ONLY mode a
        // seeking encoder (TIFF) may be given.
        let extra = match format {
            Format::Jpeg => side.jpeg_segments(),
            _ => Vec::new(),
        };
        let mut injector = match format {
            _ if extra.is_empty() => MetadataInjector::passthrough(writer),
            Format::Jpeg => MetadataInjector::jpeg(writer, extra),
            _ => MetadataInjector::passthrough(writer),
        };
        let mut sink = Polled::new(&mut injector, job);
        let encoded = encode_into(pixels, &mut sink, format, jpeg_quality, side);
        settle(job, encoded)?;
        let mut writer = injector.finish()?;
        writer
            .flush()
            .map_err(|e| format!("failed to write {path}: {e}"))?;
        job.check()
    })
}

/// What a flat file's encoder is given of an [`EncodeSidecar`], as it crosses: an absent packet is empty, and `stated` has bit 0 for
/// the profile, bit 1 for the EXIF packet and bit 2 for the density.
pub(crate) struct Stated<'a> {
    pub icc: &'a [u8],
    pub exif: &'a [u8],
    pub dpi: [f32; 2],
    pub stated: u32,
}

impl<'a> Stated<'a> {
    pub(crate) fn of(side: &'a EncodeSidecar<'_>) -> Self {
        let dpi = side.dpi.unwrap_or_default();
        Self {
            icc: side.icc.unwrap_or_default(),
            exif: side.exif.as_deref().unwrap_or_default(),
            dpi: [dpi.x, dpi.y],
            stated: u32::from(side.icc.is_some())
                | u32::from(side.exif.is_some()) << 1
                | u32::from(side.dpi.is_some()) << 2,
        }
    }
}

/// The per-format encoders — the ONE dispatch.
///
/// `W: Write + Seek` rather than `Write` because a TIFF is written by
/// seeking back to patch its directories' offsets (the `tiff` crate), while PNG,
/// JPEG, BMP, GIF and WebP need only `Write`.
/// `BufWriter<File>` satisfies both, and `MetadataInjector`'s `Seek` impl
/// refuses a seek on a spliced stream rather than corrupting the file.
pub(crate) fn encode_into<W: Write + Seek>(
    pixels: &RgbaImage,
    writer: &mut W,
    format: Format,
    jpeg_quality: u8,
    side: &EncodeSidecar<'_>,
) -> Result<(), String> {
    let ((w, h), raw) = (pixels.dimensions(), pixels.as_raw());
    let size = [w, h];
    let Stated {
        icc,
        exif,
        dpi,
        stated,
    } = Stated::of(side);
    // Blood's calls, whose sentences start "encoding failed: ".
    let mut encode = |format: u32| {
        written(writer, |sink| {
            refusable(|refusal| {
                blood::flat_encode(format, &size, raw, icc, exif, stated, sink, refusal)
            })
        })
        .map(|_| ())
    };
    match format {
        // Both callers write the 8-bit PNG through `flat_png` (13C-5).
        Format::Png => Err(PNG_ROWS_ONLY.into()),
        Format::Jpeg => written(writer, |sink| {
            refusable(|refusal| {
                let (pixels, quality) = (raw.as_chunks().0, jpeg_quality.into());
                blood::flat_jpeg(
                    &size, pixels, quality, icc, exif, &dpi, stated, sink, refusal,
                )
            })
        })
        .map(|_| ()),
        Format::Tiff => crate::tiff_encode::encode(pixels, writer, side),
        Format::Bmp => encode(BMP),
        Format::Gif => encode(GIF),
        Format::Webp => encode(WEBP),
        Format::Heic => Err(HEIC_HOST_ONLY.into()),
        Format::Avif => Err(AVIF_HOST_ONLY.into()),
        // No 8-bit encoder writes a float container (`doc_export_float`).
        Format::Exr => Err(EXR_EXPORT_ONLY.into()),
        Format::Hdr => Err(HDR_EXPORT_ONLY.into()),
        // Reached only from the export workspace's encode stage; the flat
        // writers refused above.
        Format::Jxl => writer
            .write_all(&crate::jxl_encode::encode_rgba8(pixels)?)
            .map_err(|e| format!("encoding failed: {e}")),
    }
}

/// Writes a file atomically — the ONE helper behind every save path
/// (`save_flat` here, `DrDocument::save_native` in `drdc`). `write`
/// produces the content at a temporary path in the same directory
/// (`stale_temp::name`: pid plus a process-wide sequence number keep
/// concurrent saves distinct), which is renamed over `path` only on success,
/// so a failed save never truncates or deletes an existing destination file;
/// the temporary file is removed on failure. Before writing, the folder is
/// swept of the temporaries a dead process left (`stale_temp::sweep`). Every
/// core file writer publishes atomically and durably: temp file,
/// F_BARRIERFSYNC, rename, then a best-effort F_FULLFSYNC of the parent
/// directory (`durable_file`).
pub(crate) fn save_atomically(
    path: &str,
    write: impl FnOnce(&str) -> Result<(), String>,
) -> Result<(), String> {
    static SAVE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = SAVE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if let Some(folder) = crate::durable_file::parent_dir(path) {
        crate::stale_temp::sweep(folder);
    }
    let tmp_path = crate::stale_temp::name(path, seq);
    let result = write(&tmp_path)
        .and_then(|()| {
            std::fs::File::open(&tmp_path)
                .and_then(|file| crate::durable_file::order_file(&file))
                .map_err(|e| format!("failed to flush {path}: {e}"))
        })
        .and_then(|()| {
            std::fs::rename(&tmp_path, path).map_err(|e| format!("failed to write {path}: {e}"))
        });
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp_path);
    } else {
        crate::durable_file::persist_parent_dir(path);
    }
    result
}

/// [`save_atomically`] of a file already built in memory — every PSD, PSB and
/// layered TIFF writer, and the CMYK and Lab files: the bytes are written
/// through `cancel_io::write_file`, polling `job`, which is checked once
/// more before the rename. An I/O failure reads `failed to write {path}: …`,
/// exactly the sentence each writer's own `std::fs::write` gave; a cancel
/// answers exactly `operation cancelled` and keeps the previous file.
pub(crate) fn save_bytes_atomically(
    path: &str,
    bytes: &[u8],
    job: JobContext<'_>,
) -> Result<(), String> {
    save_atomically(path, |temporary| {
        crate::cancel_io::write_file(temporary, bytes, job, |e| {
            format!("failed to write {path}: {e}")
        })?;
        job.check()
    })
}

/// Alpha-composites the image over an opaque white background, producing RGB8
/// samples: a gray JPEG's first step (`gray_export`), as an RGB one's is `blood/dr_image.blood`'s.
pub(crate) fn composite_over_white(img: &RgbaImage) -> Vec<u8> {
    let (w, h) = img.dimensions();
    let mut out = vec![0; w as usize * h as usize * 3];
    blood::over_white(img.as_raw().as_chunks().0, &mut out);
    out
}
