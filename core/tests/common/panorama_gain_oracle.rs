//! The Rust kernel `blood/panorama_gain.blood` replaced, kept as its oracle: the core's own code as it stood, but for its plan
//! and with the gains in binary64.

use crate::focus_stack_oracle::{ReadRow, MAX_FRAMES};
use crate::job_oracle::{reserved_vec, JobContext};
use crate::panorama_seam_oracle::analysis_step;

const SIGMA_N: f64 = 10.0 / 255.0;

const SIGMA_G: f64 = 1.0;

const CLIP_LOW: f32 = 0.02;
const CLIP_HIGH: f32 = 0.98;

fn checked(size: (u32, u32), frames: usize) -> Result<(usize, usize), String> {
    if size.0 == 0 || size.1 == 0 {
        return Err("panorama gains need a non-empty canvas".into());
    }
    if frames == 0 || frames > MAX_FRAMES {
        return Err(format!(
            "panorama gains take between 1 and {MAX_FRAMES} frames"
        ));
    }
    Ok((size.0 as usize, size.1 as usize))
}

fn filled<T: Clone>(count: usize, value: T) -> Result<Vec<T>, String> {
    let mut out = reserved_vec(count)?;
    out.resize(count, value);
    Ok(out)
}

fn usable(p: [f32; 4]) -> Option<[f32; 3]> {
    let rgb = [p[0], p[1], p[2]];
    (p[3] >= 1.0 && rgb.iter().all(|&v| v > CLIP_LOW && v < CLIP_HIGH)).then_some(rgb)
}

pub fn gains(
    size: (u32, u32),
    frames: usize,
    read: ReadRow<'_>,
    job: JobContext<'_>,
) -> Result<Vec<[f64; 3]>, String> {
    let (w, h) = checked(size, frames)?;
    let step = analysis_step(size) as usize;
    let columns = w.div_ceil(step);
    // `count[i * frames + j]` and `sums[i * frames + j]` (frame i's colour
    // summed over its samples shared with j), for i ≠ j.
    let mut count = filled(frames * frames, 0.0f64)?;
    let mut sums = filled(frames * frames, [0.0f64; 3])?;
    let mut samples = filled(frames * columns, None::<[f32; 3]>)?;
    let mut row = filled(w, [0.0f32; 4])?;
    let mut present: Vec<usize> = reserved_vec(frames)?;
    let rows = h.div_ceil(step);
    for (n, y) in (0..h).step_by(step).enumerate() {
        for frame in 0..frames {
            read(frame, y as u32, &mut row);
            let out = &mut samples[frame * columns..(frame + 1) * columns];
            for (slot, x) in out.iter_mut().zip((0..w).step_by(step)) {
                *slot = usable(row[x]);
            }
        }
        for column in 0..columns {
            present.clear();
            present.extend((0..frames).filter(|&k| samples[k * columns + column].is_some()));
            for (a, &i) in present.iter().enumerate() {
                for &j in &present[a + 1..] {
                    let (Some(ci), Some(cj)) =
                        (samples[i * columns + column], samples[j * columns + column])
                    else {
                        continue;
                    };
                    count[i * frames + j] += 1.0;
                    count[j * frames + i] += 1.0;
                    for c in 0..3 {
                        sums[i * frames + j][c] += f64::from(ci[c]);
                        sums[j * frames + i][c] += f64::from(cj[c]);
                    }
                }
            }
        }
        job.report((n + 1) as f64 / rows as f64, 6)?;
    }
    let mut out = vec![[1.0f64; 3]; frames];
    let noise = 1.0 / (SIGMA_N * SIGMA_N);
    let prior = 1.0 / (SIGMA_G * SIGMA_G);
    let mut matrix = filled(frames * (frames + 1), 0.0f64)?;
    for c in 0..3 {
        job.check()?;
        matrix.fill(0.0);
        let width = frames + 1;
        for i in 0..frames {
            for j in 0..frames {
                let n = count[i * frames + j];
                if i == j || n == 0.0 {
                    continue;
                }
                let mean_i = sums[i * frames + j][c] / n;
                let mean_j = sums[j * frames + i][c] / n;
                matrix[i * width + i] += n * (mean_i * mean_i * noise + prior);
                matrix[i * width + j] -= n * mean_i * mean_j * noise;
                matrix[i * width + frames] += n * prior;
            }
            if matrix[i * width + i] == 0.0 {
                // A frame in no pair: the row reads g_i = 1.
                matrix[i * width + i] = 1.0;
                matrix[i * width + frames] = 1.0;
            }
        }
        if let Some(solution) = solve(&mut matrix, frames) {
            for (gain, value) in out.iter_mut().zip(solution) {
                gain[c] = value;
            }
        }
    }
    Ok(out)
}

fn solve(m: &mut [f64], n: usize) -> Option<Vec<f64>> {
    let width = n + 1;
    for col in 0..n {
        let pivot = (col..n).max_by(|&a, &b| {
            m[a * width + col]
                .abs()
                .total_cmp(&m[b * width + col].abs())
        })?;
        if m[pivot * width + col].abs() < 1e-300 {
            return None;
        }
        if pivot != col {
            for k in 0..width {
                m.swap(pivot * width + k, col * width + k);
            }
        }
        for row in col + 1..n {
            let factor = m[row * width + col] / m[col * width + col];
            if factor != 0.0 {
                for k in col..width {
                    m[row * width + k] -= factor * m[col * width + k];
                }
            }
        }
    }
    let mut x = vec![0.0f64; n];
    for row in (0..n).rev() {
        let mut value = m[row * width + n];
        for k in row + 1..n {
            value -= m[row * width + k] * x[k];
        }
        x[row] = value / m[row * width + row];
    }
    x.iter().all(|v| v.is_finite()).then_some(x)
}

pub fn gained(gain: [f32; 3], row: &mut [[f32; 4]]) {
    for p in row {
        for c in 0..3 {
            p[c] *= gain[c];
        }
    }
}
