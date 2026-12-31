//! Bounded per-pixel research joint alpha/foreground/background estimation.
//! Gaussian conditional colors follow Chuang et al., Bayesian Matting (2001),
//! with a finite Gaussian alpha prior added to the original joint MAP energy.
//! The 3x3 Schur complement shares the color-line solver's Cholesky routines.
//! Grid and golden-section samples are an approximation, not a convergence or
//! opacity guarantee. Inputs and outputs use one caller-selected RGB domain.
//!
//! The estimate is Blood's (`blood/bayesian_color.blood`).

use crate::blood;

/// Variance of one uniform encoded-byte quantization error, not camera-noise
/// calibration. Caller-supplied color covariances include this same floor.
pub const OBSERVATION_VARIANCE: f64 = 1.0 / (12.0 * 255.0 * 255.0);
/// Nine grid points, prior, color projection, and ten golden-section samples.
pub const MAX_EVALUATIONS: usize = 21;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Gaussian {
    pub mean: [f64; 3],
    /// Finite, exactly symmetric positive-definite covariance.
    pub covariance: [[f64; 3]; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Estimate {
    pub alpha: f64,
    pub foreground: [f64; 3],
    pub background: [f64; 3],
    /// Full joint objective of the returned, gamut-clipped colors. Includes
    /// color covariance log determinants; omits shared Gaussian constants.
    pub objective: f64,
    pub evaluations: usize,
}

/// Return an immutable bounded approximation. Automatic prior endpoints are
/// uncertain; `fixed_alpha` alone restricts alpha exactly. At a fixed endpoint
/// the observed corresponding F/B color is retained exactly. Malformed input,
/// non-SPD covariance, or nonfinite intermediate arithmetic refuses.
pub fn estimate(
    color: [f64; 3],
    prior: f64,
    foreground: &Gaussian,
    background: &Gaussian,
    fixed_alpha: Option<f64>,
) -> Result<Estimate, String> {
    let mut out = Estimate {
        alpha: 0.0,
        foreground: [0.0; 3],
        background: [0.0; 3],
        objective: 0.0,
        evaluations: 0,
    };
    let gaussians = [*foreground, *background];
    let fixed_alpha = fixed_alpha.as_slice();
    let answer = blood::bayesian_color(&color, prior, &gaussians, fixed_alpha, &mut out);
    refused(answer).map_or(Ok(out), |why| Err(why.into()))
}

/// The refusal a kernel that estimates pixels answered, if it is one.
pub(crate) fn refused(answer: i32) -> Option<&'static str> {
    Some(match answer {
        3 => "bayesian color requires finite normalized colors and alpha",
        4 => "bayesian color requires normalized means and finite symmetric covariance",
        5 => "bayesian color covariance is not positive definite",
        6 => "closed-form covariance is not positive definite",
        7 => "bayesian color arithmetic is not finite",
        8 => "bayesian color objective is not finite",
        _ => return None,
    })
}
