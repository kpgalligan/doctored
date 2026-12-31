//! The Rust kernel `blood/perspective_plane.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::doc_perspective_oracle::{solve_rect_to_quad, Homography};

/// `auto`'s and `near_*`'s reach from an axis, in degrees.
pub const STRAIGHTEN_DEGREES: f64 = 30.0;
/// The relative turn floor; see the module doc.
const TURN_EPSILON: f64 = 1e-6;
/// One quad of the request.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaneQuad {
    pub from: [f64; 8],
    pub to: [f64; 8],
}

/// A straighten entry's direction as the request names it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wanted {
    Auto,
    NearHorizontal,
    NearVertical,
    Horizontal,
    Vertical,
    Degrees(f64),
}

/// One straighten entry of the request.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Straighten {
    pub quad: usize,
    pub edge: usize,
    pub wanted: Wanted,
}

/// A resolved straighten direction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Direction {
    Horizontal,
    Vertical,
    /// A line at this many degrees (clockwise on the y-down canvas).
    Angle(f64),
    /// `auto`'s "as drawn": the edge's own angle, so nothing moves.
    AsDrawn(f64),
}

/// Everything a request says besides its target.
#[derive(Clone, Debug, PartialEq)]
pub struct PerspectiveSpec {
    pub quads: Vec<PlaneQuad>,
    pub straighten: Vec<Straighten>,
    pub anchor: Option<[f64; 2]>,
}

/// A resolved layout: shared vertices, quads over them, the shared edges,
/// the kept straighten entries and each quad's maps.
#[derive(Clone, Debug)]
pub struct Layout {
    /// `[from, to]` per vertex, `to` after straightening.
    pub vertices: Vec<[[f64; 2]; 2]>,
    pub quads: Vec<[u32; 4]>,
    pub shared_edges: Vec<[u32; 2]>,
    pub straighten: Vec<(usize, usize, Direction)>,
    pub forward: Vec<[f64; 9]>,
    pub inverse: Vec<[f64; 9]>,
}

fn degenerate(i: usize) -> String {
    format!(
        "Perspective Warp quad {i} is degenerate: its corners must form a convex quad with no three in a line."
    )
}

fn folds(i: usize) -> String {
    format!(
        "Perspective Warp quad {i} folds: its warped corners must form a convex quad with no three in a line, turning the same way."
    )
}

const ANCHOR_REFUSAL: &str = "Perspective Warp anchor must be a quad corner.";

impl PerspectiveSpec {
    /// Validate, join, straighten and solve; see the module doc.
    pub fn resolve(&self) -> Result<Layout, String> {
        let mut signs = Vec::with_capacity(self.quads.len());
        for (i, quad) in self.quads.iter().enumerate() {
            signs.push(turning(&quad.from).ok_or_else(|| degenerate(i))?);
        }
        // Joins.
        let mut vertices: Vec<[[f64; 2]; 2]> = Vec::new();
        let mut owner: Vec<usize> = Vec::new();
        let mut quads: Vec<[u32; 4]> = Vec::with_capacity(self.quads.len());
        for (i, quad) in self.quads.iter().enumerate() {
            let mut ids = [0u32; 4];
            for (k, id) in ids.iter_mut().enumerate() {
                let from = [quad.from[2 * k], quad.from[2 * k + 1]];
                let to = [quad.to[2 * k], quad.to[2 * k + 1]];
                match vertices.iter().position(|v| v[0] == from) {
                    Some(j) => {
                        if vertices[j][1] != to {
                            return Err(format!(
                                "Perspective Warp quads {} and {i} share a corner but warp it to different points.",
                                owner[j]
                            ));
                        }
                        *id = j as u32;
                    }
                    None => {
                        *id = vertices.len() as u32;
                        vertices.push([from, to]);
                        owner.push(i);
                    }
                }
            }
            quads.push(ids);
        }
        // Shared edges, in order of the side that makes them shared.
        let mut sides: Vec<([u32; 2], usize)> = Vec::new();
        let mut shared_edges = Vec::new();
        for ids in &quads {
            for k in 0..4 {
                let (a, b) = (ids[k], ids[(k + 1) % 4]);
                let key = [a.min(b), a.max(b)];
                match sides.iter_mut().find(|(s, _)| *s == key) {
                    Some((_, count)) => {
                        *count += 1;
                        if *count == 2 {
                            shared_edges.push([a, b]);
                        }
                    }
                    None => sides.push((key, 1)),
                }
            }
        }
        let anchor = match self.anchor {
            None => None,
            Some(p) => Some(
                vertices
                    .iter()
                    .position(|v| v[1] == p)
                    .ok_or(ANCHOR_REFUSAL)?,
            ),
        };
        // Straighten: resolve, then apply.
        let mut seen: Vec<[u32; 2]> = Vec::new();
        let mut straighten = Vec::new();
        for entry in &self.straighten {
            let ids = quads[entry.quad];
            let (a, b) = (ids[entry.edge], ids[(entry.edge + 1) % 4]);
            let key = [a.min(b), a.max(b)];
            if seen.contains(&key) {
                continue;
            }
            let (p, q) = (vertices[a as usize][1], vertices[b as usize][1]);
            let theta = (q[1] - p[1])
                .atan2(q[0] - p[0])
                .to_degrees()
                .rem_euclid(180.0);
            let near_h = theta <= STRAIGHTEN_DEGREES || theta >= 180.0 - STRAIGHTEN_DEGREES;
            let near_v = (theta - 90.0).abs() <= STRAIGHTEN_DEGREES;
            let direction = match entry.wanted {
                Wanted::Auto if near_h => Some(Direction::Horizontal),
                Wanted::Auto if near_v => Some(Direction::Vertical),
                Wanted::Auto => Some(Direction::AsDrawn(theta)),
                Wanted::NearHorizontal => near_h.then_some(Direction::Horizontal),
                Wanted::NearVertical => near_v.then_some(Direction::Vertical),
                Wanted::Horizontal => Some(Direction::Horizontal),
                Wanted::Vertical => Some(Direction::Vertical),
                Wanted::Degrees(d) => Some(Direction::Angle(d)),
            };
            if let Some(direction) = direction {
                seen.push(key);
                straighten.push((entry.quad, entry.edge, direction));
            }
        }
        let edge = |quad: usize, k: usize| -> (usize, usize) {
            let ids = quads[quad];
            (ids[k] as usize, ids[(k + 1) % 4] as usize)
        };
        for (axis, want) in [(1, Direction::Horizontal), (0, Direction::Vertical)] {
            let mut parent: Vec<usize> = (0..vertices.len()).collect();
            let mut member = vec![false; vertices.len()];
            for &(quad, k, direction) in &straighten {
                if direction != want {
                    continue;
                }
                let (a, b) = edge(quad, k);
                let (ra, rb) = (root(&mut parent, a), root(&mut parent, b));
                parent[rb] = ra;
                member[a] = true;
                member[b] = true;
            }
            let roots: Vec<usize> = (0..vertices.len()).map(|v| root(&mut parent, v)).collect();
            let mut done = vec![false; vertices.len()];
            for v in 0..vertices.len() {
                let r = roots[v];
                if !member[v] || done[r] {
                    continue;
                }
                done[r] = true;
                let group: Vec<usize> = (0..vertices.len())
                    .filter(|&u| member[u] && roots[u] == r)
                    .collect();
                let value = match anchor.filter(|a| group.contains(a)) {
                    Some(a) => vertices[a][1][axis],
                    None => {
                        group.iter().map(|&u| vertices[u][1][axis]).sum::<f64>()
                            / group.len() as f64
                    }
                };
                for &u in &group {
                    vertices[u][1][axis] = value;
                }
            }
        }
        for &(quad, k, direction) in &straighten {
            let Direction::Angle(degrees) = direction else {
                continue;
            };
            let (sin, cos) = degrees.to_radians().sin_cos();
            let (a, b) = edge(quad, k);
            let project = |o: [f64; 2], p: [f64; 2]| {
                let t = (p[0] - o[0]) * cos + (p[1] - o[1]) * sin;
                [o[0] + t * cos, o[1] + t * sin]
            };
            let (pa, pb) = (vertices[a][1], vertices[b][1]);
            if anchor == Some(a) {
                vertices[b][1] = project(pa, pb);
            } else if anchor == Some(b) {
                vertices[a][1] = project(pb, pa);
            } else {
                let m = [(pa[0] + pb[0]) / 2.0, (pa[1] + pb[1]) / 2.0];
                vertices[a][1] = project(m, pa);
                vertices[b][1] = project(m, pb);
            }
        }
        // The warped quads and the maps.
        let mut forward = Vec::with_capacity(quads.len());
        let mut inverse = Vec::with_capacity(quads.len());
        for (i, ids) in quads.iter().enumerate() {
            let from = flat(ids.map(|v| vertices[v as usize][0]));
            let to = flat(ids.map(|v| vertices[v as usize][1]));
            if turning(&to) != Some(signs[i]) {
                return Err(folds(i));
            }
            solve_rect_to_quad((0.0, 0.0, 1.0, 1.0), &from).ok_or_else(|| degenerate(i))?;
            let (f, b) = plane_maps(&from, &to).ok_or_else(|| folds(i))?;
            forward.push(f);
            inverse.push(b);
        }
        Ok(Layout {
            vertices,
            quads,
            shared_edges,
            straighten,
            forward,
            inverse,
        })
    }
}

/// Union-find root with path halving.
fn root(parent: &mut [usize], mut v: usize) -> usize {
    while parent[v] != v {
        parent[v] = parent[parent[v]];
        v = parent[v];
    }
    v
}

fn flat(points: [[f64; 2]; 4]) -> [f64; 8] {
    let mut out = [0.0; 8];
    for (k, p) in points.iter().enumerate() {
        out[2 * k] = p[0];
        out[2 * k + 1] = p[1];
    }
    out
}

/// The sign of a convex quad's turns, or `None`; see the module doc.
pub fn turning(c: &[f64; 8]) -> Option<f64> {
    let p = |k: usize| [c[2 * (k % 4)], c[2 * (k % 4) + 1]];
    let mut sign = 0.0;
    for k in 0..4 {
        let (a, b, d) = (p(k), p(k + 1), p(k + 2));
        let e0 = [b[0] - a[0], b[1] - a[1]];
        let e1 = [d[0] - b[0], d[1] - b[1]];
        let z = e0[0] * e1[1] - e0[1] * e1[0];
        let bound = TURN_EPSILON * e0[0].hypot(e0[1]) * e1[0].hypot(e1[1]);
        if z.abs() <= bound || z.is_nan() {
            return None;
        }
        if sign == 0.0 {
            sign = z.signum();
        } else if z.signum() != sign {
            return None;
        }
    }
    Some(sign)
}

/// `a · b` for row-major 3×3 matrices.
fn multiply(a: &[f64; 9], b: &[f64; 9]) -> [f64; 9] {
    let mut out = [0.0; 9];
    for r in 0..3 {
        for c in 0..3 {
            out[r * 3 + c] = (0..3).map(|k| a[r * 3 + k] * b[k * 3 + c]).sum();
        }
    }
    out
}

/// The homogeneous w of `h` at `p`.
pub fn w_at(h: &[f64; 9], p: [f64; 2]) -> f64 {
    h[6] * p[0] + h[7] * p[1] + h[8]
}

/// `h` applied to `p`.
pub fn apply(h: &[f64; 9], p: [f64; 2]) -> [f64; 2] {
    let w = w_at(h, p);
    [
        (h[0] * p[0] + h[1] * p[1] + h[2]) / w,
        (h[3] * p[0] + h[4] * p[1] + h[5]) / w,
    ]
}

/// `h` scaled so its w is positive at the centroid of `quad`; `None` when it
/// is zero there or anything is not finite.
fn normalised(mut h: [f64; 9], quad: &[f64; 8]) -> Option<[f64; 9]> {
    let c = [
        (quad[0] + quad[2] + quad[4] + quad[6]) / 4.0,
        (quad[1] + quad[3] + quad[5] + quad[7]) / 4.0,
    ];
    let w = w_at(&h, c);
    if !w.is_finite() || w == 0.0 || !h.iter().all(|v| v.is_finite()) {
        return None;
    }
    if w < 0.0 {
        h.iter_mut().for_each(|v| *v = -*v);
    }
    Some(h)
}

/// The quad→quad maps `(forward, inverse)` of a plane; see the module doc.
pub fn plane_maps(from: &[f64; 8], to: &[f64; 8]) -> Option<([f64; 9], [f64; 9])> {
    let unit = (0.0, 0.0, 1.0, 1.0);
    let f = solve_rect_to_quad(unit, from)?;
    let t = solve_rect_to_quad(unit, to)?;
    let f_inverse = f.visible_inverse()?;
    let t_inverse = t.visible_inverse()?;
    let forward = normalised(multiply(&t.0, &f_inverse), from)?;
    let inverse = normalised(multiply(&f.0, &t_inverse), to)?;
    // A map whose determinant vanishes collapses the plane.
    if Homography(forward).determinant() == 0.0 || Homography(inverse).determinant() == 0.0 {
        return None;
    }
    Some((forward, inverse))
}

impl Layout {
    /// Every vertex goes where it stands.
    pub fn is_identity(&self) -> bool {
        self.vertices.iter().all(|v| v[0] == v[1])
    }

    /// Quad `q`'s rest corners.
    pub fn rest(&self, q: usize) -> [[f64; 2]; 4] {
        self.quads[q].map(|v| self.vertices[v as usize][0])
    }

    /// Quad `q`'s warped corners.
    pub fn warped(&self, q: usize) -> [[f64; 2]; 4] {
        self.quads[q].map(|v| self.vertices[v as usize][1])
    }
}
