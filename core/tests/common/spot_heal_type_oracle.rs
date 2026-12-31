//! The Rust kernel `blood/spot_heal_type.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::inpaint_em_oracle::hole_distance;
use crate::inpaint_sample_oracle::Sample;
use crate::job_oracle::JobContext;
use crate::patchmatch_oracle::Plane;
use crate::rng_oracle::SplitMix64;

const COVERED_THRESHOLD: u8 = 128;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpotHealParams {
    pub band: usize,
    pub tile: usize,
    pub detrend: bool,
}

pub const SHIPPED: SpotHealParams = SpotHealParams {
    band: 4,
    tile: 7,
    detrend: true,
};

const PROXIMITY_COMPARE_BUDGET: u64 = 1 << 27;

pub const PROXIMITY_NO_PATCH: &str = "Proximity Match found no clean patch beside the stroke as large as the stroke itself; use a smaller brush, or the Content-Aware type.";

const TEXTURE_ADMIT_SHARE: f64 = 0.125;

const TEXTURE_ROUNDOFF: f64 = 1e-9;

pub const TEXTURE_NOTHING: &str = "Create Texture has nothing to build a texture from: the pixels under the stroke are transparent in the sampled picture.";

fn grown_region<S: Sample, const C: usize>(
    plane: &Plane<S, C>,
    control: JobContext<'_>,
) -> Result<Vec<u8>, String> {
    let mut region: Vec<u8> = plane
        .hole
        .iter()
        .map(|c| if *c { 255 } else { 0 })
        .collect();
    crate::doc_select_oracle::offset_contour(&mut region, plane.w, plane.h, 1.0, control)?;
    Ok(region)
}

fn coordinates(w: usize, n: usize, keep: impl Fn(usize) -> bool) -> Vec<(i64, i64)> {
    (0..n)
        .filter(|i| keep(*i))
        .map(|i| ((i % w) as i64, (i / w) as i64))
        .collect()
}

type Scored = (f64, i64, i64, i64);

fn better(candidate: Scored, best: Option<Scored>) -> bool {
    match best {
        None => true,
        Some(best) => candidate
            .partial_cmp(&best)
            .is_some_and(|o| o == std::cmp::Ordering::Less),
    }
}

pub fn proximity_match<S: Sample, const C: usize>(
    plane: &Plane<S, C>,
    params: SpotHealParams,
    ring: f32,
    fine_sdf: Option<Vec<f32>>,
    control: JobContext<'_>,
) -> Result<(Vec<S>, Vec<u8>), String> {
    control.check()?;
    let (w, h) = (plane.w, plane.h);
    let n = w * h;
    let region = grown_region(plane, control)?;
    let sdf = match fine_sdf {
        Some(sdf) => sdf,
        None => hole_distance(&plane.hole, w, h, control)?,
    };
    let usable = |i: usize| plane.data[i] && plane.eligibility.as_ref().is_none_or(|e| e[i]);
    let band = params.band as f32;
    let targets = coordinates(w, n, |i| region[i] >= COVERED_THRESHOLD);
    // Outside pixels have a negative distance; the nearest are about -0.5.
    let boundary = coordinates(w, n, |i| {
        !plane.hole[i] && sdf[i] < 0.0 && -sdf[i] <= band && usable(i)
    });
    let at = |x: i64, y: i64| -> Option<usize> {
        (x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h)
            .then(|| y as usize * w + x as usize)
            .filter(|q| usable(*q))
    };
    let pixel = |i: usize| &plane.rgb[i * C..i * C + C];
    let evaluate = |dx: i64, dy: i64| -> Option<Scored> {
        for &(x, y) in &targets {
            at(x + dx, y + dy)?;
        }
        let mut sum = 0f64;
        let mut landed = 0usize;
        for &(x, y) in &boundary {
            if let Some(q) = at(x + dx, y + dy) {
                sum += S::squared_distance(pixel(y as usize * w + x as usize), pixel(q));
                landed += 1;
            }
        }
        if landed * 2 < boundary.len() {
            return None;
        }
        let score = if landed == 0 {
            0.0
        } else {
            sum / landed as f64
        };
        Some((score, dx * dx + dy * dy, dy, dx))
    };

    let radius = ring.max(0.0).ceil() as i64;
    let compares = (targets.len() + boundary.len()).max(1) as u64;
    // The smallest stride whose grid fits the budget; at `2R + 1` the grid is
    // one offset, so the search always ends.
    let stride = (1..=2 * radius + 1)
        .find(|s| {
            let side = (2 * radius / s + 1) as u64;
            side.saturating_mul(side).saturating_mul(compares) <= PROXIMITY_COMPARE_BUDGET
        })
        .unwrap_or(2 * radius + 1);
    let side = 2 * radius / stride + 1;
    let mut best: Option<Scored> = None;
    let mut index = 0usize;
    for ky in 0..side {
        for kx in 0..side {
            control.every(index)?;
            index += 1;
            let (dx, dy) = (-radius + kx * stride, -radius + ky * stride);
            if let Some(scored) = evaluate(dx, dy) {
                if better(scored, best) {
                    best = Some(scored);
                }
            }
        }
    }
    let Some(mut best) = best else {
        return Err(PROXIMITY_NO_PATCH.to_string());
    };
    let mut step = stride;
    while step > 1 {
        step = (step + 1) / 2;
        let (bx, by) = (best.3, best.2);
        for oy in -1..=1 {
            for ox in -1..=1 {
                control.every(index)?;
                index += 1;
                if let Some(scored) = evaluate(bx + ox * step, by + oy * step) {
                    if better(scored, Some(best)) {
                        best = scored;
                    }
                }
            }
        }
    }

    let (dx, dy) = (best.3, best.2);
    let mut source = plane.rgb.clone();
    for (k, &(x, y)) in targets.iter().enumerate() {
        control.every(k)?;
        let p = y as usize * w + x as usize;
        let q = (y + dy) as usize * w + (x + dx) as usize;
        source[p * C..p * C + C].copy_from_slice(&plane.rgb[q * C..q * C + C]);
    }
    Ok((source, region))
}

pub struct Trend<const C: usize> {
    pub mean: [f64; C],
    pub slope_x: [f64; C],
    pub slope_y: [f64; C],
    pub centre: (f64, f64),
}

impl<const C: usize> Trend<C> {
    fn zero() -> Self {
        Trend {
            mean: [0.0; C],
            slope_x: [0.0; C],
            slope_y: [0.0; C],
            centre: (0.0, 0.0),
        }
    }

    pub fn fit<S: Sample>(plane: &Plane<S, C>, pool: &[(i64, i64)]) -> Self {
        let count = pool.len().max(1) as f64;
        let w = plane.w;
        let value = |x: i64, y: i64, c: usize| {
            f64::from(plane.rgb[(y as usize * w + x as usize) * C + c].number())
        };
        let (mut mx, mut my) = (0f64, 0f64);
        let mut mean = [0f64; C];
        for &(x, y) in pool {
            mx += x as f64;
            my += y as f64;
            for (c, m) in mean.iter_mut().enumerate() {
                *m += value(x, y, c);
            }
        }
        mx /= count;
        my /= count;
        for m in &mut mean {
            *m /= count;
        }
        let (mut sxx, mut syy, mut sxy) = (0f64, 0f64, 0f64);
        let mut sxv = [0f64; C];
        let mut syv = [0f64; C];
        for &(x, y) in pool {
            let (u, v) = (x as f64 - mx, y as f64 - my);
            sxx += u * u;
            syy += v * v;
            sxy += u * v;
            for c in 0..C {
                let d = value(x, y, c) - mean[c];
                sxv[c] += u * d;
                syv[c] += v * d;
            }
        }
        let det = sxx * syy - sxy * sxy;
        let mut trend = Trend {
            mean,
            slope_x: [0.0; C],
            slope_y: [0.0; C],
            centre: (mx, my),
        };
        // Relative to the two variances, so the test does not depend on how
        // large the pool is; a collinear pool's determinant is round-off.
        if det > 1e-9 * sxx * syy && det > 0.0 {
            for c in 0..C {
                trend.slope_x[c] = (syy * sxv[c] - sxy * syv[c]) / det;
                trend.slope_y[c] = (sxx * syv[c] - sxy * sxv[c]) / det;
            }
        }
        trend
    }

    fn at(&self, c: usize, x: usize, y: usize) -> f64 {
        self.mean[c]
            + self.slope_x[c] * (x as f64 - self.centre.0)
            + self.slope_y[c] * (y as f64 - self.centre.1)
    }
}

pub fn create_texture<S: Sample, const C: usize>(
    plane: &Plane<S, C>,
    params: SpotHealParams,
    solid: Option<&[bool]>,
    seed: u64,
    fine_sdf: Option<Vec<f32>>,
    control: JobContext<'_>,
) -> Result<(Vec<S>, Vec<u8>), String> {
    control.check()?;
    let (w, h) = (plane.w, plane.h);
    let n = w * h;
    let solid_hole = |i: usize| plane.hole[i] && solid.is_none_or(|s| s[i]);
    let under = coordinates(w, n, solid_hole);
    if under.is_empty() {
        return Err(TEXTURE_NOTHING.to_string());
    }
    let region = grown_region(plane, control)?;
    let sdf = match fine_sdf {
        Some(sdf) => sdf,
        None => hole_distance(&plane.hole, w, h, control)?,
    };
    let usable = |i: usize| plane.data[i] && plane.eligibility.as_ref().is_none_or(|e| e[i]);
    let band = params.band as f32;
    // Outside pixels have a negative distance; the nearest are about -0.5.
    let surround = coordinates(w, n, |i| {
        !plane.hole[i] && sdf[i] < 0.0 && -sdf[i] <= band && usable(i)
    });
    let reference = if surround.is_empty() {
        &under
    } else {
        &surround
    };
    let fit = Trend::fit(plane, reference);
    let zero = Trend::zero();
    let base = if params.detrend { &fit } else { &zero };
    let residual =
        |i: usize, c: usize| f64::from(plane.rgb[i * C + c].number()) - base.at(c, i % w, i / w);
    let (mut low, mut high) = ([f64::INFINITY; C], [f64::NEG_INFINITY; C]);
    let mut magnitude = 0f64;
    for &(x, y) in reference {
        let i = y as usize * w + x as usize;
        for c in 0..C {
            let r = residual(i, c);
            low[c] = low[c].min(r);
            high[c] = high[c].max(r);
            magnitude = magnitude.max(f64::from(plane.rgb[i * C + c].number()).abs());
        }
    }
    let allowance: [f64; C] = std::array::from_fn(|c| {
        (high[c] - low[c]) * TEXTURE_ADMIT_SHARE + magnitude * TEXTURE_ROUNDOFF
    });
    let mut admitted = vec![false; n];
    for &(x, y) in &under {
        let i = y as usize * w + x as usize;
        admitted[i] = (0..C).all(|c| {
            let r = residual(i, c);
            r >= low[c] - allowance[c] && r <= high[c] + allowance[c]
        });
    }
    // A summed-area table of the pool, so whether a block lies wholly in it
    // is four reads whatever its side.
    let mut summed = vec![0u32; (w + 1) * (h + 1)];
    for y in 0..h {
        control.check()?;
        let mut row = 0u32;
        for x in 0..w {
            row += u32::from(admitted[y * w + x]);
            summed[(y + 1) * (w + 1) + x + 1] = summed[y * (w + 1) + x + 1] + row;
        }
    }
    let whole = |x: usize, y: usize, t: usize| {
        let s = |xx: usize, yy: usize| summed[yy * (w + 1) + xx];
        s(x + t, y + t) + s(x, y) - s(x + t, y) - s(x, y + t) == (t * t) as u32
    };
    let blocks_of = |t: usize| -> Result<Vec<(usize, usize)>, String> {
        let mut blocks = Vec::new();
        if t > w || t > h {
            return Ok(blocks);
        }
        for y in 0..=h - t {
            control.check()?;
            for x in 0..=w - t {
                if whole(x, y, t) {
                    blocks.push((x, y));
                }
            }
        }
        Ok(blocks)
    };
    let mut ladder: Vec<usize> = [params.tile.max(1), 5, 3]
        .into_iter()
        .filter(|t| *t <= params.tile.max(1))
        .collect();
    ladder.sort_unstable_by(|a, b| b.cmp(a));
    ladder.dedup();
    let mut chosen = None;
    for t in ladder {
        let blocks = blocks_of(t)?;
        if blocks.len() >= 2 {
            chosen = Some((t, blocks));
            break;
        }
    }
    let (t, blocks) = match chosen {
        Some(chosen) => chosen,
        None => (
            1,
            (0..n)
                .filter(|i| admitted[*i])
                .map(|i| (i % w, i / w))
                .collect(),
        ),
    };

    let mut source = plane.rgb.clone();
    for (i, r) in region.iter().enumerate() {
        control.every(i)?;
        if *r < COVERED_THRESHOLD {
            continue;
        }
        let (x, y) = (i % w, i / w);
        if blocks.is_empty() {
            for c in 0..C {
                source[i * C + c] = S::filtered(fit.at(c, x, y) as f32);
            }
            continue;
        }
        let (tx, ty) = (x / t, y / t);
        let k = SplitMix64::at(seed, tx as u64, ty as u64, t as u64).below(blocks.len());
        let (bx, by) = blocks[k];
        let (qx, qy) = (bx + x - tx * t, by + y - ty * t);
        let q = qy * w + qx;
        for c in 0..C {
            source[i * C + c] = S::filtered((base.at(c, x, y) + residual(q, c)) as f32);
        }
    }
    Ok((source, region))
}
