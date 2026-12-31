//! The Rust kernel `blood/focus_area.blood` replaced, kept as its oracle: the core's own code as it stood, but for its
//! request and its plan, with the threshold and the split functions of their own.

use crate::job_oracle::{reserved_vec, JobContext};
use crate::sampling_box_oracle::box_sum;

const LUMA_R: f32 = 0.2126;
const LUMA_G: f32 = 0.7152;
const LUMA_B: f32 = 0.0722;

const FLOOR: f64 = 1.0 / (255.0 * 255.0);
const BINS: usize = 256;
const ONE_CLASS: f64 = std::f64::consts::LN_2 * 2.0;

pub struct FocusAreaParams {
    pub range: Option<f64>,
    pub soften_edge: bool,
}

pub fn focus_area(
    rgba: &[u8],
    size: (u32, u32),
    params: &FocusAreaParams,
    job: JobContext<'_>,
) -> Result<(Vec<u8>, f64), String> {
    let (w, h) = (size.0 as usize, size.1 as usize);
    let n = w * h;
    if n == 0 || rgba.len() != n * 4 {
        return Err("focus area source does not match its dimensions".into());
    }
    // The reservation of the plan starts with a check.
    job.check()?;
    let alpha = |i: usize| rgba[i * 4 + 3];
    let read = |_frame: usize, y: u32, row: &mut [[f32; 4]]| {
        let at = y as usize * w * 4;
        for (x, out) in row.iter_mut().enumerate() {
            *out = std::array::from_fn(|c| f32::from(rgba[at + x * 4 + c]) / 255.0);
        }
    };
    let (score, coarse, vote) = crate::focus_stack_oracle::sharpness(
        size,
        &read,
        [LUMA_R, LUMA_G, LUMA_B],
        job.range(0.0, 0.6),
    )?;
    let level = |i: usize| level_at(rgba, &score, i);
    let Some((range, cut)) = threshold(rgba, &score, params.range) else {
        // No detail anywhere: nothing says any of it is in focus.
        let mut none = reserved_vec::<u8>(n)?;
        none.resize(n, 0);
        return Ok((none, params.range.unwrap_or(100.0)));
    };
    let mut chosen: Vec<u8> = reserved_vec(n)?;
    for i in 0..n {
        job.every(i)?;
        chosen.push(u8::from(level(i).is_some_and(|l| l >= cut)));
    }
    drop(score);
    job.report(0.7, 6)?;
    // The vote: selected and opaque counts over the box, one plane at a time.
    let selected = box_sum(|i| f64::from(chosen[i]), w, h, vote, job)?;
    let mut coverage = reserved_vec::<u8>(n)?;
    {
        let opaque = box_sum(|i| f64::from(u8::from(alpha(i) > 0)), w, h, vote, job)?;
        for i in 0..n {
            job.every(i)?;
            let twice = 2.0 * selected[i];
            let on = alpha(i) > 0 && (twice > opaque[i] || (twice == opaque[i] && chosen[i] == 1));
            coverage.push(if on { alpha(i) } else { 0 });
        }
    }
    drop(selected);
    drop(chosen);
    job.report(0.8, 6)?;
    let mut list = Vec::new();
    crate::selection_quick_oracle::fill_holes(&mut coverage, (w, h), &alpha, n, &mut list, job)?;
    drop(list);
    if params.soften_edge {
        crate::gaussian_plane_oracle::feather(&mut coverage, size.0, size.1, coarse as f32, job)?;
        for (i, value) in coverage.iter_mut().enumerate() {
            *value = (*value).min(alpha(i));
        }
    }
    Ok((coverage, range))
}

fn level_at(rgba: &[u8], score: &[f32], i: usize) -> Option<f64> {
    let s = f64::from(score[i]);
    (rgba[i * 4 + 3] > 0 && s >= FLOOR).then(|| s.ln())
}

/// `focus_area`'s range and its cut; `None` for no detail anywhere.
pub fn threshold(rgba: &[u8], score: &[f32], given: Option<f64>) -> Option<(f64, f64)> {
    let n = score.len();
    let level = |i: usize| level_at(rgba, score, i);
    let low = FLOOR.ln();
    let high = (0..n).filter_map(level).fold(f64::NEG_INFINITY, f64::max);
    if high == f64::NEG_INFINITY {
        return None;
    }
    let range = match given {
        Some(range) => range,
        None if high > low => otsu_range(&level, n, low, high),
        None => 0.0,
    };
    Some((range, low + (high - low) * (range / 100.0)))
}

fn otsu_range(level: &impl Fn(usize) -> Option<f64>, n: usize, low: f64, high: f64) -> f64 {
    let scale = BINS as f64 / (high - low);
    match otsu_split(level, n, low, high) {
        // The class means are in bins; one bin is `(high − low) / BINS`.
        Some((_, k, gap)) if gap / scale >= ONE_CLASS => 100.0 * (k + 1) as f64 / BINS as f64,
        _ => 0.0,
    }
}

/// The best split's variance between the classes, its bin and the distance of their means.
pub fn split(rgba: &[u8], score: &[f32], low: f64, high: f64) -> Option<(f64, usize, f64)> {
    otsu_split(&|i| level_at(rgba, score, i), score.len(), low, high)
}

fn otsu_split(
    level: &impl Fn(usize) -> Option<f64>,
    n: usize,
    low: f64,
    high: f64,
) -> Option<(f64, usize, f64)> {
    let mut histogram = [0f64; BINS];
    let scale = BINS as f64 / (high - low);
    for l in (0..n).filter_map(level) {
        histogram[(((l - low) * scale) as usize).min(BINS - 1)] += 1.0;
    }
    let total: f64 = histogram.iter().sum();
    let sum: f64 = histogram
        .iter()
        .enumerate()
        .map(|(k, c)| k as f64 * c)
        .sum();
    let (mut weight, mut below) = (0.0, 0.0);
    let mut best: Option<(f64, usize, f64)> = None;
    for (k, &count) in histogram.iter().enumerate().take(BINS - 1) {
        weight += count;
        below += k as f64 * count;
        let above = total - weight;
        if weight == 0.0 || above == 0.0 {
            continue;
        }
        let (mean_low, mean_high) = (below / weight, (sum - below) / above);
        let between = weight * above * (mean_high - mean_low).powi(2);
        if best.is_none_or(|(b, _, _)| between > b) {
            best = Some((between, k, mean_high - mean_low));
        }
    }
    best
}
