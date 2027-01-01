//! Flat Lab TIFFs as Lab Color documents (#1 Lab phase 3a): which TIFFs
//! open as one ([`lab_source_at`], header work only) and the open itself
//! ([`PrecisionDocument::open_lab`]). `gray_io` is the template.
//!
//! # Which files
//!
//! A classic TIFF (`II` or `MM`, never BigTIFF) whose first directory is
//! PhotometricInterpretation 8 (CIELab, TIFF 6.0 §23) or 9 (ICCLab, TIFF
//! Technote 4) stored as a SHORT, chunky (PlanarConfiguration absent or 1),
//! SamplesPerPixel 3, or 4 with ExtraSamples 1 (an associated alpha) or 2
//! (an unassociated one), BitsPerSample 8 or 16 on every sample,
//! SampleFormat absent, all 1, or (CIELab, whose a\*/b\* are signed)
//! [1, 2, 2] or [1, 2, 2, 1], and Compression none, LZW, Deflate or
//! PackBits. Every other file — a planar Lab TIFF among them — answers
//! `None` and keeps today's path.
//!
//! # The open
//!
//! The `tiff` crate decodes Photometric 2 (RGB) only among these, so the
//! file is decoded through an [`Overlay`] reader that presents
//! Photometric 2 and SampleFormat 1 in the directory's own value bytes —
//! no copy of the file — and the raw samples come back unsigned. Each one
//! becomes the document's code through `storage_code` (`blood/lab_encode.blood`): CIELab
//! (measured against Photoshop by phase 3a's take) or ICCLab (declared from
//! the published spec, not measured against Photoshop); alpha is the 8-bit
//! code ×257 or the 16-bit value.
//!
//! An associated alpha's colour is stored multiplied by alpha in its OFFSET
//! form: L as stored, and a\*/b\* as unsigned samples whose midpoint is
//! a\* = 0 — a CIELab a\*/b\* XOR the half code (the signed sample plus 128
//! at 8 bits, plus 32768 at 16), an ICCLab one as stored. Before the code
//! mapping each colour sample is put in that form, divided by its alpha at
//! the file's own depth through `unpremultiply` (`round(v · max / a)`
//! capped at `max`, so an 8-bit file's straight sample is what is widened)
//! and put back. A pixel at alpha 0 has no recoverable colour: it reads
//! code 0 on every channel, as
//! the RGB, Gray and CMYK opens read 0. Photoshop 26.10.0's per-layer
//! CIELab TIFFs premultiply that offset form (`lab_psd_photoshop.rs`,
//! `associated`), and its flat 16-bit Lab TIFFs saved with transparency
//! carry such an alpha (`tiff_little_endian_modes`); ICCLab's form is
//! declared by the same rule, not measured. Resolution, metadata and the EXIF
//! orientation are applied as `gray_io::open_gray` applies them, and the
//! paths are read from the 8BIM run (`tiff_paths`). The plan
//! is [`open_scratch`]: the Lab open's own measured charge
//! (`lab_limits::OPEN_BYTES_PER_PIXEL`, phase 3b) plus the wider decoded
//! samples. A multipage TIFF whose first image is page 1 opens each page
//! that matches page 1 as a hidden layer "Page n", as `open_gray` does.
//!
//! The header's rule, the samples and the plan are Blood's (`blood/lab_tiff_read.blood`).

use std::sync::Arc;

use tiff::decoder::{Decoder as TiffDecoder, DecodingResult};

use crate::blood;
use crate::blood_host::{reading, refusable};
use crate::flat_open::Patch;
use crate::job_control::{DrJobControl, JobContext};
use crate::lab_document::{LabDepth, LabPolicy};
use crate::precision_document::PrecisionDocument;
use crate::precision_image::{admit, PrecisionImage};
use crate::tiff_directory::{bytes_reader, file_reader, Overlay};
use crate::tile_store::TilePlane;

/// `dr_path_lab_source`'s answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LabSource {
    Tiff = 1,
}

/// A flat Lab TIFF's facts ([`lab_source_at`]) and the patches its decoder is shown, `patch_count` of them (`Facts` in
/// `blood/lab_tiff_read.blood`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct FileFacts {
    pub(crate) patches: [Patch; 3],
    pub(crate) patch_count: usize,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) bits: u32,
    /// The place of a `LabFileEncoding`.
    pub(crate) encoding: u32,
    pub(crate) alpha: u32,
    /// The alpha is ExtraSamples 1: the colour is stored multiplied by it
    /// (module doc).
    pub(crate) associated: u32,
}

/// The ONE header walk. `read(offset, length)` returns exactly `length`
/// bytes of the file or `None`; it is asked only for the header, the first
/// directory and its out-of-line SHORT arrays (`tiff_directory`).
pub(crate) fn walk(read: &mut dyn FnMut(u64, usize) -> Option<Vec<u8>>) -> Option<FileFacts> {
    let (mut facts, mut found) = ([FileFacts::default()], false);
    reading(read, |context| {
        blood::lab_tiff_facts(&mut facts, &mut found, context)
    });
    let [facts] = facts;
    found.then_some(facts)
}

/// Which flat Lab TIFF the file at `path` is (module doc), header work
/// only; `None` for every other file. `Err` only when the file cannot be
/// opened.
pub(crate) fn lab_source_at(path: &str) -> Result<Option<FileFacts>, String> {
    Ok(walk(&mut file_reader(path)?))
}

/// The admitted plan of opening a Lab TIFF of these facts from a file of
/// `encoded` bytes: the Lab open's own charge (`lab_limits::OPEN_BYTES_PER_PIXEL`), the file, the bookkeeping and the decoded samples.
pub(crate) fn open_plan(tiff: &FileFacts, encoded: u64) -> Result<u64, String> {
    let (per_pixel, mut out) = (crate::lab_limits::OPEN_BYTES_PER_PIXEL, 0);
    refusable(|refusal| blood::lab_tiff_plan(&[*tiff], encoded, per_pixel, &mut out, refusal))?;
    Ok(out)
}

impl PrecisionDocument {
    /// A flat Lab TIFF as a Lab Color document (module doc). `Err` for every
    /// file [`lab_source_at`] does not answer for.
    pub fn open_lab(
        path: &str,
        limit: u64,
        other: u64,
        control: Option<&DrJobControl>,
    ) -> Result<Self, String> {
        let _run = control.map(DrJobControl::begin).transpose()?;
        let job = control.map_or(JobContext::NONE, JobContext::new);
        let mut bytes = crate::precision_codec::read_regular(path, limit, other, job)?;
        // A multipage TIFF whose first image is page 1 opens every page that
        // matches it (`doc_tiff_pages`).
        let pages = crate::tiff_pages::read(&bytes)
            .filter(crate::tiff_pages::Pages::first_image_is_page_one);
        let document = match pages {
            Some(pages) => {
                Self::stack_tiff_pages(&mut bytes, &pages, path, other, |page, other, _| {
                    Self::open_lab_bytes(page, path, limit, other, job)
                })?
            }
            None => Self::open_lab_bytes(&bytes, path, limit, other, job)?,
        };
        job.report(1.0, 5)?;
        Ok(document)
    }

    /// [`Self::open_lab`] of one file's bytes already read: a one-image
    /// file, or one page of a multipage TIFF made the file's only page
    /// (`tiff_pages::with_page`).
    fn open_lab_bytes(
        bytes: &[u8],
        path: &str,
        limit: u64,
        other: u64,
        job: JobContext<'_>,
    ) -> Result<Self, String> {
        let fail = |what: String| format!("failed to decode {path}: {what}");
        let facts = walk(&mut bytes_reader(bytes))
            .ok_or_else(|| fail("the file is not a Lab Color TIFF".into()))?;
        let samples = 3 + facts.alpha as usize;
        let scratch = open_plan(&facts, bytes.len() as u64)?;
        admit(0, scratch, other, limit)?;
        job.reserve(scratch)?;
        let patches = crate::flat_open::overlaid(&facts.patches[..facts.patch_count]);
        let decoder =
            TiffDecoder::new(Overlay::new(bytes, &patches)).map_err(|e| fail(e.to_string()))?;
        let mut decoder = decoder.with_limits(crate::flat_open::decoding_limits(
            facts.width,
            facts.height,
            samples as u64 * u64::from(facts.bits / 8),
        ));
        let stored = decoder.dimensions().map_err(|e| fail(e.to_string()))?;
        if stored != (facts.width, facts.height) {
            return Err(fail("the directory's dimensions disagree".into()));
        }
        job.check()?;
        let codes: Vec<u16> = match decoder.read_image().map_err(|e| fail(e.to_string()))? {
            DecodingResult::U8(mut raw) if facts.bits == 8 => {
                let mut codes = vec![0; raw.len()];
                blood::lab_tiff_codes8(&[facts], &mut raw, &mut codes);
                codes
            }
            DecodingResult::U16(mut raw) if facts.bits == 16 => {
                blood::lab_tiff_codes16(&[facts], &mut raw);
                raw
            }
            _ => return Err(fail("the TIFF's samples are not 8 or 16-bit".into())),
        };
        job.check()?;
        let (sw, sh) = (stored.0 as usize, stored.1 as usize);
        if codes.len() != sw * sh * samples {
            return Err(fail("the sample count differs from the dimensions".into()));
        }
        let (scan, warnings) = crate::metadata::scan_report(bytes);
        let orientation = crate::metadata_tiff::orientation_of_file(bytes)
            .or_else(|| {
                scan.metadata
                    .exif
                    .as_deref()
                    .and_then(crate::metadata_tiff::orientation)
            })
            .map_or(1, |o| o.to_exif());
        let (w, h) = crate::pixel_orientation::dimensions(sw, sh, orientation);
        let plane = TilePlane::<[u16; 4]>::from_rows_with_job(
            w as u32,
            h as u32,
            |y, row| {
                let size = [sw, sh];
                blood::lab_tiff_row(&codes, samples, &size, orientation, y as usize, row);
                job.every(y as usize * w)
            },
            job,
        )?;
        drop(codes);
        let depth = if facts.bits == 16 {
            LabDepth::Sixteen
        } else {
            LabDepth::Eight
        };
        let policy = LabPolicy::for_depth(depth);
        let image = PrecisionImage::from_rgba16_tiles_unseeded(plane, policy.twin().clone())?;
        let quarter = (5..=8).contains(&orientation);
        let resolution = scan
            .resolution
            .map(|r| r.transposed_if(quarter))
            .unwrap_or_default();
        PrecisionDocument::from_image(image, scan.metadata, resolution)?
            .with_import_warnings(warnings)?
            .with_lab(Arc::new(policy))?
            .with_tiff_paths(bytes)
    }
}
