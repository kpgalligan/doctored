//! The Rust kernel `blood/align_distortion.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::align_distortion_match_oracle::{homography, match_one, Buffers};
use crate::align_vignette_oracle::{apply, invert, overlap, product, VignetteFrame};
use crate::job_oracle::JobContext;
use crate::lens_model_oracle::{radial_folds, radial_map, radial_monotone, radial_unmap};
use crate::puppet_mesh_oracle::Rect;

/// The coefficients the fit searches; see the module doc.
pub const COEFFICIENT_RANGE: (f64, f64) = (-0.25, 0.25);
/// Every pair's candidate points together; see the module doc.
pub const MAX_MATCHES: usize = 4096;
/// The fewest kept matches a pair may have; see the module doc.
pub const MIN_PAIR_MATCHES: usize = 24;
/// A patch's half side, in steps: 15 × 15 samples; see the module doc.
pub const PATCH: i64 = 7;
/// Level 1's search, ± steps around the map's prediction; see the module doc.
pub const SEARCH: i64 = 8;
/// The least NCC a kept match has; see the module doc.
pub const MIN_CORRELATION: f64 = 0.9;
/// The least standard deviation of a patch's linear Y; see the module doc.
pub const MIN_CONTRAST: f64 = 0.004;
/// The evenly spaced coefficients tried before the golden-section search.
pub const GRID: usize = 41;
/// The golden-section steps: the 0.025-wide starting bracket shrinks by
/// 0.618 each, so 40 take it below 1e-9.
const GOLDEN_STEPS: usize = 40;

/// The refusal when a pair keeps fewer than [`MIN_PAIR_MATCHES`] matches.
pub const TOO_LITTLE_OVERLAP: &str = "Geometric distortion found too little overlap \
     between the layers to measure the distortion. Nothing was changed.";

/// One kept match: its pair, the two raw canvas points (frame i's, its
/// anchor's), and the corrected points the objective writes for each k.
#[derive(Clone, Copy)]
pub struct Match {
    pub pair: u32,
    pub from: [f64; 2],
    pub to: [f64; 2],
    pub from_u: [f64; 2],
    pub to_u: [f64; 2],
}

/// A frame's patch step: max(1, round(max(w, h) / 600)); see the module doc.
pub fn step(rect: Rect) -> i64 {
    let longer = f64::from(rect.2.max(rect.3));
    ((longer / 600.0).round() as i64).max(1)
}

/// A frame's lens centre and normalising radius: the rect's centre and
/// max(w, h) / 2, in canvas pixels.
pub fn lens_frame(rect: Rect) -> ([f64; 2], f64) {
    let (w, h) = (f64::from(rect.2), f64::from(rect.3));
    (
        [rect.0 as f64 + w / 2.0, rect.1 as f64 + h / 2.0],
        w.max(h) / 2.0,
    )
}

/// Whether the coefficient `k` folds the frame at `rect`: `radial_folds` at
/// the corner's normalised radius, or a corner with no corrected point (for
/// k < 0 that is k < −4/(27·r_c²), tighter than `radial_folds`). The one fold
/// test: `project_layer`'s refusal and the fit's +∞. k = 0 never folds.
pub fn folds(rect: Rect, k: f64) -> bool {
    if k == 0.0 {
        return false;
    }
    let (centre, radius) = lens_frame(rect);
    if !k.is_finite() || radius <= 0.0 {
        return true;
    }
    let (w, h) = (f64::from(rect.2), f64::from(rect.3));
    let corner = w.hypot(h) / 2.0 / radius;
    if radial_folds([k, 0.0, 0.0], corner * corner) {
        return true;
    }
    let (x0, y0) = (rect.0 as f64, rect.1 as f64);
    [[x0, y0], [x0 + w, y0], [x0 + w, y0 + h], [x0, y0 + h]]
        .into_iter()
        .any(|p| radial_unmap(centre, radius, p, [k, 0.0, 0.0]).is_none())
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
pub struct PairGrid {
    pub i: usize,
    pub anchor: usize,
    pub map: [f64; 9],
    pub step: i64,
    pub origin: [i64; 2],
    pub size: [i64; 2],
    pub count: [usize; 2],
}

/// The fit's state: the frames, the pair grids, each frame's lens, the job.
pub struct Model<'a> {
    pub frames: &'a [VignetteFrame],
    pub grids: Vec<PairGrid>,
    pub lenses: Vec<([f64; 2], f64)>,
    pub job: JobContext<'a>,
}

/// Every pair's homography between the corrected points and the summed
/// squared transfer error.
pub type PairFit = (Vec<[f64; 9]>, f64);

/// One pass's answer: k, each pair's homography between the corrected
/// points, the summed squared transfer error and the matches kept.
struct Solved {
    coefficient: f64,
    pairs: Vec<[f64; 9]>,
    total: f64,
    matches: Vec<Match>,
}

impl Model<'_> {
    /// Every grid's candidates matched through `predict(pair, point)`, the
    /// progress reported over `from..to`.
    fn collect(
        &self,
        capacity: usize,
        predict: impl Fn(usize, [f64; 2]) -> Option<[f64; 2]>,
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
            let pair = |p: [f64; 2]| predict(index, p);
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
                        (grid.i, grid.anchor, grid.step),
                        [px, py],
                        &pair,
                        luminance,
                        &mut buffers,
                    ) {
                        matches.push(Match {
                            pair: index as u32,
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

    /// Writes every match's corrected points at k; `false` (+∞) where a
    /// frame folds or a point has no corrected preimage.
    fn correct(&self, k: f64, matches: &mut [Match]) -> Result<bool, String> {
        let frames = self.frames;
        if self
            .grids
            .iter()
            .any(|g| folds(frames[g.i].rect, k) || folds(frames[g.anchor].rect, k))
        {
            return Ok(false);
        }
        let radial = [k, 0.0, 0.0];
        for (index, m) in matches.iter_mut().enumerate() {
            self.job.every(index)?;
            let grid = &self.grids[m.pair as usize];
            let (ci, ri) = self.lenses[grid.i];
            let (ca, ra) = self.lenses[grid.anchor];
            let (Some(u), Some(v)) = (
                radial_unmap(ci, ri, m.from, radial),
                radial_unmap(ca, ra, m.to, radial),
            ) else {
                return Ok(false);
            };
            m.from_u = u;
            m.to_u = v;
        }
        Ok(true)
    }

    /// Every pair's homography at k and the summed squared transfer error,
    /// or `None` (+∞) where the module doc says so.
    fn evaluate(&self, k: f64, matches: &mut [Match]) -> Result<Option<PairFit>, String> {
        if !self.correct(k, matches)? {
            return Ok(None);
        }
        let mut maps = Vec::with_capacity(self.grids.len());
        let mut total = 0.0;
        for index in 0..self.grids.len() {
            let mine = corrected(matches, index);
            let Some(h) = homography(&mine) else {
                return Ok(None);
            };
            for (p, q) in &mine {
                let Some(r) = apply(&h, p[0], p[1]) else {
                    return Ok(None);
                };
                total += (r[0] - q[0]).powi(2) + (r[1] - q[1]).powi(2);
            }
            maps.push(h);
        }
        Ok(total.is_finite().then_some((maps, total)))
    }

    fn objective(&self, k: f64, matches: &mut [Match]) -> Result<f64, String> {
        Ok(self
            .evaluate(k, matches)?
            .map_or(f64::INFINITY, |(_, total)| total))
    }

    /// The outlier pass at k: each pair's homography on its corrected
    /// points, and a match farther from it than 4 × the pair's median
    /// residual + s px dropped; a pair under [`MIN_PAIR_MATCHES`] before or
    /// after refuses.
    fn reject(&self, k: f64, mut matches: Vec<Match>) -> Result<Vec<Match>, String> {
        if !self.correct(k, &mut matches)? {
            return Err(TOO_LITTLE_OVERLAP.into());
        }
        let mut kept: Vec<Match> = Vec::with_capacity(matches.len());
        for (index, grid) in self.grids.iter().enumerate() {
            self.job.check()?;
            let mine = corrected(&matches, index);
            if mine.len() < MIN_PAIR_MATCHES {
                return Err(TOO_LITTLE_OVERLAP.into());
            }
            let h = homography(&mine).ok_or(TOO_LITTLE_OVERLAP)?;
            let residuals: Vec<f64> = mine
                .iter()
                .map(|(p, q)| {
                    apply(&h, p[0], p[1])
                        .map_or(f64::INFINITY, |r| (r[0] - q[0]).hypot(r[1] - q[1]))
                })
                .collect();
            let mut sorted = residuals.clone();
            sorted.sort_by(f64::total_cmp);
            let cut = 4.0 * sorted[sorted.len() / 2] + grid.step as f64;
            let before = kept.len();
            kept.extend(
                matches
                    .iter()
                    .filter(|m| m.pair as usize == index)
                    .zip(&residuals)
                    .filter(|(_, r)| **r <= cut)
                    .map(|(m, _)| *m),
            );
            if kept.len() - before < MIN_PAIR_MATCHES {
                return Err(TOO_LITTLE_OVERLAP.into());
            }
        }
        Ok(kept)
    }

    /// The best of the [`GRID`] values' index, or the refusal when every
    /// value is +∞.
    pub fn search(&self, values: &[f64], matches: &mut [Match]) -> Result<usize, String> {
        let mut scores = Vec::with_capacity(values.len());
        for &value in values {
            scores.push(self.objective(value, matches)?);
        }
        let best = (0..values.len())
            .min_by(|&x, &y| scores[x].total_cmp(&scores[y]))
            .unwrap_or(0);
        if scores[best].is_finite() {
            Ok(best)
        } else {
            Err(TOO_LITTLE_OVERLAP.into())
        }
    }

    /// One pass (module doc): the outliers dropped at `start`, the grid, the
    /// outliers dropped again at the grid's best, the grid again, then the
    /// golden-section search between the best value's neighbours.
    fn solve(
        &self,
        start: f64,
        matches: Vec<Match>,
        (from, to): (f64, f64),
    ) -> Result<Solved, String> {
        let (low, high) = COEFFICIENT_RANGE;
        let values: Vec<f64> = (0..GRID)
            .map(|k| low + (high - low) * k as f64 / (GRID - 1) as f64)
            .collect();
        let mut matches = self.reject(start, matches)?;
        let first = self.search(&values, &mut matches)?;
        let mut matches = self.reject(values[first], matches)?;
        let best = self.search(&values, &mut matches)?;
        self.job.report(from + (to - from) * 0.5, 3)?;
        let (coefficient, (pairs, total)) = self.refine(&values, best, &mut matches)?;
        self.job.report(to, 3)?;
        Ok(Solved {
            coefficient,
            pairs,
            total,
            matches,
        })
    }

    /// The golden-section search between the grid's best value's
    /// neighbours, then the evaluation at its answer (the module doc's
    /// FIT): k and every pair's homography and summed squared error.
    pub fn refine(
        &self,
        values: &[f64],
        best: usize,
        matches: &mut [Match],
    ) -> Result<(f64, PairFit), String> {
        let (mut a, mut b) = (
            values[best.saturating_sub(1)],
            values[(best + 1).min(GRID - 1)],
        );
        let ratio = (5.0_f64.sqrt() - 1.0) / 2.0;
        let (mut c, mut d) = (b - ratio * (b - a), a + ratio * (b - a));
        let (mut ec, mut ed) = (self.objective(c, matches)?, self.objective(d, matches)?);
        for _ in 0..GOLDEN_STEPS {
            if ec < ed {
                b = d;
                d = c;
                ed = ec;
                c = b - ratio * (b - a);
                ec = self.objective(c, matches)?;
            } else {
                a = c;
                c = d;
                ec = ed;
                d = a + ratio * (b - a);
                ed = self.objective(d, matches)?;
            }
        }
        let mut coefficient = (a + b) / 2.0;
        let mut result = self.evaluate(coefficient, matches)?;
        if result.is_none() {
            // The bracket's midpoint can only fail at the range's folding
            // edge; the grid's best is the coefficient then.
            coefficient = values[best];
            result = self.evaluate(coefficient, matches)?;
        }
        Ok((coefficient, result.ok_or(TOO_LITTLE_OVERLAP)?))
    }
}

/// Pair `index`'s corrected points.
fn corrected(matches: &[Match], index: usize) -> Vec<([f64; 2], [f64; 2])> {
    matches
        .iter()
        .filter(|m| m.pair as usize == index)
        .map(|m| (m.from_u, m.to_u))
        .collect()
}

/// The fit (module doc). `frames` lists each layer's rect and Vision map
/// (its canvas point to the reference's); `anchors[i]` is the index of the
/// frame frame `i` pairs with, earlier than `i` (anchors[0] is ignored).
/// `linear(frame, x, y)` is frame `frame`'s pixel at canvas pixel (x, y) in
/// linear light, or `None` outside its rect or below full alpha. Refuses
/// [`TOO_LITTLE_OVERLAP`] for a pair under [`MIN_PAIR_MATCHES`].
pub fn fit(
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
    let mut found = Vec::with_capacity(n - 1);
    for i in 1..n {
        job.check()?;
        let a = anchors[i];
        let inverse = invert(&frames[a].map).ok_or(TOO_LITTLE_OVERLAP)?;
        let map = product(&inverse, &frames[i].map);
        let s = step(frames[i].rect);
        let inset = (PATCH + SEARCH + 1) * s;
        let Some((origin, size, area)) = overlap(frames[i].rect, frames[a].rect, &map) else {
            return Err(TOO_LITTLE_OVERLAP.into());
        };
        let size = [size[0] as i64 - 2 * inset, size[1] as i64 - 2 * inset];
        if size[0] < 1 || size[1] < 1 {
            return Err(TOO_LITTLE_OVERLAP.into());
        }
        let origin = [origin[0] + inset, origin[1] + inset];
        found.push((i, a, map, s, origin, size, area));
    }
    let total: f64 = found.iter().map(|f| f.6).sum();
    let mut grids = Vec::with_capacity(found.len());
    let mut capacity = 0usize;
    for (i, anchor, map, step, origin, size, area) in found {
        let budget = (MAX_MATCHES as f64 * area / total).floor();
        if budget.is_nan() || budget < 1.0 {
            return Err(TOO_LITTLE_OVERLAP.into());
        }
        let (w, h) = (size[0] as f64, size[1] as f64);
        let spacing = (w * h / budget).sqrt().max(1.0);
        let nx = ((w / spacing).floor() as usize).clamp(1, size[0] as usize);
        let ny = ((h / spacing).floor() as usize)
            .clamp(1, size[1] as usize)
            .min((budget as usize / nx).max(1));
        capacity += nx * ny;
        grids.push(PairGrid {
            i,
            anchor,
            map,
            step,
            origin,
            size,
            count: [nx, ny],
        });
    }
    let model = Model {
        frames,
        grids,
        lenses: frames.iter().map(|f| lens_frame(f.rect)).collect(),
        job,
    };
    let luminance = |frame: usize, x: i64, y: i64| -> Option<f64> {
        linear(frame, x, y).map(|p| (p[0] + p[1] + p[2]) / 3.0)
    };

    // ---- pass 1: predicted by the host's lens-free maps
    let matches = model.collect(
        capacity,
        |pair, p| {
            let map = &model.grids[pair].map;
            apply(map, p[0], p[1])
        },
        &luminance,
        (0.0, 0.3),
    )?;
    let first = model.solve(0.0, matches, (0.3, 0.5))?;

    // ---- pass 2: predicted through pass 1's lens and corrected maps, so
    // the search reaches the whole overlap however far the lens moved it.
    let k1 = first.coefficient;
    let maps1 = first.pairs;
    drop(first.matches);
    let radial = [k1, 0.0, 0.0];
    let matches = model.collect(
        capacity,
        |pair, p| {
            let grid = &model.grids[pair];
            let (ci, ri) = model.lenses[grid.i];
            let (ca, ra) = model.lenses[grid.anchor];
            let u = radial_unmap(ci, ri, p, radial)?;
            let v = apply(&maps1[pair], u[0], u[1])?;
            let r2 = ((v[0] - ca[0]) / ra).powi(2) + ((v[1] - ca[1]) / ra).powi(2);
            radial_monotone(r2, radial).then(|| radial_map(ca, ra, v, radial, 1.0))
        },
        &luminance,
        (0.5, 0.8),
    )?;
    let solved = model.solve(k1, matches, (0.8, 1.0))?;

    // ---- the maps along the anchors
    let mut maps = vec![[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]; n];
    for (grid, pair) in model.grids.iter().zip(&solved.pairs) {
        let m = product(&maps[grid.anchor], pair);
        if m[8].is_nan() || m[8].abs() <= 1e-300 {
            return Err(TOO_LITTLE_OVERLAP.into());
        }
        maps[grid.i] = m.map(|v| v / m[8]);
    }
    let count = solved.matches.len() as u64;
    Ok(DistortionFit {
        coefficient: solved.coefficient,
        maps,
        matches: count,
        residual: (solved.total / count.max(1) as f64).sqrt(),
    })
}
