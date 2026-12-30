//! The Rust kernel `blood/sampling_surface.blood` replaced, kept as its oracle: the core's own code as it stood.

use std::ops::Range;

use crate::filter_kernels_oracle::SampleRange;
use crate::job_oracle::{reserved_vec, JobContext};

fn code(value: f32) -> u64 {
    code_of(f64::from(value))
}

fn code_of(value: f64) -> u64 {
    (value.clamp(0.0, 1.0) * 65535.0).round() as u64
}

#[derive(Clone, Copy)]
struct Headroom {
    lo: f64,
    span: f64,
}

impl Headroom {
    const UNIT: Self = Self { lo: 0.0, span: 1.0 };

    fn of(range: &SampleRange) -> Self {
        match range {
            SampleRange::Unit => Self::UNIT,
            SampleRange::Extended { visible } => {
                let lo = visible
                    .min
                    .iter()
                    .fold(0.0_f64, |m, v| m.min(f64::from(*v)));
                let hi = visible
                    .max
                    .iter()
                    .fold(1.0_f64, |m, v| m.max(f64::from(*v)));
                Self { lo, span: hi - lo }
            }
        }
    }

    fn code(&self, value: f32) -> u64 {
        code_of((f64::from(value) - self.lo) / self.span)
    }
}

pub fn surface_plane_in(
    read: impl Fn(usize) -> [f32; 4],
    dimensions: (u32, u32),
    radius: u32,
    threshold: f64,
    range: &SampleRange,
    job: JobContext<'_>,
) -> Result<Vec<[f32; 4]>, String> {
    let h = dimensions.1;
    let headroom = Headroom::of(range);
    surface_rows(read, dimensions, radius, threshold, 0..h, h, headroom, job)
}

#[allow(clippy::too_many_arguments)]
pub fn surface_band(
    read: impl Fn(usize) -> [f32; 4],
    dimensions: (u32, u32),
    radius: u32,
    threshold: f64,
    rows: Range<u32>,
    band_rows: u32,
    job: JobContext<'_>,
) -> Result<Vec<[f32; 4]>, String> {
    surface_rows(
        read,
        dimensions,
        radius,
        threshold,
        rows,
        band_rows,
        Headroom::UNIT,
        job,
    )
}

#[allow(clippy::too_many_arguments)]
fn surface_rows(
    read: impl Fn(usize) -> [f32; 4],
    dimensions: (u32, u32),
    radius: u32,
    threshold: f64,
    rows: Range<u32>,
    band_rows: u32,
    headroom: Headroom,
    job: JobContext<'_>,
) -> Result<Vec<[f32; 4]>, String> {
    if rows.start >= rows.end || rows.end > dimensions.1 || rows.end - rows.start > band_rows {
        return Err("surface blur band rows lie outside the plane".into());
    }
    let (w, h) = (dimensions.0 as usize, dimensions.1 as usize);
    let (first, end) = (rows.start as usize, rows.end as usize);
    let len = end - first;
    let r = radius as i64;
    let (wi, hi) = (w as i64, h as i64);
    let mut out: Vec<[f32; 4]> = reserved_vec(len * w)?;
    for i in first * w..end * w {
        job.every(i)?;
        out.push(read(i));
    }
    let mut column_alpha: Vec<u32> = reserved_vec(w * 256)?;
    column_alpha.resize(w * 256, 0);
    let mut column_value: Vec<u32> = reserved_vec(w * 256)?;
    column_value.resize(w * 256, 0);
    // The tent's reach in u16 codes: 2.5·T levels of 257 codes each, over
    // a histogram spanning `headroom.span` (1 at 8 and 16 bits).
    let reach = 2.5 * threshold * 257.0 / headroom.span;
    for channel in 0..3 {
        column_alpha.fill(0);
        column_value.fill(0);
        let sample = |index: usize| {
            let p = read(index);
            (headroom.code(p[channel]), code(p[3]))
        };
        // One row of one column into (or out of) that column's histogram.
        let shift = |alpha_sums: &mut [u32], value_sums: &mut [u32], x: usize, row: i64, add| {
            let (value, alpha) = sample(row.clamp(0, hi - 1) as usize * w + x);
            let bin = x * 256 + (value >> 8) as usize;
            accumulate(alpha_sums, value_sums, bin, alpha, value, add);
        };
        for x in 0..w {
            job.every(x)?;
            for dy in -r..=r {
                shift(
                    &mut column_alpha,
                    &mut column_value,
                    x,
                    first as i64 + dy,
                    true,
                );
            }
        }
        for y in first..end {
            job.check()?;
            if y > first {
                for x in 0..w {
                    let (leave, enter) = (y as i64 - 1 - r, y as i64 + r);
                    shift(&mut column_alpha, &mut column_value, x, leave, false);
                    shift(&mut column_alpha, &mut column_value, x, enter, true);
                }
            }
            let mut kernel_alpha = [0_u64; 256];
            let mut kernel_value = [0_u64; 256];
            for dx in -r..=r {
                slide(&mut kernel_alpha, column(&column_alpha, dx, wi), None);
                slide(&mut kernel_value, column(&column_value, dx, wi), None);
            }
            for x in 0..w {
                if x > 0 {
                    let (enter, leave) = (x as i64 + r, x as i64 - 1 - r);
                    let alpha = (
                        column(&column_alpha, enter, wi),
                        column(&column_alpha, leave, wi),
                    );
                    slide(&mut kernel_alpha, alpha.0, Some(alpha.1));
                    let value = (
                        column(&column_value, enter, wi),
                        column(&column_value, leave, wi),
                    );
                    slide(&mut kernel_value, value.0, Some(value.1));
                }
                let index = y * w + x;
                let centre = sample(index).0 as f64;
                let low = ((centre - reach).max(0.0) as usize) >> 8;
                let high = ((centre + reach).min(65535.0) as usize) >> 8;
                let (mut numerator, mut denominator) = (0.0_f64, 0.0_f64);
                for b in low..=high {
                    let alpha = kernel_alpha[b];
                    // Exact: at most 65280·201²·65535 + 201²·65535·255 < 2^53.
                    let value = (b as u64 * 256) * alpha + kernel_value[b];
                    let (alpha, value) = (alpha as f64, value as f64);
                    // The bin's own mean stands for every code in it; see the
                    // module doc for why that is exact at 8 bits. An empty bin
                    // (alpha and value 0) and a bin past the tent's reach
                    // (weight clamped to 0) both add exactly +0.0, with no
                    // branch for the predictor to miss.
                    let mean = value / alpha.max(1.0);
                    let weight = (1.0 - (mean - centre).abs() / reach).max(0.0);
                    numerator += weight * value;
                    denominator += weight * alpha;
                }
                if denominator > 0.0 {
                    let unit = numerator / denominator / 65535.0;
                    out[index - first * w][channel] = (headroom.lo + headroom.span * unit) as f32;
                }
            }
            job.report(
                (channel * len + (y - first) + 1) as f64 / (3 * len) as f64,
                6,
            )?;
        }
    }
    Ok(out)
}

fn accumulate(
    alpha_sums: &mut [u32],
    value_sums: &mut [u32],
    bin: usize,
    alpha: u64,
    value: u64,
    add: bool,
) {
    // alpha ≤ 65535 and the offset ≤ 255, so both terms fit u32.
    let (alpha, weighted) = (alpha as u32, (alpha * (value & 255)) as u32);
    if add {
        alpha_sums[bin] = alpha_sums[bin].wrapping_add(alpha);
        value_sums[bin] = value_sums[bin].wrapping_add(weighted);
    } else {
        alpha_sums[bin] = alpha_sums[bin].wrapping_sub(alpha);
        value_sums[bin] = value_sums[bin].wrapping_sub(weighted);
    }
}

fn column(sums: &[u32], x: i64, wi: i64) -> &[u32] {
    let start = x.clamp(0, wi - 1) as usize * 256;
    &sums[start..start + 256]
}

fn slide(kernel: &mut [u64; 256], enter: &[u32], leave: Option<&[u32]>) {
    let enter: &[u32; 256] = enter.try_into().unwrap_or(&[0; 256]);
    match leave {
        None => {
            for (k, e) in kernel.iter_mut().zip(enter) {
                *k = k.wrapping_add(u64::from(*e));
            }
        }
        Some(leave) => {
            let leave: &[u32; 256] = leave.try_into().unwrap_or(&[0; 256]);
            for ((k, e), l) in kernel.iter_mut().zip(enter).zip(leave) {
                *k = k.wrapping_add(u64::from(*e)).wrapping_sub(u64::from(*l));
            }
        }
    }
}
