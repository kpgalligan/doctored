//! KERNEL: the analytic area coverage of a path whose subpaths fold by HELD
//! OPERATIONS, one `path_geometry::SubpathOp` per subpath
//! (`designs/v1-paths-held-subpaths.md`, HS-2). A path without operations is
//! `artwork_coverage::rasterize`'s, whose samples and cost this module never
//! touches.
//!
//! THE FOLD. Each subpath's own region is taken under the fill rule on its
//! OWN winding (nonzero: not zero; even-odd: odd), and the regions fold in
//! order: union, difference, intersection, symmetric difference
//! (`r ∨ s`, `r ∧ ¬s`, `r ∧ s`, `r ⊕ s`). The fold starts from everything
//! when the first subpath subtracts, otherwise from nothing, so a first unite
//! is that subpath's region. The subpath index is the moves seen before an
//! edge, less one (`artwork_coverage::outline_by_subpath`), never the loop
//! arithmetic of `PathShape::commands`.
//!
//! THE WALK. The edges are swept by row exactly as `rasterize` sweeps them
//! (sorted by top, an active list kept in `min y` order). Each row's
//! breakpoints are `artwork_coverage::edge_breaks` and the pair stage
//! (`artwork_pair_sweep.pair_breaks`), sorted and deduplicated; per interval
//! between two breakpoints a spanning list gives each crossing `(x,
//! direction, subpath)`, sorted by x. Between two consecutive crossings no
//! subpath's winding changes, so every subpath is wholly inside or outside on
//! the run and so is the fold; the run is spanned (`artwork_coverage::span`)
//! where the fold holds, the run left of the first crossing and right of the
//! last included. The folded region within an interval is a union of runs,
//! integrated exactly as the single winding is, and a shared edge bounds an
//! empty run, so two subpaths sharing an edge leave no seam. The sort and the
//! run walk duplicate `artwork_coverage::accumulate_interval`, the master
//! copy, with one winding per subpath in place of one sum.
//!
//! ONE CLUSTER PER ROW. `rasterize`'s x-clusters rest on a loop adding
//! winding only inside its x-extent and the row's area being the SUM of the
//! clusters'. A fold is not a sum: an intersect clears what lies outside its
//! subpath, and a first subtract covers the whole row. So each row here runs
//! as ONE cluster, the reference body's shape.
//!
//! ROWS A SUBPATH MISSES. A subpath with no active edge in a row is outside
//! everywhere on it, so it folds as a constant: a unite, subtract or exclude
//! of nothing changes nothing, and an intersect with nothing clears everything
//! before it. A row therefore starts from `false` after its LAST absent
//! intersect (or from the fold's start when there is none) and visits only
//! the present subpaths after it. Finding that intersect walks the intersects
//! back from the last, past present ones only, so it costs at most the row's
//! present subpaths plus one, under the row's charged active edges. A row with
//! no active edge, and every row above the outline's first and below its
//! last, is the fold of every subpath outside: 65535 when the first subpath
//! subtracts and no subpath intersects, otherwise 0.
//!
//! THE CHARGE (`artwork_coverage::charge`, `MAX_SCAN_WORK`, its refusal
//! sentence): the window's pixels up front, each visited row's active edges,
//! `edge_breaks`' and `pair_breaks`' own charges, and per interval
//! `|spanning| + runs × present` (`runs` the crossings plus one, `present`
//! the row's present subpaths: the windings reset and the fold per run). The
//! present list's sort is uncharged, at most `A·log₂A` comparisons under the
//! row's charged `A` active edges. Polling: a check per row and per interval,
//! the per-edge polls of the two break stages. More moves than
//! `path_geometry::MAX_SUBPATHS`, or an operation count other than the moves,
//! refuses once the outline is walked, before the scan charges or allocates.
//!
//! SCRATCH, per edge of the flattened outline (at most `MAX_PATH_EDGES`),
//! against `ffi_artwork::dr_artwork_path_coverage`'s 196 bytes, the figure
//! `path_geometry::coverage_scratch` reserves: the edges 32, their subpath
//! tags 4, the top-order permutation 4, the active edges 32 and their tags 4,
//! the spanning list 4, the breakpoints 8, the crossings 16 (an `f64`, an
//! `i32` and a `u32`), and the pair stage's open, full and merge lists 12 and
//! its x at the row's top and bottom 16: 132 bytes. No cluster buffer is
//! allocated. Per subpath (at most 4,096) a row stamp, a winding, a present
//! entry and an intersect entry, 16 bytes, 64 KiB in all, inside the growth
//! margin; per column the two accumulation planes, 16 bytes of the 24
//! reserved.
//!
//! The fold and the scan run in `blood/artwork_ops_coverage.blood`.

use crate::artwork_coverage::rasterized;
use crate::blood;
use crate::job_control::JobContext;
use crate::path_geometry::SubpathOp;
use crate::precision_image::pixel_count;

/// The refusal of an operation count other than the subpaths'.
pub(crate) const MISMATCH: &str = "artwork path operations do not match its subpaths";

/// The operations as Blood takes them, each its FFI code.
pub(crate) fn codes(ops: &[SubpathOp]) -> Vec<u8> {
    ops.iter().map(|&op| op as u8).collect()
}

/// The fold with every subpath outside: whether the shape covers what its
/// subpaths do not reach (`PathShape::unbounded`).
pub(crate) fn holds_outside(ops: &[SubpathOp]) -> bool {
    let mut out = false;
    blood::ops_hold_outside(&codes(ops), &mut out);
    out
}

/// The coverage of `commands` / `points` (`artwork_coverage`'s verbs, in
/// output pixel coordinates) over a `width` × `height` window, row-major u16,
/// the subpaths folded by `ops`, one per move (module doc). Refuses an
/// operation count other than the moves, more than `MAX_SUBPATHS` moves, and
/// everything `rasterize` refuses, with its sentences.
pub(crate) fn rasterize_ops(
    commands: &[u8],
    points: &[[f64; 2]],
    ops: &[SubpathOp],
    width: u32,
    height: u32,
    even_odd: bool,
    job: JobContext<'_>,
) -> Result<Vec<u16>, String> {
    let n = pixel_count(width, height)?;
    let (ops, rule) = (codes(ops), u32::from(even_odd) | 2);
    rasterized(n, |plane| {
        let size = [width, height];
        blood::artwork_rasterize(
            commands,
            points,
            &ops,
            rule,
            &size,
            plane,
            blood::host(&job),
        )
    })
}

/// [`rasterize_ops`] with no job: the seam a black-box test reads the
/// routine through (`tests/path_shared_edge.rs`).
#[doc(hidden)]
pub fn ops_coverage(
    commands: &[u8],
    points: &[[f64; 2]],
    ops: &[SubpathOp],
    width: u32,
    height: u32,
    even_odd: bool,
) -> Result<Vec<u16>, String> {
    rasterize_ops(
        commands,
        points,
        ops,
        width,
        height,
        even_odd,
        JobContext::NONE,
    )
}
