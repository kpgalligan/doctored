//! The matting solvers and the mask kernels beside them, for `core/tests/blood_{matting,masks}.rs`: each under
//! plain types, with a job as its control, and what an answer hides.

use serde_json::Value;

use crate::blood;
use crate::closed_form_matting::{ClosedFormParams, Terms};
use crate::job_control::{DrJobControl, JobContext};
use crate::matting_input::ConstraintInput;
use crate::sampled_matting::MattingParams;
use crate::{
    closed_form_matting, color_range_band, foreground_solve, inpaint_source_mask, mask_grow,
    model_mask, trimap_strokes, unpremultiply,
};

pub use crate::bayesian_color::Gaussian;
pub use crate::color_range_band::{band_coverage, cluster_radius, cluster_weight, ramp};
pub use crate::mask_grow::{holds, union_with, union_with_canvas, widened, CanvasSpan, PlaneRect};
pub use crate::model_mask::{ModelMaskRequest, Values};
pub use crate::trimap_strokes::Segment;
pub use crate::unpremultiply::straight;

/// A boundary sample, as `blood/matting_samples.blood` keeps it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Sample {
    pub x: u32,
    pub y: u32,
    pub rgb: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Nearby {
    pub sample: Sample,
    pub distance: f32,
}

/// The pair of samples a pixel is mixed from, as `blood/sampled_matting.blood` answers it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Fit {
    pub alpha: f32,
    pub foreground: [f32; 3],
    pub background: [f32; 3],
    pub confidence: f32,
}

/// What an index of `points` finds from each place of `at`, 16 candidates and their count a place, and the visits
/// left of `allowance`.
#[allow(clippy::type_complexity)]
pub fn nearby(
    points: &[Sample],
    at: &[[u32; 2]],
    mut allowance: u64,
    control: &DrJobControl,
) -> Result<(Vec<Nearby>, Vec<usize>, u64), String> {
    let job = JobContext::new(control);
    let mut out = vec![Nearby::default(); at.len() * 16];
    let mut counts = vec![0; at.len()];
    let host = blood::host(&job);
    match blood::sampled_nearby(points, at, &mut allowance, &mut out, &mut counts, host) {
        3 => return Err(crate::sampled_matting::VISITS_EXCEEDED.into()),
        answer => blood::finished(answer)?,
    }
    Ok((out, counts, allowance))
}

pub fn pair(color: [f32; 3], f: &[Nearby], b: &[Nearby], params: &MattingParams) -> Option<Fit> {
    let (mut fit, mut found) = (Fit::default(), false);
    blood::sampled_pair(
        &color,
        f,
        b,
        std::slice::from_ref(params),
        &mut fit,
        &mut found,
    );
    found.then_some(fit)
}

pub fn distribution(samples: &[Nearby]) -> Gaussian {
    let mut out = Gaussian {
        mean: [0.0; 3],
        covariance: [[0.0; 3]; 3],
    };
    blood::bayesian_distribution(samples, &mut out);
    out
}

/// The status of a closed-form solve, its system's rows and right side, and its solution.
#[allow(clippy::type_complexity)]
pub fn closed_form(
    colors: &[[f32; 3]],
    size: (u32, u32),
    trimap: &[u8],
    prior: &[u8],
    prior_weight: f64,
    params: &ClosedFormParams,
) -> (i32, Vec<[f64; 25]>, Vec<f64>, Vec<f64>) {
    let unknown = trimap.iter().filter(|&&label| label == 128).count();
    let terms = Terms {
        epsilon: params.epsilon,
        residual_rms_tolerance: params.residual_rms_tolerance,
        prior_weight,
        max_iterations: params.max_iterations,
        unknown,
    };
    let mut rows = vec![[0.0; 25]; unknown];
    let (mut rhs, mut values) = (vec![0.0; unknown], vec![0.0; unknown]);
    let status = blood::closed_form_values(
        colors,
        size.0 as usize,
        size.1 as usize,
        trimap,
        prior,
        &[terms],
        &mut rows,
        &mut rhs,
        &mut values,
    );
    (status, rows, rhs, values)
}

/// A closed-form matte of hard labels as its caller's job sees it: the alpha, and the solve's
/// iterations, clipped pixels and residuals.
#[allow(clippy::type_complexity)]
pub fn closed_form_job(
    colors: &[[f32; 3]],
    size: (u32, u32),
    trimap: &[u8],
    prior: &[u8],
    params: &ClosedFormParams,
    control: &DrJobControl,
) -> Result<(Vec<u8>, usize, usize, [f64; 2]), String> {
    let input = ConstraintInput::Legacy(trimap);
    let job = JobContext::new(control);
    let m = closed_form_matting::estimate_input_job(colors, size, input, prior, params, job)?;
    let residuals = [m.residual_rms, m.relative_residual];
    Ok((
        m.alpha.into_raw(),
        m.iterations,
        m.clipped_pixels,
        residuals,
    ))
}

pub fn strokes(
    input: &[u8],
    size: (u32, u32),
    json: &str,
    control: &DrJobControl,
) -> Result<Vec<u8>, String> {
    trimap_strokes::apply_strokes(input, size.0, size.1, json, JobContext::new(control))
}

pub fn segment(a: [f64; 2], b: [f64; 2], radius: f64, size: (u32, u32)) -> Segment {
    Segment::new(a, b, radius, size.0, size.1)
}

/// The squared distances of `at`, which a segment holds up to its radius squared.
pub fn segment_distances(segment: &Segment, at: &[[f64; 2]]) -> Vec<f64> {
    let mut out = vec![0.0; at.len()];
    blood::segment_distances(std::slice::from_ref(segment), at, &mut out);
    out
}

/// Content-Aware Fill's source permission of a request's JSON.
pub fn source_mask(
    json: Value,
    size: (u32, u32),
    control: &DrJobControl,
) -> Result<Vec<bool>, String> {
    let mask: inpaint_source_mask::SourceMask =
        serde_json::from_value(json).map_err(|e| e.to_string())?;
    mask.compile(size.0, size.1, JobContext::new(control))
}

pub fn foreground(
    input: Vec<[f32; 4]>,
    size: (u32, u32),
    control: &DrJobControl,
) -> Result<Vec<[f32; 6]>, String> {
    foreground_solve::solve(input, size, JobContext::new(control))
}

/// Each pixel's next colors from `colors` as they stand, in binary64.
pub fn foreground_relaxed(
    input: &[[f32; 4]],
    size: (usize, usize),
    colors: &[[f32; 6]],
) -> Vec<[f64; 6]> {
    let mut out = vec![[0.0; 6]; input.len()];
    let (input, colors) = (input.as_flattened(), colors.as_flattened());
    blood::foreground_relaxed(input, size.0, size.1, colors, &mut out);
    out
}

pub fn straighten_u8(pixel: &mut [u8]) {
    unpremultiply::straighten_u8(pixel);
}

pub fn straighten_u16(pixel: &mut [u16]) {
    unpremultiply::straighten_u16(pixel);
}

pub fn settled_u8(
    samples: Vec<u8>,
    from: PlaneRect,
    stored: PlaneRect,
    outside: u8,
) -> Option<(PlaneRect, Vec<u8>)> {
    mask_grow::settled(samples, from, stored, outside)
}

pub fn settled_u16(
    samples: Vec<u16>,
    from: PlaneRect,
    stored: PlaneRect,
    outside: u16,
) -> Option<(PlaneRect, Vec<u16>)> {
    mask_grow::settled(samples, from, stored, outside)
}

pub fn grown_u8(samples: &[u8], from: PlaneRect, to: PlaneRect, outside: u8) -> Option<Vec<u8>> {
    mask_grow::grown(samples, from, to, outside)
}

pub fn grown_u16(
    samples: &[u16],
    from: PlaneRect,
    to: PlaneRect,
    outside: u16,
) -> Option<Vec<u16>> {
    mask_grow::grown(samples, from, to, outside)
}

pub fn model_coverage(
    plane: &[f32],
    size: (u32, u32, u32),
    request: &ModelMaskRequest,
    clip: Option<&[u8]>,
    canvas: (u32, u32),
    control: &DrJobControl,
) -> Result<(Vec<u16>, u64), String> {
    let job = JobContext::new(control);
    model_mask::model_mask_coverage(plane, size, request, clip, canvas, job)
}

/// A summed plane at a position, before its threshold.
pub fn model_sample(summed: &[f32], size: (usize, usize), at: (f64, f64)) -> f64 {
    let mut out = 0.0;
    blood::model_sample(summed, size.0, size.1, at.0, at.1, &mut out);
    out
}

pub fn skin_coverage(lab: [f32; 3], fuzziness: f32) -> f32 {
    color_range_band::skin_coverage([0.0; 3], lab, fuzziness)
}
