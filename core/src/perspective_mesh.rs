//! Perspective Warp's plane mesh: the triangles a resolved
//! `perspective_plane::Layout` renders its planes through. Free functions
//! and one value type; `perspective_warp` lays them over its extension.
//!
//! GROUPS are the connected components of quads joined through shared
//! edges. A group is PROJECTIVE when, on every shared edge, the forward maps
//! of the quads holding it agree within `SEAM_EPSILON·max(1, rest edge
//! length)` px at the edge's ¼, ½ and ¾ points: a projective map of a line
//! is fixed by three points, and the joined corners already agree, so three
//! more interior points settle it. A projective quad renders as two
//! triangles, `[c0, c1, c2]` and `[c0, c2, c3]`, whose sources go through
//! the quad's own inverse homography: exact, and continuous across every
//! shared edge because the maps agree there.
//!
//! An AFFINE group (its homographies slide along a shared edge) renders each
//! quad as an `n × n` grid, `n = clamp(⌈L / SUB_TARGET_PX⌉, 4, 64)` with `L`
//! the longest warped side in the group, every quad of the group at the same
//! `n` so their shared sides hold the same points. With `c0 = (0,0)`,
//! `c1 = (1,0)`, `c2 = (1,1)`, `c3 = (0,1)`, a sub-vertex's rest point is the
//! bilinear blend of the rest corners, and its warped point is
//! `H_q(rest) + C_q(u, v)`, the Coons patch of the side corrections
//! `C_q = (1−v)·d(u,0) + u·d(1,v) + v·d(u,1) + (1−u)·d(0,v)`. On an unshared
//! side `d` is 0, so the side is the plane's own straight border; on a shared
//! side `d(r)` is the mean of the side's quads' `H_s(r)` less `H_q(r)`, so
//! every quad lands the side's points on the same mean. It is 0 at corners.
//! Each shared side's `n − 1` interior sub-vertices are made once, by its
//! lowest-index quad, and reused by every quad holding it, so the two sides
//! of a seam hold the very same vertex pairs and the map has no gap or
//! overlap there. Cells split on the `(i,j)–(i+1,j+1)` diagonal and take
//! their sources at rest (piecewise affine). A sub-triangle that turns the
//! other way once warped refuses with its quad's fold sentence.
//!
//! The mesh is `blood/perspective_mesh.blood`'s; Rust holds it.
use crate::blood;
use crate::perspective_plane::{folds, Layout};

/// One triangle, for Blood: its vertices and its quad.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct PlaneTriangle {
    pub vertices: [u32; 3],
    pub quad: u32,
}

/// The rendered plane mesh.
#[derive(Clone, Debug)]
pub struct PlaneMesh {
    pub rest: Vec<[f64; 2]>,
    pub warped: Vec<[f64; 2]>,
    /// Quads ascending.
    pub triangles: Vec<PlaneTriangle>,
    /// Per quad: 1 for a projective group, else its group's `n`.
    pub subdivisions: Vec<u32>,
    /// Each quad's triangle range.
    pub ranges: Vec<[usize; 2]>,
}

/// Per quad: 1 for a projective group, else its group's `n`.
pub(crate) fn subdivisions(layout: &Layout) -> Vec<u32> {
    let mut out = vec![0; layout.quads.len()];
    blood::plane_subdivisions(
        &layout.vertices,
        &layout.quads,
        &layout.shared_edges,
        &layout.forward,
        &mut out,
    );
    out
}

/// The plane mesh's triangle count.
pub(crate) fn plane_triangles(layout: &Layout) -> usize {
    triangles_of(&subdivisions(layout))
}

fn triangles_of(subdivisions: &[u32]) -> usize {
    subdivisions
        .iter()
        .map(|&n| 2 * n as usize * n as usize)
        .sum()
}

/// Build the plane mesh; see the module doc.
pub(crate) fn build(layout: &Layout) -> Result<PlaneMesh, String> {
    let subdivisions = subdivisions(layout);
    // At most: a side two affine quads share is made once.
    let affine = subdivisions.iter().filter(|&&n| n > 1);
    let made: usize = affine.map(|&n| (n as usize + 1).pow(2)).sum();
    let most = layout.vertices.len() + made;
    let mut rest = vec![[0.0; 2]; most];
    let mut warped = vec![[0.0; 2]; most];
    let mut triangles = vec![PlaneTriangle::default(); triangles_of(&subdivisions)];
    let mut ranges = vec![[0; 2]; layout.quads.len()];
    let (mut count, mut blame) = (0, 0);
    let answer = blood::plane_build(
        &layout.vertices,
        &layout.quads,
        &layout.shared_edges,
        &layout.forward,
        &subdivisions,
        &mut rest,
        &mut warped,
        &mut triangles,
        &mut ranges,
        &mut count,
        &mut blame,
    );
    if answer == 3 {
        return Err(folds(blame));
    }
    rest.truncate(count);
    warped.truncate(count);
    Ok(PlaneMesh {
        rest,
        warped,
        triangles,
        subdivisions,
        ranges,
    })
}
