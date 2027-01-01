//! Experimental local color-line alpha solve; no FFI or editor exposure.
//!
//! Levin, Lischinski and Weiss, A Closed Form Solution to Natural Image Matting,
//! equations10–12: https://doi.org/10.1109/TPAMI.2007.1177 . Known trimap
//! constraints are exact. The prior initializes PCG only; it is not hidden
//! ground truth or an extra data term. Numerical convergence does NOT establish
//! that the image's alpha is identifiable. Missing foreground/background labels,
//! exceeded work budgets and nonconvergence refuse instead of publishing a matte.
//!
//! experimental spatial color-line alpha solver with exact known labels, a compact local stencil
//! and preconditioned conjugate gradients. The original entry point retains hard categorical labels
//! and initializer-only prior semantics; nonconvergence and absent constraint classes refuse.
//! Neither numerical convergence nor a soft prior is physical confidence.
//!
//! The checks of every pixel, the window count, the system and the solve are Blood's
//! (`blood/closed_form_matting.blood`, `blood/matting_laplacian.blood`); the refusals, the budgets and the
//! reservations are here.

use crate::pixels::GrayImage;
use crate::{
    blood,
    doc::MAX_PIXELS,
    job_control::{DrJobControl, JobContext},
    matting_input::{ConstraintInput, SoftPriorInput},
};

pub const MAX_UNKNOWN_PIXELS: usize = 500_000;
pub const MAX_ACTIVE_WINDOWS: usize = 1_000_000;
pub(crate) const MAX_STENCIL_TERMS: u64 = 20_000_000_000;

#[derive(Clone, Copy, Debug)]
pub struct ClosedFormParams {
    pub epsilon: f64,
    pub max_iterations: usize,
    pub residual_rms_tolerance: f64,
}

impl Default for ClosedFormParams {
    fn default() -> Self {
        Self {
            // Nine independent uniform8-bit quantization errors have summed
            // variance9/(12*255²). This regularizes a3x3 encoded-RGB window
            // at its measurement noise floor. Other domains select epsilon.
            epsilon: 9.0 / (12.0 * 255.0 * 255.0),
            max_iterations: 500,
            residual_rms_tolerance: 1e-6,
        }
    }
}

impl ClosedFormParams {
    pub(crate) fn validate(&self) -> Result<(), String> {
        if !self.epsilon.is_finite()
            || !(1e-9..=1.0).contains(&self.epsilon)
            || !(1..=1000).contains(&self.max_iterations)
            || !self.residual_rms_tolerance.is_finite()
            || !(1e-9..=1e-3).contains(&self.residual_rms_tolerance)
        {
            return Err(
                "closed-form matting parameters are outside finite supported ranges".into(),
            );
        }
        Ok(())
    }
}

pub struct ClosedFormMatte {
    pub alpha: GrayImage,
    pub unknown_pixels: usize,
    pub active_windows: usize,
    pub iterations: usize,
    /// True reduced-system residual before final0..1 clipping/byte encoding.
    pub residual_rms: f64,
    pub relative_residual: f64,
    pub clipped_pixels: usize,
}

/// What the solve is told, as `blood/closed_form_matting.blood` takes it: a prior of no weight
/// initializes only.
#[repr(C)]
pub(crate) struct Terms {
    pub(crate) epsilon: f64,
    pub(crate) residual_rms_tolerance: f64,
    pub(crate) prior_weight: f64,
    pub(crate) max_iterations: usize,
    pub(crate) unknown: usize,
}

/// How the solve ended, converged or not.
#[repr(C)]
#[derive(Default)]
pub(crate) struct Outcome {
    iterations: usize,
    clipped: usize,
    residual_rms: f64,
    relative_residual: f64,
}

/// Conservative scratch including output, excluding borrowed colors/trimap/prior.
/// 5N covers a full-canvas u32 index and alpha byte;260U covers the25-double
/// stencil, RHS, pixel indices and five PCG vectors with alignment headroom.
pub fn scratch_estimate(width: u32, height: u32, unknown: usize) -> Option<u64> {
    (u64::from(width) * u64::from(height))
        .checked_mul(5)?
        .checked_add((unknown as u64).checked_mul(260)?)?
        .checked_add(64 * 1024)
}

/// Immutable safe experimental API. RGB must be finite0..1 in a declared
/// caller-selected compositing domain; there is no implicit profile conversion.
/// Trimap labels are exactly0/128/255. A NULL-equivalent optional token runs
/// the same bounded algorithm without cancellation. Tokens remain single-use.
pub fn estimate(
    colors: &[[f32; 3]],
    width: u32,
    height: u32,
    trimap: &[u8],
    prior: &[u8],
    params: &ClosedFormParams,
    control: Option<&DrJobControl>,
) -> Result<ClosedFormMatte, String> {
    estimate_input(
        colors,
        (width, height),
        ConstraintInput::Legacy(trimap),
        prior,
        params,
        control,
    )
}

/// Version-1 uncertain automatic prior plus optional explicit user constraints.
/// This shares the legacy stencil, PCG, admission and residual confirmation.
/// No known sample class is required: the positive prior term removes the
/// nullspace, but cannot establish physical identifiability or qualify quality.
pub fn estimate_soft_prior(
    colors: &[[f32; 3]],
    size: (u32, u32),
    prior: &[u8],
    input: SoftPriorInput<'_>,
    params: &ClosedFormParams,
    control: Option<&DrJobControl>,
) -> Result<ClosedFormMatte, String> {
    estimate_input(
        colors,
        size,
        ConstraintInput::Soft(input),
        prior,
        params,
        control,
    )
}

fn estimate_input(
    colors: &[[f32; 3]],
    (width, height): (u32, u32),
    input: ConstraintInput<'_>,
    prior: &[u8],
    params: &ClosedFormParams,
    control: Option<&DrJobControl>,
) -> Result<ClosedFormMatte, String> {
    let _run = control.map(DrJobControl::begin).transpose()?;
    let job = control.map_or(JobContext::NONE, JobContext::new);
    estimate_input_job(colors, (width, height), input, prior, params, job)
}

pub(crate) fn estimate_input_job(
    colors: &[[f32; 3]],
    (width, height): (u32, u32),
    input: ConstraintInput<'_>,
    prior: &[u8],
    params: &ClosedFormParams,
    job: JobContext<'_>,
) -> Result<ClosedFormMatte, String> {
    let n = u64::from(width) * u64::from(height);
    let (constraints, prior_weight) = match input {
        ConstraintInput::Legacy(trimap) => (Some(trimap), 0.0),
        ConstraintInput::Soft(input) => {
            input.validate()?;
            (input.user_constraints, input.prior_weight)
        }
    };
    if width == 0
        || height == 0
        || n > MAX_PIXELS
        || colors.len() != n as usize
        || constraints.is_some_and(|labels| labels.len() != colors.len())
        || prior.len() != colors.len()
    {
        return Err("closed-form matting dimensions or buffer lengths are invalid".into());
    }
    // Missing explicit constraints makes every pixel unknown. Refuse before
    // allocating the label plane; the existing full-resolution caps stay fixed.
    if constraints.is_none() && n > MAX_UNKNOWN_PIXELS as u64 {
        return Err(format!(
            "closed-form matting has {n} unknown pixels; limit is {MAX_UNKNOWN_PIXELS}; narrow the unknown band or refine a smaller area"
        ));
    }
    let owned_labels;
    let label_scratch = if constraints.is_none() { n } else { 0 };
    let trimap = match constraints {
        Some(labels) => labels,
        None => {
            job.reserve(
                scratch_estimate(width, height, n as usize)
                    .and_then(|bytes| bytes.checked_add(n))
                    .ok_or("closed-form scratch overflow")?,
            )?;
            owned_labels = vec![128; n as usize];
            &owned_labels
        }
    };
    params.validate()?;
    let mut counts = [0_usize; 3];
    match blood::matting_labels(colors, trimap, &mut counts, blood::host(&job)) {
        3 => return Err("closed-form colors must be finite normalized RGB".into()),
        4 => return Err("closed-form trimap labels must be exactly0,128 or255".into()),
        answer => blood::finished(answer)?,
    }
    let unknown = counts[1];
    if unknown > MAX_UNKNOWN_PIXELS {
        return Err(format!(
            "closed-form matting has {unknown} unknown pixels; limit is {MAX_UNKNOWN_PIXELS}; narrow the unknown band or refine a smaller area"
        ));
    }
    if prior_weight == 0.0 && unknown > 0 && (counts[0] == 0 || counts[2] == 0) {
        return Err("closed-form matting needs known foreground and background constraints; missing translucent-foreground evidence cannot be inferred".into());
    }
    // Two preconditioner triangular sweeps plus a matrix product per iteration,
    // with true-residual confirmation and restart: five passes per iteration
    // conservatively include an extra residual product and dense vector work.
    let terms = (unknown as u64) * 25 * (5 * params.max_iterations as u64 + 3);
    if terms > MAX_STENCIL_TERMS {
        return Err(
            "closed-form matting exceeds the bounded solver work budget; narrow the unknown band or refine a smaller area"
                .into(),
        );
    }
    let (w, h) = (width as usize, height as usize);
    let mut windows = 0;
    if unknown > 0 {
        let most = MAX_ACTIVE_WINDOWS;
        match blood::matting_windows(w, h, trimap, most, &mut windows, blood::host(&job)) {
            3 => return Err("closed-form matting exceeds the bounded window budget; narrow the unknown band or refine a smaller area".into()),
            answer => blood::finished(answer)?,
        }
    }
    job.reserve(
        scratch_estimate(width, height, unknown)
            .and_then(|bytes| bytes.checked_add(label_scratch))
            .ok_or("closed-form scratch overflow")?,
    )?;
    if unknown == 0 {
        let mut output = vec![0; trimap.len()];
        let copied = blood::matting_coverage(trimap, &mut output, blood::host(&job));
        blood::finished(copied)?;
        job.report(1.0, 5)?;
        return Ok(ClosedFormMatte {
            alpha: GrayImage::from_raw(width, height, output)
                .ok_or("invalid closed-form output")?,
            unknown_pixels: 0,
            active_windows: 0,
            iterations: 0,
            residual_rms: 0.0,
            relative_residual: 0.0,
            clipped_pixels: 0,
        });
    }
    let terms = Terms {
        epsilon: params.epsilon,
        residual_rms_tolerance: params.residual_rms_tolerance,
        prior_weight,
        max_iterations: params.max_iterations,
        unknown,
    };
    let mut output = vec![0; trimap.len()];
    let mut outcome = Outcome::default();
    let answer = blood::closed_form_solve(
        colors,
        w,
        h,
        trimap,
        prior,
        &[terms],
        &mut output,
        &mut outcome,
        blood::host(&job),
    );
    let Outcome {
        iterations,
        clipped,
        residual_rms,
        relative_residual,
    } = outcome;
    match answer {
        3 => return Err("closed-form covariance is not positive definite".into()),
        4 => {
            return Err("closed-form matting produced an invalid positive-definite system".into())
        }
        5 => return Err("closed-form matting solve lost positive definiteness".into()),
        6 => return Err(format!("closed-form matting did not converge after {iterations} iterations (RMS residual {residual_rms:.6e}, relative {relative_residual:.6e}); add constraints or reduce the unknown region")),
        answer => blood::finished(answer)?,
    }
    Ok(ClosedFormMatte {
        alpha: GrayImage::from_raw(width, height, output).ok_or("invalid closed-form output")?,
        unknown_pixels: unknown,
        active_windows: windows,
        iterations,
        residual_rms,
        relative_residual,
        clipped_pixels: clipped,
    })
}
