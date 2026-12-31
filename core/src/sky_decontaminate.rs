//! Sky Replacement's edge decontamination: the old sky's colour taken
//! out of the horizon's edge pixels before they are composited over the new
//! sky. Without it Fade Edge lets the source's partly-sky pixels through at
//! partial coverage, and a bright old sky shows as a light halo along the
//! horizon of a dark replacement. Free functions and one value type over a
//! canvas-sized picture; `sky_harmonize::prepare` builds it, and both
//! outputs and the preview read the decontaminated colour through
//! `Prepared.foreground`, so the New Layers group's "Foreground Edge" child
//! (`sky_group::edge_planes`) and the Duplicate Layer pixel never disagree.
//!
//! # The model
//!
//! An edge pixel's source colour is the mix `C = α·F + (1 − α)·B` of the
//! foreground `F` and the old sky `B`, with `α = 1 − m0` from the sky
//! model's coverage `m0`. Two coarse grids of `CELLS_PER_SIDE`² cells at
//! most hold the alpha-weighted sums of the source's PURE sky samples
//! (`m0 ≥` `PURE`) and PURE foreground samples (`m0 ≤ 1 −` `PURE`). At a
//! pixel the bilinear tent over the four nearest cells estimates `B` (and the
//! nearby foreground); the solve is `F_s = clamp((C − (1 − α)·B)/α, 0, 1)`.
//! Below `SOLVE_FLOOR` the solve blends toward the nearby foreground
//! estimate (see the constants).
//!
//! # The band
//!
//! `in_band` is where the solve applies: model coverage
//! above `1 − PURE` (the exact complement of the foreground-sample test, so
//! a pixel counted as a foreground sample is never solved and never enters
//! the edge layer's mask), a refined mask `m` strictly between 0 and 1 (a
//! pixel the refined mask fully excludes — the strip a negative Shift Edge
//! hands back to the source — keeps its own colour, which is what Shift Edge
//! is for; one it fully covers shows only the sky) and a visible pixel.
//!
//! Every value is display-encoded RGB in 0…1, like `sky_harmonize`'s.
//!
//! The grids' sums, the estimates and the solve are Blood's (`blood/sky_decontaminate.blood`);
//! this side holds the grids.

use crate::blood;
use crate::blood_host::{Hosted, Pixels, Read};
use crate::job_control::JobContext;

/// The grids' cells and whole sums, in the layout Blood shares.
#[repr(C)]
#[derive(Default)]
pub(crate) struct Grids {
    width: u32,
    /// Pixels per cell side.
    cell: u32,
    cols: u32,
    rows: u32,
    /// The whole picture's sums of each grid, the fallback where the four
    /// nearest cells hold no weight.
    pub(crate) sky_total: [f64; 4],
    pub(crate) fore_total: [f64; 4],
}

/// The two estimate grids over one picture (module doc).
pub(crate) struct Decontamination {
    pub(crate) grids: Grids,
    /// Per cell `[Σa·R, Σa·G, Σa·B, Σa]` of the pure sky samples.
    pub(crate) sky: Vec<[f64; 4]>,
    /// The same of the pure foreground samples.
    pub(crate) fore: Vec<[f64; 4]>,
}

impl Decontamination {
    /// One pass over `m0` (`dimensions` sized), reading the samples through
    /// `read`; cancellable through `job`.
    pub(crate) fn new(
        read: impl Fn(usize) -> [f32; 4],
        m0: &[u16],
        dimensions: (u32, u32),
        job: JobContext<'_>,
    ) -> Result<Decontamination, String> {
        let mut grids = Grids::default();
        blood::sky_grids(dimensions.0, dimensions.1, &mut grids);
        let cells = grids.cols as usize * grids.rows as usize;
        let mut sky = vec![[0.0f64; 4]; cells];
        let mut fore = vec![[0.0f64; 4]; cells];
        let read = Read(read);
        let host = Hosted::<dyn Pixels>::new(&read);
        let answer = blood::sky_grid_sums(
            &mut grids,
            m0,
            &mut sky,
            &mut fore,
            host.context(),
            blood::host(&job),
        );
        host.settle(answer)?;
        Ok(Decontamination { grids, sky, fore })
    }
}
