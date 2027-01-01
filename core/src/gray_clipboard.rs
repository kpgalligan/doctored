//! The Grayscale clipboard (#1 phase 4): the Gray payload, its RZCB v5
//! codec, the paste across modes and the one-channel TIFF the pasteboard
//! carries beside it.
//!
//! # The payload
//!
//! [`GrayClipboardPayload`] is an RGB payload (`ClipboardPayload`) holding
//! R = G = B in the Gray profile's twin — exactly what Copy, Copy Merged and
//! Cut read from a Gray document, whose storage is the RGB precision
//! document's (`gray_document`'s module doc) — and the document's Gray
//! policy: the Gray ICC bytes and the declared depth (8, 16 or 32; f32
//! storage exactly at 32).
//!
//! # RZCB v5
//!
//! All little-endian: `b"RZCB"`, u32 version = 5, u8 depth (8, 16 or 32),
//! u32 ICC length (at most `MAX_DRDC_BLOB_LEN`) + the Gray ICC bytes, then
//! ONE complete RZCB v3 stream (`precision_clipboard_codec`'s module doc).
//! The decoder refuses a bad depth, an ICC `GrayPolicy::new` refuses, an
//! inner stream that is not version 3, an inner profile that is not
//! byte-equal to the policy's twin, storage disagreeing with the depth
//! (f32 ⇔ 32) and trailing bytes (the inner stream's own length check);
//! v1 to v4 decode as before (`cmyk_clipboard_codec::AnyClipboardPayload`).
//!
//! # Paste
//!
//! [`paste`] is `ffi_clipboard`'s dispatch whenever the document or the
//! payload is Gray. Between Gray documents the same ICC bytes paste bit for
//! bit; another Gray profile keeps the numbers under Don't Convert (the
//! depth step only, then a relabel) and converts under Convert
//! ([`ClipboardPayload::converted_to_gray`]: the luminance through the
//! source twin, encoded into the destination's). An RGB payload into a Gray
//! document converts by Image ▸ Mode ▸ Grayscale's rule; a CMYK payload
//! goes to ProPhoto RGB first (Mode ▸ Grayscale's CMYK stage), then to Gray.
//! A Gray payload into an RGB document is the RGB paste of its twin pixels
//! (Mode ▸ RGB Color's conversion), and into a CMYK document the RGB → CMYK
//! paste of them. Across modes Don't Convert refuses
//! ([`CROSS_MODE_PRESERVE`]).
//!
//! # Memory
//!
//! A conversion into Gray admits bookkeeping plus the Gray payload and its
//! encoding (`2·payload_bytes`) before allocating; the paste that follows
//! holds them, and before it runs the converting arm admits the insertion and
//! the host's display preparation of the result as a CMYK paste does
//! (`cmyk_clipboard::cmyk_paste_insertion`):
//! `doc_paste_layers::LAYER_PASTE_MARGIN_PER_PIXEL` over the canvas plus four
//! bookkeeping units. `scripts/gray-admission/measure.py`
//! (`paste-rgb-into-gray-16`) holds the sum to ⌈1.25 × the measured peak⌉;
//! the conversion term alone was 0.389 × the measured peak. The
//! pasteboard TIFF admits bookkeeping plus 8 B a window pixel
//! (`copy-gray-16`).
//!
//! # The pasteboard TIFF
//!
//! [`GrayClipboardPayload::gray_tiff`] writes the payload's gray (and its
//! alpha only when some sample is not opaque) as one-channel TIFF, 8 bits
//! (`round(v / 257)`) for a depth-8 policy, else 16, a float payload reduced
//! to 16 bits under its own tone map first, with the Gray ICC verbatim.
//! [`GrayClipboardPayload::from_gray_tiff`] reads such a TIFF from another
//! app (any gray TIFF `gray_io::gray_source` answers for) back as a payload.
//!
//! The stream's own header, the pasteboard TIFF's samples and the charges are Blood's (`blood/gray_clipboard.blood`).

use std::sync::Arc;

use serde_json::Value;

use crate::blood;
use crate::blood_host::refusable;
use crate::cmyk_clipboard_codec::AnyClipboardPayload;
use crate::dr_image::Format;
use crate::gray_document::{GrayDepth, GrayPolicy};
use crate::gray_io::GraySource;
use crate::gray_working::GrayWorkingSpace;
use crate::icc::IccProfile;
use crate::job_control::{DrJobControl, JobContext};
use crate::metadata::Resolution;
use crate::metadata_write::EncodeSidecar;
use crate::precision_clipboard::{ClipboardPayload, PasteProfile, PasteRequest};
use crate::precision_clipboard_codec::{payload_bytes, UNREAD_DEPTH};
use crate::precision_document::PrecisionDocument;
use crate::precision_image::{
    admit, filled, pixel_count, PrecisionImage, PrecisionStorage, BOOKKEEPING_BYTES,
};

/// The Gray payload's version.
pub(crate) const VERSION_GRAY: u32 = 5;
/// Magic, version, depth byte and ICC length word.
const HEADER: usize = 13;

/// The refusal of Don't Convert across colour modes (module doc).
pub(crate) const CROSS_MODE_PRESERVE: &str = "Don't Convert keeps numbers within one colour mode; pixels pasted between Grayscale and another mode are always converted";

/// What `held` samples of `per` bytes are charged with a pipeline's `tables` and bookkeeping (`conversion` in
/// `blood/gray_clipboard.blood`).
pub(crate) fn conversion_scratch(held: u64, per: u64, tables: u64) -> Result<u64, String> {
    let mut out = 0;
    refusable(|refusal| blood::clip_conversion(held, per, tables, &mut out, refusal))?;
    Ok(out)
}

/// `other` with a converted payload's `held` bytes, `times` over.
pub(crate) fn holding(other: u64, held: u64, times: u64) -> Result<u64, String> {
    let mut out = 0;
    refusable(|refusal| blood::clip_holding(other, held, times, &mut out, refusal))?;
    Ok(out)
}

/// The insertion and the host's display preparation of a converted paste's result into `doc`, admitted with `held` (module doc, "Memory"),
/// charged as a CMYK paste charges them.
pub(crate) fn admit_insertion(
    doc: &PrecisionDocument,
    held: u64,
    limit: u64,
) -> Result<(), String> {
    let (w, h) = doc.dimensions();
    let margin = crate::doc_paste_layers::LAYER_PASTE_MARGIN_PER_PIXEL;
    let (pixels, mut insertion) = (pixel_count(w, h)? as u64, 0);
    refusable(|refusal| blood::clip_insertion(pixels, margin, &mut insertion, refusal))?;
    admit(doc.retained_bytes(), insertion, held, limit)
}

/// One Gray clipboard window (module doc).
#[derive(Clone)]
pub(crate) struct GrayClipboardPayload {
    pub(crate) rgb: ClipboardPayload,
    pub(crate) policy: Arc<GrayPolicy>,
}

/// The storage a Gray document of `depth` holds.
fn storage_of(depth: GrayDepth) -> PrecisionStorage {
    if depth == GrayDepth::ThirtyTwo {
        PrecisionStorage::Rgba32Float
    } else {
        PrecisionStorage::Rgba16Unorm
    }
}

impl GrayClipboardPayload {
    /// `rgb` under `policy`. Refuses pixels not in the policy's twin (by
    /// bytes) and storage that disagrees with the depth (f32 ⇔ 32).
    pub(crate) fn new(rgb: ClipboardPayload, policy: Arc<GrayPolicy>) -> Result<Self, String> {
        if rgb.image().profile().bytes() != policy.twin().bytes() {
            return Err(
                "a Grayscale clipboard payload's pixels must be in its Gray profile's twin".into(),
            );
        }
        if rgb.storage() != storage_of(policy.depth()) {
            return Err("a Grayscale clipboard payload's storage does not match its depth".into());
        }
        Ok(Self { rgb, policy })
    }

    /// The RZCB v5 stream (module doc).
    pub(crate) fn encode(&self) -> Result<Vec<u8>, String> {
        let icc = self.policy.bytes();
        let mut header = [0; HEADER];
        let depth = self.policy.depth().bits();
        refusable(|refusal| blood::gray_clip_head_bytes(depth, icc.len(), &mut header, refusal))?;
        // The inner stream is the bulk: prefix it in place rather than copy
        // it into a second buffer.
        let mut out = self.rgb.encode()?;
        out.try_reserve_exact(header.len() + icc.len())
            .map_err(|_| "clipboard payload size overflow")?;
        out.splice(0..0, header.iter().chain(icc.iter()).copied());
        Ok(out)
    }

    /// The RZCB v5 reader (module doc): every refusal before the inner
    /// stream's samples are allocated, which `ClipboardPayload::decode`
    /// admits.
    pub(crate) fn decode(bytes: &[u8], limit: u64, other: u64) -> Result<Self, String> {
        admit(0, BOOKKEEPING_BYTES, other, limit)?;
        let (mut bits, mut inner_at) = (0, 0);
        refusable(|refusal| blood::gray_clip_head(bytes, &mut bits, &mut inner_at, refusal))?;
        let depth = GrayDepth::from_bits(bits).ok_or(UNREAD_DEPTH)?;
        let icc_len = inner_at - HEADER;
        // ICC parsers can materialize sampled curves; 64 times the encoded
        // bytes bounds their parsed state (`ffi_precision_input`'s rule).
        admit(0, BOOKKEEPING_BYTES + icc_len as u64 * 64, other, limit)?;
        let policy = GrayPolicy::new(&bytes[HEADER..inner_at], depth)?;
        let inner = &bytes[inner_at..];
        refusable(|refusal| blood::gray_clip_inner(inner, refusal))?;
        let rgb = ClipboardPayload::decode(inner, limit, other)?;
        Self::new(rgb, Arc::new(policy))
    }

    /// The inner payload's description with `"mode":"gray"`, the version,
    /// the declared depth and the Gray profile's name.
    pub(crate) fn info(&self) -> Value {
        let mut info = self.rgb.info();
        info["version"] = VERSION_GRAY.into();
        info["mode"] = "gray".into();
        info["gray_depth"] = self.policy.depth().bits().into();
        info["gray_profile"] = self.policy.name().into();
        info
    }

    /// The payload's one-channel TIFF (module doc). Admits bookkeeping and
    /// 8 B a window pixel (the samples and the encoding) first; a float
    /// payload's 16-bit staging admits its own conversion.
    pub(crate) fn gray_tiff(&self, limit: u64, other: u64) -> Result<Vec<u8>, String> {
        let (w, h) = self.rgb.dimensions();
        let count = pixel_count(w, h)?;
        let scratch = conversion_scratch(count as u64, 8, 0)?;
        admit(0, scratch, other, limit)?;
        let own = self.rgb.image().profile().clone();
        let staged = self.rgb.converted_with_context(
            PrecisionStorage::Rgba16Unorm,
            &own,
            PasteProfile::Convert,
            limit,
            holding(other, scratch, 1)?,
            JobContext::NONE,
        )?;
        let source = staged.as_ref().unwrap_or(&self.rgb);
        let runs = || {
            source
                .image()
                .runs_rgba16()
                .ok_or("the Grayscale clipboard payload has no 16-bit samples")
        };
        let alpha = runs()?.any(|run| {
            let mut translucent = false;
            blood::gray_clip_translucent(run, &mut translucent);
            translucent
        });
        let channels = if alpha { 2 } else { 1 };
        let side = EncodeSidecar {
            icc: Some(self.policy.bytes()),
            dpi: Some(self.rgb.resolution()),
            ..EncodeSidecar::NONE
        };
        if self.policy.depth() == GrayDepth::Eight {
            let (mut samples, mut at) = (filled(count * channels, 0u8)?, 0);
            for run in runs()? {
                let len = run.len() * channels;
                blood::gray_clip_samples8(run, alpha, &mut samples[at..at + len]);
                at += len;
            }
            crate::gray_encode::encode_gray8(
                &samples,
                alpha,
                (w, h),
                Format::Tiff,
                0,
                &side,
                JobContext::NONE,
            )
        } else {
            let (mut samples, mut at) = (filled(count * channels, 0u16)?, 0);
            for run in runs()? {
                let len = run.len() * channels;
                blood::gray_samples16(run.as_flattened(), alpha, &mut samples[at..at + len]);
                at += len;
            }
            crate::gray_encode::encode_gray16(
                &samples,
                alpha,
                (w, h),
                Format::Tiff,
                &side,
                JobContext::NONE,
            )
        }
    }

    /// A pasteboard image that is a gray TIFF `gray_io::gray_source` answers
    /// for, as a payload at (0, 0) of its depth (8 or 16); `Ok(None)` for any
    /// other bytes. An embedded Gray ICC is kept, and one `GrayPolicy::new`
    /// refuses is an `Err`, as `open_gray` refuses it; an untagged TIFF is
    /// ASSIGNED `fallback_icc` (when it is a usable Gray profile), else the
    /// working Gray `working`, and the second value is the untagged sentence
    /// naming it. Admitted as a gray open (`gray_io::open_scratch`).
    pub(crate) fn from_gray_tiff(
        bytes: &[u8],
        fallback_icc: Option<&[u8]>,
        working: GrayWorkingSpace,
        limit: u64,
        other: u64,
    ) -> Result<Option<(Self, Option<String>)>, String> {
        if crate::gray_io::gray_source(bytes) != Some(GraySource::Tiff) {
            return Ok(None);
        }
        let icc = crate::codecs::Tiff::open(bytes)
            .ok()
            .and_then(crate::gray_io::tiff_icc)
            .flatten();
        let decoded = crate::gray_io::decode_samples(
            bytes,
            GraySource::Tiff,
            "the clipboard image",
            limit,
            other,
            JobContext::NONE,
        )?;
        let depth = decoded.depth;
        let (policy, assigned) = match icc {
            Some(icc) => (GrayPolicy::new(&icc, depth)?, None),
            None => {
                let policy = match fallback_icc.and_then(|icc| GrayPolicy::new(icc, depth).ok()) {
                    Some(policy) => policy,
                    None => GrayPolicy::for_space(working, depth)?,
                };
                let sentence = crate::gray_io::untagged_sentence(policy.name());
                (policy, Some(sentence))
            }
        };
        let (w, h) = decoded.stored;
        let count = pixel_count(w, h)?;
        let channels = decoded.channels;
        if decoded.samples.len() != count * channels {
            return Err(
                "the clipboard image's sample count differs from its dimensions".to_string(),
            );
        }
        let mut pixels = filled(count, [0u16; 4])?;
        // One row of every sample, as it lies.
        blood::gray_row(&decoded.samples, channels, &[count, 1], 1, 0, &mut pixels);
        drop(decoded);
        let image = PrecisionImage::from_rgba16_decoded(w, h, pixels, policy.twin().clone(), None)?;
        let rgb = ClipboardPayload {
            image,
            offset: (0, 0),
            resolution: Resolution::default(),
            coverage: None,
            byte_origin: depth == GrayDepth::Eight,
            tone_map: None,
            editable: None,
        };
        Ok(Some((Self::new(rgb, Arc::new(policy))?, assigned)))
    }
}

impl ClipboardPayload {
    /// This payload as Gray pixels in `policy`'s twin at its depth (module
    /// doc): the depth step first, in the payload's own profile under
    /// Convert (f32 → u16 under its tone map, u16 → f32 promotion), then
    /// `gray_convert::gray_image` (Image ▸ Mode ▸ Grayscale's rule). Admits
    /// bookkeeping plus the result and its encoding before allocating.
    pub(crate) fn converted_to_gray(
        &self,
        policy: &GrayPolicy,
        limit: u64,
        other: u64,
        job: JobContext<'_>,
    ) -> Result<ClipboardPayload, String> {
        job.check()?;
        let storage = storage_of(policy.depth());
        let own = self.image().profile().clone();
        let staged = self.converted_with_context(
            storage,
            &own,
            PasteProfile::Convert,
            limit,
            other,
            job.range(0.0, 0.3),
        )?;
        let source = staged.as_ref().unwrap_or(self);
        let held = holding(
            other,
            staged.as_ref().map_or(0, ClipboardPayload::payload_bytes),
            1,
        )?;
        let (w, h) = self.dimensions();
        let window = payload_bytes(w, h, storage, self.coverage.is_some());
        let scratch = conversion_scratch(window, 2, 0)?;
        admit(0, scratch, held, limit)?;
        job.reserve(scratch)?;
        let image = crate::gray_convert::gray_image(
            source.image(),
            &own,
            policy,
            false,
            job.range(0.3, 1.0),
        )?;
        let tone_map = (storage == PrecisionStorage::Rgba32Float).then(|| {
            source
                .tone_map()
                .unwrap_or(crate::float_document::ToneMap::Clip)
        });
        Ok(ClipboardPayload {
            image,
            offset: self.offset(),
            resolution: self.resolution(),
            coverage: self.coverage.clone(),
            byte_origin: false,
            tone_map,
            editable: self.editable.clone(),
        })
    }
}

/// The paste whenever `doc` or `payload` is Gray (module doc, "Paste").
pub(crate) fn paste(
    doc: &PrecisionDocument,
    payload: &AnyClipboardPayload,
    request: &PasteRequest,
    limit: u64,
    other: u64,
    control: Option<&DrJobControl>,
) -> Result<PrecisionDocument, String> {
    crate::cmyk_clipboard::paste_request_refusal(request)?;
    let convert = request.profile == PasteProfile::Convert;
    if let Some(policy) = doc.gray_policy() {
        // The conversion takes no job: the RGB paste that follows begins the
        // job control (`ffi_clipboard`'s CMYK → RGB arm).
        let converted = match payload {
            // `ffi_clipboard::dispatch_paste` sends a Lab payload to
            // `lab_clipboard` before this arm.
            AnyClipboardPayload::Lab(_) => {
                return Err("a Lab Color payload pastes through lab_clipboard".into());
            }
            AnyClipboardPayload::Gray(gray)
                if gray.policy.bytes() == policy.bytes() || !convert =>
            {
                return doc.clipboard_paste(&gray.rgb, request, limit, other, control);
            }
            AnyClipboardPayload::Gray(gray) => {
                gray.rgb
                    .converted_to_gray(policy, limit, other, JobContext::NONE)?
            }
            AnyClipboardPayload::Rgb(_) | AnyClipboardPayload::Cmyk(_) if !convert => {
                return Err(CROSS_MODE_PRESERVE.into());
            }
            AnyClipboardPayload::Rgb(rgb) => {
                rgb.converted_to_gray(policy, limit, other, JobContext::NONE)?
            }
            AnyClipboardPayload::Cmyk(cmyk) => {
                let rgb = cmyk.converted_to_rgb(
                    &IccProfile::prophoto_rgb(),
                    PrecisionStorage::Rgba16Unorm,
                    PasteProfile::Convert,
                    limit,
                    other,
                    JobContext::NONE,
                )?;
                let held = holding(other, rgb.payload_bytes(), 1)?;
                rgb.converted_to_gray(policy, limit, held, JobContext::NONE)?
            }
        };
        let held = holding(other, converted.payload_bytes(), 2)?;
        admit_insertion(doc, held, limit)?;
        return doc.clipboard_paste(&converted, request, limit, held, control);
    }
    let AnyClipboardPayload::Gray(gray) = payload else {
        return Err("the Grayscale paste needs a Grayscale document or payload".into());
    };
    if !convert {
        return Err(CROSS_MODE_PRESERVE.into());
    }
    if !doc.is_cmyk() {
        // Mode ▸ RGB Color's conversion: the twin's pixels into the
        // document's profile.
        return doc.clipboard_paste(&gray.rgb, request, limit, other, control);
    }
    let _run = control.map(DrJobControl::begin).transpose()?;
    let job = control.map_or(JobContext::NONE, JobContext::new);
    let policy = doc.require_cmyk_policy("Paste")?.clone();
    let converted = gray.rgb.converted_to_cmyk(
        &policy,
        policy.depth(),
        PasteProfile::Convert,
        limit,
        other,
        job.range(0.0, 0.6),
    )?;
    let held = holding(other, converted.payload_bytes(), 2)?;
    doc.cmyk_clipboard_paste(&converted, request, limit, held, job.range(0.6, 1.0))
}
