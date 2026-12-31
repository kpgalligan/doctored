//! PATH TRACING — a u16 coverage plane to a Bézier path: Make Work
//! Path from a selection. A kernel: it names no document type, and the one
//! caller is `ffi_path::dr_path_trace`.
//!
//! Three steps, each bounded by the caller's `tolerance` in pixels.
//!
//! **1. The half-coverage contour.** A sample sits at its pixel's centre
//! (`x + 0.5`, `y + 0.5`) and the plane is ringed with zeros, so every
//! contour closes. Marching squares over the cells between four neighbouring
//! samples finds where the coverage crosses one half; a crossing is placed by
//! LINEAR interpolation between its two samples, so an anti-aliased edge is
//! traced where the half level actually falls and a hard edge on the pixel
//! boundary. A sample is inside at 32768 and above — the cut
//! `path_geometry`'s hard-edged coverage makes — and the level interpolated
//! to is 32767.5, which no sample equals, so a crossing never lands on a
//! sample and no contour is degenerate. A cell whose two diagonals disagree
//! (a saddle) joins the pair whose mean of four samples is inside. Contours
//! are followed with the inside on one fixed side, so each crossing is left
//! by exactly one cell and entered by its neighbour: every contour is a
//! closed loop and is visited once.
//!
//! **2. Douglas–Peucker** at `tolerance` reduces a loop to the vertices a
//! polygon needs; they are where a corner can be. The contour turns a CORNER
//! where the chord over the last [`window`] pixels of arc and the chord over
//! the next differ by more than 45°: a circle of radius above 1.3 windows
//! turns less than that and stays smooth, a right angle does not. Each
//! vertex is moved to the sharpest turn within a window of it before it is
//! judged, because the reduction only lands near a corner.
//!
//! **3. Schneider's cubic fit** ("An Algorithm for Automatically Fitting
//! Digitized Curves", Graphics Gems 1990) runs between consecutive corners
//! over the contour's own points, not the reduced polygon, so the error it
//! bounds is the distance to what was traced: every contour point lies within
//! `tolerance` of the fitted curve at its parameter. A run whose points all
//! lie within `tolerance` of its chord becomes a straight segment. A loop
//! with no corner is one smooth closed run from its first vertex. The fit
//! and the point helpers both steps use live in `blood/path_fit.blood`.
//!
//! The result is closed subpaths under the even-odd rule, so a hole is the
//! loop inside its outline. A loop whose box is no larger than `tolerance` on
//! either side is dropped: it is smaller than the error the caller allowed.
//! Rasterizing the result at the same size reproduces the half-coverage
//! region to within `tolerance` plus the pixel the contour is sampled at.
//!
//! The steps run in `blood/path_trace.blood` and `blood/path_fit.blood`.

use crate::blood;
use crate::blood_host::Lists;
use crate::job_control::JobContext;
use crate::path_geometry::{Anchor, FillRule, PathShape, Subpath, MAX_PATH_ANCHORS, MAX_SUBPATHS};
use crate::precision_image::{filled, pixel_count};

/// The tightest tolerance a trace accepts, in pixels. Below a quarter pixel
/// the fit follows the sampling grid's own stair steps rather than the shape.
pub const MIN_TRACE_TOLERANCE: f64 = 0.25;
/// The loosest tolerance a trace accepts, in pixels.
pub const MAX_TRACE_TOLERANCE: f64 = 64.0;
/// The most contour points one trace follows, over every loop. A selection's
/// outline is a few points per pixel of its length, so this is an outline
/// about a million pixels long — far past any drawn or grown selection, and
/// reached only by a plane of scattered single pixels (a noisy colour
/// range), which has no useful path. It bounds the working memory
/// `ffi_path` charges and the time of the fit.
pub const MAX_CONTOUR_POINTS: usize = 2_097_152;

/// The bytes of the trace's visited-edge bit set: two bits for each sample of
/// the ringed plane. `ffi_path` charges it.
pub(crate) fn seen_bytes(width: u32, height: u32) -> u64 {
    (2 * (u64::from(width) + 2) * (u64::from(height) + 2)).div_ceil(8)
}

/// The working memory a trace of a `width` x `height` plane may hold, beyond
/// the caller's plane: the visited-edge bits; 64 bytes for each contour
/// point it can follow (16 for the loop, 16 for its copy as a run, 8 for its
/// parameter, 9 for the reduction's flag and kept index, the rest growth
/// slack) — a cell holds at most two crossings and a trace follows at most
/// [`MAX_CONTOUR_POINTS`]; and 48 MiB for the fitted cubics, the result at
/// `MAX_PATH_ANCHORS` and its JSON (about 1 KiB an anchor while the JSON
/// tree is alive, as `path_native::transient_bound` counts it).
pub(crate) fn scratch_bytes(width: u32, height: u32) -> u64 {
    let cells = (u64::from(width) + 1) * (u64::from(height) + 1);
    let points = (2 * cells).min(MAX_CONTOUR_POINTS as u64);
    seen_bytes(width, height) + points * 64 + 48 * 1024 * 1024
}

/// Traces the region of `coverage` (row-major, `width` x `height`, one u16
/// per pixel) at or above one half into closed Bézier subpaths under the
/// even-odd rule, each within `tolerance` pixels of the half-coverage
/// contour (the module doc's three steps). A plane with nothing at or above
/// one half answers an empty shape.
///
/// `Err`: a `tolerance` that is not finite or lies outside
/// [`MIN_TRACE_TOLERANCE`]..=[`MAX_TRACE_TOLERANCE`]; a zero, oversized or
/// mis-sized plane; an outline of more than [`MAX_CONTOUR_POINTS`] points;
/// a result of more than `MAX_SUBPATHS` loops or `MAX_PATH_ANCHORS` anchors
/// (the sentence says to raise the tolerance); a cancellation.
pub(crate) fn trace(
    coverage: &[u16],
    width: u32,
    height: u32,
    tolerance: f64,
    job: JobContext<'_>,
) -> Result<PathShape, String> {
    let lists = traced(coverage, (width, height), tolerance, false, job)?;
    let anchor = |(p, &smooth): (&[[f64; 2]; 3], &u8)| Anchor {
        point: p[0],
        handle_in: p[1],
        handle_out: p[2],
        smooth: smooth != 0,
    };
    let anchors = lists.points.as_chunks::<3>().0;
    let mut anchors = anchors.iter().zip(&lists.bytes).map(anchor);
    let mut from = 0;
    let subpath = |&end: &usize| {
        let count = end - from;
        from = end;
        Subpath {
            anchors: anchors.by_ref().take(count).collect(),
            closed: true,
        }
    };
    PathShape {
        subpaths: lists.counts.iter().map(subpath).collect(),
        fill_rule: FillRule::EvenOdd,
        ops: None,
    }
    .validated()
}

/// The kernel's lists: the traced anchors, or with `loops` each contour's own points (`path_trace.export_trace`).
pub(crate) fn traced(
    coverage: &[u16],
    (width, height): (u32, u32),
    tolerance: f64,
    loops: bool,
    job: JobContext<'_>,
) -> Result<Lists, String> {
    if !tolerance.is_finite() || !(MIN_TRACE_TOLERANCE..=MAX_TRACE_TOLERANCE).contains(&tolerance) {
        return Err(format!(
            "trace tolerance must be between {MIN_TRACE_TOLERANCE} and {MAX_TRACE_TOLERANCE} pixels"
        ));
    }
    if pixel_count(width, height)? != coverage.len() {
        return Err("trace coverage does not match its dimensions".into());
    }
    let mut seen = filled(seen_bytes(width, height) as usize, 0u8)?;
    let (answer, lists) = Lists::taken(|context| {
        let size = [width, height];
        let job = blood::host(&job);
        blood::path_trace(coverage, &size, tolerance, &mut seen, loops, context, job)
    })?;
    match answer {
        3 => Err(format!(
            "the outline is too intricate to trace (more than {MAX_CONTOUR_POINTS} contour points)"
        )),
        4 => Err(format!(
            "the outline traces to more than {MAX_SUBPATHS} subpaths or \
             {MAX_PATH_ANCHORS} anchors; raise the tolerance"
        )),
        _ => Ok(lists),
    }
}
