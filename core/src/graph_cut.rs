//! KERNEL: one binary minimum s-t cut on a 4-connected pixel grid
//! (Auto-Blend Layers ▸ Panorama's seams, `panorama_seam`).
//!
//! # The problem
//!
//! A [`CutGrid`] labels every pixel source (`false`) or sink (`true`). A
//! FIXED pixel keeps the side it names. A free pixel pays `unary[i][0]` on
//! the sink side and `unary[i][1]` on the source side, and every link whose
//! two pixels take different sides pays its capacity (`right[i]` for the
//! pixel to the right, `down[i]` for the pixel below; symmetric). [`min_cut`]
//! answers a labelling of least total cost.
//!
//! # The algorithm
//!
//! Boykov and Kolmogorov's augmenting-path max-flow ("An Experimental
//! Comparison of Min-Cut/Max-Flow Algorithms for Energy Minimization in
//! Vision", PAMI 2004; the steps of their `maxflow` 3.0): a search tree grows
//! from each terminal, a path is found where the trees touch, the path is
//! saturated, and the nodes it cut off are re-adopted or freed. Chosen over
//! push-relabel because a seam grid is a planar 4-connected grid with short
//! augmenting paths, where the two reused trees do the least work, and over
//! Dinic because it rebuilds no level graph per phase. A free pixel's two
//! unary costs are one signed terminal capacity (`unary[0] − unary[1]`
//! toward the source when positive, toward the sink when negative): the
//! common part is a constant of every labelling. A fixed pixel is a terminal
//! capacity no path can saturate (`FIXED`).
//!
//! # The answer
//!
//! After the flow is maximal, the free pixels still reachable from the
//! source in the residual graph (exactly the source tree, because no active
//! node is left) are source; every other free pixel is sink, so a free pixel
//! with no cost and no link is sink. Fixed pixels keep their side.
//!
//! # Working set
//!
//! [`CUT_BYTES_PER_NODE`] per pixel: Blood's node (48: four residual capacities, the terminal
//! capacity, the time stamp and distance, a place of the active queue and one of the orphan list at
//! their bound of one entry a node, the parent and the tree and active flags) and the answer (1),
//! charged with a little to spare.
//!
//! The solver is Blood's (`blood/graph_cut.blood`); the nodes are allocated here.

use crate::blood;
use crate::job_control::JobContext;
use crate::precision_image::filled;

/// [`cut_bytes`]' charge per node (module doc).
const CUT_BYTES_PER_NODE: u64 = 52;

/// A pixel's side in [`least_cut`]: fixed at the source, fixed at the sink, or free. An answer is
/// one of the first two.
const SOURCE: u8 = 0;
const SINK: u8 = 1;
const FREE: u8 = 2;

/// One pixel of the flow, as `blood/graph_cut.blood` keeps it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Node {
    /// Residual capacity of the arc from the node toward each neighbour.
    pub cap: [u32; 4],
    /// Residual terminal capacity: positive from the source, negative to the
    /// sink.
    pub tr: i64,
    pub ts: u32,
    pub dist: u32,
    active_at: u32,
    orphan_at: u32,
    pub parent: u8,
    pub sink: u8,
    pub active: u8,
    spare: u8,
}

/// One grid to cut (module doc). Every plane is `width × height`, row-major.
#[derive(Clone, Debug, Default)]
pub struct CutGrid {
    pub width: usize,
    pub height: usize,
    /// `Some(false)` a fixed source pixel, `Some(true)` a fixed sink pixel,
    /// `None` a free one.
    pub fixed: Vec<Option<bool>>,
    /// `[cost if sink, cost if source]`; read only for a free pixel.
    pub unary: Vec<[u32; 2]>,
    /// The link between pixel `i` and `i + 1`; the last column is unused.
    pub right: Vec<u32>,
    /// The link between pixel `i` and `i + width`; the last row is unused.
    pub down: Vec<u32>,
}

/// The solver's own bytes for `nodes` pixels (module doc), beside the grid.
pub(crate) fn cut_bytes(nodes: u64) -> u64 {
    nodes.saturating_mul(CUT_BYTES_PER_NODE)
}

/// The least-cost labelling of `grid`, true = sink (module doc). A grid
/// whose planes are not `width × height` answers an empty labelling.
pub fn min_cut(grid: &CutGrid) -> Vec<bool> {
    min_cut_with_context(grid, JobContext::NONE).map_or(Vec::new(), |(sides, _)| sides)
}

/// [`min_cut`] polling `job`, with the flow as it ended; `Err` for planes that are not `width ×
/// height`, a refused allocation or a cancel.
pub(crate) fn min_cut_with_context(
    grid: &CutGrid,
    job: JobContext<'_>,
) -> Result<(Vec<bool>, Vec<Node>), String> {
    let (w, h) = (grid.width, grid.height);
    let n = w
        .checked_mul(h)
        .ok_or("graph cut grid exceeds addressable memory")?;
    if grid.fixed.len() != n
        || grid.unary.len() != n
        || grid.right.len() != n
        || grid.down.len() != n
    {
        return Err("graph cut planes differ from the grid".into());
    }
    let side = |fixed: &Option<bool>| match fixed {
        Some(false) => SOURCE,
        Some(true) => SINK,
        None => FREE,
    };
    let mut sides: Vec<u8> = grid.fixed.iter().map(side).collect();
    let nodes = least_cut(
        (w, h),
        &grid.unary,
        &grid.right,
        &grid.down,
        &mut sides,
        job,
    )?;
    Ok((sides.into_iter().map(|side| side == SINK).collect(), nodes))
}

/// The least-cost labelling of a grid of `size` in `sides`, which comes holding each pixel's fixed
/// side or [`FREE`]; the other planes are [`CutGrid`]'s. Answers the flow as it ended.
pub(crate) fn least_cut(
    size: (usize, usize),
    unary: &[[u32; 2]],
    right: &[u32],
    down: &[u32],
    sides: &mut [u8],
    job: JobContext<'_>,
) -> Result<Vec<Node>, String> {
    if u32::try_from(sides.len()).is_err() {
        return Err("graph cut grid exceeds addressable memory".into());
    }
    let mut nodes = filled(sides.len(), Node::default())?;
    blood::finished(blood::graph_cut(
        size.0,
        size.1,
        unary,
        right,
        down,
        &mut nodes,
        sides,
        blood::host(&job),
    ))?;
    Ok(nodes)
}
