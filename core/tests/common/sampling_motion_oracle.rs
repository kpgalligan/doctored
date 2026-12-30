//! The Rust kernel `blood/sampling_motion.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::filter_kernels_oracle::SampleRange;
use crate::job_oracle::{reserved_vec, JobContext};
use crate::sampling_radial_oracle::{sample, sample_exact};

pub fn motion_plane(
    read: impl Fn(usize) -> [f32; 4],
    dimensions: (u32, u32),
    angle: f64,
    distance: u32,
    range: &SampleRange,
    job: JobContext<'_>,
) -> Result<Vec<[f32; 4]>, String> {
    let alpha_floor = range.alpha_floor();
    let exact = matches!(range, SampleRange::Extended { .. });
    let (w, h) = (dimensions.0 as usize, dimensions.1 as usize);
    let (sin, cos) = angle.to_radians().sin_cos();
    let count = distance as usize + 1;
    let half = f64::from(distance) / 2.0;
    let mut steps: Vec<(f64, f64)> = reserved_vec(count)?;
    for k in 0..count {
        let t = k as f64 - half;
        steps.push((t * cos, -t * sin));
    }
    let mut out = reserved_vec(w * h)?;
    for y in 0..h {
        job.check()?;
        for x in 0..w {
            job.every(y * w + x)?;
            let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
            let mut acc = [0.0_f64; 4];
            for &(dx, dy) in &steps {
                let p = if exact {
                    sample_exact(&read, (w, h), (px + dx, py + dy), true)
                } else {
                    sample(&read, (w, h), ((px + dx) as f32, (py + dy) as f32), true).map(f64::from)
                };
                for c in 0..4 {
                    acc[c] += p[c];
                }
            }
            let mean = acc.map(|v| v / count as f64);
            out.push(if mean[3] < alpha_floor {
                [0.0; 4]
            } else {
                mean.map(|v| v as f32)
            });
        }
        job.report((y + 1) as f64 / h as f64, 6)?;
    }
    Ok(out)
}
