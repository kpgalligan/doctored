//! The Rust kernel `blood/inpaint_exemplar.blood` replaced, kept as its oracle: the core's own code as it stood.

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use crate::inpaint_sample_oracle::Sample;
use crate::job_oracle::JobContext;
use crate::patchmatch_oracle::{self as patchmatch, Plane, Sources, PATCH};

const REACH_SHORT_SIDES: usize = 3;

const REACH_MIN: usize = 4 * PATCH;

const DATA_EPSILON: f32 = 1e-3;

const START_EVALUATIONS_PER_TARGET: u64 = 200;

fn luminance<S: Sample, const C: usize>(rgb: &[S], i: usize) -> f32 {
    (0..C).map(|c| rgb[i * C + c].number()).sum::<f32>() / C as f32
}

pub fn exemplar_start<S: Sample, const C: usize>(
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
        compared: std::cell::Cell::new(None),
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

pub fn priority<S: Sample, const C: usize>(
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

pub fn known_distance<S: Sample, const C: usize>(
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

pub struct Copies {
    pub uses: Vec<((i64, i64), (i64, i64))>,
    pub near: Vec<Vec<u32>>,
    /// The variance and the mean squared difference `refuses` last compared.
    pub compared: std::cell::Cell<Option<(f64, f64)>>,
}

impl Copies {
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

    pub fn refuses<S: Sample, const C: usize>(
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
            self.compared.set(Some((variance, mean_square)));
            if mean_square > variance + floor {
                return true;
            }
        }
        false
    }
}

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
