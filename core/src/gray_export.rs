//! The export of a Grayscale document that keeps gray (#1 phase 1b):
//! profile `document` with PNG, TIFF or JPEG writes ONE channel (two with
//! alpha) at 8 or 16 bits, JPEG at 8, with the Gray ICC embedded; a 32-bit
//! Gray document's TIFF at 32 bits is the float stage's
//! (`doc_export_float::export_float`, #1 phase 3c).
//! `doc_export`'s typed plan and stages hand a Gray document here (the
//! `cmyk_export` dispatch).
//!
//! * **Kept gray** — the ordinary stages run first (the float pre-stage's
//!   tone map on a 32-bit document, resample, sharpen) on the R = G = B
//!   storage; then [`PrecisionDocument::gray_export_stages`] takes R (and
//!   alpha) of the u16 composite at 16 bits, or of its 8-bit reduction
//!   (`quantize_with_context`, the request's dither) at 8. Alpha is written
//!   only when some pixel is not opaque. A JPEG flattens over white first
//!   (`dr_image::composite_over_white`, the RGB JPEG's rule). The sidecar is
//!   the RGB one (`doc_color::image_sidecar_with_policy`) with the twin's
//!   ICC replaced by the Gray profile's bytes, verbatim; `gray_encode`
//!   writes the file.
//! * **Refused** — a kept request in any other format has no one-channel
//!   export ([`PrecisionDocument::gray_export_refusal`]); PNG and JPEG at 32
//!   bits are refused by the request's own validation.
//! * **RGB** — profile `srgb`, `display-p3` or `file` runs the RGB stages
//!   unchanged from the twin: an RGB file.
//!
//! The refusal, the plan's term and the channels themselves are Blood's (`blood/gray_export.blood`); the composite, the sidecar, the
//! encoders and the stages' order are here.

use crate::blood;
use crate::blood_host::refusable;
use crate::doc_export::{output_dimensions, ExportRequest, ExportResult, OutputProfile};
use crate::dr_image::Format;
use crate::job_control::{JobContext, CANCELLED};
use crate::precision_document::PrecisionDocument;
use crate::precision_image::{reserved_vec, PrecisionImage, PrecisionRun};
use crate::tiff_spot::{has_transparency, transparent8};

/// What a kept-gray export of `pixels` output pixels charges beside the RGB stages' own plan.
pub(crate) fn export_bytes(pixels: u64) -> u64 {
    let mut out = 0;
    blood::gray_export_bytes(pixels, &mut out);
    out
}

/// The gray of an 8-bit composite of `channels` samples a pixel, and its alpha (the fourth) when it is kept, interleaved.
pub(crate) fn gray8_samples(
    composite: &[u8],
    channels: usize,
    alpha: bool,
    job: JobContext<'_>,
) -> Result<Vec<u8>, String> {
    let length = composite.len() / channels * if alpha { 2 } else { 1 };
    let mut samples = reserved_vec(length)?;
    samples.resize(length, 0);
    let job = blood::host(&job);
    if blood::gray_samples8(composite, channels, alpha, &mut samples, job) == blood::CANCELLED {
        return Err(CANCELLED.into());
    }
    Ok(samples)
}

impl PrecisionDocument {
    /// True when `request` keeps gray (module doc).
    pub(crate) fn keeps_gray(&self, request: &ExportRequest) -> bool {
        self.is_gray() && matches!(request.profile, OutputProfile::Document)
    }

    /// Why a kept-gray `request` cannot be written (module doc).
    pub(crate) fn gray_export_refusal(&self, request: &ExportRequest) -> Option<String> {
        if !self.keeps_gray(request) {
            return None;
        }
        let format = request.format_name().as_bytes();
        refusable(|refusal| blood::gray_export_checked(format, refusal)).err()
    }

    /// The last stages of a kept-gray export (module doc) over `prepared`,
    /// the resampled and sharpened u16 composite.
    pub(crate) fn gray_export_stages(
        &self,
        prepared: &PrecisionImage,
        request: &ExportRequest,
        job: JobContext<'_>,
    ) -> Result<ExportResult, String> {
        let policy = self
            .gray_policy()
            .ok_or("a kept-gray export requires a Grayscale document")?
            .clone();
        let (w, h) = output_dimensions(prepared.dimensions(), request)?;
        if prepared.dimensions() != (w, h) {
            return Err("a kept-gray export's composite is not at the output size".into());
        }
        let format = request.format;
        let (mut side, carried, outcome) = crate::doc_color::image_sidecar_with_policy(
            self.profile(),
            self.metadata(),
            self.resolution(),
            format,
            request.embed_profile,
            request.strip_metadata,
            (w, h),
            &request.metadata,
        );
        // The sidecar decided WHETHER a profile is embedded (and reported
        // it); the Gray profile's bytes are what is embedded, not the twin's.
        if side.icc.is_some() {
            side.icc = Some(policy.bytes());
        }
        // A TIFF carries the paths in its 8BIM run (`tiff_paths`).
        if let Some(paths) = self.tiff_path_run().filter(|_| format == Format::Tiff) {
            crate::tiff_paths::attach(&mut side, paths);
        }
        let bytes = if request.bit_depth == 16 {
            let (samples, alpha) = gray16_samples(prepared, job)?;
            // The encode is the last stage; its codec polls as it writes.
            job.report(0.9, 1)?;
            crate::gray_encode::encode_gray16(&samples, alpha, (w, h), format, &side, job)?
        } else {
            let reduced = prepared.quantize_with_context(request.dither, job)?;
            job.check()?;
            if format == Format::Jpeg {
                let flat = crate::dr_image::composite_over_white(&reduced);
                drop(reduced);
                let samples = gray8_samples(flat.as_raw(), 3, false, job)?;
                drop(flat);
                job.report(0.9, 1)?;
                crate::gray_encode::encode_gray8(
                    &samples,
                    false,
                    (w, h),
                    format,
                    request.jpeg_quality,
                    &side,
                    job,
                )?
            } else {
                let alpha = transparent8(&reduced);
                let samples = gray8_samples(reduced.as_raw(), 4, alpha, job)?;
                drop(reduced);
                job.report(0.9, 1)?;
                crate::gray_encode::encode_gray8(
                    &samples,
                    alpha,
                    (w, h),
                    format,
                    request.jpeg_quality,
                    &side,
                    job,
                )?
            }
        };
        job.report(1.0, 5)?;
        ExportResult::gray_kept(
            bytes,
            (w, h),
            carried,
            request.bit_depth,
            request,
            policy.name().to_string(),
            outcome,
        )
    }
}

/// R (and alpha, when some pixel is not opaque) of a u16 composite.
fn gray16_samples(image: &PrecisionImage, job: JobContext<'_>) -> Result<(Vec<u16>, bool), String> {
    let (w, h) = image.dimensions();
    let not_rgba16 = || "a kept-gray export requires RGBA16 UNORM storage".to_string();
    let mut alpha = false;
    for y in 0..h {
        for (_, run) in image.row_segments(y, 0, w) {
            let PrecisionRun::Rgba16(run) = run else {
                return Err(not_rgba16());
            };
            alpha |= has_transparency(run);
        }
        if alpha {
            break;
        }
    }
    let per = if alpha { 2 } else { 1 };
    let length = w as usize * h as usize * per;
    let mut samples = reserved_vec(length)?;
    samples.resize(length, 0);
    let mut at = 0;
    for y in 0..h {
        for (_, run) in image.row_segments(y, 0, w) {
            let PrecisionRun::Rgba16(run) = run else {
                return Err(not_rgba16());
            };
            let end = at + run.len() * per;
            blood::gray_samples16(run.as_flattened(), alpha, &mut samples[at..end]);
            at = end;
        }
        job.every(y as usize * w as usize)?;
    }
    Ok((samples, alpha))
}
