//! The Rust kernel `blood/model_mask.blood` replaced, kept as its oracle: the core's own code as
//! it stood, but for its request.

use crate::job_oracle::{reserved_vec, JobContext};
use crate::sampling_radial_oracle::sample_exact;
use doctored_core::blood::probe::matting::{ModelMaskRequest, Values};

pub const MAX_PLANE_SIDE: u32 = 4096;
pub const MAX_CHANNELS: u32 = 16;
pub const COVERAGE_FLOOR: f64 = 1.0 / 256.0;

pub fn check_plane(len: usize, (pw, ph, pc): (u32, u32, u32)) -> Result<usize, String> {
    if pw == 0 || ph == 0 || pc == 0 {
        return Err("model output plane must have a positive size and channel count".into());
    }
    if pw > MAX_PLANE_SIDE || ph > MAX_PLANE_SIDE || pc > MAX_CHANNELS {
        return Err(format!(
            "model output plane is larger than {MAX_PLANE_SIDE} px a side or {MAX_CHANNELS} channels"
        ));
    }
    let cell = pw as usize * ph as usize;
    let expected = cell * pc as usize;
    if len != expected {
        return Err(format!(
            "model output has {len} samples; {pw} x {ph} x {pc} needs {expected}"
        ));
    }
    Ok(cell)
}

pub fn model_mask_coverage(
    plane: &[f32],
    size: (u32, u32, u32),
    request: &ModelMaskRequest,
    clip: Option<&[u8]>,
    canvas: (u32, u32),
    job: JobContext<'_>,
) -> Result<(Vec<u16>, u64), String> {
    let cell = check_plane(plane.len(), size)?;
    let (pw, ph, pc) = size;
    let n = canvas.0 as usize * canvas.1 as usize;
    if clip.is_some_and(|c| c.len() != n) {
        return Err("model mask clip must be canvas-sized".into());
    }
    if request.channels.iter().any(|&c| c >= pc as usize) {
        return Err(format!(
            "a model mask channel is not in the model output ({pc} channels)"
        ));
    }
    let [fx, fy, fw, fh] = request.frame;
    if fw == 0
        || fh == 0
        || u64::from(fx) + u64::from(fw) > u64::from(canvas.0)
        || u64::from(fy) + u64::from(fh) > u64::from(canvas.1)
    {
        return Err("the model mask frame lies outside the canvas".into());
    }
    let mut summed: Vec<f32> = reserved_vec(cell)?;
    summed.resize(cell, 0.0);
    for &c in &request.channels {
        job.check()?;
        for (sum, &s) in summed.iter_mut().zip(&plane[c * cell..(c + 1) * cell]) {
            *sum += s;
        }
    }
    if summed.iter().any(|s| !s.is_finite()) {
        return Err("model output is not finite".into());
    }
    let mut output: Vec<u16> = reserved_vec(n)?;
    output.resize(n, 0);
    // The summed value rides in the red channel of an opaque sample, so
    // `sample_exact`'s premultiplication (by alpha 1) leaves it unchanged.
    let read = |i: usize| [summed[i], 0.0, 0.0, 1.0];
    let (sx, sy) = (f64::from(pw) / f64::from(fw), f64::from(ph) / f64::from(fh));
    let width = canvas.0 as usize;
    let mut covered = 0u64;
    for y in fy..fy + fh {
        job.report(f64::from(y - fy) / f64::from(fh), 0)?;
        let v = (f64::from(y - fy) + 0.5) * sy;
        let row = y as usize * width;
        for x in fx..fx + fw {
            let u = (f64::from(x - fx) + 0.5) * sx;
            let s = sample_exact(&read, (pw as usize, ph as usize), (u, v), true)[0];
            let value = match request.values {
                Values::Logit => {
                    if s > 0.0 {
                        1.0
                    } else {
                        0.0
                    }
                }
                Values::Probability => s.clamp(0.0, 1.0),
            };
            let value = if value < COVERAGE_FLOOR { 0.0 } else { value };
            let index = row + x as usize;
            let keep = clip.map_or(1.0, |c| f64::from(c[index]) / 255.0);
            let sample = (value * keep * 65535.0).round() as u16;
            if sample >= 32768 {
                covered += 1;
            }
            output[index] = sample;
        }
    }
    job.check()?;
    Ok((output, covered))
}
