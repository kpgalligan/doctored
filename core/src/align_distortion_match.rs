//! Geometric Distortion's patch matcher and homography fit (phase
//! 2b-4), split from `align_distortion` (the master of the model, the
//! objective and the search, whose module doc describes the matches): the
//! normalised cross-correlation of a luminance patch against a buffered
//! window, the sub-pixel vertex, and the Hartley-normalised DLT. Plain
//! numbers only.
//!
//! THE PATCH is warped by the prediction's local inverse Jacobian (one-pixel
//! forward differences of the prediction), sampled bilinearly in frame i, so
//! it lines up with the anchor's regular grid however the two views differ in
//! local scale (23% at the far edge of take2's ±20° overlaps); the anchor's
//! windows stay unresampled and buffered. A Jacobian whose scale passes
//! `MAX_SHEAR` either way is not a registration and skips the candidate.
//! A level-2 peak with a neighbour whose window left the anchor has no
//! sub-pixel position and is skipped.
//!
//! The numbers are `blood/align_distortion_match.blood`'s, the homography among them. Rust keeps the reads:
//! the patch's taps and the two windows, each filled through the document's closure, a sample a layer does
//! not have as NaN, which every step after it refuses as it refuses an absent one.
use crate::align_distortion::{PairGrid, PATCH, SEARCH};
use crate::align_vignette::Frame;
use crate::blood;

/// A patch's samples per side.
const SIDE: usize = (2 * PATCH + 1) as usize;
/// Level 1's window's samples per side.
const WINDOW: usize = (2 * (PATCH + SEARCH) + 1) as usize;

/// One patch and one level-1 window of f64: the matcher's fixed buffers.
pub(crate) const PATCH_SCRATCH_BYTES: u64 =
    ((SIDE * SIDE + WINDOW * WINDOW) * std::mem::size_of::<f64>()) as u64;

/// Where a pair's frame point lies in its anchor: through `map`, and in pass 2 through both frames'
/// lenses at the coefficient `lens` as well.
pub(crate) struct Prediction {
    pub(crate) map: [f64; 9],
    pub(crate) lens: Option<f64>,
}

/// One candidate before its first read: the pixel's centre in its frame, and the pixel of the
/// anchor its prediction falls in.
#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(crate) struct Candidate {
    centre: [f64; 2],
    base: [i64; 2],
}

/// Where a patch reads one of its samples: the top-left of the four pixels it is bilinear over,
/// and its place between them.
#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(crate) struct Tap {
    corner: [i64; 2],
    t: f64,
    u: f64,
}

/// The matcher's buffers: the patch with its taps and their pixels, level 1's window, level 2's and
/// level 2's scores.
pub(crate) struct Buffers {
    taps: Vec<Tap>,
    read: Vec<[f64; 4]>,
    patch: Vec<f64>,
    window: Vec<f64>,
    refine: Vec<f64>,
    scores: Vec<f64>,
}

impl Buffers {
    pub(crate) fn new() -> Self {
        Self {
            taps: vec![Tap::default(); SIDE * SIDE],
            read: vec![[0.0; 4]; SIDE * SIDE],
            patch: vec![0.0; SIDE * SIDE],
            window: vec![0.0; WINDOW * WINDOW],
            refine: Vec::new(),
            scores: Vec::new(),
        }
    }
}

/// One candidate (`align_distortion`'s module doc): frame `grid.i`'s pixel
/// `[px, py]` matched in frame `grid.anchor` around `prediction`'s image of its
/// centre, the patch at step `grid.step`; the two canvas points, or `None`.
pub(crate) fn match_one(
    frames: &[Frame],
    grid: &PairGrid,
    [px, py]: [i64; 2],
    prediction: &Prediction,
    luminance: &impl Fn(usize, i64, i64) -> Option<f64>,
    buffers: &mut Buffers,
) -> Option<([f64; 2], [f64; 2])> {
    let (anchor, s) = (grid.anchor, grid.step);
    let (mut candidate, mut found) = (Candidate::default(), false);
    blood::match_place(
        frames,
        std::slice::from_ref(grid),
        &prediction.map,
        prediction.lens.as_slice(),
        px,
        py,
        &mut buffers.taps,
        &mut candidate,
        &mut found,
    );
    if !found {
        return None;
    }
    // The patch, read once: frame i sampled along the prediction's inverse
    // Jacobian, so it lines up with the anchor's regular grid.
    for (slot, tap) in buffers.read.iter_mut().zip(&buffers.taps) {
        let [x, y] = tap.corner;
        let at = |dx: i64, dy: i64| luminance(grid.i, x + dx, y + dy);
        *slot = [at(0, 0)?, at(1, 0)?, at(0, 1)?, at(1, 1)?];
    }
    let mut norm = 0.0;
    let patch = &mut buffers.patch;
    blood::match_weigh(&buffers.taps, &buffers.read, patch, &mut norm, &mut found);
    if !found {
        return None;
    }

    // Level 1: steps of s around the prediction.
    let [bx, by] = candidate.base;
    let reach = PATCH + SEARCH;
    for (k, slot) in buffers.window.iter_mut().enumerate() {
        let ty = (k / WINDOW) as i64 - reach;
        let tx = (k % WINDOW) as i64 - reach;
        *slot = luminance(anchor, bx + tx * s, by + ty * s).unwrap_or(f64::NAN);
    }
    let mut best = [0; 2];
    blood::match_coarse(patch, norm, &buffers.window, &mut best, &mut found);
    if !found {
        return None;
    }

    // Level 2: step 1 within ±s of level 1's best.
    let (cx, cy) = (bx + best[0] * s, by + best[1] * s);
    let half = (PATCH + 1) * s;
    let side = ((2 * PATCH + 2) * s + 1) as usize;
    buffers.refine.clear();
    buffers.refine.resize(side * side, 0.0);
    for (k, slot) in buffers.refine.iter_mut().enumerate() {
        let ty = (k / side) as i64 - half;
        let tx = (k % side) as i64 - half;
        *slot = luminance(anchor, cx + tx, cy + ty).unwrap_or(f64::NAN);
    }
    let span = (2 * s + 1) as usize;
    let scores = &mut buffers.scores;
    scores.clear();
    scores.resize(span * span, f64::NAN);
    let mut to = [0.0; 2];
    let refine = &buffers.refine;
    blood::match_fine(
        patch,
        norm,
        refine,
        s,
        &[cx, cy],
        scores,
        &mut to,
        &mut found,
    );
    found.then_some((candidate.centre, to))
}
