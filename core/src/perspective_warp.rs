//! Perspective Warp's extension and map: how the rest of the layer
//! follows the planes. Free functions over a resolved
//! `perspective_plane::Layout` and its `perspective_mesh::PlaneMesh`; the
//! adapters (`doc_perspective_warp`, `precision_perspective_warp`,
//! `selected_pixels_perspective`, `ffi_perspective_warp`) call [`prepare`]
//! and [`map`].
//!
//! THE EXTENSION. The subject is the layer rect; the grid covers it and the
//! rest quads' outward bounds (`puppet_mesh::grid`, Normal density). Its
//! vertices are pinned, first rule wins: (a) a vertex inside (closed) a rest
//! quad goes where the rendered plane puts it (`PlaneMesh::forward_at`, the
//! highest-index such quad); (b) otherwise a vertex of a grid triangle whose
//! rest triangle meets a rest quad (that quad's RING, highest index) goes to
//! `H_q(v)` when `w_q(v) ≥ ½·min` over the quad's corners of `w_q`, and else
//! moves with the quad's nearest corner, `v + (to − from)`. The guard keeps
//! the homography away from its vanishing line, where it runs to infinity
//! and flips; half the corners' least w is well inside the side the quad
//! lives on. The rest of the grid follows by `puppet_arap::solve` in Distort
//! mode (shear resisted, scale free), Puppet Warp's one ARAP solve.
//!
//! THE MAP. Grid triangles come first in index order (tag `u32::MAX`), then
//! the plane mesh on top (tag = quad). A grid triangle whose three vertices
//! were all pinned by `H_q` of one projective quad `q` takes its source
//! through `q`'s inverse homography, so the map continues the plane exactly
//! across its border; every other grid triangle is piecewise affine at rest.
//! The destination is the outward bounds of every map triangle's warped
//! corners. Resampling is `puppet_render::render` (Catmull-Rom, the Free
//! Transform default and Puppet Warp's); there is no filter option.
//!
//! ADMISSION (the plan's terms): [`GRID_BYTES`] for the grid and its pins,
//! `puppet_arap::SOLVER_BYTES`, `puppet_render::MAP_BYTES`, [`TRIANGLE_BYTES`]
//! per plane triangle and 2 MiB of bookkeeping ([`scratch`]), plus each
//! depth's source copy, output and `puppet_render::MARGIN_BYTES_PER_PIXEL`
//! per destination pixel (`doc_puppet::mesh_warp_plan`).
//!
//! Record (the Release app at `DR_WORKING_LIMIT_BYTES` 8 GiB, a fresh
//! instance per case, `MallocLargeCache=0`, E = `ri_interval_max_phys_footprint`
//! − pre around the one `perspective_warp` call, 3 runs + a baseline twin;
//! `scripts/perspective-warp-admission/measure.py`; Apple M2 Max, 96 GiB,
//! 2026-10-13): a 6000×4000 one-layer document of two-colour Clouds. P is the
//! host's admitted plan (the core plan's `scratch_bytes` plus the host's 24n
//! projection, `MeshWarpWork.prepareLayer`), declared before the runs.
//! - 8-bit, one keystone quad over most of the layer (warped to 6319×4039):
//!   P 941,629,224; E 391,479,536 / 391,397,592 / 391,512,304 (2.405×).
//! - 16-bit, the same: P 1,139,718,988; E 374,374,616 / 370,622,680 /
//!   373,588,208 (3.044×).
//! - 32-bit float, the same: P 1,944,283,172; E 793,330,240 / 793,264,704 /
//!   793,264,704 (2.451×).
//! - The selection's float at 8 bits (a 4000×2400 selection, its quad
//!   keystoned): P 703,244,000; E 431,145,296 / 431,128,888 / 431,096,120
//!   (1.631×).
//! - 8-bit, two quads joined along x = 3000 and warped so their homographies
//!   slide there (an affine group at n = 64, 16,384 plane triangles; warped
//!   to 6085×4088): P 940,647,328; E 388,579,568 / 388,727,024 / 388,579,568
//!   (2.420×).
//!
//! The baseline twins read E ≤ 49,152. Every case clears ⌈1.25 × max E⌉ at
//! the margin Puppet Warp set, so it stays 4; a miss raises
//! `MARGIN_BYTES_PER_PIXEL` only.
//!
//! The extension's pins and the map's triangles are `blood/perspective_warp.blood`'s. Rust keeps the order
//! of the stages, their admission and the prepared warp.
use serde_json::Value;

use crate::blood;
use crate::job_control::{JobContext, CANCELLED};
use crate::perspective_mesh::{build, plane_triangles, PlaneMesh};
use crate::perspective_plane::{Layout, PerspectiveSpec};
use crate::precision_image::admit;
use crate::puppet_arap::{solve, Mode, Pin, PuppetPose, SOLVER_BYTES};
use crate::puppet_mesh::{grid, outward_bounds, Density, PuppetMesh, Rect};
use crate::puppet_render::{MapTriangle, PoseMap, MAP_BYTES};
use crate::selected_pixels_walk::union;

/// The grid, its pin targets and classification (`O(vertices + triangles)`
/// at the 3000-vertex cap), at most.
pub(crate) const GRID_BYTES: u64 = 1 << 20;
/// One plane triangle's record, its map triangle and its bucket share.
pub(crate) const TRIANGLE_BYTES: u64 = 256;
/// Fixed bookkeeping on top of the terms above.
const BOOKKEEPING: u64 = 2 * 1024 * 1024;
pub(crate) const PIXEL_LIMIT_REFUSAL: &str =
    "Perspective Warp would make the layer larger than the pixel limit.";
/// The grid tag of a map triangle, as Blood writes it.
const EXTENSION: u32 = u32::MAX;

/// The warp's working memory besides each depth's source copy and output.
pub(crate) fn scratch(layout: &Layout) -> u64 {
    GRID_BYTES
        .saturating_add(SOLVER_BYTES)
        .saturating_add(MAP_BYTES)
        .saturating_add(TRIANGLE_BYTES.saturating_mul(plane_triangles(layout) as u64))
        .saturating_add(BOOKKEEPING)
}

/// The prepared warp both the plan and the edit start from. Made once per
/// call and moved, never stored, so its size does not matter.
#[allow(clippy::large_enum_variant)]
pub(crate) enum Prepared {
    Identity,
    Ready {
        pose: PuppetPose,
        layout: Layout,
        plane: PlaneMesh,
        dest: Rect,
        vertices: usize,
    },
}

/// The extension's pins and, per grid vertex, the projective quad whose
/// homography pinned it (`u64::MAX` for none); see the module doc.
pub(crate) fn extension_pins(
    layout: &Layout,
    plane: &PlaneMesh,
    mesh: &PuppetMesh,
    job: JobContext<'_>,
) -> Result<(Vec<Pin>, Vec<u64>), String> {
    let count = mesh.vertices().len();
    let mut pins = vec![Pin::default(); count];
    let mut by_plane = vec![0; count];
    let mut pinned = 0;
    let answer = blood::extension_pins(
        &layout.vertices,
        &layout.quads,
        &layout.shared_edges,
        &layout.forward,
        &layout.inverse,
        &plane.rest,
        &plane.warped,
        &plane.triangles,
        &plane.subdivisions,
        &plane.ranges,
        mesh.vertices(),
        mesh.triangles(),
        &mut pins,
        &mut by_plane,
        blood::host(&job),
        &mut pinned,
    );
    if answer == blood::CANCELLED {
        return Err(CANCELLED.into());
    }
    pins.truncate(pinned);
    Ok((pins, by_plane))
}

/// Resolve, mesh, pin and solve `spec` over the layer standing at `subject`,
/// admitting the grid, the solver and the plane triangles first.
pub(crate) fn prepare(
    spec: &PerspectiveSpec,
    subject: Rect,
    limit: u64,
    other: u64,
    job: JobContext<'_>,
) -> Result<Prepared, String> {
    let layout = spec.resolve()?;
    if layout.is_identity() {
        return Ok(Prepared::Identity);
    }
    admit(
        0,
        GRID_BYTES
            .saturating_add(SOLVER_BYTES)
            .saturating_add(TRIANGLE_BYTES.saturating_mul(plane_triangles(&layout) as u64)),
        other,
        limit,
    )?;
    let plane = build(&layout)?;
    let corners: Vec<[f64; 2]> = layout.vertices.iter().map(|v| v[0]).collect();
    let rect = union(subject, outward_bounds(&corners));
    let mesh = grid(rect, Density::Normal)?;
    let (pins, _) = extension_pins(&layout, &plane, &mesh, job)?;
    let pose = solve(&mesh, &pins, Mode::Distort, job)?;
    let warped: Vec<[f64; 2]> = pose
        .positions()
        .iter()
        .chain(&plane.warped)
        .copied()
        .collect();
    let dest = outward_bounds(&warped);
    if u64::from(dest.2) * u64::from(dest.3) > crate::doc::MAX_PIXELS
        || i32::try_from(dest.0).is_err()
        || i32::try_from(dest.1).is_err()
        || !warped.iter().all(|p| p[0].is_finite() && p[1].is_finite())
    {
        return Err(PIXEL_LIMIT_REFUSAL.into());
    }
    let vertices = mesh.vertices().len() + plane.rest.len();
    Ok(Prepared::Ready {
        pose,
        layout,
        plane,
        dest,
        vertices,
    })
}

/// The inverse map of a prepared warp; see the module doc.
pub(crate) fn map(
    layout: &Layout,
    plane: &PlaneMesh,
    pose: &PuppetPose,
) -> Result<PoseMap, String> {
    let mesh = pose.mesh();
    let (_, by_plane) = extension_pins(layout, plane, mesh, JobContext::NONE)?;
    let count = mesh.triangles().len() + plane.triangles.len();
    let mut triangles = vec![MapTriangle::default(); count];
    blood::extension_map(
        &layout.vertices,
        &layout.quads,
        &layout.shared_edges,
        &layout.forward,
        &layout.inverse,
        &plane.rest,
        &plane.warped,
        &plane.triangles,
        &plane.subdivisions,
        &plane.ranges,
        mesh.vertices(),
        mesh.triangles(),
        pose.positions(),
        &by_plane,
        &mut triangles,
    );
    PoseMap::from_triangles(triangles, mesh.spacing())
}

/// One probed point: the plane index (`None` for the extension) and the
/// source point, or `None` where nothing maps.
pub type ProbedPoint = Option<(Option<usize>, [f64; 2])>;

/// Test seam: `fields` (`{"quads","straighten"?,"anchor"?}`) prepared over
/// the layer rect `subject`, and each canvas point of `points` through
/// [`map`]. An identity layout answers each point itself.
#[doc(hidden)]
pub fn probe(
    fields: &str,
    subject: (i64, i64, u32, u32),
    points: &[[f64; 2]],
) -> Result<Vec<ProbedPoint>, String> {
    let spec = PerspectiveSpec::from_fields(fields)?;
    match prepare(&spec, subject, u64::MAX, 0, JobContext::NONE)? {
        Prepared::Identity => Ok(points.iter().map(|&p| Some((None, p))).collect()),
        Prepared::Ready {
            pose,
            layout,
            plane,
            ..
        } => {
            let map = map(&layout, &plane, &pose)?;
            Ok(points
                .iter()
                .map(|&p| {
                    map.locate(p)
                        .map(|(tag, s)| ((tag != EXTENSION).then_some(tag as usize), s))
                })
                .collect())
        }
    }
}

/// The resolved layout of `fields` (`{"quads","straighten"?,"anchor"?}`),
/// described; the FFI's layout call.
pub(crate) fn describe_fields(fields: &str) -> Result<Value, String> {
    Ok(PerspectiveSpec::from_fields(fields)?.resolve()?.describe())
}
