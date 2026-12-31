//! Merge to HDR's pixel math: the exposure-weighted scene-linear merge
//! of 2…16 frames of one scene, the estimate of their relative exposures when
//! no metadata gives them, and the ghost test. Free functions over
//! [`FrameRows`], which hands out one canvas row of one frame at a time as
//! linear light; this module names no document type and `doc_merge_hdr` is the
//! adapter that reads the rows from layers.
//!
//! # The merge
//!
//! A frame's sample at a pixel carries its linear RGB, its `level` (the
//! largest STORED channel over full scale, so one clipped channel is seen
//! before the transfer curve hides it) and its alpha. With `e_i = ev_i −
//! ev_reference` (stops; larger = more light), over the frames with alpha > 0:
//!
//! ```text
//! w_i = alpha_i · weight(level_i) · 2^e_i
//! rgb = Σ w_i · linear_i / 2^e_i  ÷  Σ w_i
//! ```
//!
//! accumulated in f64 and rounded once to f32, so the result is the scene's
//! radiance on the reference frame's scale. `linear_i / 2^e_i` is frame `i`'s
//! own estimate of that radiance. The `2^e_i` in the weight is the
//! photon-noise weight: a frame that collected `2^e` times the light has
//! `2^e` times less variance in that estimate, so the longest exposure that is
//! not clipped decides a shadow and the shortest decides a highlight. Output
//! alpha is the largest frame alpha, and a pixel no frame covers is
//! `[0, 0, 0, 0]`.
//!
//! When `Σ w_i` is 0 no frame is trusted there, and the least bad one is
//! taken alone: where every covering frame is at or above `LEVEL_CLIP`, the
//! SHORTEST exposure (the one closest to not clipping), counted in
//! `all_clipped`; otherwise the LONGEST exposure among the covering frames
//! below `LEVEL_CLIP` (the one with the most signal in a shadow every frame
//! lost), counted in `all_dark`. Ties go to the first listed frame. A sample
//! with a non-finite component is treated as alpha 0, so no NaN or infinity
//! can enter a sum.
//!
//! # The lattice
//!
//! Exposure estimation and the ghost test need statistics of the frames
//! against each other, not every pixel: one pre-pass reads a lattice of rows
//! and columns `stride = ceil(sqrt(w·h / LATTICE_SAMPLES))` apart, starting at
//! 0. At a lattice sample a frame is WELL EXPOSED when its weight is exactly 1
//! and its alpha exactly 1; a sample is JOINT for two frames when both are.
//! `Y` is the mean of the three linear channels.
//!
//! [`estimate_evs`] orders the frames by their median `level` (darkest first:
//! neighbours in that order overlap the most), takes for each neighbouring
//! pair the median of `log2(Y_b / Y_a)` over their joint samples, accumulates
//! along the order and answers relative to frame 0. A pair with fewer than
//! `MIN_PAIR_SAMPLES` joint samples has no estimate, and the answer names it
//! ([`Estimate::Unpaired`]) rather than guessing.
//!
//! # Ghosts
//!
//! With `deghost`, each non-reference frame `i` is measured against the
//! reference over their joint lattice samples: `r = ln Y_i − ln Y_ref − e_i ·
//! ln 2` is 0 for a static pixel and exact EVs, `m_i` is the median of `r`
//! (the frame's constant offset: an EV that is a little wrong, a flicker),
//! `sigma_i = 1.4826 · median |r − m_i|` is the robust noise of a static
//! pixel, and `tau_i = max(DEGHOST_SIGMAS · sigma_i, ln(1 + DEGHOST_FLOOR))`.
//! A frame with fewer than `MIN_PAIR_SAMPLES` joint samples is not judged. In
//! the merge, frame `i` is judged at a pixel only where it and the reference
//! are JOINT there, the population `sigma_i` was measured on; a pixel where
//! any judged frame has `|r − m_i| > tau_i` takes the reference's linear value
//! alone. The residual is centred on `m_i`, so a constant error in a frame's
//! EV moves `m_i` and not the verdict. Outside the joint region nothing is
//! judged: the noise estimate does not hold there.
//!
//! The kernel is Blood's (`blood/merge_hdr.blood`), which has the constants of the weight, the
//! lattice and the ghost test, each with why; its planes and rows are allocated here.

use crate::blood;
use crate::blood_host::Hosted;
use crate::job_control::JobContext;
use crate::precision_image::filled;

/// The fewest frames a merge takes: one frame has nothing to merge with.
pub const MIN_FRAMES: usize = 2;

/// The most frames a merge takes. A bracket of the whole admitted span
/// ([`EV_SPAN_MAX`]) at one-stop steps is 16 frames, and the merge holds one
/// row of every frame at once, so the count is what bounds that buffer.
pub const MAX_FRAMES: usize = 16;

/// The largest distance, in stops, between any frame and the reference. A
/// stored sample is at most 1.0 and the merge divides it by `2^e`, so at 15
/// stops the largest merged value is 2^15 = 32768, inside the float
/// document's ±65504 (`float_document::FLOAT_RANGE_MAX`); one more stop would
/// not be.
pub const EV_SPAN_MAX: f64 = 15.0;

/// One frame's sample at one canvas pixel.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct FrameSample {
    /// Linear-light RGB, straight (not multiplied by alpha).
    pub linear: [f32; 3],
    /// The largest stored channel over full scale, in [0, 1].
    pub level: f32,
    /// Coverage in [0, 1]; 0 where the frame has no pixel.
    pub alpha: f32,
}

/// The frames of one merge on one canvas grid.
pub trait FrameRows {
    /// How many frames there are.
    fn frames(&self) -> usize;
    /// The canvas, `(width, height)`.
    fn size(&self) -> (u32, u32);
    /// Canvas row `y` of `frame` into `out`, whose length is the width. Every
    /// element is written; alpha is 0 where the frame has no pixel.
    fn row(&self, frame: usize, y: u32, out: &mut [FrameSample]);
}

/// The lattice's sample count per frame: positions 0, stride, 2·stride, …
/// along each axis.
fn lattice_count(width: u32, height: u32) -> u64 {
    let mut out = 0;
    blood::merge_lattice_count(width, height, &mut out);
    out
}

/// The planes a lattice of every frame is read into, with the canvas row it is read through: per
/// sample, `Y` where the frame is well exposed (NaN elsewhere) and the level where it covers (NaN
/// elsewhere), frame after frame.
struct Lattice {
    count: usize,
    luma: Vec<f64>,
    level: Vec<f32>,
    line: Vec<FrameSample>,
}

impl Lattice {
    fn of(rows: &dyn FrameRows) -> Result<Self, String> {
        let (width, height) = rows.size();
        let refused = || "merge to hdr lattice exceeds addressable memory".to_string();
        let count = usize::try_from(lattice_count(width, height)).map_err(|_| refused())?;
        let all = count.checked_mul(rows.frames()).ok_or_else(refused)?;
        Ok(Self {
            count,
            luma: filled(all, 0.0)?,
            level: filled(all, 0.0)?,
            line: filled(width as usize, FrameSample::default())?,
        })
    }
}

/// What [`estimate_evs`] found.
#[derive(Debug, PartialEq)]
pub enum Estimate {
    /// One EV per frame, relative to frame 0 (`evs[0]` is 0).
    Evs(Vec<f64>),
    /// Frames `a` and `b`, neighbours in median-level order, have fewer than
    /// `MIN_PAIR_SAMPLES` joint samples, so there is no estimate.
    Unpaired { a: usize, b: usize },
}

/// The frames' relative exposures from their own pixels (module doc, "The
/// lattice"). `Err` only for a cancel or a failed allocation.
pub fn estimate_evs(rows: &dyn FrameRows, job: JobContext<'_>) -> Result<Estimate, String> {
    let (width, height) = rows.size();
    let mut lattice = Lattice::of(rows)?;
    let mut scratch: Vec<f64> = filled(lattice.count, 0.0)?;
    let (mut evs, mut pair) = (vec![0.0; rows.frames()], [0; 2]);
    let host = Hosted::<dyn FrameRows>::new(rows);
    let answer = blood::merge_estimate(
        width,
        height,
        &mut lattice.luma,
        &mut lattice.level,
        &mut lattice.line,
        &mut scratch,
        &mut evs,
        &mut pair,
        host.context(),
        blood::host(&job),
    );
    Ok(match host.settle(answer)? {
        blood::DONE => Estimate::Evs(evs),
        _ => Estimate::Unpaired {
            a: pair[0],
            b: pair[1],
        },
    })
}

/// One frame's ghost test: the median residual, the threshold around
/// it and the robust noise sigma the threshold came from; `judged` is 0 for the reference
/// and for a frame with too few joint samples.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Ghost {
    pub median: f64,
    pub tau: f64,
    pub sigma: f64,
    pub judged: u64,
}

/// How a merge ended at its pixels ([`Merged`] says what each counts).
#[repr(C)]
#[derive(Default)]
pub(crate) struct Counts {
    all_clipped: u64,
    all_dark: u64,
    deghosted: u64,
}

/// A finished merge.
pub struct Merged {
    /// Straight linear RGBA, row-major, canvas-sized.
    pub pixels: Vec<[f32; 4]>,
    /// Pixels where every covering frame was clipped (the shortest exposure
    /// was taken alone).
    pub all_clipped: u64,
    /// Pixels where no frame had weight and at least one was not clipped (the
    /// longest such exposure was taken alone).
    pub all_dark: u64,
    /// Pixels the ghost test gave to the reference alone.
    pub deghosted: u64,
    /// Per frame, the robust noise sigma the ghost test measured (natural log
    /// units); `None` for the reference, an unjudged frame, and every frame
    /// when `deghost` was off.
    pub noise_sigma: Vec<Option<f64>>,
}

/// Each frame's ghost test against the reference (module doc, "Ghosts"), with the lattice it reads.
pub(crate) fn ghost_tests(
    rows: &dyn FrameRows,
    exposure: &[f64],
    reference: usize,
    job: JobContext<'_>,
) -> Result<Vec<Ghost>, String> {
    let (width, height) = rows.size();
    let mut lattice = Lattice::of(rows)?;
    let mut residuals: Vec<f64> = filled(lattice.count, 0.0)?;
    let mut deviations: Vec<f64> = filled(lattice.count, 0.0)?;
    let mut tests = vec![Ghost::default(); exposure.len()];
    let host = Hosted::<dyn FrameRows>::new(rows);
    let answer = blood::merge_ghost_tests(
        width,
        height,
        exposure,
        reference,
        &mut lattice.luma,
        &mut lattice.level,
        &mut lattice.line,
        &mut residuals,
        &mut deviations,
        &mut tests,
        host.context(),
        blood::host(&job),
    );
    host.settle(answer)?;
    Ok(tests)
}

/// The merge of `rows` (module doc). `evs` holds one exposure value per frame
/// in stops and `reference` is the frame whose scale the result is on. `Err`
/// for a count that does not match, a cancel or a failed allocation.
pub fn merge(
    rows: &dyn FrameRows,
    evs: &[f64],
    reference: usize,
    deghost: bool,
    job: JobContext<'_>,
) -> Result<Merged, String> {
    let frames = rows.frames();
    if frames == 0 || evs.len() != frames || reference >= frames {
        return Err(
            "merge to hdr needs one exposure value per frame and a reference among them".into(),
        );
    }
    let (width, height) = rows.size();
    let exposure: Vec<f64> = evs.iter().map(|ev| ev - evs[reference]).collect();
    let tests = if deghost {
        ghost_tests(rows, &exposure, reference, job)?
    } else {
        vec![Ghost::default(); frames]
    };
    let noise_sigma = tests
        .iter()
        .map(|test| (test.judged != 0).then_some(test.sigma))
        .collect();
    let w = width as usize;
    let count = w
        .checked_mul(height as usize)
        .ok_or("merge to hdr canvas exceeds addressable memory")?;
    let mut pixels: Vec<[f32; 4]> = filled(count, [0.0; 4])?;
    let held = frames
        .checked_mul(w)
        .ok_or("merge to hdr row buffer exceeds addressable memory")?;
    let mut buffer: Vec<FrameSample> = filled(held, FrameSample::default())?;
    let mut counts = Counts::default();
    let host = Hosted::<dyn FrameRows>::new(rows);
    let answer = blood::merge_rows(
        width,
        height,
        &exposure,
        reference,
        deghost,
        &tests,
        &mut buffer,
        &mut pixels,
        &mut counts,
        host.context(),
        blood::host(&job),
    );
    host.settle(answer)?;
    Ok(Merged {
        pixels,
        all_clipped: counts.all_clipped,
        all_dark: counts.all_dark,
        deghosted: counts.deghosted,
        noise_sigma,
    })
}

/// The working memory [`merge`] holds beside its output for a `width` ×
/// `height` canvas and `frames` frames: one row of every frame, the lattice's
/// 12 bytes per sample per frame with its one-row read buffer, and the two
/// median work lists. `None` on overflow. [`estimate_evs`] holds less.
pub fn scratch_bytes(width: u32, height: u32, frames: usize) -> Option<u64> {
    let frames = u64::try_from(frames).ok()?;
    let sample = std::mem::size_of::<FrameSample>() as u64;
    let row = u64::from(width).checked_mul(sample)?;
    let lattice = lattice_count(width, height);
    row.checked_mul(frames)?
        .checked_add(row)?
        .checked_add(lattice.checked_mul(12)?.checked_mul(frames)?)?
        .checked_add(lattice.checked_mul(16)?)
}
