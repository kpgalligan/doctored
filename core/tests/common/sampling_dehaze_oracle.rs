//! The Rust kernel `blood/sampling_dehaze.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::filter_kernels_oracle::SampleRange;
use crate::job_oracle::{reserved_vec, JobContext};
use crate::sampling_presence_oracle::base_delta;

const AIRLIGHT_TOP_SHARE: f64 = 0.001;
const DARK_BINS: usize = 65_536;
const AIRLIGHT_DIVISOR_FLOOR: f64 = 0.05;
const VEIL_EPSILON_LEVEL: f64 = 0.1;
const DEHAZE_STRENGTH: f64 = 0.95;
const TRANSMISSION_FLOOR: f64 = 0.1;
const HAZE_MIX: f64 = 0.6;

fn dark(sample: [f32; 4], airlight: [f64; 3]) -> f64 {
    let mut least = 1.0_f64;
    for c in 0..3 {
        least = least.min(f64::from(sample[c]) / airlight[c].max(AIRLIGHT_DIVISOR_FLOOR));
    }
    least.max(0.0)
}

fn bin(sample: [f32; 4]) -> usize {
    let least = sample[0].min(sample[1]).min(sample[2]);
    (f64::from(least).clamp(0.0, 1.0) * (DARK_BINS - 1) as f64).round() as usize
}

pub fn airlight(
    read: impl Fn(usize) -> [f32; 4],
    n: usize,
    job: JobContext<'_>,
) -> Result<Option<[f64; 3]>, String> {
    let mut bins: Vec<u64> = reserved_vec(DARK_BINS)?;
    bins.resize(DARK_BINS, 0);
    let mut visible = 0_u64;
    for i in 0..n {
        job.every(i)?;
        let sample = read(i);
        if sample[3] > 0.0 {
            bins[bin(sample)] += 1;
            visible += 1;
        }
    }
    if visible == 0 {
        return Ok(None);
    }
    let wanted = ((visible as f64 * AIRLIGHT_TOP_SHARE) as u64).max(1);
    let (mut threshold, mut seen) = (0_usize, 0_u64);
    for (index, count) in bins.iter().enumerate().rev() {
        seen += count;
        if seen >= wanted {
            threshold = index;
            break;
        }
    }
    drop(bins);
    let (mut sum, mut count) = ([0.0_f64; 3], 0_u64);
    for i in 0..n {
        job.every(i)?;
        let sample = read(i);
        if sample[3] > 0.0 && bin(sample) >= threshold {
            for c in 0..3 {
                sum[c] += f64::from(sample[c]);
            }
            count += 1;
        }
    }
    Ok(Some(sum.map(|s| s / count as f64)))
}

pub fn veil(
    read: impl Fn(usize) -> [f32; 4],
    dimensions: (u32, u32),
    airlight: [f64; 3],
    radius: u32,
    job: JobContext<'_>,
) -> Result<Vec<f32>, String> {
    let grey = |i: usize| {
        let sample = read(i);
        let w = dark(sample, airlight) as f32;
        [w, w, w, sample[3]]
    };
    let mut plane = base_delta(grey, dimensions, radius, VEIL_EPSILON_LEVEL, job)?;
    for (i, value) in plane.iter_mut().enumerate() {
        job.every(i)?;
        let w = dark(read(i), airlight);
        *value = (w + f64::from(*value).min(0.0)).clamp(0.0, 1.0) as f32;
    }
    Ok(plane)
}

pub fn unit_rgb(sample: [f32; 4]) -> [f32; 4] {
    [
        sample[0].clamp(0.0, 1.0),
        sample[1].clamp(0.0, 1.0),
        sample[2].clamp(0.0, 1.0),
        sample[3],
    ]
}

pub fn dehaze_in(
    sample: [f32; 4],
    airlight: [f64; 3],
    veil: f32,
    amount: f64,
    range: &SampleRange,
) -> [f32; 4] {
    if amount == 0.0 || sample[3] <= 0.0 {
        return sample;
    }
    let extended = matches!(range, SampleRange::Extended { .. });
    let mut out = sample;
    if amount > 0.0 {
        let t =
            (1.0 - DEHAZE_STRENGTH * (amount / 100.0) * f64::from(veil)).max(TRANSMISSION_FLOOR);
        for c in 0..3 {
            let value = f64::from(sample[c]);
            if extended && value > 1.0 {
                continue;
            }
            let floor = if extended { value.min(0.0) } else { 0.0 };
            out[c] = ((value - airlight[c]) / t + airlight[c]).clamp(floor, 1.0) as f32;
        }
    } else {
        let mix = HAZE_MIX * -amount / 100.0;
        for c in 0..3 {
            let value = f64::from(sample[c]);
            out[c] = (value + (airlight[c] - value) * mix) as f32;
        }
    }
    out
}
