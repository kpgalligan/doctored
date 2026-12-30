//! The Rust kernel `blood/sampling_gaussian.blood` replaced, kept as its oracle: the core's own code as it stood. Its taps are `sampling_gaussian_oracle`.

use std::ops::Range;

use crate::filter_kernels_oracle::SampleRange;
use crate::job_oracle::{reserved_vec, JobContext};
use crate::sampling_gaussian_fast_oracle::BAND_ROWS;
use crate::sampling_gaussian_oracle::gaussian_taps_in;

fn runs_fast(sigma: f64, range: &SampleRange) -> bool {
    sigma >= 4.0 && matches!(range, SampleRange::Unit)
}

pub fn blur_bounded(
    width: u32,
    height: u32,
    sigma: f64,
    range: &SampleRange,
    read: impl Fn(usize) -> [f32; 4],
    job: JobContext<'_>,
) -> Result<Vec<[f32; 4]>, String> {
    blur_band(
        width,
        height,
        sigma,
        0..height,
        range,
        read,
        job.range(0.0, 0.9),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn blur_band(
    width: u32,
    height: u32,
    sigma: f64,
    rows: Range<u32>,
    range: &SampleRange,
    read: impl Fn(usize) -> [f32; 4],
    job: JobContext<'_>,
) -> Result<Vec<[f32; 4]>, String> {
    if !rows.start.is_multiple_of(BAND_ROWS) || rows.start >= rows.end || rows.end > height {
        return Err("Gaussian band rows lie outside the plane".into());
    }
    let (w, h) = (width as usize, height as usize);
    let (r0, r1) = (rows.start as usize, rows.end as usize);
    let len = r1 - r0;
    if sigma == 0.0 {
        let mut out = reserved_vec(len * w)?;
        for i in r0 * w..r1 * w {
            job.every(i)?;
            out.push(read(i));
        }
        return Ok(out);
    }
    if runs_fast(sigma, range) {
        return crate::sampling_gaussian_fast_oracle::band((width, height), sigma, rows, read, job);
    }
    let weights = gaussian_taps_in(sigma, matches!(range, SampleRange::Extended { .. }))?;
    let half = (weights.len() / 2) as i64;
    // A ring of min(taps, h) horizontal rows: output row y reads rows
    // clamp(y − half ..= y + half), which all lie in the last `taps` rows
    // computed. Each row is computed once per call, in HEAD's tap order, so
    // the output is bit-identical to the former whole horizontal plane. A
    // band starts the ring at its first window row.
    let slots = weights.len().min(h);
    let mut ring: Vec<[f32; 4]> = reserved_vec(slots * w)?;
    ring.resize(slots * w, [0.0; 4]);
    let mut next = (r0 as i64 - half).max(0) as usize;
    let mut out = reserved_vec(len * w)?;
    for y in r0..r1 {
        let need = (y as i64 + half).min(h as i64 - 1) as usize;
        while next <= need {
            job.check()?;
            let slot = (next % slots) * w;
            for x in 0..w {
                job.every(x)?;
                let mut acc = [0.0_f64; 4];
                for (j, weight) in weights.iter().enumerate() {
                    let sx = (x as i64 + j as i64 - half).clamp(0, w as i64 - 1) as usize;
                    let pixel = read(next * w + sx);
                    for c in 0..4 {
                        acc[c] += weight * f64::from(pixel[c]);
                    }
                }
                ring[slot + x] = acc.map(|v| v as f32);
            }
            next += 1;
        }
        job.check()?;
        for x in 0..w {
            job.every(x)?;
            let mut acc = [0.0_f64; 4];
            for (j, weight) in weights.iter().enumerate() {
                let sy = (y as i64 + j as i64 - half).clamp(0, h as i64 - 1) as usize;
                let sample = ring[(sy % slots) * w + x];
                for c in 0..4 {
                    acc[c] += weight * f64::from(sample[c]);
                }
            }
            out.push(acc.map(|v| v as f32));
        }
        job.report((y + 1 - r0) as f64 / len as f64, 6)?;
    }
    Ok(out)
}
