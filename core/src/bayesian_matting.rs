//! Experimental source-only joint Bayesian alpha/foreground/background model.
//!
//! Chuang et al. (CVPR 2001) supplies the Gaussian compositing objective. This
//! bounded adaptation uses a finite automatic alpha prior and source-derived
//! color supports, not a supplied ground-truth trimap. Automatic supports are
//! uncertain distribution observations; only explicit user labels pin alpha.
//! Every automatic endpoint is solved. No source/reference names enter this API.
//!
//! Uncertain eroded source-color supports feed shared bounded spatial/color sampling and one
//! weighted Gaussian per class; no reference or fixture name enters inference. Conditional Gaussian
//! color solves share the existing3x3 SPD factor; bounded scalar alpha search is not a
//! convergence/opacity claim. Whole-call objective-evaluation and measured spatial-node caps are
//! separate. Exact known labels, source endpoints, input purity and cancellation are independently
//! tested.
//!
//! The passes over the picture are Blood's (`blood/bayesian_matting.blood`, `blood/matting_samples.blood`); the
//! refusals, the caps and the reservation are here.
use crate::pixels::GrayImage;
use crate::{
    bayesian_color, blood,
    doc::MAX_PIXELS,
    job_control::{DrJobControl, JobContext},
    sampled_matting::{MAX_BOUNDARY_SAMPLES, VISITS_EXCEEDED},
};

/// Objective evaluations only; spatial lookup has its own measured cap.
pub const MAX_JOINT_EVALUATIONS: u64 = 200_000_000;
pub const MAX_SPATIAL_VISITS: u64 = 2_000_000_000;
const SCRATCH_OVERHEAD: u64 = 16 * 1024 * 1024;

pub struct BayesianMatte {
    pub alpha: GrayImage,
    pub foreground: Vec<[f32; 3]>,
    pub foreground_samples: usize,
    pub background_samples: usize,
    pub automatic_foreground_support: usize,
    pub automatic_background_support: usize,
    pub joint_evaluations: u64,
    pub spatial_node_visits: u64,
    pub alpha_changed_pixels: usize,
    pub high_prior_alpha_changed_pixels: usize,
    pub foreground_changed_pixels: usize,
}

/// What an estimate counts, as `blood/bayesian_matting.blood` keeps it. A pair is the background's,
/// then the foreground's.
#[repr(C)]
#[derive(Default)]
pub(crate) struct Counts {
    samples: [usize; 2],
    automatic_support: [usize; 2],
    evaluations: u64,
    visits_left: u64,
    alpha_changed: usize,
    high_prior_alpha_changed: usize,
    foreground_changed: usize,
}

/// All RGB is finite normalized encoded RGB from an opaque observed composite.
/// Unknown user labels are128; only0/255 are hard constraints. No automatic
/// seed is a hard constraint or a claim of physical opacity. Missing either
/// color population, memory/work excess and cancellation refuse atomically.
/// `working_limit` includes borrowed colors/prior/labels plus returned buffers.
pub fn estimate(
    colors: &[[f32; 3]],
    size: (u32, u32),
    prior: &[u8],
    user: &[u8],
    working_limit: u64,
    control: Option<&DrJobControl>,
) -> Result<BayesianMatte, String> {
    let _run = control.map(DrJobControl::begin).transpose()?;
    let job = control.map_or(JobContext::NONE, JobContext::new);
    let (w, h) = (size.0 as usize, size.1 as usize);
    let n = u64::from(size.0) * u64::from(size.1);
    if n == 0
        || n > MAX_PIXELS
        || colors.len() != n as usize
        || prior.len() != colors.len()
        || user.len() != colors.len()
    {
        return Err("bayesian matting dimensions or buffers are invalid".into());
    }
    let mut unknown = 0_u64;
    match blood::bayesian_unknown(colors, user, &mut unknown, blood::host(&job)) {
        3 => {
            return Err(
                "bayesian matting requires normalized RGB and categorical user labels".into(),
            )
        }
        answer => blood::finished(answer)?,
    }
    let forecast = unknown
        .checked_mul(bayesian_color::MAX_EVALUATIONS as u64)
        .ok_or("bayesian matting work overflow")?;
    if forecast > MAX_JOINT_EVALUATIONS {
        return Err(format!(
            "bayesian matting joint work {forecast} exceeds {MAX_JOINT_EVALUATIONS}; narrow the unknown band or refine a smaller area"
        ));
    }
    // 14N borrowed, 13N output, sequential 8N distance scratch, support bytes,
    // and a bounded spatial/color sample index. Factor2 covers vector capacity
    // and the existing distance transform's row/column scratch even for1xN.
    let scratch = 64 * n + SCRATCH_OVERHEAD;
    if working_limit == 0 || scratch + 14 * n > working_limit {
        return Err("bayesian matting exceeds its complete working-memory allowance".into());
    }
    job.reserve(scratch)?;
    let mut counts = Counts {
        visits_left: MAX_SPATIAL_VISITS,
        ..Counts::default()
    };
    let mut alpha = vec![0; n as usize];
    let mut foreground = vec![[0.0; 3]; n as usize];
    if unknown == 0 {
        blood::finished(blood::bayesian_hard(
            colors,
            prior,
            user,
            &mut alpha,
            &mut foreground,
            &mut counts,
            blood::host(&job),
        ))?;
    } else {
        let answer = blood::bayesian_estimate(
            colors,
            w,
            h,
            prior,
            user,
            MAX_BOUNDARY_SAMPLES,
            &mut alpha,
            &mut foreground,
            &mut counts,
            blood::host(&job),
        );
        if let Some(why) = bayesian_color::refused(answer) {
            return Err(why.into());
        }
        match answer {
            9 => return Err(format!("bayesian matting lacks source-derived color support: foreground {}, background {}; automatic support is not observed opaque truth", counts.samples[1], counts.samples[0])),
            10 => {
                return Err(
                    "bayesian matting exceeds the unchanged boundary-sample cap; narrow the unknown band or refine a smaller area"
                        .into(),
                )
            }
            11 => return Err(VISITS_EXCEEDED.into()),
            answer => blood::finished(answer)?,
        }
    }
    Ok(BayesianMatte {
        alpha: GrayImage::from_raw(size.0, size.1, alpha).ok_or("invalid bayesian matte")?,
        foreground,
        foreground_samples: counts.samples[1],
        background_samples: counts.samples[0],
        automatic_foreground_support: counts.automatic_support[1],
        automatic_background_support: counts.automatic_support[0],
        joint_evaluations: counts.evaluations,
        spatial_node_visits: MAX_SPATIAL_VISITS - counts.visits_left,
        alpha_changed_pixels: counts.alpha_changed,
        high_prior_alpha_changed_pixels: counts.high_prior_alpha_changed,
        foreground_changed_pixels: counts.foreground_changed,
    })
}
