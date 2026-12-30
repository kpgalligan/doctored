//! Edge refinement of selection coverage (Select and Mask's Edge
//! Detection): inside a band around the coverage's 50% contour, and under
//! Refine Edge brush strokes, coverage is re-estimated from the picture's own
//! colours. Free functions over f32 planes; `selection_refine` (byte) and
//! `precision_selection`'s `refine_edge` kind (u16) are the adapters.
//!
//! WHERE. The write area `W` is every AUTOMATIC pixel whose signed distance to
//! the contour (`doc_select::signed_distance_from_membership` at coverage
//! ≥ 0.5) is at most `radius` in magnitude, plus every INCLUDE pixel, minus
//! every EXCLUDE pixel (the area plane: 0 EXCLUDE / 128 AUTOMATIC /
//! 255 INCLUDE; no plane = all automatic). Outside `W` every sample is
//! returned bit-identical; an empty `W` returns the coverage unchanged.
//!
//! WHAT. For each of R, G and B the He/Sun/Tang guided filter (ECCV 2010,
//! equations 5, 6 and 8) of the coverage `p` with that channel `I` (encoded
//! RGB times source alpha, so latent colour under transparency is ignored) as
//! the guide, over the clipped box window of half-width `r = max(4, ⌈radius⌉)`:
//!
//! ```text
//! a = cov(I, p) / (var(I) + ε),   b = mean(p) − a·mean(I),   q = mean(a)·I + mean(b)
//! ```
//!
//! and a CONFIDENCE `k = cov(I, p)² / ((var(I) + ε)·(var(p) + δ))` in 0…1: the
//! share of the coverage's local variance the channel's linear fit explains
//! (R², regularized like `a`). Three scalar filters, not one on luma, because
//! two colours of equal luminance carry no luma edge; a channel that does not
//! separate them has a small `k` and is weighted out.
//!
//! - Smart Radius off: `q = Σ(k_c² + 1e-4)·q_c / Σ(k_c² + 1e-4)` — the
//!   confidence-weighted mean of the three estimates, and their plain mean (a
//!   box-blurred edge of half-width `r`) where no channel sees an edge.
//! - Smart Radius on: `out = coverage + max_c(k_c)·(q − coverage)` — the
//!   refinement fades with the best channel's confidence, so a hard mask edge
//!   across flat colour stays hard and a hair edge takes the estimate.
//!
//! CONSTANTS. `ε = 0.0004` is a 2% intensity variation squared: below it a
//! window is treated as flat, which limits how far noise is amplified into
//! coverage. `δ = 1e-6` only keeps `k` finite where the window holds no
//! coverage edge (`cov` is 0 there, so `k` is 0). The `1e-4` weight floor
//! keeps the smart-off mean defined where every `k` is 0.
//!
//! THE WORK RECTANGLE. Everything is computed over `W`'s bounding box grown by
//! `2r` and clipped to the canvas: `q` at a pixel reads `a` and `b` within
//! `r`, each of which reads statistics within `r`, so the result inside `W`
//! is the full-canvas one.
//!
//! MEMORY. [`BYTES_PER_PIXEL`] bounds the adapter's whole edge stage. The
//! kernel holds the write flags (1 B) and, over the work rectangle, six
//! shared planes (mean and variance of `p`, the weighted sum and weight, the
//! best confidence, the box filter's scratch) and four per channel — 41 B a
//! pixel at most, the channels run one after another; the distance field's
//! two planes (8 B) are freed before any of them. The adapter's f32 coverage
//! and result (8 B) and its byte or u16 planes sit beside that.
//!
//! The kernel is Blood's (`blood/edge_refine.blood`).
use crate::blood;
use crate::blood_host::{Hosted, Pixels, Read};
use crate::job_control::JobContext;

/// The largest Edge Detection radius, in canvas pixels.
pub(crate) const MAX_EDGE_RADIUS: f32 = 64.0;

/// The adapter's reservation for the edge stage, per canvas pixel (module
/// doc, MEMORY).
///
/// Record (the Release app at `DR_WORKING_LIMIT_BYTES` 8 GiB, a fresh
/// instance per case, `MallocLargeCache=0`, E =
/// `ri_interval_max_phys_footprint` − pre around the one MCP call, 3 runs + a
/// baseline twin at E ≤ 98,304; a 6000×4000 16-bit layer of two-colour Clouds
/// with a hard elliptical selection at (50, 50), 5900×3900, whose edge band's
/// bounding box is nearly the canvas):
/// `refine_selection edge_radius 8` (the typed `refine_edge` kind): E
/// 1,588,102,272 / 1,588,216,984 / 1,588,036,760 against a plan of at least
/// 2,745,437,184 (1.729×; 9 MiB + 114 B a pixel — this constant, the kind's
/// 40 B and twice its input, and the composite's 8 B — leaving out the
/// analysis term's render and statistics scratch).
pub(crate) const BYTES_PER_PIXEL: u64 = 64;

/// Edge refinement's two controls: the band's half-width in canvas pixels
/// (0…[`MAX_EDGE_RADIUS`]; 0 refines only INCLUDE pixels) and Smart Radius.
#[derive(Clone, Copy)]
pub(crate) struct EdgeRefine {
    pub radius: f32,
    pub smart: bool,
}

/// Validates an area plane and answers whether it holds an INCLUDE pixel.
/// `Err` for any value other than the three categories.
pub(crate) fn area_includes(area: &[u8]) -> Result<bool, String> {
    let mut includes = false;
    checked(blood::area_includes(area, &mut includes))?;
    Ok(includes)
}

/// `answer` as a result: 3 is an area value that is none of the three.
fn checked(answer: i32) -> Result<(), String> {
    if answer == 3 {
        return Err(
            "refinement area values must be 0 (exclude), 128 (automatic) or 255 (include)".into(),
        );
    }
    Ok(())
}

/// Refines `coverage` (0…1, canvas-sized, row-major) against the guide
/// `guide_at(i)` — pixel `i`'s encoded RGB in 0…1 times its alpha — as the
/// module doc describes. `area` is the optional category plane (validated
/// here: [`area_includes`]). Returns a new plane; samples outside the write
/// area are bit-identical to the input. `Err`: a plane whose length is not
/// the canvas's, an invalid area value, or a cancelled job.
pub(crate) fn refine(
    guide_at: impl Fn(usize) -> [f32; 3],
    coverage: &[f32],
    area: Option<&[u8]>,
    dimensions: (u32, u32),
    parameters: EdgeRefine,
    job: JobContext<'_>,
) -> Result<Vec<f32>, String> {
    let (w, h) = (dimensions.0 as usize, dimensions.1 as usize);
    let n = w * h;
    if coverage.len() != n || area.is_some_and(|a| a.len() != n) {
        return Err("edge refinement plane length differs from the canvas".into());
    }
    if n == 0 {
        return Ok(Vec::new());
    }
    let mut out = coverage.to_vec();
    let read = Read(|i| {
        let [r, g, b] = guide_at(i);
        [r, g, b, 1.0]
    });
    let host = Hosted::<dyn Pixels>::new(&read);
    let answer = blood::edge_refine(
        coverage,
        area.unwrap_or_default(),
        w,
        h,
        parameters.radius,
        parameters.smart,
        &mut out,
        host.context(),
        blood::host(&job),
    );
    checked(host.settle(answer)?)?;
    Ok(out)
}
