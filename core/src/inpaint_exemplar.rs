//! The coarsest level's start in a pyramid deeper than one level: a
//! priority-ordered exemplar fill (Criminisi, Pérez & Toyama, *Region
//! Filling and Object Removal by Exemplar-Based Image Inpainting*, IEEE TIP
//! 2004) with a repeat guard, under a work bound. `inpaint_em::inpaint_plane`
//! calls [`exemplar_start`] where a single-level fill calls
//! `patchmatch::onion_peel`.
//!
//! # Why the coarsest level does not start from the onion peel
//!
//! The coarsest level decides the structure of the whole fill, and the EM
//! iterations after it refine what its start gives them. The onion peel gives
//! each hole pixel the mean of its known neighbours, rim inward, and so no
//! line at all: a line that crosses the hole (a plank seam, an edge, a
//! horizon) came back placed within one coarse pixel at best, 4 to 16 px at
//! full resolution, and a horizon or a coping edge not even that, and the
//! finer levels locked that in. Started from the hidden picture reduced, the
//! same pyramid carried every line to the finest level, so the start was the
//! defect.
//!
//! Here the front (the unfilled hole pixels beside a filled one) is filled in
//! order of `P = C·(D + ε)`. `C`, the confidence, is the patch's filled share,
//! a copied pixel counting at the confidence of the step that copied it. `D`,
//! the data term, is how squarely the patch's strongest isophote (its largest
//! known gradient, turned a quarter) meets the front, over the full scale. A
//! line that meets the hole is extended first, and each step copies the
//! unfilled pixels of the chosen pixel's 7 × 7 patch from the admissible
//! source patch closest over its filled pixels, searched exhaustively within a
//! box around it. Thinning those candidates to a strided list lost the seams:
//! the exhaustive match is what finds the patch that continues a faint coarse
//! line. What the copies leave (a component no front touches, or the rest of
//! the hole after a step that finds no admissible source) is left to
//! `patchmatch::onion_peel_from`.
//!
//! # The repeat guard
//!
//! Unguarded, the start carries whatever edge meets the front, and repeats an
//! exemplar to do it: a fence's top corner at a sign's rim was copied twice
//! down the sign's hole, a stair-step, at every seed, and a knot in a desk's
//! grain was copied into the hole beside the real one. A straight line is
//! continued the same way, by stamping a short exemplar again shifted along
//! itself, so barring every origin near one already used starved the start
//! and lost every line. [`Copies::refuses`] bars a reuse only where it would
//! show: the pixels two copies share land twice, a displacement apart, which
//! is invisible exactly where the picture repeats itself over that
//! displacement, as a straight line or a regular texture does and a corner
//! does not.
//!
//! # The work bound
//!
//! Each step scans every admissible origin in its box, so the start costs up
//! to hole × candidates distances. A fill whose box is its window (a
//! transparent border, a corner-to-corner scratch: `inpaint_em`'s
//! `framing_level`) stops at depth 2 with a coarsest level half the canvas
//! wide and a box that holds every origin, and there the start ran far more
//! distances than the fill's whole search (the figures are at
//! [`START_EVALUATIONS_PER_TARGET`]). So before anything is allocated
//! that bound is held to [`START_EVALUATIONS_PER_TARGET`] times the targets
//! the fill's searched levels are scheduled to search, and past it the level
//! starts from the onion peel as a single-level fill does. Single-level fills
//! never take the start: there it cost up to 85 % more work and gained
//! nothing measured.
//!
//! # Cost
//!
//! Counted, not timed: candidate distance terms, guard terms and the front's
//! priority terms against the same fill's search terms. Over the content-aware
//! test files, 154 of whose 1,405 fills took the start, it came to 0.29 % in
//! aggregate and 5.4 % at worst (an 82 × 72 window at depth 2), and 7.6 % on a
//! spot heal across a horizon at 1820 px. Those fills are all under the bound;
//! a fill over it costs what it did before the start.
//!
//! # Determinism
//!
//! Nothing here is random. The front is a heap ordered by `P` under
//! `f32::total_cmp` and then the lowest window index, the scan visits the box
//! in raster order and keeps the first of equal distances, so the same plane
//! gives the same start.

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use crate::inpaint_sample::Sample;
use crate::job_control::JobContext;
use crate::patchmatch::{self, Plane, Sources, PATCH};

/// The candidate box's half side, in short sides of the coarsest hole's box.
/// A line that crosses the hole is continued from the band it enters by, and
/// three short sides reach across a compact hole and its ring from any front
/// pixel. On a 3000 × 120 band the box cut the start from 10.3 % to 2.4 % of
/// the fill's search with every line oracle unchanged.
const REACH_SHORT_SIDES: usize = 3;

/// The box's least half side: four patches, so a thin hole whose short side
/// is a few coarse pixels still sees more than the band along its rim.
const REACH_MIN: usize = 4 * PATCH;

/// `ε` in `P = C·(D + ε)`, in the data term's units (a fraction of the full
/// scale). Where no isophote meets the front (`D = 0`) the fill still goes by
/// confidence, rim inward, instead of every pixel tying at 0. Measured, a
/// line's steps had `D` of 0.04 to 0.31 and texture's 0.001 to 0.018, so `ε`
/// sits far under every line and reorders only texture and flat front. It is
/// the value every figure here was measured with.
const DATA_EPSILON: f32 = 1e-3;

/// The work bound: the start runs only while its hole × candidates is at most
/// this many times the target-iterations the fill's searched levels are
/// scheduled for. Every start measured on the content-aware tests and the
/// photographs came to 54.3 or less (a spot heal across a horizon at 1820 px),
/// and a 10 px transparent border around a 4000 × 3000 picture to 29,709: let
/// through, that start ran 1.88 billion candidate distances, 2,447 for each
/// target-iteration of the fill's search. 200 is far from both.
const START_EVALUATIONS_PER_TARGET: u64 = 200;

/// The plane's `C` channels at `i`, averaged: the luminance the isophote is
/// taken on.
fn luminance<S: Sample, const C: usize>(rgb: &[S], i: usize) -> f32 {
    (0..C).map(|c| rgb[i * C + c].number()).sum::<f32>() / C as f32
}

/// The start of the coarsest level of a pyramid deeper than one level: every
/// `plane.hole` pixel is given a first colour, from exemplar copies where the
/// work bound admits the start and the onion peel elsewhere (module doc).
///
/// `sources` is the level's admissible origins, `sdf` and `fallback` what the
/// onion peel takes, `search_targets` the hole pixels × EM iterations the
/// fill's searched levels are scheduled for (`inpaint_em`'s
/// `scheduled_search_targets`). Every buffer is sized to this level and
/// dropped on return.
pub(crate) fn exemplar_start<S: Sample, const C: usize>(
    plane: &mut Plane<S, C>,
    sources: &Sources,
    sdf: &[f32],
    fallback: [S; C],
    search_targets: u64,
    control: JobContext<'_>,
) -> Result<(), String> {
    let Some(reach) = admitted_reach(plane, sources, search_targets) else {
        let known = plane.data.clone();
        return patchmatch::onion_peel_from(plane, sdf, fallback, known, control);
    };
    let (w, h, reach) = (plane.w as i64, plane.h as i64, reach as i64);
    let n = plane.w * plane.h;
    let half = (PATCH / 2) as i64;
    let mut filled: Vec<bool> = (0..n).map(|i| plane.data[i] && !plane.hole[i]).collect();
    let mut conf: Vec<f32> = filled.iter().map(|f| if *f { 1.0 } else { 0.0 }).collect();
    let mut remaining = plane.hole.iter().filter(|h| **h).count();
    let mut stamps = vec![0u32; n];
    let mut front = BinaryHeap::new();
    for i in 0..n {
        if let Some((priority, confidence)) = priority(plane, &filled, &conf, i) {
            front.push(Entry {
                priority,
                index: i,
                stamp: 0,
                confidence,
            });
        }
    }
    let mut copies = Copies {
        uses: Vec::new(),
        near: vec![Vec::new(); n],
    };
    while remaining > 0 {
        let Some(entry) = front.pop() else {
            break;
        };
        if entry.stamp != stamps[entry.index] || filled[entry.index] {
            continue;
        }
        control.check()?;
        let target = (
            (entry.index % plane.w) as i64 - half,
            (entry.index / plane.w) as i64 - half,
        );
        let Some(source) = best_source(plane, sources, &filled, &copies, target, reach, control)?
        else {
            break;
        };
        copies.record(source, (source.0 - target.0, source.1 - target.1), (w, h));
        let (px, py) = target;
        for dy in 0..PATCH as i64 {
            for dx in 0..PATCH as i64 {
                let (tx, ty) = (px + dx, py + dy);
                if tx < 0 || ty < 0 || tx >= w || ty >= h {
                    continue;
                }
                let t = (ty * w + tx) as usize;
                if !plane.hole[t] || filled[t] {
                    continue;
                }
                // A source patch is all valid pixels, never hole, so it is
                // not written by its own copy.
                let s = ((source.1 + dy) * w + source.0 + dx) as usize;
                plane.rgb.copy_within(s * C..s * C + C, t * C);
                filled[t] = true;
                conf[t] = entry.confidence;
                remaining -= 1;
            }
        }
        // A pixel's priority reads its patch and that patch's 4-neighbours,
        // so only the hole pixels within `half + 1` of the copied box can
        // have changed (or joined the front). Their older entries go stale.
        let r = half + 1;
        for qy in (py - r).max(0)..=(py + PATCH as i64 - 1 + r).min(h - 1) {
            for qx in (px - r).max(0)..=(px + PATCH as i64 - 1 + r).min(w - 1) {
                let q = (qy * w + qx) as usize;
                if !plane.hole[q] {
                    continue;
                }
                stamps[q] = stamps[q].wrapping_add(1);
                if let Some((priority, confidence)) = priority(plane, &filled, &conf, q) {
                    front.push(Entry {
                        priority,
                        index: q,
                        stamp: stamps[q],
                        confidence,
                    });
                }
            }
        }
    }
    if remaining > 0 {
        patchmatch::onion_peel_from(plane, sdf, fallback, filled, control)?;
    }
    Ok(())
}

/// The work bound (module doc): the candidate box's half side when the start
/// may run, `None` when the level has no hole, no source patch, or more
/// candidate evaluations than [`START_EVALUATIONS_PER_TARGET`] ×
/// `search_targets`. `hole × candidates` bounds the start's evaluations from
/// above while the origin list is unstrided: each step fills at least one
/// pixel and scans at most `candidates` origins. Past `MAX_ORIGINS` the list
/// is thinned while the box scan is not, so the product can undercount, but
/// only on a coarsest level so large that its product is far past the bound.
fn admitted_reach<S: Sample, const C: usize>(
    plane: &Plane<S, C>,
    sources: &Sources,
    search_targets: u64,
) -> Option<usize> {
    let (x0, y0, x1, y1) = plane.hole_box()?;
    let hole = plane.hole.iter().filter(|h| **h).count() as u64;
    let short = (x1 - x0 + 1).min(y1 - y0 + 1);
    let reach = (REACH_SHORT_SIDES * short).max(REACH_MIN);
    let side = 2 * reach as u64 + 1;
    let candidates = (sources.len() as u64).min(side.saturating_mul(side));
    let admitted = !sources.is_empty()
        && hole.saturating_mul(candidates)
            <= START_EVALUATIONS_PER_TARGET.saturating_mul(search_targets);
    admitted.then_some(reach)
}

/// The confidence-weighted priority of hole pixel `i` and its confidence term,
/// or `None` when it is filled or not on the front (no filled 4-neighbour).
fn priority<S: Sample, const C: usize>(
    plane: &Plane<S, C>,
    filled: &[bool],
    conf: &[f32],
    i: usize,
) -> Option<(f32, f32)> {
    if !plane.hole[i] || filled[i] {
        return None;
    }
    let (w, h) = (plane.w as i64, plane.h as i64);
    let at = |x: i64, y: i64| x >= 0 && y >= 0 && x < w && y < h && filled[(y * w + x) as usize];
    let (x, y) = ((i % plane.w) as i64, (i / plane.w) as i64);
    if !(at(x - 1, y) || at(x + 1, y) || at(x, y - 1) || at(x, y + 1)) {
        return None;
    }
    let half = (PATCH / 2) as i64;
    let lum = |x: i64, y: i64| luminance::<S, C>(&plane.rgb, (y * w + x) as usize);
    let mut sum = 0f32;
    // (|g|², gx, gy) of the patch's strongest gradient, taken only where all
    // four neighbours are filled so a central difference never reads the
    // hole's placeholder; the first of equals in dy-then-dx order.
    let mut g = (0f32, 0f32, 0f32);
    for dy in -half..=half {
        for dx in -half..=half {
            let (qx, qy) = (x + dx, y + dy);
            if !at(qx, qy) {
                continue;
            }
            sum += conf[(qy * w + qx) as usize];
            if at(qx - 1, qy) && at(qx + 1, qy) && at(qx, qy - 1) && at(qx, qy + 1) {
                let gx = (lum(qx + 1, qy) - lum(qx - 1, qy)) * 0.5;
                let gy = (lum(qx, qy + 1) - lum(qx, qy - 1)) * 0.5;
                let m = gx * gx + gy * gy;
                if m > g.0 {
                    g = (m, gx, gy);
                }
            }
        }
    }
    let confidence = sum / (PATCH * PATCH) as f32;
    // The front's normal: the central difference of the filled indicator.
    let f = |x: i64, y: i64| if at(x, y) { 1.0f32 } else { 0.0 };
    let (mx, my) = (f(x + 1, y) - f(x - 1, y), f(x, y + 1) - f(x, y - 1));
    let (ix, iy) = (-g.2, g.1);
    let len = (mx * mx + my * my).sqrt();
    let data = if len > 0.0 {
        ((ix * mx + iy * my) / len).abs() / S::FULL
    } else {
        0.0
    };
    Some((confidence * (data + DATA_EPSILON), confidence))
}

/// The admissible origin within `reach` of the target patch's corner
/// `(px, py)` whose patch is closest over the target's filled pixels and that
/// the repeat guard admits, the first of equals in raster order; `None` when
/// none is.
fn best_source<S: Sample, const C: usize>(
    plane: &Plane<S, C>,
    sources: &Sources,
    filled: &[bool],
    copies: &Copies,
    (px, py): (i64, i64),
    reach: i64,
    control: JobContext<'_>,
) -> Result<Option<(i64, i64)>, String> {
    let last = (plane.w as i64 - PATCH as i64, plane.h as i64 - PATCH as i64);
    let mut best: Option<(f64, (i64, i64))> = None;
    for sy in (py - reach).max(0)..=(py + reach).min(last.1) {
        control.check()?;
        for sx in (px - reach).max(0)..=(px + reach).min(last.0) {
            if !sources.contains(sx as i32, sy as i32) {
                continue;
            }
            let limit = best.map_or(f64::INFINITY, |b| b.0);
            let d = known_distance(plane, filled, (px, py), (sx, sy), limit);
            if d < limit && !copies.refuses(plane, (sx, sy), (sx - px, sy - py)) {
                best = Some((d, (sx, sy)));
            }
        }
    }
    Ok(best.map(|b| b.1))
}

/// The SSD between the target patch at `(px, py)` and the complete source
/// patch at `(sx, sy)` over the target's filled pixels inside the window,
/// stopped after the first patch row at which it reaches `limit`. The
/// per-pixel term is `Sample::squared_distance`, the one SSD kernel;
/// `patchmatch_nnf`'s distance compares EVERY pixel of a target, estimate
/// included, which is the search's measure and not a start's.
fn known_distance<S: Sample, const C: usize>(
    plane: &Plane<S, C>,
    filled: &[bool],
    (px, py): (i64, i64),
    (sx, sy): (i64, i64),
    limit: f64,
) -> f64 {
    let (w, h) = (plane.w as i64, plane.h as i64);
    let mut d = 0f64;
    for dy in 0..PATCH as i64 {
        let ty = py + dy;
        if !(0..h).contains(&ty) {
            continue;
        }
        for dx in 0..PATCH as i64 {
            let tx = px + dx;
            if !(0..w).contains(&tx) {
                continue;
            }
            let t = (ty * w + tx) as usize;
            if !filled[t] {
                continue;
            }
            let s = ((sy + dy) * w + sx + dx) as usize;
            d += S::squared_distance(&plane.rgb[t * C..t * C + C], &plane.rgb[s * C..s * C + C]);
        }
        if d >= limit {
            break;
        }
    }
    d
}

/// Every copy the start has made, for the repeat guard.
struct Copies {
    /// Each copy's source origin and offset (source − target).
    uses: Vec<((i64, i64), (i64, i64))>,
    /// Per window position, the ids of the copies whose source patch a patch
    /// with its origin there would overlap (`|Δ|∞ < PATCH`).
    near: Vec<Vec<u32>>,
}

impl Copies {
    /// Logs a copy from `origin` at `offset` in a `w × h` window.
    fn record(&mut self, origin: (i64, i64), offset: (i64, i64), (w, h): (i64, i64)) {
        let id = self.uses.len() as u32;
        self.uses.push((origin, offset));
        let r = PATCH as i64 - 1;
        for oy in (origin.1 - r).max(0)..=(origin.1 + r).min(h - 1) {
            for ox in (origin.0 - r).max(0)..=(origin.0 + r).min(w - 1) {
                self.near[(oy * w + ox) as usize].push(id);
            }
        }
    }

    /// Whether a candidate at `origin`, copying at `offset`, repeats what the
    /// picture does not: for each earlier copy at another offset whose source
    /// patch it overlaps, the pixels both would copy land a displacement
    /// `shift` apart, and each is compared with the pixel `shift` from it in
    /// the picture.
    ///
    /// Only a pixel the fill may sample is compared (real colour, not hole,
    /// permitted by the source mask), so an excluded pixel cannot steer the
    /// guard any more than the search. Where fewer than half of the shared
    /// pixels have one (the displacement lands in the hole, or off the
    /// window), the repeat cannot be judged and the copy is admitted:
    /// refusing there lost the edge (46 %) and the seam (59 %), which are
    /// continued along their own length into the hole.
    fn refuses<S: Sample, const C: usize>(
        &self,
        plane: &Plane<S, C>,
        origin: (i64, i64),
        offset: (i64, i64),
    ) -> bool {
        let (w, h) = (plane.w as i64, plane.h as i64);
        let patch = PATCH as i64;
        // One code of rounding at any depth, so a flat area (variance near 0)
        // does not refuse over its quantization.
        let floor = f64::from(S::FULL / 255.0).powi(2);
        for &id in &self.near[(origin.1 * w + origin.0) as usize] {
            let (used, at) = self.uses[id as usize];
            if at == offset {
                continue;
            }
            let shift = (at.0 - offset.0, at.1 - offset.1);
            let (mut sum, mut squares, mut differences) = (0f64, 0f64, 0f64);
            let (mut count, mut overlap) = (0u32, 0u32);
            for dy in 0..patch {
                for dx in 0..patch {
                    let (qx, qy) = (origin.0 + dx, origin.1 + dy);
                    if qx < used.0 || qy < used.1 || qx >= used.0 + patch || qy >= used.1 + patch {
                        continue;
                    }
                    overlap += 1;
                    let (rx, ry) = (qx + shift.0, qy + shift.1);
                    if rx < 0 || ry < 0 || rx >= w || ry >= h {
                        continue;
                    }
                    let (q, r) = ((qy * w + qx) as usize, (ry * w + rx) as usize);
                    let sampled = plane.data[r]
                        && !plane.hole[r]
                        && plane.eligibility.as_ref().is_none_or(|e| e[r]);
                    if !sampled {
                        continue;
                    }
                    count += 1;
                    for c in 0..C {
                        let a = f64::from(plane.rgb[q * C + c].number());
                        let b = f64::from(plane.rgb[r * C + c].number());
                        sum += a + b;
                        squares += a * a + b * b;
                        differences += (a - b) * (a - b);
                    }
                }
            }
            if 2 * count < overlap {
                continue;
            }
            // Two unrelated samples differ by twice the pooled variance on
            // average and a repeat by its noise alone, so the variance is the
            // midpoint between them. Half and twice it kept every line too;
            // at half, the sign's fence kept a notch.
            let n = f64::from(2 * count * C as u32);
            let variance = squares / n - (sum / n).powi(2);
            let mean_square = differences / f64::from(count * C as u32);
            if mean_square > variance + floor {
                return true;
            }
        }
        false
    }
}

/// A front pixel's place in the heap: the highest priority first, the lowest
/// window index among equals, which is the order a full scan of the front
/// would choose in. `stamp` names the state it was computed in; a later one
/// at the same index makes it stale.
struct Entry {
    priority: f32,
    index: usize,
    stamp: u32,
    confidence: f32,
}

impl Ord for Entry {
    fn cmp(&self, other: &Self) -> Ordering {
        self.priority
            .total_cmp(&other.priority)
            .then(other.index.cmp(&self.index))
    }
}

impl PartialOrd for Entry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Entry {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Entry {}
