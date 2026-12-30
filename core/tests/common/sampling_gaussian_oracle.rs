//! The Rust kernel `blood/sampling_gaussian.blood` replaced, kept as its oracle: the core's own code as it
//! stood, its range an `extended` flag.

use crate::job_oracle::reserved_vec;

pub const EXTENDED_TAIL: f64 = 1e-7;

fn half_width(sigma: f64, extended: bool) -> i64 {
    match extended {
        false => (3.0 * sigma).ceil() as i64,
        true => {
            let weight = |k: i64| (-0.5 * (k as f64 / sigma).powi(2)).exp();
            let far = (8.0 * sigma).ceil() as i64;
            let total = 1.0 + 2.0 * (1..=far).map(weight).sum::<f64>();
            let mut dropped = 0.0;
            let mut half = far;
            while half > 0 {
                let next = dropped + 2.0 * weight(half);
                if next >= EXTENDED_TAIL * total {
                    break;
                }
                dropped = next;
                half -= 1;
            }
            half
        }
    }
}

fn taps_of(sigma: f64, half: i64) -> Result<Vec<f64>, String> {
    if !sigma.is_finite() || sigma <= 0.0 {
        return Err("Gaussian sigma must be finite and positive".into());
    }
    let mut weights = reserved_vec((2 * half + 1) as usize)?;
    for k in -half..=half {
        weights.push((-0.5 * (k as f64 / sigma).powi(2)).exp());
    }
    let sum: f64 = weights.iter().sum();
    for weight in &mut weights {
        *weight /= sum;
    }
    Ok(weights)
}

pub fn gaussian_taps_in(sigma: f64, extended: bool) -> Result<Vec<f64>, String> {
    taps_of(sigma, half_width(sigma, extended))
}
