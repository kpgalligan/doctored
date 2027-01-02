//! OpenEXR: the pure inspect / decode / encode SEAM for the 32-bit float
//! document, over the `exr` crate.
//!
//! # The boundary
//!
//! Like `tiff_float`, this module answers only "can this crate read and
//! write the container exactly". What a sample MEANS — the finite rule, the
//! alpha convention, which primaries become which profile — is `float_io`'s,
//! so samples leave here as the file stores them: RGBA in the file's own
//! primaries, alpha ASSOCIATED (the OpenEXR convention), NaN and infinity
//! counted in [`ExrImage::non_finite`] and passed through unchanged.
//!
//! # What is read
//!
//! The first part that is not deep and has channels named exactly `R`, `G`
//! and `B` (plus `A` when it has one), at its largest resolution level,
//! scanline or tiled, any compression the `exr` crate decodes, HALF, FLOAT or
//! UINT samples widened to f32 (a half widens exactly). The part's DATA
//! window is the image; the DISPLAY window and the data window's position in
//! it are reported in the plan and applied by the caller.
//!
//! Refused by name: a file whose parts are all deep, a file with no part
//! holding R, G and B (grayscale and luminance-chroma files), and a file that
//! mixes a deep part with flat ones — the `exr` crate validates every header
//! before it reads a block and has no deep reader, so the flat part beside a
//! deep one cannot be reached through it. Subsampled channels are refused by
//! the crate itself.
//!
//! # What is written
//!
//! One part, RGBA, ZIP in 16-line scanline blocks, increasing Y, FLOAT or
//! HALF samples, with the `chromaticities` attribute. Increasing line order
//! makes the crate write its blocks in file order, so the bytes are a pure
//! function of the samples.
//!
//! # Why the plan is separate from the decode
//!
//! [`inspect`] reads the headers only and reports what a decode costs
//! ([`ExrPlan::scratch_bytes`]: the RGBA f32 plane this returns plus the
//! crate's block buffers), so a caller admits the allocation before it
//! happens — `tiff_float::inspect` / `decode`'s split.
//!
//! The part that is opened, its plan, the refusals and the calls of the `exr` crate are Blood's (`blood/exr_float.blood`,
//! through `codecs_float`). Here are the pixels' two ends: the plane a decode fills, a run of a row at a time, and the
//! one an encode reads the same way, its halves made by Blood.

use std::io::{Cursor, Seek, Write};

use crate::blood;
use crate::blood_host::refusable;
use crate::cancel_io::{settle, Polled};
use crate::codecs::taken;
use crate::codecs_float::{exr_written, Exr};
use crate::job_control::JobContext;
use crate::precision_image::filled;
use crate::tiff_float::FloatSampleType;

/// xy chromaticities, in this order everywhere: red, green, blue, white.
pub type Chromaticities = [[f32; 2]; 4];

/// True when `bytes` start with the OpenEXR magic number.
pub fn is_exr(bytes: &[u8]) -> bool {
    let mut found = false;
    blood::is_exr(bytes, &mut found);
    found
}

/// What an OpenEXR file's headers say about the part a decode would open.
#[derive(Clone, Debug, PartialEq)]
pub struct ExrPlan {
    /// The opened part's DATA window.
    pub width: u32,
    pub height: u32,
    /// The DISPLAY window's size.
    pub canvas: (u32, u32),
    /// The data window's origin minus the display window's.
    pub offset: (i32, i32),
    /// True when the part has an `A` channel.
    pub alpha: bool,
    /// The opened part's index, and how many parts the file holds.
    pub part: usize,
    pub parts: usize,
    pub part_name: Option<String>,
    /// The `chromaticities` attribute; `None` when the file has none, which
    /// OpenEXR defines as Rec.709 primaries.
    pub chromaticities: Option<Chromaticities>,
    pub pixel_aspect: f32,
    /// The RGBA f32 plane a decode returns plus the codec's working copies.
    pub scratch_bytes: u64,
}

/// One decoded part: `samples` is RGBA as stored (associated alpha), row 0 =
/// top, `A = 1` when the part has no alpha channel.
#[derive(Clone, Debug)]
pub struct ExrImage {
    pub plan: ExrPlan,
    pub samples: Vec<f32>,
    /// How many samples were NaN or infinite. They are in `samples`
    /// unchanged; this is the disclosure, not a repair.
    pub non_finite: u64,
}

/// [`ExrPlan`] as it crosses (`exr_float.Plan`): `part_name` is a buffer handed over, whenever `named` is not 0.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct ExrRecord {
    width: u32,
    height: u32,
    canvas: [u32; 2],
    offset: [i32; 2],
    chromaticities: [[f32; 2]; 4],
    pixel_aspect: f32,
    chromatic: u32,
    alpha: u32,
    named: u32,
    part: usize,
    parts: usize,
    scratch_bytes: u64,
    part_name: doctored_codecs::DrcBytes,
}

/// Header-only inspection. Allocates no pixels.
pub fn inspect(bytes: &[u8], label: &str) -> Result<ExrPlan, String> {
    planned(bytes, label, u64::MAX)
}

fn planned(bytes: &[u8], label: &str, limit: u64) -> Result<ExrPlan, String> {
    let mut plan = [ExrRecord::default()];
    Exr::new(bytes).walked(|exr| {
        refusable(|refusal| {
            blood::exr_plan(exr, bytes, label.as_bytes(), limit, &mut plan, refusal)
        })
    })?;
    let [plan] = plan;
    let name = String::from_utf8(taken(plan.part_name)).unwrap_or_default();
    Ok(ExrPlan {
        width: plan.width,
        height: plan.height,
        canvas: plan.canvas.into(),
        offset: plan.offset.into(),
        alpha: plan.alpha != 0,
        part: plan.part,
        parts: plan.parts,
        part_name: (plan.named != 0).then_some(name),
        chromaticities: (plan.chromatic != 0).then_some(plan.chromaticities),
        pixel_aspect: plan.pixel_aspect,
        scratch_bytes: plan.scratch_bytes,
    })
}

/// Decodes the part [`inspect`] plans, when it costs at most `limit` scratch
/// bytes.
pub fn decode(bytes: &[u8], label: &str, limit: u64) -> Result<ExrImage, String> {
    let plan = planned(bytes, label, limit)?;
    let width = plan.width as usize;
    let mut samples = filled(width * plan.height as usize * 4, 0.0)?;
    let store = |x, y, run: &[[f32; 4]]| {
        // A spoilt tile may say it lies past the picture: what of it is not in the plane is left out.
        let at = (y * width + x) * 4;
        let into = samples.get_mut(at..).unwrap_or_default();
        for (to, from) in into.iter_mut().zip(run.as_flattened()) {
            *to = *from;
        }
    };
    Exr::new(bytes).decoded(store, |exr, runs| {
        let (width, height) = (plan.width, plan.height);
        refusable(|refusal| blood::exr_decode(exr, width, height, label.as_bytes(), runs, refusal))
    })?;
    let mut non_finite = 0;
    blood::non_finite(&samples, &mut non_finite);
    Ok(ExrImage {
        plan,
        samples,
        non_finite,
    })
}

/// Writes `rgba` (`width * height * 4` samples, row 0 = top, stored as they
/// are — the caller has already multiplied by alpha) as a one-part RGBA
/// OpenEXR file: ZIP scanlines, `samples` wide, declaring `chromaticities`.
/// A half sample is the nearest half to its f32 (ties to even).
pub fn encode(
    width: u32,
    height: u32,
    rgba: &[f32],
    samples: FloatSampleType,
    chromaticities: Chromaticities,
) -> Result<Vec<u8>, String> {
    encode_polled(
        width,
        height,
        rgba,
        samples,
        chromaticities,
        JobContext::NONE,
    )
}

/// [`encode`] through `cancel_io::Polled`: the `exr` writer hands each
/// compressed block to the sink as it is finished, so `job` is polled as the
/// file grows; a cancel answers exactly `operation cancelled`.
pub(crate) fn encode_polled(
    width: u32,
    height: u32,
    rgba: &[f32],
    samples: FloatSampleType,
    chromaticities: Chromaticities,
    job: JobContext<'_>,
) -> Result<Vec<u8>, String> {
    refusable(|refusal| blood::exr_encodes(width, height, rgba.len(), refusal))?;
    let mut buffer = Cursor::new(Vec::new());
    let mut out = Polled::new(&mut buffer, job);
    settle(
        job,
        encode_into(&mut out, (width, height), rgba, samples, chromaticities),
    )?;
    Ok(buffer.into_inner())
}

/// The file itself, of samples that are as many as they should be.
pub(crate) fn encode_into(
    out: &mut (impl Write + Seek),
    (width, height): (u32, u32),
    rgba: &[f32],
    samples: FloatSampleType,
    chromaticities: Chromaticities,
) -> Result<(), String> {
    let stride = width as usize;
    let run = |x: usize, y: usize, len: usize| &rgba[(y * stride + x) * 4..][..len];
    let walk = |half| {
        move |runs, sink| {
            let stated = chromaticities.as_flattened();
            refusable(|refusal| blood::exr_encode(width, height, half, stated, runs, sink, refusal))
        }
    };
    let written = match samples {
        FloatSampleType::F32 => exr_written(
            out,
            |x, y, into: &mut [f32]| into.copy_from_slice(run(x, y, into.len())),
            walk(false),
        ),
        FloatSampleType::F16 => exr_written(
            out,
            |x, y, into: &mut [u16]| {
                blood::halves_of(run(x, y, into.len()), into);
            },
            walk(true),
        ),
    };
    written.map(drop)
}
