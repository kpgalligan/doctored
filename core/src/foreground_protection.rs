//! Experimental source-only restriction of foreground color correction.
//!
//! This hypothesis protects pixels outside a low-coverage footprint and pixels
//! matching nearby high-prior observed foreground colors. It does not infer
//! physical opacity, change alpha, or qualify decontamination by construction.
//! Source and prior may themselves be ambiguous; the original opaque/color
//! gates must score the complete output without exemptions.
//!
//! failed source-only color-protection hypothesis over the existing foreground estimate, with a
//! declared low-alpha footprint, nearby observed foreground support, exact user-known RGB, bounded
//! samples and cancellation. It never changes alpha or uses reference colors; all original combined
//! gates remain mandatory.
//!
//! The passes over the picture are Blood's (`blood/foreground_protection.blood`); the refusals, the cap and
//! the reservation are here.
use crate::pixels::{GrayImage, RgbaImage};
use crate::{
    blood,
    doc::MAX_PIXELS,
    job_control::{DrJobControl, JobContext},
};

/// How far Blood looks around a pixel each way.
const RADIUS: u32 = 16;
const MAX_SAMPLE_CHECKS: u64 = 250_000_000;

pub struct ProtectedForeground {
    /// None means unchanged source RGB, not unchanged estimated RGB.
    pub image: Option<RgbaImage>,
    pub eligible_pixels: usize,
    pub protected_by_source_color: usize,
    pub corrected_pixels: usize,
}

/// Immutable encoded-RGBA8 research API. User labels must be exact 0/128/255;
/// all user-known pixels retain source RGB. Inputs must share opaque extent.
pub fn protect(
    source: &RgbaImage,
    estimated: &RgbaImage,
    alpha: &GrayImage,
    prior: &GrayImage,
    user_constraints: &[u8],
    control: Option<&DrJobControl>,
) -> Result<ProtectedForeground, String> {
    let _run = control.map(DrJobControl::begin).transpose()?;
    let job = control.map_or(JobContext::NONE, JobContext::new);
    let (w, h) = source.dimensions();
    let n = u64::from(w) * u64::from(h);
    if n == 0
        || n > MAX_PIXELS
        || estimated.dimensions() != (w, h)
        || alpha.dimensions() != (w, h)
        || prior.dimensions() != (w, h)
        || user_constraints.len() != n as usize
    {
        return Err("foreground protection dimensions or buffer lengths are invalid".into());
    }
    let (alpha, prior) = (alpha.as_raw(), prior.as_raw());
    let mut eligible_pixels = 0;
    match blood::protection_eligible(
        source.as_raw(),
        estimated.as_raw(),
        alpha,
        prior,
        user_constraints,
        &mut eligible_pixels,
        blood::host(&job),
    ) {
        3 => {
            return Err(
                "foreground protection requires opaque pixels and categorical user labels".into(),
            )
        }
        answer => blood::finished(answer)?,
    }
    let checks = eligible_pixels as u64 * u64::from(2 * RADIUS + 1).pow(2);
    if checks > MAX_SAMPLE_CHECKS {
        return Err(
            "foreground protection exceeds the bounded local-sample budget; narrow the unknown band or refine a smaller area"
                .into(),
        );
    }
    if eligible_pixels == 0 {
        return Ok(ProtectedForeground {
            image: None,
            eligible_pixels,
            protected_by_source_color: 0,
            corrected_pixels: 0,
        });
    }
    job.reserve(n * 4 + 64 * 1024)?;
    let mut bytes = vec![0; source.as_raw().len()];
    let mut counts = [0; 2];
    blood::finished(blood::protection_protect(
        source.as_raw(),
        estimated.as_raw(),
        w as usize,
        h as usize,
        alpha,
        prior,
        user_constraints,
        &mut bytes,
        &mut counts,
        blood::host(&job),
    ))?;
    let [protected, corrected] = counts;
    let output = RgbaImage::from_raw(w, h, bytes).ok_or("invalid foreground protection output")?;
    Ok(ProtectedForeground {
        image: (corrected > 0).then_some(output),
        eligible_pixels,
        protected_by_source_color: protected,
        corrected_pixels: corrected,
    })
}
