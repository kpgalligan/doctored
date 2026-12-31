//! The Rust kernel `blood/perspective_warp.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::job_oracle::{Job, JobContext};
use crate::perspective_mesh_oracle::PlaneMesh;
use crate::perspective_plane_oracle::{apply, w_at, Layout};
use crate::puppet_arap_oracle::{Pin, PuppetPose};
use crate::puppet_mesh_oracle::PuppetMesh;
use crate::puppet_render_oracle::{MapTriangle, PoseMap, TriangleSource};

/// The grid tag of a map triangle.
const EXTENSION: u32 = u32::MAX;

/// Is `p` inside (closed) the convex quad `c`?
fn quad_contains(c: &[[f64; 2]; 4], p: [f64; 2]) -> bool {
    let mut sign = 0.0f64;
    for k in 0..4 {
        let (a, b) = (c[k], c[(k + 1) % 4]);
        let z = (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
        if z == 0.0 {
            continue;
        }
        if sign == 0.0 {
            sign = z.signum();
        } else if z.signum() != sign {
            return false;
        }
    }
    true
}

/// Do the convex polygons `a` and `b` meet (touching counts)? Separating
/// axes over both polygons' edge normals.
fn meets(a: &[[f64; 2]], b: &[[f64; 2]]) -> bool {
    for poly in [a, b] {
        for k in 0..poly.len() {
            let (p, q) = (poly[k], poly[(k + 1) % poly.len()]);
            let normal = [q[1] - p[1], p[0] - q[0]];
            let range = |s: &[[f64; 2]]| {
                s.iter()
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
                        let d = v[0] * normal[0] + v[1] * normal[1];
                        (lo.min(d), hi.max(d))
                    })
            };
            let (alo, ahi) = range(a);
            let (blo, bhi) = range(b);
            if alo.max(blo) > ahi.min(bhi) {
                return false;
            }
        }
    }
    true
}

/// The extension's pins and, per grid vertex, the projective quad whose
/// homography pinned it; see the module doc.
pub fn extension_pins(
    layout: &Layout,
    plane: &PlaneMesh,
    mesh: &PuppetMesh,
    job: JobContext<'_>,
) -> Result<(Vec<Pin>, Vec<Option<usize>>), String> {
    let rest = mesh.vertices();
    let count = layout.quads.len();
    let quads: Vec<[[f64; 2]; 4]> = (0..count).map(|q| layout.rest(q)).collect();
    let boxes: Vec<[f64; 4]> = quads
        .iter()
        .map(|c| {
            c.iter().fold(
                [
                    f64::INFINITY,
                    f64::INFINITY,
                    f64::NEG_INFINITY,
                    f64::NEG_INFINITY,
                ],
                |b, p| {
                    [
                        b[0].min(p[0]),
                        b[1].min(p[1]),
                        b[2].max(p[0]),
                        b[3].max(p[1]),
                    ]
                },
            )
        })
        .collect();
    let in_box =
        |b: &[f64; 4], p: [f64; 2]| p[0] >= b[0] && p[0] <= b[2] && p[1] >= b[1] && p[1] <= b[3];
    let mut inside: Vec<Option<usize>> = vec![None; rest.len()];
    for (q, c) in quads.iter().enumerate() {
        job.check()?;
        for (v, &p) in rest.iter().enumerate() {
            if in_box(&boxes[q], p) && quad_contains(c, p) {
                inside[v] = Some(q);
            }
        }
    }
    let mut ring: Vec<Option<usize>> = vec![None; rest.len()];
    for (t, tri) in mesh.triangles().iter().enumerate() {
        job.every(t)?;
        let corners = tri.map(|v| rest[v as usize]);
        let tbox = corners.iter().fold(
            [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ],
            |b, p| {
                [
                    b[0].min(p[0]),
                    b[1].min(p[1]),
                    b[2].max(p[0]),
                    b[3].max(p[1]),
                ]
            },
        );
        for (q, c) in quads.iter().enumerate() {
            let b = &boxes[q];
            let overlap = tbox[0] <= b[2] && b[0] <= tbox[2] && tbox[1] <= b[3] && b[1] <= tbox[3];
            if overlap && meets(&corners, c) {
                for &v in tri {
                    let slot = &mut ring[v as usize];
                    *slot = Some(slot.map_or(q, |r| r.max(q)));
                }
            }
        }
    }
    let mut pins = Vec::new();
    let mut by_plane: Vec<Option<usize>> = vec![None; rest.len()];
    for (v, &p) in rest.iter().enumerate() {
        let target = if let Some(q) = inside[v] {
            if plane.projective[q] {
                by_plane[v] = Some(q);
            }
            plane
                .forward_at(layout, q, p)
                .unwrap_or_else(|| apply(&layout.forward[q], p))
        } else if let Some(q) = ring[v] {
            let h = &layout.forward[q];
            let least = quads[q]
                .iter()
                .map(|&c| w_at(h, c))
                .fold(f64::INFINITY, f64::min);
            if w_at(h, p) >= 0.5 * least {
                if plane.projective[q] {
                    by_plane[v] = Some(q);
                }
                apply(h, p)
            } else {
                let warped = layout.warped(q);
                let mut nearest = 0;
                let mut best = f64::INFINITY;
                for (k, c) in quads[q].iter().enumerate() {
                    let d = (c[0] - p[0]).powi(2) + (c[1] - p[1]).powi(2);
                    if d < best {
                        best = d;
                        nearest = k;
                    }
                }
                let (from, to) = (quads[q][nearest], warped[nearest]);
                [p[0] + (to[0] - from[0]), p[1] + (to[1] - from[1])]
            }
        } else {
            continue;
        };
        pins.push(Pin {
            from: p,
            to: target,
            depth: 0,
            rotate: None,
        });
    }
    Ok((pins, by_plane))
}

/// The inverse map of a prepared warp; see the module doc.
pub fn map(layout: &Layout, plane: &PlaneMesh, pose: &PuppetPose) -> Result<PoseMap, String> {
    let mesh = &pose.mesh;
    let (_, by_plane) = extension_pins(layout, plane, mesh, JobContext::new(&Job::default()))?;
    let rest = mesh.vertices();
    let positions = &pose.positions;
    let mut triangles: Vec<MapTriangle> =
        Vec::with_capacity(mesh.triangles().len() + plane.triangles.len());
    for tri in mesh.triangles() {
        let q = by_plane[tri[0] as usize];
        let projective =
            q.is_some() && by_plane[tri[1] as usize] == q && by_plane[tri[2] as usize] == q;
        let source = match q {
            Some(q) if projective => TriangleSource::Projective(layout.inverse[q]),
            _ => TriangleSource::Rest(tri.map(|v| rest[v as usize])),
        };
        triangles.push(MapTriangle {
            corners: tri.map(|v| positions[v as usize]),
            source,
            tag: EXTENSION,
        });
    }
    triangles.extend(plane.map_triangles(layout));
    PoseMap::from_triangles(triangles, mesh.spacing())
}
