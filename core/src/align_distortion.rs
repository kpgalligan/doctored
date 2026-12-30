//! Auto-Align Layers' Geometric Distortion (phase 2b-4): one radial
//! coefficient fitted from patch matches in the registered overlaps of a
//! stack, and the refined maps between the corrected frames. Plain numbers
//! only; the adapters are `doc_align_distortion` (both depths), which read
//! each layer's linear light through a closure, and the reprojection applies
//! the coefficient through `align_projection` (`lens_model::radial_map`, Lens
//! Correction's own radial map).
//!
//! THE MODEL (take2's D re-read, `scripts/photoshop-probe/
//! panorama_lens_reread.py`: three frames of one lens, one correction each).
//! ONE coefficient `k` for the stack. A frame's lens is centred on its rect,
//! c = the rect's centre, normalised by R = max(w, h) / 2 (Lens Correction's
//! normalisation, `lens_frame`), and a layer pixel p is the SOURCE of the
//! corrected point u: p = `radial_map(c, R, u, [k, 0, 0], 1)`, so u =
//! `radial_unmap(c, R, p, [k, 0, 0])`. Negative k is barrel distortion
//! (straight lines bow outward), positive k pincushion.
//!
//! The numbers are `blood/align_distortion.blood`'s. Rust keeps the walk over the candidates, because each
//! reads the document's layers through a closure (`align_distortion_match`), and the match list.
//!
//! THE MATCHES. Each later frame i pairs with its anchor a (the reference or
//! the neighbour the host chained it to) through A = H_a⁻¹·H_i, the maps
//! taking a layer's canvas point to the reference's (`align_vignette`'s
//! overlap probe and helpers). A grid over the part of frame i the probe
//! finds inside frame a, inset by (PATCH + SEARCH + 1)·s so every patch and
//! search window can lie inside frame i, is spaced so the pairs share
//! [`MAX_MATCHES`] in proportion to their overlap area; s = [`step`] of frame
//! i. A patch samples the luminance Y (the mean of the linear channels) of
//! frame i at steps of s, 15 × 15 samples, read once into a buffer, warped by
//! the prediction's local Jacobian (`align_distortion_match`); one whose
//! standard deviation is below `MIN_CONTRAST` is skipped. Level 1 searches
//! frame a at steps of s within ±[`SEARCH`] steps around the prediction, by
//! normalised cross-correlation (NCC) over one buffered window; level 2
//! searches at step 1 within ±s of level 1's best, over a second buffered
//! window ([`refine_bytes`]); a parabola through the peak's two neighbours on
//! each axis gives the sub-pixel position. A match is kept when both peaks
//! are interior (neither on its search's edge, every neighbour scored) and
//! its NCC is at least `MIN_CORRELATION`.
//!
//! TWO PASSES. Pass 1 predicts through A, the host's lens-free maps; a lens
//! moves a frame's edge by more than the ±8-step search (k −0.05 moves a
//! 600 px frame's edge midpoint 16 px), so pass 1's matches cluster where
//! the lens moved little. Pass 2 matches the same grid again, predicted
//! through pass 1's coefficient and corrected maps (undistort, map,
//! distort), so it reaches the whole overlap; its answer is the fit's. Pass
//! 1's matches are dropped before pass 2's are made, so the scratch is one
//! pass's.
//!
//! THE FIT (each pass). Each pair's homography is fitted to its corrected
//! matches (raw at k = 0 in pass 1, at pass 1's k in pass 2), and a match
//! farther from it than 4 × the pair's median residual + s px is dropped (a
//! repeated texture's wrong peak); after the grid below, the same cut runs
//! once more at the grid's best k, because at k = 0 the lens itself
//! inflates the median and lets wrong peaks a lens's width away through. A
//! pair under `MIN_PAIR_MATCHES` before or after a cut refuses
//! [`TOO_LITTLE_OVERLAP`]. For a coefficient k
//! both points of every match are undistorted, each with its own frame's c
//! and R, each pair's homography P is fitted to the corrected points by a
//! Hartley-normalised DLT with h33 = 1 (8 × 8 normal equations), and the
//! objective is Σ|P(u_i) − u_a|². A k at which [`folds`] holds for either
//! frame of a pair, or at which any kept match has no corrected point,
//! scores +∞. k is the best of 41 evenly spaced values over
//! `COEFFICIENT_RANGE` (searched again after the second cut), refined by
//! 40 golden-section steps between that value's neighbours
//! (`align_vignette`'s pattern). The maps compose along
//! the anchors: maps[0] = I, maps[i] = maps[a]·P_i, each a frame's corrected
//! canvas point to the reference's corrected point; `residual` is the RMS
//! transfer error, in pixels, at k.
//!
//! WHY THE NUMBERS:
//! - `COEFFICIENT_RANGE` ±0.25: at R = max(w, h)/2 a 3:2 frame's corner is
//!   at r² 1.44, where 0.25 moves the corner by more than a third of R: far
//!   past any camera lens, and past it [`folds`] refuses anyway.
//! - [`MAX_MATCHES`] 4096: each match is two points, so a few thousand pin a
//!   one-parameter radial curve and 8-parameter homographies far below a
//!   pixel, while the search stays a fraction of a second at 24 MP.
//! - `MIN_PAIR_MATCHES` 24: three times the eight unknowns of the pair's
//!   homography, so the coefficient is not absorbed by a pair that fits any
//!   map exactly.
//! - [`PATCH`] 7 (15 × 15 samples) and [`SEARCH`] 8 steps: a patch of 225
//!   samples gives an NCC whose noise is far below the 0.9 cut on textured
//!   content, and ±8 steps covers the host's registration error (a few
//!   pixels at s = 1) with room for the lens's own displacement.
//! - `MIN_CORRELATION` 0.9 (NCC): a true match of the same lens's pixels
//!   correlates above 0.95 even under a few percent of local scale; 0.9
//!   keeps those and drops repeated or flat content.
//! - `MIN_CONTRAST` 0.004 (std of linear Y): about one 8-bit code in the
//!   mid-tones; below it the patch is flat and its NCC is noise.
//! - [`step`] max(w, h)/600: the patch and the search scale with the frame,
//!   so a 24 MP frame searches the same share of itself as a 600 px one.
use crate::align_distortion_match::{match_one, Buffers, Prediction, PATCH_SCRATCH_BYTES};
use crate::align_vignette::{placed, Frame, VignetteFrame};
use crate::blood::{self, DONE};
use crate::job_control::{JobContext, CANCELLED};
use crate::puppet_mesh::Rect;

/// Every pair's candidate points together; see the module doc.
pub(crate) const MAX_MATCHES: usize = 4096;
/// A patch's half side, in steps: 15 × 15 samples; see the module doc.
pub(crate) const PATCH: i64 = 7;
/// Level 1's search, ± steps around the map's prediction; see the module doc.
pub(crate) const SEARCH: i64 = 8;

/// The refusal when a pair keeps fewer than `MIN_PAIR_MATCHES` matches.
pub const TOO_LITTLE_OVERLAP: &str = "Geometric distortion found too little overlap \
     between the layers to measure the distortion. Nothing was changed.";
/// `blood/align_distortion.blood`'s status for it.
const TOO_LITTLE: i32 = 3;

/// One kept match: its pair, the two raw canvas points (frame i's, its
/// anchor's), and the corrected points the objective writes for each k.
#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct Match {
    pair: u64,
    from: [f64; 2],
    to: [f64; 2],
    from_u: [f64; 2],
    to_u: [f64; 2],
}

/// The fit's scratch at its largest: [`MAX_MATCHES`] match records, one
/// patch and one level-1 window of f64 (`align_distortion_match`'s
/// [`PATCH_SCRATCH_BYTES`]). Level 2's window grows with the step and is
/// [`refine_bytes`].
pub(crate) const FIT_SCRATCH_BYTES: u64 =
    MAX_MATCHES as u64 * std::mem::size_of::<Match>() as u64 + PATCH_SCRATCH_BYTES;

/// Level 2's buffered window for a frame of step `step`: (16·s + 1)² f64
/// (the patch's 15 samples at step s, searched ±s at step 1).
pub(crate) fn refine_bytes(step: i64) -> u64 {
    let side = (2 * PATCH + 2) as u64 * step.max(1) as u64 + 1;
    side.saturating_mul(side).saturating_mul(8)
}

/// A frame's patch step: max(1, round(max(w, h) / 600)); see the module doc.
pub fn step(rect: Rect) -> i64 {
    let mut out = 0;
    blood::distortion_step(&[rect.into()], &mut out);
    out
}

/// Whether the coefficient `k` folds the frame at `rect`: `radial_folds` at
/// the corner's normalised radius, or a corner with no corrected point (for
/// k < 0 that is k < −4/(27·r_c²), tighter than `radial_folds`). The one fold
/// test: `project_layer`'s refusal and the fit's +∞. k = 0 never folds.
pub fn folds(rect: Rect, k: f64) -> bool {
    let mut out = false;
    blood::distortion_folds(&[rect.into()], k, &mut out);
    out
}

/// The fitted distortion: `coefficient` is k, `maps` each frame's corrected
/// canvas point to the reference's (row-major, m[8] = 1), `matches` the kept
/// matches and `residual` the RMS transfer error in pixels at k.
#[derive(Clone, Debug)]
pub struct DistortionFit {
    pub coefficient: f64,
    pub maps: Vec<[f64; 9]>,
    pub matches: u64,
    pub residual: f64,
}

/// One pair's candidate grid over frame `i`'s inset overlap with its anchor.
#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(crate) struct PairGrid {
    pub(crate) i: usize,
    pub(crate) anchor: usize,
    pub(crate) map: [f64; 9],
    pub(crate) step: i64,
    origin: [i64; 2],
    size: [i64; 2],
    count: [usize; 2],
}

/// The fit's state: the frames, the pair grids, the job.
struct Model<'a> {
    frames: &'a [Frame],
    grids: Vec<PairGrid>,
    job: JobContext<'a>,
}

/// One pass's answer: k, each pair's homography between the corrected
/// points, the summed squared transfer error and the matches kept.
struct Solved {
    coefficient: f64,
    pairs: Vec<[f64; 9]>,
    total: f64,
    kept: u64,
}

impl Model<'_> {
    /// Every grid's candidates matched through `predict(pair)`, the
    /// progress reported over `from..to`.
    fn collect(
        &self,
        capacity: usize,
        predict: impl Fn(usize) -> Prediction,
        luminance: &impl Fn(usize, i64, i64) -> Option<f64>,
        (from, to): (f64, f64),
    ) -> Result<Vec<Match>, String> {
        let mut matches: Vec<Match> = Vec::new();
        matches
            .try_reserve_exact(capacity.min(MAX_MATCHES))
            .map_err(|_| "could not allocate the distortion fit".to_string())?;
        let mut buffers = Buffers::new();
        let mut walked = 0usize;
        let walk = capacity.max(1) as f64;
        for (index, grid) in self.grids.iter().enumerate() {
            let [nx, ny] = grid.count;
            let prediction = predict(index);
            for gy in 0..ny {
                let py =
                    grid.origin[1] + ((gy as f64 + 0.5) * grid.size[1] as f64 / ny as f64) as i64;
                for gx in 0..nx {
                    self.job.every(walked)?;
                    walked += 1;
                    if matches.len() == matches.capacity() {
                        break;
                    }
                    let px = grid.origin[0]
                        + ((gx as f64 + 0.5) * grid.size[0] as f64 / nx as f64) as i64;
                    if let Some((from_point, to_point)) = match_one(
                        self.frames,
                        grid,
                        [px, py],
                        &prediction,
                        luminance,
                        &mut buffers,
                    ) {
                        matches.push(Match {
                            pair: index as u64,
                            from: from_point,
                            to: to_point,
                            from_u: from_point,
                            to_u: to_point,
                        });
                    }
                }
                self.job
                    .report(from + (to - from) * walked as f64 / walk, 1)?;
            }
        }
        Ok(matches)
    }

    /// One pass (module doc): the outliers dropped at `start`, the grid, the
    /// outliers dropped again at the grid's best, the grid again, then the
    /// golden-section search between the best value's neighbours.
    fn solve(
        &self,
        start: f64,
        mut matches: Vec<Match>,
        (from, to): (f64, f64),
    ) -> Result<Solved, String> {
        let mut solved = Solved {
            coefficient: 0.0,
            pairs: vec![[0.0; 9]; self.grids.len()],
            total: 0.0,
            kept: 0,
        };
        match blood::distortion_solve(
            self.frames,
            &self.grids,
            start,
            &mut matches,
            from,
            to,
            blood::host(&self.job),
            &mut solved.coefficient,
            &mut solved.pairs,
            &mut solved.total,
            &mut solved.kept,
        ) {
            blood::CANCELLED => return Err(CANCELLED.into()),
            TOO_LITTLE => return Err(TOO_LITTLE_OVERLAP.into()),
            answer => debug_assert_eq!(answer, DONE),
        }
        Ok(solved)
    }
}

/// The fit (module doc). `frames` lists each layer's rect and Vision map
/// (its canvas point to the reference's); `anchors[i]` is the index of the
/// frame frame `i` pairs with, earlier than `i` (anchors[0] is ignored).
/// `linear(frame, x, y)` is frame `frame`'s pixel at canvas pixel (x, y) in
/// linear light, or `None` outside its rect or below full alpha. Refuses
/// [`TOO_LITTLE_OVERLAP`] for a pair under `MIN_PAIR_MATCHES`.
pub(crate) fn fit(
    frames: &[VignetteFrame],
    anchors: &[usize],
    linear: impl Fn(usize, i64, i64) -> Option<[f64; 3]>,
    job: JobContext<'_>,
) -> Result<DistortionFit, String> {
    let n = frames.len();
    if n < 2 || anchors.len() != n || (1..n).any(|i| anchors[i] >= i) {
        return Err(TOO_LITTLE_OVERLAP.into());
    }
    // ---- the grids
    let frames = placed(frames);
    let mut grids = vec![PairGrid::default(); n - 1];
    let mut capacity = 0usize;
    match blood::distortion_grids(
        &frames,
        anchors,
        MAX_MATCHES,
        &mut grids,
        blood::host(&job),
        &mut capacity,
    ) {
        blood::CANCELLED => return Err(CANCELLED.into()),
        TOO_LITTLE => return Err(TOO_LITTLE_OVERLAP.into()),
        answer => debug_assert_eq!(answer, DONE),
    }
    let model = Model {
        frames: &frames,
        grids,
        job,
    };
    let luminance = |frame: usize, x: i64, y: i64| -> Option<f64> {
        linear(frame, x, y).map(|p| (p[0] + p[1] + p[2]) / 3.0)
    };

    // ---- pass 1: predicted by the host's lens-free maps
    let matches = model.collect(
        capacity,
        |pair| Prediction {
            map: model.grids[pair].map,
            lens: None,
        },
        &luminance,
        (0.0, 0.3),
    )?;
    let first = model.solve(0.0, matches, (0.3, 0.5))?;

    // ---- pass 2: predicted through pass 1's lens and corrected maps, so
    // the search reaches the whole overlap however far the lens moved it.
    let k1 = first.coefficient;
    let matches = model.collect(
        capacity,
        |pair| Prediction {
            map: first.pairs[pair],
            lens: Some(k1),
        },
        &luminance,
        (0.5, 0.8),
    )?;
    let solved = model.solve(k1, matches, (0.8, 1.0))?;

    // ---- the maps along the anchors
    let mut maps = vec![[0.0; 9]; n];
    if blood::distortion_chain(&model.grids, &solved.pairs, &mut maps) == TOO_LITTLE {
        return Err(TOO_LITTLE_OVERLAP.into());
    }
    Ok(DistortionFit {
        coefficient: solved.coefficient,
        maps,
        matches: solved.kept,
        residual: (solved.total / solved.kept.max(1) as f64).sqrt(),
    })
}
