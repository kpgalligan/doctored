//! The Rust kernel `blood/edge_refine.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::doc_select_oracle::signed_distance_from_membership;
use crate::job_oracle::JobContext;

pub const AREA_EXCLUDE: u8 = 0;

pub const AREA_AUTO: u8 = 128;

pub const AREA_INCLUDE: u8 = 255;

const EPSILON: f32 = 0.0004;

const DELTA: f32 = 1e-6;

const WEIGHT_FLOOR: f32 = 1e-4;

#[derive(Clone, Copy)]
pub struct EdgeRefine {
    pub radius: f32,
    pub smart: bool,
}

pub fn area_includes(area: &[u8]) -> Result<bool, String> {
    let mut includes = false;
    for &value in area {
        match value {
            AREA_INCLUDE => includes = true,
            AREA_EXCLUDE | AREA_AUTO => {}
            _ => {
                return Err(
                    "refinement area values must be 0 (exclude), 128 (automatic) or 255 (include)"
                        .into(),
                )
            }
        }
    }
    Ok(includes)
}

fn box_mean(
    plane: &mut [f32],
    scratch: &mut [f32],
    (w, h): (usize, usize),
    r: usize,
    job: JobContext<'_>,
) -> Result<(), String> {
    for y in 0..h {
        job.check()?;
        let row = &plane[y * w..(y + 1) * w];
        let mut sum: f64 = row[..=r.min(w - 1)].iter().map(|v| f64::from(*v)).sum();
        for x in 0..w {
            let (left, right) = (x.saturating_sub(r), (x + r).min(w - 1));
            scratch[y * w + x] = (sum / (right - left + 1) as f64) as f32;
            if x >= r {
                sum -= f64::from(row[x - r]);
            }
            if x + r + 1 < w {
                sum += f64::from(row[x + r + 1]);
            }
        }
    }
    let mut sums = vec![0.0_f64; w];
    for y in 0..=r.min(h - 1) {
        for (sum, value) in sums.iter_mut().zip(&scratch[y * w..(y + 1) * w]) {
            *sum += f64::from(*value);
        }
    }
    for y in 0..h {
        job.check()?;
        let (top, bottom) = (y.saturating_sub(r), (y + r).min(h - 1));
        let count = (bottom - top + 1) as f64;
        for (out, sum) in plane[y * w..(y + 1) * w].iter_mut().zip(&sums) {
            *out = (sum / count) as f32;
        }
        if y >= r {
            for (sum, value) in sums.iter_mut().zip(&scratch[(y - r) * w..(y - r + 1) * w]) {
                *sum -= f64::from(*value);
            }
        }
        if y + r + 1 < h {
            for (sum, value) in sums
                .iter_mut()
                .zip(&scratch[(y + r + 1) * w..(y + r + 2) * w])
            {
                *sum += f64::from(*value);
            }
        }
    }
    Ok(())
}

pub fn refine(
    guide_at: impl Fn(usize) -> [f32; 3],
    coverage: &[f32],
    area: Option<&[u8]>,
    dimensions: (u32, u32),
    parameters: EdgeRefine,
    job: JobContext<'_>,
) -> Result<Vec<f32>, String> {
    let (w, h) = (dimensions.0 as usize, dimensions.1 as usize);
    let n = w * h;
    if coverage.len() != n || area.is_some_and(|a| a.len() != n) {
        return Err("edge refinement plane length differs from the canvas".into());
    }
    if let Some(area) = area {
        area_includes(area)?;
    }
    let radius = parameters.radius;
    let mut out = coverage.to_vec();
    if n == 0 {
        return Ok(out);
    }
    // The write area and its bounding box.
    let mut write = vec![0_u8; n];
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    {
        let sdf = if radius > 0.0 {
            Some(signed_distance_from_membership(
                w,
                h,
                |i| coverage[i] >= 0.5,
                job,
            )?)
        } else {
            None
        };
        for (i, flag) in write.iter_mut().enumerate() {
            job.every(i)?;
            let chosen = match area.map_or(AREA_AUTO, |a| a[i]) {
                AREA_EXCLUDE => false,
                AREA_INCLUDE => true,
                _ => sdf.as_ref().is_some_and(|s| s[i].abs() <= radius),
            };
            if chosen {
                *flag = 1;
                let (x, y) = (i % w, i / w);
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
            }
        }
    }
    if x0 >= x1 {
        return Ok(out);
    }
    job.report(0.1, 6)?;
    let r = (radius.ceil() as usize).max(4);
    let (x0, y0) = (x0.saturating_sub(2 * r), y0.saturating_sub(2 * r));
    let (x1, y1) = ((x1 + 2 * r).min(w), (y1 + 2 * r).min(h));
    let size = (x1 - x0, y1 - y0);
    let m = size.0 * size.1;
    let canvas = |i: usize| (i / size.0 + y0) * w + (i % size.0 + x0);
    let mut scratch = vec![0.0_f32; m];
    // The coverage's own window statistics, shared by the three channels.
    let mut mean_p: Vec<f32> = (0..m).map(|i| coverage[canvas(i)]).collect();
    let mut var_p: Vec<f32> = mean_p.iter().map(|p| p * p).collect();
    box_mean(&mut mean_p, &mut scratch, size, r, job)?;
    box_mean(&mut var_p, &mut scratch, size, r, job)?;
    for (variance, mean) in var_p.iter_mut().zip(&mean_p) {
        *variance = (*variance - mean * mean).max(0.0);
    }
    let mut weighted = vec![0.0_f32; m];
    let mut weight = vec![0.0_f32; m];
    let mut best = vec![0.0_f32; m];
    for channel in 0..3 {
        let stage = job.range(0.1 + 0.3 * channel as f64, 0.1 + 0.3 * (channel + 1) as f64);
        let guide: Vec<f32> = (0..m).map(|i| guide_at(canvas(i))[channel]).collect();
        // `first` is mean(I), then the confidence; `second` is mean(I²), then
        // b, then mean(b); `third` is mean(I·p), then a, then mean(a).
        let mut first = guide.clone();
        let mut second: Vec<f32> = guide.iter().map(|g| g * g).collect();
        let mut third: Vec<f32> = (0..m).map(|i| guide[i] * coverage[canvas(i)]).collect();
        box_mean(&mut first, &mut scratch, size, r, stage)?;
        box_mean(&mut second, &mut scratch, size, r, stage)?;
        box_mean(&mut third, &mut scratch, size, r, stage)?;
        stage.report(0.5, 6)?;
        for i in 0..m {
            stage.every(i)?;
            let covariance = third[i] - first[i] * mean_p[i];
            let variance = (second[i] - first[i] * first[i]).max(0.0);
            let a = covariance / (variance + EPSILON);
            third[i] = a;
            second[i] = mean_p[i] - a * first[i];
            first[i] = (covariance * covariance / ((variance + EPSILON) * (var_p[i] + DELTA)))
                .clamp(0.0, 1.0);
        }
        box_mean(&mut second, &mut scratch, size, r, stage)?;
        box_mean(&mut third, &mut scratch, size, r, stage)?;
        for i in 0..m {
            stage.every(i)?;
            let q = (third[i] * guide[i] + second[i]).clamp(0.0, 1.0);
            let k = first[i];
            let share = k * k + WEIGHT_FLOOR;
            weighted[i] += share * q;
            weight[i] += share;
            best[i] = best[i].max(k);
        }
        stage.report(1.0, 6)?;
    }
    for i in 0..m {
        job.every(i)?;
        let at = canvas(i);
        if write[at] == 0 {
            continue;
        }
        let q = weighted[i] / weight[i];
        out[at] = if parameters.smart {
            (coverage[at] + best[i] * (q - coverage[at])).clamp(0.0, 1.0)
        } else {
            q
        };
    }
    Ok(out)
}
