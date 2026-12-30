//! Poisson (membrane) blending: the ONE solver behind every healing op —
//! the healing brush, the patch tool, spot healing and content-aware fill.
//! Free functions over plain window-sized buffers, with no `DrDocument`
//! knowledge, so every caller shares this arithmetic.
//!
//! The solver is Blood's (`blood/poisson.blood`: the correction form, red-black multigrid, the
//! stopping rule, and the measured accuracy and cost of each); this module is its Rust face.
//!
//! Callers hand coverage bytes; **covered means byte ≥ 128**
//! ([`COVERED_THRESHOLD`]), the same 50 % contour `doc_select`'s morphology
//! resolves masks at. The classification rule is stated once, on [`Region`],
//! and nowhere else.
//!
//! Nothing in this module is exported through the C header. It is `pub` only
//! because `core/tests/` is black-box: the worked examples with known
//! closed-form answers are asserted against the solver directly.

use crate::blood;
use crate::job_control::{JobContext, CANCELLED};

/// Coverage byte at or above which a pixel is inside the solve region.
pub const COVERED_THRESHOLD: u8 = 128;

/// The region a membrane solve runs over, in WINDOW coordinates.
///
/// # The one classification rule
///
/// A **candidate** is `covered ∧ usable`. For a candidate, a 4-neighbour is
/// *skipped* when it is off-window, off-layer, or `covered ∧ ¬usable` — it
/// contributes nothing and reduces the divisor, a zero-flux (homogeneous
/// Neumann) edge. A neighbour that is `usable ∧ ¬covered` makes the
/// candidate a **Dirichlet boundary** pixel (`u = b`, fixed). Everything
/// else is a stencil neighbour. A candidate with no Dirichlet-making
/// neighbour and a divisor ≥ 1 is an **unknown**; a candidate with divisor 0
/// is **inert** and keeps `u = 0` — an isolated opaque pixel in a
/// transparent sea heals as a plain clone, which is the only defensible
/// answer when there is no neighbourhood to match.
///
/// Dividing by the actual neighbour count rather than a constant 4 is what
/// keeps a footprint that touches the canvas edge from growing a dark rim
/// there.
pub struct Region<'a> {
    /// Window width in pixels.
    pub w: usize,
    /// Window height in pixels.
    pub h: usize,
    /// Coverage ≥ [`COVERED_THRESHOLD`]. See the classification rule above.
    pub covered: &'a [bool],
    /// Inside the canvas AND inside the layer's extent AND layer alpha > 0.
    pub usable: &'a [bool],
}

/// Solves Δũ = 0 over the unknowns of `region` with ũ = `b` on its Dirichlet
/// boundary, writing ũ into `u`.
///
/// `b[p]` is `(destination − source)[p]` in 0..255 units, read only at
/// candidate pixels. `u` must be at least `w * h` long and is expected to
/// arrive zeroed: this writes the boundary values, the solved unknowns and
/// the constant gauge, and leaves inert pixels and non-candidates exactly as
/// it found them.
///
/// `max_diameter` is the CEILING on ω's characteristic size — the caller's
/// window side. Each level's ω comes from that level's own hydraulic
/// diameter `4A/P`: `A` is its unknown + boundary count and `P` its boundary
/// count, one counting pass over the classification. That estimate is exact
/// for the two shapes healing produces most — a disc of radius `r` gives
/// `2r`, a strip of width `w` gives `2w` whatever its length — where the
/// bounding box would hand a long thin stroke `ω ≈ 1.995` and a rate of
/// 0.995. Only the classification can know `P`, so the caller supplies the
/// clamp rather than the diameter.
///
/// Returns the number of unknowns solved. 0 means every candidate was a
/// boundary pixel or inert; `u` is still filled at the boundary, where the
/// correction is exactly `b` and the healed pixel is therefore exactly the
/// destination.
pub fn solve_membrane(region: &Region, b: &[f32], max_diameter: usize, u: &mut [f32]) -> usize {
    solve_membrane_with_context(region, b, max_diameter, u, JobContext::NONE)
        .expect("uncancellable context")
}

pub(crate) fn solve_membrane_with_context(
    region: &Region,
    b: &[f32],
    max_diameter: usize,
    u: &mut [f32],
    control: JobContext<'_>,
) -> Result<usize, String> {
    solve_membrane_policy(region, b, max_diameter, u, control, false)
}

/// The same multigrid algorithm with a separately bounded, measured u16
/// residual gate. Legacy callers retain their original stopping schedule.
pub(crate) fn solve_membrane_precision(
    region: &Region,
    b: &[f32],
    max_diameter: usize,
    u: &mut [f32],
    control: JobContext<'_>,
) -> Result<usize, String> {
    solve_membrane_policy(region, b, max_diameter, u, control, true)
}

fn solve_membrane_policy(
    region: &Region,
    b: &[f32],
    max_diameter: usize,
    u: &mut [f32],
    control: JobContext<'_>,
    precision: bool,
) -> Result<usize, String> {
    let mut unknowns = 0;
    let answer = blood::poisson_solve(
        region.w,
        region.h,
        region.covered,
        region.usable,
        b,
        max_diameter,
        u,
        blood::host(&control),
        precision,
        &mut unknowns,
    );
    match answer {
        blood::DONE => Ok(unknowns),
        blood::CANCELLED => Err(CANCELLED.into()),
        3 => Err("high-depth healing produced a nonfinite residual".into()),
        _ => Err(
            "high-depth healing did not reach its residual gate within the work limit; heal a smaller area or fewer separate parts"
                .into(),
        ),
    }
}

/// Conservative bound covering the legacy initial solve, 32 extra cycles,
/// and residual scans, including the single-level forty-sweep schedule.
pub(crate) fn precision_sweep_budget(pixels: usize) -> u64 {
    let mut out = 0;
    blood::poisson_sweep_budget(pixels, true, &mut out);
    out
}

/// The WORST-CASE pixel-update budget for a finest level with `unknowns`
/// unknowns — the schedule at its ceiling, which is what a cost bound has to
/// quote. It is a constant times the unknown count and never a function of the region's
/// diameter.
pub fn sweep_budget(unknowns: usize) -> u64 {
    let mut out = 0;
    blood::poisson_sweep_budget(unknowns, false, &mut out);
    out
}
