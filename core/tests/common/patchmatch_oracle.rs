//! The Rust kernel `blood/patchmatch.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::inpaint_sample_oracle::Sample;
use crate::job_oracle::JobContext;

pub const PATCH: usize = 7;
pub const PATCH_AREA: u32 = (PATCH * PATCH) as u32;
pub const MAX_LEVELS: usize = 8;
pub const MAX_ORIGINS: usize = 1_000_000;

pub struct Plane<S = u8, const C: usize = 3> {
    pub w: usize,
    pub h: usize,
    pub rgb: Vec<S>,
    pub hole: Vec<bool>,
    pub data: Vec<bool>,
    pub eligibility: Option<Vec<bool>>,
}

impl<S: Sample, const C: usize> Plane<S, C> {
    pub fn hole_box(&self) -> Option<(usize, usize, usize, usize)> {
        let (mut x0, mut y0) = (usize::MAX, usize::MAX);
        let (mut x1, mut y1) = (0usize, 0usize);
        let mut any = false;
        for (i, inside) in self.hole.iter().enumerate() {
            if !*inside {
                continue;
            }
            let (x, y) = (i % self.w, i / self.w);
            any = true;
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        }
        any.then_some((x0, y0, x1, y1))
    }

    pub fn indices(mask: &[bool]) -> Vec<u32> {
        mask.iter()
            .enumerate()
            .filter_map(|(i, m)| m.then_some(i as u32))
            .collect()
    }
}

pub fn should_coarsen<S: Sample, const C: usize>(plane: &Plane<S, C>) -> bool {
    let Some(hole) = plane.hole_box() else {
        return false;
    };
    let (x0, y0, x1, y1) = hole;
    let beside = x0.max(plane.w - 1 - x1);
    let above = y0.max(plane.h - 1 - y1);
    if !(box_coarsenable(plane, hole) && beside.max(above) > 2 * PATCH) {
        return false;
    }
    let narrower = beside.min(above);
    let short = (x1 - x0 + 1).min(y1 - y0 + 1);
    !(PATCH..=2 * PATCH).contains(&narrower) || short > AXIS_STOP_EXTENT
}

pub const AXIS_STOP_EXTENT: usize = 64;

const SETTLED_PER_ITERATION: usize = 48;

pub fn coarsest_iterations<S: Sample, const C: usize>(plane: &Plane<S, C>, searched: usize) -> u32 {
    let floor = em_iterations(0, searched);
    let Some((x0, y0, x1, y1)) = plane.hole_box() else {
        return floor;
    };
    let short = (x1 - x0 + 1).min(y1 - y0 + 1);
    let settles = (short * short).div_ceil(SETTLED_PER_ITERATION);
    let affordable = 4usize.pow(searched.saturating_sub(1).min(MAX_LEVELS) as u32);
    (settles.min(affordable) as u32).max(floor)
}

pub fn coarsenable<S: Sample, const C: usize>(plane: &Plane<S, C>) -> bool {
    plane
        .hole_box()
        .is_some_and(|hole| box_coarsenable(plane, hole))
}

fn box_coarsenable<S: Sample, const C: usize>(
    plane: &Plane<S, C>,
    hole: (usize, usize, usize, usize),
) -> bool {
    let (x0, y0, x1, y1) = hole;
    let extent = (x1 - x0 + 1).max(y1 - y0 + 1);
    extent > 2 * PATCH && plane.w.min(plane.h) > 4 * PATCH
}

pub fn em_iterations(from_coarsest: usize, levels: usize) -> u32 {
    if from_coarsest == 0 {
        10
    } else if from_coarsest + 1 == levels {
        3
    } else {
        5
    }
}

pub fn reduce<S: Sample, const C: usize>(
    fine: &Plane<S, C>,
    control: JobContext<'_>,
) -> Result<Plane<S, C>, String> {
    control.check()?;
    let (w, h) = (fine.w.div_ceil(2), fine.h.div_ceil(2));
    let mut rgb = vec![S::default(); w * h * C];
    let mut hole = vec![false; w * h];
    let mut data = vec![false; w * h];
    let mut eligibility = fine.eligibility.as_ref().map(|_| vec![true; w * h]);
    for cy in 0..h {
        control.check()?;
        for cx in 0..w {
            let i = cy * w + cx;
            let (mut children, mut with_data, mut in_hole) = (0u32, 0u32, 0u32);
            let mut sum = [0f64; C];
            let mut any = [0f64; C];
            for dy in 0..2 {
                for dx in 0..2 {
                    let (fx, fy) = (cx * 2 + dx, cy * 2 + dy);
                    if fx >= fine.w || fy >= fine.h {
                        continue;
                    }
                    let j = fy * fine.w + fx;
                    let px = &fine.rgb[j * C..j * C + C];
                    children += 1;
                    if let (Some(coarse), Some(source)) = (&mut eligibility, &fine.eligibility) {
                        coarse[i] &= source[j];
                    }
                    for (a, v) in any.iter_mut().zip(px) {
                        *a += f64::from(v.number());
                    }
                    if fine.data[j] {
                        with_data += 1;
                        for (s, v) in sum.iter_mut().zip(px) {
                            *s += f64::from(v.number());
                        }
                    }
                    if fine.hole[j] {
                        in_hole += 1;
                    }
                }
            }
            data[i] = with_data > 0;
            hole[i] = children > 0 && in_hole == children;
            // With no data-carrying child the mean of all of them is a
            // placeholder: the pixel is either hole (about to be
            // re-estimated) or has no colour at all (fully transparent), and
            // neither is ever read as a source.
            let (total, count) = if with_data > 0 {
                (sum, with_data)
            } else {
                (any, children.max(1))
            };
            for (v, t) in rgb[i * C..i * C + C].iter_mut().zip(&total) {
                *v = S::mean(*t, u64::from(count));
            }
        }
    }
    Ok(Plane {
        w,
        h,
        rgb,
        hole,
        data,
        eligibility,
    })
}

fn upsampled<S: Sample, const C: usize>(
    coarse: &Plane<S, C>,
    (x, y): (usize, usize),
    admits: impl Fn(usize) -> bool,
) -> Option<[S; C]> {
    let xc = x as f32 * 0.5 - 0.25;
    let yc = y as f32 * 0.5 - 0.25;
    let (x0, y0) = (xc.floor(), yc.floor());
    let (fx, fy) = (xc - x0, yc - y0);
    let (x0, y0) = (x0 as i64, y0 as i64);
    let mut acc = [0f32; C];
    let mut weight = 0f32;
    for (dx, dy, wx, wy) in [
        (0i64, 0i64, 1.0 - fx, 1.0 - fy),
        (1, 0, fx, 1.0 - fy),
        (0, 1, 1.0 - fx, fy),
        (1, 1, fx, fy),
    ] {
        let (sx, sy) = (x0 + dx, y0 + dy);
        if sx < 0 || sy < 0 || sx >= coarse.w as i64 || sy >= coarse.h as i64 {
            continue;
        }
        let j = sy as usize * coarse.w + sx as usize;
        if !(coarse.data[j] || coarse.hole[j]) || !admits(j) {
            continue;
        }
        let k = wx * wy;
        for (a, v) in acc.iter_mut().zip(&coarse.rgb[j * C..j * C + C]) {
            *a += k * v.number();
        }
        weight += k;
    }
    (weight > 0.0).then(|| acc.map(|a| S::filtered(a / weight)))
}

pub fn prolongate<S: Sample, const C: usize>(
    coarse: &Plane<S, C>,
    fine: &mut Plane<S, C>,
    control: JobContext<'_>,
) -> Result<(), String> {
    control.check()?;
    for y in 0..fine.h {
        control.check()?;
        for x in 0..fine.w {
            let i = y * fine.w + x;
            if !fine.hole[i] {
                continue;
            }
            if let Some(colour) = upsampled(coarse, (x, y), |_| true) {
                fine.rgb[i * C..i * C + C].copy_from_slice(&colour);
            }
        }
    }
    Ok(())
}

pub fn coarse_band<S: Sample, const C: usize>(
    coarse: &Plane<S, C>,
    fine: &Plane<S, C>,
    control: JobContext<'_>,
) -> Result<Vec<S>, String> {
    control.check()?;
    let mut band = fine.rgb.clone();
    for y in 0..fine.h {
        control.check()?;
        for x in 0..fine.w {
            let i = y * fine.w + x;
            let colour = match (&fine.eligibility, &coarse.eligibility) {
                (Some(own), Some(permitted)) if own[i] && !fine.hole[i] => {
                    upsampled(coarse, (x, y), |j| permitted[j])
                }
                _ => upsampled(coarse, (x, y), |_| true),
            };
            if let Some(colour) = colour {
                band[i * C..i * C + C].copy_from_slice(&colour);
            }
        }
    }
    Ok(band)
}

pub fn onion_peel<S: Sample, const C: usize>(
    plane: &mut Plane<S, C>,
    sdf: &[f32],
    fallback: [S; C],
    control: JobContext<'_>,
) -> Result<(), String> {
    // `data` and `hole` never share a pixel at any level (`reduce` keeps a
    // coarse pixel hole only when no child carries data), so every hole pixel
    // is filled here, as before `onion_peel_from` existed.
    let known = plane.data.clone();
    onion_peel_from(plane, sdf, fallback, known, control)
}

pub fn onion_peel_from<S: Sample, const C: usize>(
    plane: &mut Plane<S, C>,
    sdf: &[f32],
    fallback: [S; C],
    mut known: Vec<bool>,
    control: JobContext<'_>,
) -> Result<(), String> {
    control.check()?;
    let mut order: Vec<u32> = plane
        .hole
        .iter()
        .zip(&known)
        .enumerate()
        .filter_map(|(i, (hole, known))| (*hole && !*known).then_some(i as u32))
        .collect();
    order.sort_unstable_by(|a, b| {
        let (sa, sb) = (sdf[*a as usize], sdf[*b as usize]);
        sa.partial_cmp(&sb)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.cmp(b))
    });
    for (index, p) in order.into_iter().enumerate() {
        control.every(index)?;
        let i = p as usize;
        let (x, y) = (i % plane.w, i / plane.w);
        let mut sum = [0f64; C];
        let mut count = 0u32;
        for dy in -1i64..=1 {
            for dx in -1i64..=1 {
                let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                if (dx == 0 && dy == 0)
                    || nx < 0
                    || ny < 0
                    || nx >= plane.w as i64
                    || ny >= plane.h as i64
                {
                    continue;
                }
                let j = ny as usize * plane.w + nx as usize;
                if !known[j] {
                    continue;
                }
                count += 1;
                for (s, v) in sum.iter_mut().zip(&plane.rgb[j * C..j * C + C]) {
                    *s += f64::from(v.number());
                }
            }
        }
        let out: [S; C] = if count > 0 {
            std::array::from_fn(|c| S::mean(sum[c], u64::from(count)))
        } else {
            fallback
        };
        plane.rgb[i * C..i * C + C].copy_from_slice(&out);
        known[i] = true;
    }
    Ok(())
}

pub struct Sources {
    admissible: Vec<bool>,
    origins: Vec<(u32, u32)>,
    ow: usize,
    oh: usize,
}

impl Sources {
    pub fn len(&self) -> usize {
        self.origins.len()
    }

    pub fn is_empty(&self) -> bool {
        self.origins.is_empty()
    }

    pub fn origin(&self, i: usize) -> (u32, u32) {
        self.origins[i]
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= 0
            && y >= 0
            && (x as usize) < self.ow
            && (y as usize) < self.oh
            && self.admissible[y as usize * self.ow + x as usize]
    }
}

pub fn sources(
    valid: &[bool],
    w: usize,
    h: usize,
    control: JobContext<'_>,
) -> Result<Sources, String> {
    control.check()?;
    if w < PATCH || h < PATCH {
        return Ok(Sources {
            admissible: Vec::new(),
            origins: Vec::new(),
            ow: 0,
            oh: 0,
        });
    }
    // Row-major (w+1) x (h+1) prefix sums; u32 is ample, the window is capped
    // far below 2^32 pixels.
    let stride = w + 1;
    let mut integral = vec![0u32; stride * (h + 1)];
    for y in 0..h {
        control.check()?;
        let mut row = 0u32;
        for x in 0..w {
            row += u32::from(valid[y * w + x]);
            integral[(y + 1) * stride + x + 1] = integral[y * stride + x + 1] + row;
        }
    }
    let (ow, oh) = (w - PATCH + 1, h - PATCH + 1);
    let mut admissible = vec![false; ow * oh];
    let mut origins = Vec::new();
    for y in 0..oh {
        control.check()?;
        for x in 0..ow {
            let sum = integral[(y + PATCH) * stride + x + PATCH] + integral[y * stride + x]
                - integral[y * stride + x + PATCH]
                - integral[(y + PATCH) * stride + x];
            if sum == PATCH_AREA {
                admissible[y * ow + x] = true;
                origins.push((x as u32, y as u32));
            }
        }
    }
    if origins.len() > MAX_ORIGINS {
        // Stride the LIST, never the plane: the search may still reach any
        // admissible origin, only the random draw is thinned.
        let k = origins.len().div_ceil(MAX_ORIGINS);
        origins = origins.into_iter().step_by(k).collect();
    }
    Ok(Sources {
        admissible,
        origins,
        ow,
        oh,
    })
}

pub fn min_origins(hole_area: usize) -> usize {
    256.max(hole_area / 16)
}
