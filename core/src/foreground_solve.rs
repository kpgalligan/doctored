//! The foreground-colour solver shared by the byte (`foreground_estimate`) and
//! 16-bit (`precision_foreground`) estimates: the local two-variable
//! compositing/alpha-gradient energy of Germer et al., Fast Multi-Level
//! Foreground Estimation (2020), equations 3/9:
//! https://arxiv.org/abs/2006.14970 . This is a new implementation, not a port.
//! Coarse-to-fine triangle resampling uses the shared sampling implementation
//! (`sampling::resize_fields`). Ten low-resolution and two higher-resolution
//! sweeps are approximation bounds, not convergence claims.
//!
//! Free functions over f32 fields: the adapters decode their own storage into
//! the input field and quantize the estimate back.
//!
//! The solver is Blood's (`blood/foreground_solve.blood`).

use crate::{blood, job_control::JobContext};

/// Solves foreground and background colours for `input` — one `[r, g, b,
/// alpha]` per pixel of a `size` plane, row-major, RGB in the caller's
/// compositing domain and alpha the matte in 0…1 — and returns one
/// `[Fr, Fg, Fb, Br, Bg, Bb]` per pixel, each in 0…1. The input pyramid is at
/// most 32 bytes a pixel (even for a 1×N plane), the live old and new
/// estimates and the separable resize intermediate at most 60; the caller
/// reserves for them. Reports progress from 0.15 (pyramid built) to 0.95.
/// `Err` only for a cancelled job.
pub(crate) fn solve(
    input: Vec<[f32; 4]>,
    size: (u32, u32),
    job: JobContext<'_>,
) -> Result<Vec<[f32; 6]>, String> {
    let mut out = vec![[0.0; 6]; input.len()];
    blood::finished(blood::foreground_solve(
        input.as_flattened(),
        size.0,
        size.1,
        out.as_flattened_mut(),
        blood::host(&job),
    ))?;
    Ok(out)
}
