//! Native artwork coverage from vector outlines, independent of authored ink.
//! Curves flatten to at most 1/4096 pixel control-polygon distance. Linear
//! edges integrate analytically between every row, vertex, column crossing and
//! edge intersection. Midpoint integration is exact on those linear intervals;
//! there is no fixed subpixel grid. The final area rounds once to u16.
//!
//! Since 13A-6b the scan is an ACTIVE-EDGE SWEEP. The edges are ordered by
//! their top (`total_cmp` on `min y`, through an index permutation so each
//! keeps its loop index); that sort is UNCHARGED — at most E·log₂E ≈ 19·E
//! comparisons, bounded by `MAX_PATH_EDGES` like the outline itself. Rows
//! above the outline's first row and below its last are zero and are skipped
//! (one poll and one report per non-empty skipped block); inside `[first,
//! last)` a cursor admits each edge whose top lies above the row's bottom, a
//! retain drops each whose bottom lies at or above the row's top, and
//! `row_coverage` — THE row body — integrates the row. The active SET per row
//! is exactly the full scan's (`min(max y, row + 1) > max(min y, row)` iff
//! `max y > row` and `min y < row + 1`; an edge ending exactly on the row's
//! top or starting exactly on its bottom is excluded by both), and because the
//! cursor pushes in top order and the retain keeps order, the active list
//! stays SORTED BY `min y` — `row_coverage`'s precondition.
//!
//! The row body is a y-ordered sweep, so a row does not pay `active²`. The
//! retained full-scan reference `reference_rasterize`
//! (`core/tests/common/artwork_coverage_oracle.rs`) runs the earlier
//! all-pairs body verbatim, `reference_row_coverage` (all pairs, every active
//! edge per interval); both bodies share `edge_breaks`, `accumulate_interval`
//! and `emit_row`. The PAIR STAGE (`artwork_pair_sweep`) walks the edges
//! in order, keeping an OPEN list: before edge `b` it drops each open `a`
//! whose `min(max y_a, row + 1)` is at or below `max(min y_b, row)`, crosses
//! `b` with every open `a` that remains, then opens `b`; except that a pair of
//! FULL edges (both spanning the whole row) is not crossed there but found by
//! an inversion sweep over their x at the row's top and bottom, so parallel
//! edges that all overlap in y no longer cost `active²`. The INTERVAL SWEEP walks the sorted breakpoints'
//! midpoints `y` with a SPANNING list: a cursor admits edges with `min y ≤ y`,
//! then each with `max y ≤ y` is dropped, and the survivors' intersections
//! are accumulated.
//!
//! The row body first splits the active edges into X-CLUSTERS and
//! runs both sweeps per cluster (`cluster_coverage`), on the cluster's OWN
//! breakpoints, into the row's shared accumulation planes. `outline` tags
//! every edge with its CLOSED LOOP (a new index at every move and after every
//! close; the implicit close belongs to its loop); a loop's x-extent within the
//! row is the range of its active edges' x at their clipped ends, and extents
//! that overlap STRICTLY are merged into one cluster. Before the clusters one
//! long line of glyphs merged every glyph's breakpoints into one row-wide
//! list, so each of its ≈ `active` intervals visited ≈ every glyph's spanning
//! edges and the row cost grew with the square of the line length; now a row
//! costs the sum of its glyphs' own costs, linear in the line's length.
//!
//! EXACTNESS. A closed loop's winding number at a point of the row is the
//! signed count of its crossings on the horizontal ray to the left, all of
//! them on active edges; left of the loop's x-extent there are none, and right
//! of it there are all of them, which sum to zero. So a loop contributes
//! winding only inside its extent, the winding inside a cluster is its own
//! loops' sum, and the row's covered area is the sum of the clusters' — exact
//! in real arithmetic, under nonzero and even-odd alike (clusters only touch
//! at a point). Within a cluster, neither the edge order nor the sweeps reach
//! a sample. The breakpoints are sorted and deduplicated before use, so their
//! push order is irrelevant. A pair's crossing `low − d0·(high − low)/(d1 −
//! d0)` is exact under operand swap (IEEE negation is exact, `(−a)/(−b) =
//! a/b`, and `x − y = −(y − x)`), and the sweep evaluates it with the
//! reference's own `low`/`high`/crossing expressions. The PAIR SET equals the
//! reference's `high > low` set over the cluster: with `min y_a ≤ min y_b`
//! (the order), `low = max(min y_b, row)`, and `max y_b > low` holds for every
//! active, non-horizontal `b`, so `high > low` iff `min(max y_a, row + 1) >
//! low` — the open-list predicate — and because `low` never decreases along
//! the order, an `a` dropped once never pairs with a later `b`. A full × full
//! pair adds a break only when the two edges' x order at the row's top and
//! bottom is strictly reversed, which is the set the inversion sweep reports
//! (`artwork_pair_sweep`'s EXACTNESS). The
//! PER-INTERVAL SET is exactly `min y ≤ y < max y` (the reference's test): the
//! midpoints strictly increase over sorted, deduplicated breaks, so an
//! admitted edge stays admitted and a dropped one never returns. Equal-x
//! intersections bound empty spans and are sorted by x before the winding
//! walk. A ONE-CLUSTER row (every row of a single glyph, every row whose loops
//! all overlap) therefore equals the full scan sample for sample — its cluster
//! is the active list in the same order; a row of several clusters integrates
//! each on its own breakpoints, a different floating-point summation of the
//! same area, and may differ by at most one code.
//!
//! MONOTONICITY. The sweep charges ONLY `n` up front, then `active` per
//! visited row, then the row body's charges; the full scan charges `n + E·H`
//! up front (plus 2 per skipped row), then per row the column crossings (the
//! same set; within a row they come in sorted-by-top order, not outline
//! order), `active²` and `breaks·(active + 1)`. Per row of `A` active edges,
//! `B` reference breakpoints and `C` clusters of `A_c` edges and `B_c`
//! breakpoints: the pair stage charges at most `2·|open| + 1` per edge with
//! `|open|` taken before the drop (`artwork_pair_sweep`'s WORK: a full edge's
//! full pairs are charged 2 each only when reported), at most `2i + 1` for a
//! cluster's `i`-th edge, so at most `Σ A_c² ≤ A²`; the interval sweep charges `|spanning|` per interval and 1 per
//! cluster, at most `Σ (B_c − 1)·A_c + C ≤ (B − 1)·A + A = B·A < B(A + 1)`,
//! because a cluster's breakpoints are a subset of the reference's (the same
//! expressions over a subset of its pairs and edges) and each cluster holds
//! at least one edge. The grouping's sorts are uncharged, at most
//! `A·log₂A` comparisons under the row's charged `A`. `Σ_rows active ≤ E·H`,
//! so at every `charge` checkpoint the sweep's running total is at most the
//! full scan's: nothing the full scan accepts is refused, and the caps and
//! the refusal sentence are unchanged. The at-the-cap boundary fixture keeps
//! its verdict. The 18,000-edge outline of parallel full edges, one cluster,
//! now finishes: none of its pairs is inverted, so its pair term is `E`, not
//! `E²`; an outline whose full edges all cross still refuses. (Charging `n + E` up front would break
//! this: an outline whose every edge spans every row has `Σ active = E·H`, and
//! the full scan's total may sit exactly at `MAX_SCAN_WORK`, which `charge`
//! accepts.) A line of separate glyphs is charged `Σ_rows (active + C)` plus
//! its glyphs' own pair and interval terms, so a long line is bounded by
//! `MAX_PATH_EDGES` before the work cap. Polling: one `every(i)` per edge in
//! the grouping, edge and pair loops, one `every` per 4096 pair tests of a
//! cluster, and one `check()` per interval.
//!
//! Analytic flattened-edge area handles fractional x/y coverage, winding and crossings; curve
//! flatness uses point-to-segment distance so backtracking controls cannot collapse. Since 13A-6b
//! `artwork_coverage::rasterize` is an active-edge sweep (edges sorted by top, rows outside the
//! outline skipped, `n` charged up front then the active count per row) over `row_coverage`, THE
//! row body; that body is a y-ordered sweep (the PAIR STAGE, `artwork_pair_sweep`: an open list
//! charged at most `2·|open| + 1` per edge and an inversion sweep for full × full pairs, then an
//! INTERVAL SWEEP over a spanning list), and it runs
//! per X-CLUSTER of closed loops (`|spanning|` per interval, 1 per cluster), so one long line of
//! glyphs costs linear in its length. The `#[doc(hidden)]` full-scan reference
//! `reference_rasterize` (the pre-13A-6b scan over a row band, the
//! `tests/bounded_artwork_coverage.rs` oracle) runs the earlier all-pairs body
//! `reference_row_coverage`; both share `edge_breaks` / `accumulate_interval` / `emit_row` — this
//! module doc is the exactness and never-charged-above-the-reference argument. Caller coverage
//! outputs remain untouched on refusal/cancellation; flattening, area, assembly and publication
//! have admission/work/polling bounds.
//! A path whose subpaths fold by held operations is the sibling `artwork_ops_coverage`'s: one
//! cluster per row over `outline_by_subpath`'s edges, through `edge_breaks`, `span`, `emit_row`.
//!
//! The outline, the scan and the pair stage run in `blood/artwork_coverage.blood` and
//! `blood/artwork_pair_sweep.blood`. What stays here is the caps the callers read, the refusals' sentences and the
//! plane, whose allocation may fail.
use crate::artwork_ops_coverage::MISMATCH;
use crate::blood;
use crate::job_control::{JobContext, CANCELLED};
use crate::path_geometry::too_many_subpaths;
use crate::precision_image::{filled, pixel_count, NO_ROOM};

pub const MAX_PATH_POINTS: usize = 262_144;
/// The flattened outline's edge bound, and each row's breakpoint bound.
/// 524,288 since the x-clusters (262,144 before): at the 1/4096 px flatness
/// a prose glyph at 24 px is about 450 edges, so once the scan work stopped
/// growing with the square of a line's length the old bound was what refused
/// a line, at about 580 characters; this one carries about 1,160. Every scratch
/// buffer of the scan holds at most this many entries, which is what
/// `dr_artwork_path_coverage` reserves (`ffi_artwork.rs`), so the two move
/// together.
pub const MAX_PATH_EDGES: usize = 524_288;
/// The work one [`rasterize`] call may charge (`charge`): the window's pixel
/// count up front, then each visited row's active edges and the row body's
/// pair and interval terms (module doc, MONOTONICITY). The up-front term is
/// at most `doc::MAX_PIXELS`, because `pixel_count` refuses a larger window
/// first, so a window's size alone never reaches this cap; what can is an
/// outline's row work, known only by running the sweep.
pub(crate) const MAX_SCAN_WORK: u64 = 256_000_000;

/// One loop's x-extent within a row, which Rust sorts for the scan (`blood_host`).
#[repr(C)]
pub(crate) struct Extent {
    pub(crate) lo: f64,
    hi: f64,
    from: u32,
    to: u32,
}

/// From `p` to the segment `a`–`b` (`blood/artwork_coverage.blood`).
pub fn distance(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let mut out = 0.0;
    blood::segment_distance(&[p, a, b], &mut out);
    out
}

/// The sentence of an `artwork_coverage.Refused`'s reason, `why`.
pub(crate) fn refused(why: i32) -> String {
    match why {
        3 => "artwork path exceeds its finite geometry bounds".into(),
        4 => "unknown artwork path command".into(),
        5 => "artwork path point count mismatch".into(),
        6 => "artwork path needs a move command".into(),
        7 => "artwork path has unused points".into(),
        8 => "artwork outline exceeds the flattened edge limit".into(),
        9 => "artwork curve exceeds the subdivision limit".into(),
        10 => "artwork outline exceeds the bounded area-integration work limit; simplify the path or reduce its size".into(),
        11 => "artwork row exceeds its integration breakpoint limit".into(),
        13 => too_many_subpaths(),
        14 => MISMATCH.into(),
        _ => unreachable!("no such refusal"),
    }
}

/// A plane of `n` samples as `kernel` writes it. An allocation that fails is an empty plane, which the kernel
/// refuses when it comes to it, after what it refuses first.
pub(crate) fn rasterized(
    n: usize,
    kernel: impl FnOnce(&mut [u16]) -> i32,
) -> Result<Vec<u16>, String> {
    let mut plane = filled(n, 0).unwrap_or_default();
    match kernel(&mut plane) {
        blood::DONE => Ok(plane),
        blood::CANCELLED => Err(CANCELLED.into()),
        NO_PLANE => Err(NO_ROOM.into()),
        why => Err(refused(why)),
    }
}

/// The kernel had no plane to write.
const NO_PLANE: i32 = 12;

/// The coverage of `commands` (verbs 0 move, 1 line, 2 quadratic, 3 cubic, 4 close) and their `points`, in output
/// pixel coordinates, over a `width` x `height` window: the active-edge sweep of the module doc.
pub(crate) fn rasterize(
    commands: &[u8],
    points: &[[f64; 2]],
    width: u32,
    height: u32,
    even_odd: bool,
    job: JobContext<'_>,
) -> Result<Vec<u16>, String> {
    let n = pixel_count(width, height)?;
    let rule = u32::from(even_odd);
    rasterized(n, |plane| {
        let size = [width, height];
        blood::artwork_rasterize(commands, points, &[], rule, &size, plane, blood::host(&job))
    })
}
