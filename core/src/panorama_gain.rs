//! KERNEL: Auto-Blend Layers ▸ Panorama's Seamless Tones and Colors:
//! one RGB gain per frame, so overlapping frames agree before the seams are
//! cut and the multi-band blend runs.
//!
//! # The samples
//!
//! Every `panorama_seam::analysis_step`-th pixel in x and y, read through the
//! adapters' row reader (`focus_stack::ReadRow`). A sample counts where at
//! least two frames have alpha 1 and no channel of them is at or above 0.98
//! or at or below 0.02 (a clipped channel says nothing about exposure). Each
//! such pair `i < j` adds one to `N_ij` and its two colours to the pair's
//! sums, so `Ī_ij` is frame `i`'s mean over its overlap with `j`.
//!
//! # The solve
//!
//! Per channel, the gains `g` minimise Brown and Lowe's error (Automatic
//! Panoramic Image Stitching, IJCV 2007, §6):
//!
//! `Σ_{i<j} N_ij [ (g_i Ī_ij − g_j Ī_ji)² / σ_N² + ((1 − g_i)² + (1 − g_j)²) / σ_g² ]`
//!
//! with σ_N = 10/255 and σ_g = 1: a linear system, solved in f64 with partial
//! pivoting. A frame in no pair keeps gain 1.
//!
//! Why σ_g = 1 and not the paper's 0.1. The prior pulls each gain toward 1,
//! and at 0.1 it pulls hard enough to leave the step it is meant to remove:
//! two frames of mean 0.5, one a 0.8 exposure of the other, come out with
//! gain ratio g_A/g_B = 0.851, a visible 6% step left at the seam. At σ_g = 1
//! the ratio is 0.8006, so the overlap agrees to a code, and the prior still
//! fixes the overall level (the gains straddle 1) so the panorama does not
//! drift brighter or darker than its frames.
//!
//! The kernel is Blood's (`blood/panorama_gain.blood`).

use crate::blood;
use crate::blood_host::{Frames, Hosted};
use crate::focus_stack::{ReadRow, MAX_FRAMES};
use crate::job_control::JobContext;
use crate::panorama_seam::analysis_step;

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

/// `(scratch bytes, work units)` of [`gains`]: the pair counts and sums
/// (32 bytes a pair of frames), one sampled row of every frame (16 bytes a
/// sample), one canvas row, and the solve's matrix; the work is every frame's
/// sampled rows.
pub(crate) fn gains_plan(size: (u32, u32), frames: usize) -> Result<(u64, u64), String> {
    let (w, h) = checked(size, frames)?;
    let step = u64::from(analysis_step(size));
    let (w, h, f) = (w as u64, h as u64, frames as u64);
    let columns = w.div_ceil(step);
    let rows = h.div_ceil(step);
    Ok((
        (f * f * 40)
            .saturating_add(f.saturating_mul(columns).saturating_mul(16))
            .saturating_add(w.saturating_mul(16))
            .saturating_add(f * 8),
        rows.saturating_mul(w).saturating_mul(f),
    ))
}

/// The per-frame RGB gains (module doc), one per frame in reader order.
/// `Err` for a refused size or a cancel.
pub(crate) fn gains(
    size: (u32, u32),
    frames: usize,
    read: ReadRow<'_>,
    job: JobContext<'_>,
) -> Result<Vec<[f32; 3]>, String> {
    let gains = precise_gains(size, frames, read, job)?;
    Ok(gains.iter().map(|gain| gain.map(|v| v as f32)).collect())
}

/// [`gains`] before they are narrowed; every one is 1 where a channel's system is singular.
pub(crate) fn precise_gains(
    size: (u32, u32),
    frames: usize,
    read: ReadRow<'_>,
    job: JobContext<'_>,
) -> Result<Vec<[f64; 3]>, String> {
    checked(size, frames)?;
    let mut out = vec![[1.0; 3]; frames];
    let host = Hosted::<Frames>::new(read);
    let answer = blood::panorama_gains(
        size.0,
        size.1,
        frames,
        &mut out,
        host.context(),
        blood::host(&job),
    );
    host.settle(answer)?;
    Ok(out)
}

/// One row through a frame's gain: RGB times `gain`, alpha untouched,
/// unclamped (the caller rounds into its storage).
pub(crate) fn gained(gain: [f32; 3], row: &mut [[f32; 4]]) {
    blood::panorama_gained(&gain, row);
}
