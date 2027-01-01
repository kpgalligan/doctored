//! Experimental full-resolution local soft-prior matting with bounded tiles.
//!
//! Each 256px output tile solves the shared closed-form objective with a 16px
//! context halo, then copies its central samples. This is a declared local
//! approximation: tile convergence is not convergence of the global system.
//! No resizing, automatic hard labels, overlap blending or reference input.
//! Aggregate stencil-work admission includes every repeated halo pixel and
//! lowers the iteration ceiling to remain inside the original 20B budget.
//!
//! `tiled_soft_matting.rs` adds bounded native-resolution local solves with a halo and aggregate
//! work admission; local convergence is not global convergence.
//!
//! The tiles' places and their copies in and out are Blood's (`blood/tiled_soft_matting.blood`). The loop over
//! them is here, since each solve reserves for itself.
use crate::pixels::GrayImage;
use crate::{
    blood,
    closed_form_matting::{
        estimate_input_job, scratch_estimate, ClosedFormParams, MAX_STENCIL_TERMS,
    },
    doc::MAX_PIXELS,
    job_control::{DrJobControl, JobContext},
    matting_input::{ConstraintInput, SoftPriorInput},
};

pub struct TiledSoftMatte {
    pub alpha: GrayImage,
    pub tile_count: usize,
    pub processed_tile_pixels: u64,
    pub iteration_limit: usize,
    pub iterations_total: usize,
    pub maximum_tile_residual_rms: f64,
    pub estimated_stencil_terms: u64,
}

/// A tile's own pixels, and those its solve reads: left, top, right and bottom.
#[repr(C)]
#[derive(Default)]
pub(crate) struct Tile {
    output: [u32; 4],
    sample: [u32; 4],
}

/// The tiles' count, the pixels all their solves read, and the most one reads.
#[repr(C)]
#[derive(Default)]
pub(crate) struct Survey {
    count: usize,
    processed: u64,
    largest: u64,
}

/// Pure full-resolution experimental API. Only explicit user constraints are
/// exact. Every local solve must converge, or the entire call returns an error.
/// Borrowed full source/prior/constraints are excluded from scratch admission.
pub fn estimate(
    colors: &[[f32; 3]],
    (width, height): (u32, u32),
    prior: &[u8],
    input: SoftPriorInput<'_>,
    params: &ClosedFormParams,
    control: Option<&DrJobControl>,
) -> Result<TiledSoftMatte, String> {
    let _run = control.map(DrJobControl::begin).transpose()?;
    let job = control.map_or(JobContext::NONE, JobContext::new);
    input.validate()?;
    params.validate()?;
    let pixels = u64::from(width) * u64::from(height);
    if pixels == 0
        || pixels > MAX_PIXELS
        || colors.len() != pixels as usize
        || prior.len() != colors.len()
        || input
            .user_constraints
            .is_some_and(|p| p.len() != colors.len())
    {
        return Err("tiled matting dimensions or buffer lengths are invalid".into());
    }
    let mut survey = Survey::default();
    let answer = blood::matting_tiles(width, height, &mut survey, blood::host(&job));
    blood::finished(answer)?;
    let Survey {
        count: tile_count,
        processed,
        largest,
    } = survey;
    let iteration_limit = ((MAX_STENCIL_TERMS / (25 * processed)).saturating_sub(3) / 5)
        .min(params.max_iterations as u64) as usize;
    if iteration_limit == 0 {
        return Err(
            "tiled matting exceeds the aggregate bounded solver work budget; narrow the unknown band or refine a smaller area"
                .into(),
        );
    }
    let estimated_stencil_terms = processed * 25 * (5 * iteration_limit as u64 + 3);
    // One full output, per-tile borrowed-field copies (12-byte RGB + 2 masks),
    // and the existing solver's conservative 265-byte per-pixel peak.
    let reservation = pixels
        + 14 * largest
        + scratch_estimate(largest as u32, 1, largest as usize)
            .ok_or("tiled matting scratch overflow")?;
    job.reserve(reservation)?;
    let job = job.with_reservation_floor(reservation);
    let mut output = vec![0; pixels as usize];
    let mut iterations_total = 0;
    let mut max_residual = 0_f64;
    let local_params = ClosedFormParams {
        max_iterations: iteration_limit,
        ..*params
    };
    let columns = width as usize;
    for number in 0..tile_count {
        let mut tile = [Tile::default()];
        blood::matting_tile(width, height, number, &mut tile[0]);
        let [x, y, right, bottom] = tile[0].sample;
        let (w, h) = (right - x, bottom - y);
        let area = w as usize * h as usize;
        let mut tile_colors = vec![[0.0; 3]; area];
        let mut tile_prior = vec![0; area];
        let mut tile_labels = vec![0; area];
        blood::finished(blood::matting_tile_gather(
            colors,
            prior,
            input.user_constraints.unwrap_or_default(),
            columns,
            &tile,
            &mut tile_colors,
            &mut tile_prior,
            &mut tile_labels,
            blood::host(&job),
        ))?;
        let local_input = SoftPriorInput {
            user_constraints: Some(&tile_labels),
            ..input
        };
        let result = estimate_input_job(
            &tile_colors,
            (w, h),
            ConstraintInput::Soft(local_input),
            &tile_prior,
            &local_params,
            job.range(
                number as f64 / tile_count as f64,
                (number + 1) as f64 / tile_count as f64,
            ),
        )
        .map_err(|error| format!("tiled matting tile {number} at {x},{y} refused: {error}"))?;
        iterations_total += result.iterations;
        max_residual = max_residual.max(result.residual_rms);
        let alpha = result.alpha.as_raw();
        let answer = blood::matting_tile_put(alpha, columns, &tile, &mut output, blood::host(&job));
        blood::finished(answer)?;
    }
    job.report(1.0, 5)?;
    Ok(TiledSoftMatte {
        alpha: GrayImage::from_raw(width, height, output).ok_or("invalid tiled matting output")?,
        tile_count,
        processed_tile_pixels: processed,
        iteration_limit,
        iterations_total,
        maximum_tile_residual_rms: max_residual,
        estimated_stencil_terms,
    })
}
