//! The Rust kernel `blood/sampled_matting.blood` replaced, kept as its oracle: the core's own
//! code as it stood, a reservation being its checkpoint alone.

use crate::job_oracle::JobContext;
use crate::matting_samples_oracle::{Nearby, Sample, SampleIndex, CANDIDATES};
use doctored_core::pixels::GrayImage;
use doctored_core::sampled_matting::MattingParams;

const MAX_PIXELS: u64 = 100_000_000;

pub const MAX_UNKNOWN_PIXELS: usize = 1_000_000;
pub const MAX_BOUNDARY_SAMPLES: usize = 250_000;

pub struct SampledMatte {
    pub alpha: GrayImage,
    pub foreground: Vec<[f32; 3]>,
    pub background: Vec<[f32; 3]>,
    pub confidence: GrayImage,
    pub unknown_pixels: usize,
    pub unresolved_pixels: usize,
    pub foreground_samples: usize,
    pub background_samples: usize,
}

pub fn estimate(
    colors: &[[f32; 3]],
    width: u32,
    height: u32,
    trimap: &[u8],
    prior: &[u8],
    params: &MattingParams,
    job: JobContext<'_>,
) -> Result<SampledMatte, String> {
    // `DrJobControl::begin`'s checkpoint and report.
    job.report(0.0, 1)?;
    let result = estimate_inner(colors, width, height, trimap, prior, params, job)?;
    job.report(1.0, 5)?;
    Ok(result)
}

fn estimate_inner(
    colors: &[[f32; 3]],
    width: u32,
    height: u32,
    trimap: &[u8],
    prior: &[u8],
    params: &MattingParams,
    job: JobContext<'_>,
) -> Result<SampledMatte, String> {
    let n = u64::from(width) * u64::from(height);
    if width == 0
        || height == 0
        || n > MAX_PIXELS
        || n as usize != colors.len()
        || trimap.len() != colors.len()
        || prior.len() != colors.len()
    {
        return Err("matting dimensions or buffer lengths are invalid".into());
    }
    if !params.minimum_separation.is_finite()
        || params.minimum_separation <= 0.0
        || !params.maximum_residual.is_finite()
        || params.maximum_residual <= 0.0
        || !params.spatial_weight.is_finite()
        || params.spatial_weight < 0.0
    {
        return Err("matting sample parameters must be finite and positive".into());
    }
    let (w, h) = (width as usize, height as usize);
    let mut unknown = 0;
    let mut samples = [0_usize; 2];
    for i in 0..colors.len() {
        job.every(i)?;
        if colors[i]
            .iter()
            .any(|v| !v.is_finite() || !(0.0..=1.0).contains(v))
        {
            return Err("matting colors must be finite normalized RGB".into());
        }
        match trimap[i] {
            128 => unknown += 1,
            label @ (0 | 255) => {
                if boundary(trimap, w, h, i) {
                    samples[usize::from(label == 255)] += 1;
                }
            }
            _ => return Err("matting trimap labels must be exactly 0, 128 or 255".into()),
        }
    }
    if unknown > MAX_UNKNOWN_PIXELS {
        return Err(format!(
            "matting has {unknown} unknown pixels; limit is {MAX_UNKNOWN_PIXELS}; narrow the unknown band or refine a smaller area"
        ));
    }
    if samples.iter().sum::<usize>() > MAX_BOUNDARY_SAMPLES {
        return Err(format!(
            "matting boundary exceeds {MAX_BOUNDARY_SAMPLES} samples; narrow the unknown band or refine a smaller area"
        ));
    }
    if unknown > 0 && samples.contains(&0) {
        return Err("matting unknown region needs known foreground and background samples; a translucent object may require additional color evidence".into());
    }
    job.check()?;
    let mut foreground_samples = Vec::with_capacity(samples[1]);
    let mut background_samples = Vec::with_capacity(samples[0]);
    for i in 0..colors.len() {
        job.every(i)?;
        if trimap[i] != 128 && boundary(trimap, w, h, i) {
            let sample = Sample {
                x: (i % w) as u32,
                y: (i / w) as u32,
                rgb: colors[i],
            };
            if trimap[i] == 255 {
                foreground_samples.push(sample);
            } else {
                background_samples.push(sample);
            }
        }
    }
    let foreground_index = SampleIndex::new(foreground_samples, job)?;
    let background_index = SampleIndex::new(background_samples, job)?;
    job.report(0.15, 6)?;
    let mut alpha = vec![0; colors.len()];
    let mut confidence = vec![0; colors.len()];
    let mut foreground = vec![[0.0; 3]; colors.len()];
    let mut background = vec![[0.0; 3]; colors.len()];
    let mut unresolved = 0;
    let mut nearby_f = [Nearby::default(); CANDIDATES];
    let mut nearby_b = [Nearby::default(); CANDIDATES];
    for i in 0..colors.len() {
        // A pixel tests at most256 sample pairs. Poll every64 targets rather
        // than the dense-cell interval to keep cancellation bounded.
        if i & 63 == 0 {
            job.check()?;
        }
        match trimap[i] {
            255 => {
                alpha[i] = 255;
                foreground[i] = colors[i];
                confidence[i] = 255;
            }
            0 => {
                background[i] = colors[i];
                confidence[i] = 255;
            }
            _ => {
                alpha[i] = prior[i];
                let x = (i % w) as u32;
                let y = (i / w) as u32;
                let f_count = foreground_index.nearby(x, y, &mut nearby_f, job)?;
                let b_count = background_index.nearby(x, y, &mut nearby_b, job)?;
                let found = choose_pair(
                    colors[i],
                    &nearby_f[..f_count],
                    &nearby_b[..b_count],
                    params,
                );
                if let Some(fit) = found {
                    alpha[i] = (fit.alpha * 255.0).round() as u8;
                    foreground[i] = fit.foreground;
                    background[i] = fit.background;
                    confidence[i] = (fit.confidence * 255.0).round().max(1.0) as u8;
                } else {
                    unresolved += 1;
                }
            }
        }
        if i % w == w - 1 {
            job.report(0.15 + 0.85 * (i + 1) as f64 / colors.len() as f64, 6)?;
        }
    }
    Ok(SampledMatte {
        alpha: GrayImage::from_raw(width, height, alpha).ok_or("invalid matting output")?,
        foreground,
        background,
        confidence: GrayImage::from_raw(width, height, confidence)
            .ok_or("invalid confidence output")?,
        unknown_pixels: unknown,
        unresolved_pixels: unresolved,
        foreground_samples: samples[1],
        background_samples: samples[0],
    })
}

fn boundary(trimap: &[u8], w: usize, h: usize, i: usize) -> bool {
    let (x, y) = (i % w, i / w);
    (x > 0 && trimap[i - 1] == 128)
        || (x + 1 < w && trimap[i + 1] == 128)
        || (y > 0 && trimap[i - w] == 128)
        || (y + 1 < h && trimap[i + w] == 128)
}

pub struct Fit {
    pub alpha: f32,
    pub foreground: [f32; 3],
    pub background: [f32; 3],
    pub confidence: f32,
}

pub fn choose_pair(
    color: [f32; 3],
    f: &[Nearby],
    b: &[Nearby],
    params: &MattingParams,
) -> Option<Fit> {
    let nearest_f = f.first()?.distance.max(1.0);
    let nearest_b = b.first()?.distance.max(1.0);
    let mut best_cost = f32::INFINITY;
    let mut best = None;
    for foreground in f {
        for background in b {
            let fc = foreground.sample.rgb;
            let bc = background.sample.rgb;
            let mut numerator = 0.0;
            let mut denominator = 0.0;
            for channel in 0..3 {
                let difference = fc[channel] - bc[channel];
                numerator += (color[channel] - bc[channel]) * difference;
                denominator += difference * difference;
            }
            let separation = denominator.sqrt();
            if separation <= params.minimum_separation {
                continue;
            }
            let alpha = (numerator / denominator).clamp(0.0, 1.0);
            let residual = (0..3)
                .map(|c| (color[c] - (alpha * fc[c] + (1.0 - alpha) * bc[c])).powi(2))
                .sum::<f32>()
                .sqrt();
            if residual >= params.maximum_residual {
                continue;
            }
            let spatial = foreground.distance / nearest_f + background.distance / nearest_b;
            let cost = residual + params.spatial_weight * spatial;
            if cost < best_cost {
                best_cost = cost;
                let separation_confidence =
                    ((separation - params.minimum_separation) / params.minimum_separation).min(1.0);
                best = Some(Fit {
                    alpha,
                    foreground: fc,
                    background: bc,
                    confidence: separation_confidence * (1.0 - residual / params.maximum_residual),
                });
            }
        }
    }
    best
}
