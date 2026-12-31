//! KERNEL: Auto-Blend Layers ▸ Panorama's seams: which frame each
//! canvas pixel shows, chosen by one minimum cut through each overlap.
//!
//! Free functions over one canvas rectangle. A frame is only a row reader
//! (`focus_stack::ReadRow`, the adapters' reader with Seamless Tones' gains
//! already applied), and the answer has `focus_stack::winners`' contract: a
//! frame index or `NO_WINNER` per canvas pixel, label `k` only where frame
//! `k` has alpha above 0.
//!
//! # The analysis grid
//!
//! The canvas is cut on a grid of square blocks, `analysis_step` pixels a
//! side: the least step whose grid has at most `ANALYSIS_PIXELS` (4 Mi) blocks.
//! A block's coverage by a frame is the mean alpha over the block's canvas
//! pixels, and its colour the alpha-weighted mean RGB; the frame COVERS the
//! block when that coverage is at least ½. The grid caps the cut's memory
//! and time whatever the canvas, at the price of a seam placed to a block.
//!
//! # The seams, bottom up
//!
//! The composite starts empty. Frames are taken in ascending order (bottom
//! first) in one streamed pass each. With `P` the composite's covered blocks
//! and `K` frame `k`'s: `K ∖ P` takes `k`; the overlap `O = P ∩ K` gets one
//! minimum cut ([`graph_cut`]) over its bounding box grown by one block. The
//! free nodes are `O`; `P ∖ K` is fixed source (keep the composite), `K ∖ P`
//! fixed sink (take `k`), and any other box block fixed source with no link.
//! A sink block takes `k`, and the composite's colour there becomes frame
//! `k`'s.
//!
//! The link between two blocks costs `e(p) + e(q) + ε`, ε = 1/255, so a seam
//! is never free and the shortest one wins on flat ground. `e = D + G`
//! where both cover: `D` the mean absolute RGB difference between the
//! composite's colour and frame `k`'s, `G` the larger luma gradient of the
//! two (luma by the caller's `luma` weights: `blend::LUMA_*` on RGB, L\*
//! alone on a Lab document, `lab_stack::LIGHTNESS_LUMA`; central differences over covered
//! neighbours, one-sided at an edge, the magnitude `hypot`). Where only one
//! covers, `e` is that image's `G`; where none does, 0. So the seam runs
//! where the two frames agree AND neither has an edge: through sky, not
//! through a face or a building's edge.
//!
//! The unary term places a seam where the links leave a choice. With `dP`
//! and `dK` the depth of a block inside `P` and inside `K` (the
//! `style_stroke_distance` chamfer distance to the nearest block outside it
//! in the box, the grid's diagonal when nothing is outside) and λ = 4/255:
//! under [`SeamPreference::Centre`] taking `k` costs `λ·dP/(dP+dK)` and keeping
//! the composite `λ·dK/(dP+dK)`, so on flat ground the seam runs midway
//! through the overlap; `Upper` takes at 0 and keeps at λ, `Lower` the
//! reverse. `Lower` is in force (take2's W): on flat ground the
//! composite keeps the whole overlap and the seam runs along the
//! composite's own edge, as Photoshop's did in that take. λ is four of ε: a
//! seam bends around anything that costs more than four codes a block along
//! it rather than cut through it. Every cost is `round(4096 · x)` as a `u32`.
//!
//! # Full resolution
//!
//! A canvas pixel takes its block's label. A pixel whose label's frame has
//! alpha 0 there, or with no label while a frame covers it, takes the frame
//! of largest alpha there (ties the lower index); none covers →
//! `NO_WINNER`. That pass reads every frame once.
//!
//! # Working set
//!
//! Per grid block: the composite's label and colour (13), frame `k`'s
//! coverage and colour (13), the cut grid (17: fixed side, two unary costs,
//! two links), the energy (4) and the two distance planes with their inputs
//! (10) — [`SEAM_BYTES_PER_GRID_PIXEL`] — plus `graph_cut::cut_bytes`.
//! Per canvas pixel: the labels (1). Plus a few rows.
//!
//! Each stage is Blood's (`blood/panorama_seam.blood`), which has the costs' constants; the planes
//! are allocated here.

use crate::blood;
use crate::blood_host::{Frames, Hosted};
use crate::focus_stack::{ReadRow, MAX_FRAMES, NO_WINNER};
use crate::graph_cut;
use crate::job_control::JobContext;
use crate::precision_image::filled;

/// The live planes per grid block (module doc). The admission drive holds
/// the whole edit's plan; a miss there raises a canvas-scaled constant, never
/// this one (`focus_stack`'s records).
const SEAM_BYTES_PER_GRID_PIXEL: u64 = 57;

/// The seam's preference where the links leave a choice (module doc).
/// Centre was the default until a take's W said otherwise; Upper and Lower
/// are the take's other build rows.
#[derive(Clone, Copy, Debug)]
pub enum SeamPreference {
    Centre,
    Upper,
    Lower,
}

/// The preference in force: take2's W is Lower. On two identical flat
/// frames Photoshop's upper frame shows only from the overlap's far edge
/// (its mask starts at x 799 of an 400..800 overlap, share 0.0025), so the
/// composite below keeps the whole overlap where nothing else decides.
const SEAM_PREFERENCE: SeamPreference = SeamPreference::Lower;

/// The least step `s ≥ 1` with `⌈w/s⌉ · ⌈h/s⌉ ≤ ANALYSIS_PIXELS`.
pub(crate) fn analysis_step(size: (u32, u32)) -> u32 {
    let mut out = 0;
    blood::seam_analysis_step(size.0, size.1, &mut out);
    out
}

fn checked(size: (u32, u32), frames: usize) -> Result<(usize, usize, u64), String> {
    if size.0 == 0 || size.1 == 0 {
        return Err("panorama seams need a non-empty canvas".into());
    }
    if frames == 0 || frames > MAX_FRAMES {
        return Err(format!(
            "panorama seams take between 1 and {MAX_FRAMES} frames"
        ));
    }
    let pixels = u64::from(size.0) * u64::from(size.1);
    if usize::try_from(pixels).is_err() {
        return Err("panorama canvas exceeds addressable memory".into());
    }
    Ok((size.0 as usize, size.1 as usize, pixels))
}

/// `(scratch bytes, work units)` of [`seams`] (module doc, "Working set").
/// The work is two passes a frame over the canvas (the blocks and the full
/// resolution) and one cut a frame over the grid.
pub(crate) fn seams_plan(size: (u32, u32), frames: usize) -> Result<(u64, u64), String> {
    let (_, _, pixels) = checked(size, frames)?;
    let step = u64::from(analysis_step(size));
    let blocks = u64::from(size.0).div_ceil(step) * u64::from(size.1).div_ceil(step);
    let w = u64::from(size.0);
    Ok((
        blocks
            .saturating_mul(SEAM_BYTES_PER_GRID_PIXEL)
            .saturating_add(graph_cut::cut_bytes(blocks))
            .saturating_add(pixels)
            // The full-resolution pass's per-column buffers: `row` 16,
            // `kept` 1 and `best` 8 (an `(f32, u8)` pads to 8) bytes.
            .saturating_add(w.saturating_mul(25))
            .saturating_add(w.div_ceil(step).saturating_mul(32)),
        pixels
            .saturating_mul(2 * frames as u64)
            .saturating_add(blocks.saturating_mul(frames as u64)),
    ))
}

/// The analysis grid's geometry, as Blood holds it: a block's side, the canvas and the grid.
#[repr(C)]
#[derive(Default)]
pub(crate) struct Grid {
    pub(crate) step: usize,
    pub(crate) w: usize,
    pub(crate) h: usize,
    pub(crate) gw: usize,
    pub(crate) gh: usize,
}

/// The box of blocks a frame is cut in: its first column and row, and its size.
#[repr(C)]
#[derive(Default)]
pub(crate) struct Bounds {
    pub(crate) x0: usize,
    pub(crate) y0: usize,
    pub(crate) w: usize,
    pub(crate) h: usize,
}

/// One frame's blocks: covered (coverage ≥ ½) and the alpha-weighted mean colour.
struct Blocks {
    covered: Vec<u8>,
    colour: Vec<[f32; 3]>,
}

/// [`seams`]' composite so far: each block's label and colour.
struct Composite {
    label: Vec<u8>,
    colour: Vec<[f32; 3]>,
}

fn frame_blocks(
    grid: &Grid,
    frame: usize,
    read: ReadRow<'_>,
    job: JobContext<'_>,
) -> Result<Blocks, String> {
    let n = grid.gw * grid.gh;
    let mut covered = filled(n, 0u8)?;
    let mut colour = filled(n, [0.0f32; 3])?;
    let host = Hosted::<Frames>::new(read);
    let answer = blood::seam_frame_blocks(
        std::slice::from_ref(grid),
        frame,
        &mut covered,
        &mut colour,
        host.context(),
        blood::host(&job),
    );
    host.settle(answer)?;
    Ok(Blocks { covered, colour })
}

/// One frame's cut against the composite (module doc, "The seams"): each box block's side, none
/// where the frame meets nothing.
fn cut_overlap(
    grid: &Grid,
    composite: &Composite,
    blocks: &Blocks,
    luma: [f32; 3],
    preference: SeamPreference,
    job: JobContext<'_>,
) -> Result<(Bounds, Vec<u8>), String> {
    let grid = std::slice::from_ref(grid);
    let mut bounds = Bounds::default();
    let host = blood::host(&job);
    blood::finished(blood::seam_overlap(
        grid,
        &composite.label,
        &blocks.covered,
        &mut bounds,
        host,
    ))?;
    let m = bounds.w * bounds.h;
    let mut sides = filled(m, 0u8)?;
    if m == 0 {
        return Ok((bounds, sides));
    }
    let mut unary = filled(m, [0u32; 2])?;
    let (mut right, mut down) = (filled(m, 0u32)?, filled(m, 0u32)?);
    {
        let (mut energy, mut outside) = (filled(m, 0.0f32)?, filled(m, 0u8)?);
        let (mut d_p, mut d_k) = (filled(m, 0.0f32)?, filled(m, 0.0f32)?);
        blood::finished(blood::seam_costs(
            grid,
            std::slice::from_ref(&bounds),
            &composite.label,
            &composite.colour,
            &blocks.covered,
            &blocks.colour,
            &luma,
            preference as i32,
            &mut energy,
            &mut outside,
            &mut d_p,
            &mut d_k,
            &mut sides,
            &mut unary,
            &mut right,
            &mut down,
            host,
        ))?;
    }
    let size = (bounds.w, bounds.h);
    graph_cut::least_cut(size, &unary, &right, &down, &mut sides, job)?;
    Ok((bounds, sides))
}

/// The frame each canvas pixel shows (module doc), row-major: a frame
/// index, or `NO_WINNER` where no frame has alpha above 0. `seams[p] == k`
/// implies frame `k` has alpha above 0 at `p`. `luma` weights R, G and B
/// into the gradient's luma (module doc). `Err` for a refused size, a
/// refused allocation or a cancel.
pub(crate) fn seams(
    size: (u32, u32),
    frames: usize,
    read: ReadRow<'_>,
    luma: [f32; 3],
    job: JobContext<'_>,
) -> Result<Vec<u8>, String> {
    preferring(size, frames, read, luma, SEAM_PREFERENCE, job)
}

/// [`seams`] under a preference.
pub(crate) fn preferring(
    size: (u32, u32),
    frames: usize,
    read: ReadRow<'_>,
    luma: [f32; 3],
    preference: SeamPreference,
    job: JobContext<'_>,
) -> Result<Vec<u8>, String> {
    let (w, h, _) = checked(size, frames)?;
    let mut grid = Grid::default();
    blood::seam_grid(size.0, size.1, &mut grid);
    let n = grid.gw * grid.gh;
    let mut composite = Composite {
        label: filled(n, NO_WINNER)?,
        colour: filled(n, [0.0; 3])?,
    };
    let share = 1.0 / (frames + 1) as f64;
    for frame in 0..frames {
        let part = job.range(frame as f64 * share, (frame + 1) as f64 * share);
        let blocks = frame_blocks(&grid, frame, read, part.range(0.0, 0.5))?;
        let cut = part.range(0.5, 1.0);
        let (bounds, sides) = cut_overlap(&grid, &composite, &blocks, luma, preference, cut)?;
        blood::seam_join(
            std::slice::from_ref(&grid),
            std::slice::from_ref(&bounds),
            &sides,
            frame as u8,
            &blocks.covered,
            &blocks.colour,
            &mut composite.label,
            &mut composite.colour,
        );
    }
    let label = composite.label;
    drop(composite.colour);
    let last = job.range(frames as f64 * share, 1.0);
    let mut out = filled(w * h, NO_WINNER)?;
    let host = Hosted::<Frames>::new(read);
    let answer = blood::seam_full_resolution(
        std::slice::from_ref(&grid),
        frames,
        &label,
        &mut out,
        host.context(),
        blood::host(&last),
    );
    host.settle(answer)?;
    Ok(out)
}
