//! The Rust kernel `blood/puppet_arap.blood` replaced, kept as its oracle: the core's own code as it stood, but for the count of its steps.

use crate::job_oracle::JobContext;
use crate::puppet_cholesky_oracle::factor;
use crate::puppet_mesh_oracle::PuppetMesh;

/// The stop rule: no vertex moved by this much (px) in the last iteration.
const TOLERANCE: f64 = 1e-4;
const MAX_ITERATIONS: usize = 50;

/// The options bar's Mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Rigid,
    Normal,
    Distort,
}

/// One validated pin, canvas pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pin {
    pub from: [f64; 2],
    pub to: [f64; 2],
    pub depth: i32,
    /// Fixed rotation in degrees; `None` is Auto.
    pub rotate: Option<f64>,
}

/// A snapped pin in a pose.
#[derive(Clone, Copy, Debug)]
pub struct PosePin {
    pub vertex: usize,
    /// The vertex's rest position (the snapped `from`).
    pub from: [f64; 2],
    pub depth: i32,
}

/// A solved deformation of a mesh.
pub struct PuppetPose {
    pub mesh: PuppetMesh,
    pub positions: Vec<[f64; 2]>,
    pub pins: Vec<PosePin>,
    /// The global steps taken.
    pub steps: u64,
}

/// Rest-triangle constants: area and the three basis gradients.
struct Element {
    area: f64,
    gradients: [[f64; 2]; 3],
}

fn element(r: [[f64; 2]; 3]) -> Element {
    let e1 = [r[1][0] - r[0][0], r[1][1] - r[0][1]];
    let e2 = [r[2][0] - r[0][0], r[2][1] - r[0][1]];
    let det = e1[0] * e2[1] - e2[0] * e1[1];
    // Rows of [e1 e2]⁻¹ are the gradients of the barycentric weights 1 and 2.
    let g1 = [e2[1] / det, -e2[0] / det];
    let g2 = [-e1[1] / det, e1[0] / det];
    Element {
        area: det.abs() / 2.0,
        gradients: [[-g1[0] - g2[0], -g1[1] - g2[1]], g1, g2],
    }
}

/// `J` of a triangle at `x` (its three deformed corners).
fn gradient(e: &Element, x: [[f64; 2]; 3]) -> [[f64; 2]; 2] {
    let mut j = [[0.0; 2]; 2];
    for (k, g) in e.gradients.iter().enumerate() {
        for c in 0..2 {
            for d in 0..2 {
                j[c][d] += x[k][c] * g[d];
            }
        }
    }
    j
}

/// The local step's target for `j`: see the module doc.
fn fit(j: [[f64; 2]; 2], mode: Mode, fixed: Option<f64>) -> [[f64; 2]; 2] {
    let (a, b, c, d) = (j[0][0], j[0][1], j[1][0], j[1][1]);
    let phi = fixed.unwrap_or_else(|| (c - b).atan2(a + d));
    let (sin, cos) = phi.sin_cos();
    let s = (cos * (a + d) + sin * (c - b)) / 2.0;
    let scale = match mode {
        Mode::Rigid => 1.0,
        Mode::Normal => (1.0 + s) / 2.0,
        Mode::Distort => s,
    };
    [[scale * cos, -scale * sin], [scale * sin, scale * cos]]
}

/// Union-find root with path halving.
fn root(parent: &mut [usize], mut v: usize) -> usize {
    while parent[v] != v {
        parent[v] = parent[parent[v]];
        v = parent[v];
    }
    v
}

/// Snap the pins (refusing by name) and solve; see the module doc.
pub fn solve(
    mesh: &PuppetMesh,
    pins: &[Pin],
    mode: Mode,
    job: JobContext<'_>,
) -> Result<PuppetPose, String> {
    let rest = mesh.vertices();
    let triangles = mesh.triangles();
    let n = rest.len();
    let mut pinned: Vec<Option<usize>> = vec![None; n];
    let mut snapped = Vec::with_capacity(pins.len());
    let mut positions = rest.to_vec();
    for (i, pin) in pins.iter().enumerate() {
        let v = mesh
            .snap(pin.from)
            .ok_or_else(|| format!("Puppet Warp pin {i} is outside the mesh."))?;
        if let Some(j) = pinned[v] {
            return Err(format!("Puppet Warp pins {j} and {i} share a mesh vertex."));
        }
        pinned[v] = Some(i);
        positions[v] = if pin.from == rest[v] {
            pin.to
        } else {
            [
                rest[v][0] + (pin.to[0] - pin.from[0]),
                rest[v][1] + (pin.to[1] - pin.from[1]),
            ]
        };
        snapped.push(PosePin {
            vertex: v,
            from: rest[v],
            depth: pin.depth,
        });
    }
    // Components: a vertex is free when it is unpinned and its component
    // holds a pin; everything else stays where it was put.
    let mut parent: Vec<usize> = (0..n).collect();
    for t in triangles {
        let a = root(&mut parent, t[0] as usize);
        for &v in &t[1..] {
            let b = root(&mut parent, v as usize);
            parent[b] = a;
        }
    }
    let mut anchored = vec![false; n];
    for p in &snapped {
        let r = root(&mut parent, p.vertex);
        anchored[r] = true;
    }
    let mut free = vec![usize::MAX; n];
    let mut count = 0;
    for v in 0..n {
        let r = root(&mut parent, v);
        if pinned[v].is_none() && anchored[r] {
            free[v] = count;
            count += 1;
        }
    }
    let elements: Vec<Element> = triangles
        .iter()
        .map(|t| element(t.map(|v| rest[v as usize])))
        .collect();
    // Fixed rotations: the lowest pin index wins a shared triangle.
    let fixed: Vec<Option<f64>> = triangles
        .iter()
        .map(|tri| {
            tri.iter()
                .filter_map(|&v| pinned[v as usize])
                .filter_map(|i| pins[i].rotate.map(|degrees| (i, degrees)))
                .min_by_key(|(i, _)| *i)
                .map(|(_, degrees)| degrees.to_radians())
        })
        .collect();
    if count == 0 {
        return Ok(PuppetPose {
            mesh: mesh.clone(),
            positions,
            pins: snapped,
            steps: 0,
        });
    }
    // Assemble K_ff and the constant fixed-vertex right-hand side.
    let mut lower = Vec::new();
    let mut constant = vec![[0.0f64; 2]; count];
    for (t, tri) in triangles.iter().enumerate() {
        job.every(t)?;
        let e = &elements[t];
        for a in 0..3 {
            let va = tri[a] as usize;
            let fa = free[va];
            if fa == usize::MAX {
                continue;
            }
            for (&vb, gb) in tri.iter().zip(&e.gradients) {
                let vb = vb as usize;
                let k = e.area * (e.gradients[a][0] * gb[0] + e.gradients[a][1] * gb[1]);
                let fb = free[vb];
                if fb == usize::MAX {
                    for (c, slot) in constant[fa].iter_mut().enumerate() {
                        *slot -= k * positions[vb][c];
                    }
                } else if fb <= fa {
                    lower.push((fa, fb, k));
                }
            }
        }
    }
    let envelope = factor(count, &lower, job)?;
    drop(lower);
    let identity_target = [[1.0, 0.0], [0.0, 1.0]];
    let mut targets = vec![identity_target; triangles.len()];
    let mut rhs = [vec![0.0f64; count], vec![0.0f64; count]];
    let mut steps = 0;
    for iteration in 0..=MAX_ITERATIONS {
        steps += 1;
        job.check()?;
        if iteration > 0 {
            for (t, tri) in triangles.iter().enumerate() {
                job.every(t)?;
                let j = gradient(&elements[t], tri.map(|v| positions[v as usize]));
                targets[t] = fit(j, mode, fixed[t]);
            }
        }
        for (c, column) in rhs.iter_mut().enumerate() {
            for (slot, k) in column.iter_mut().zip(&constant) {
                *slot = k[c];
            }
        }
        for (t, tri) in triangles.iter().enumerate() {
            let e = &elements[t];
            for (a, &v) in tri.iter().enumerate() {
                let fa = free[v as usize];
                if fa == usize::MAX {
                    continue;
                }
                let g = e.gradients[a];
                for (c, column) in rhs.iter_mut().enumerate() {
                    column[fa] += e.area * (g[0] * targets[t][c][0] + g[1] * targets[t][c][1]);
                }
            }
        }
        envelope.solve_in_place(&mut rhs[0]);
        envelope.solve_in_place(&mut rhs[1]);
        let mut largest = 0.0f64;
        for v in 0..n {
            let f = free[v];
            if f == usize::MAX {
                continue;
            }
            let next = [rhs[0][f], rhs[1][f]];
            if !next[0].is_finite() || !next[1].is_finite() {
                return Err("the Puppet Warp solve did not converge".into());
            }
            largest = largest
                .max((next[0] - positions[v][0]).abs())
                .max((next[1] - positions[v][1]).abs());
            positions[v] = next;
        }
        if iteration > 0 && largest < TOLERANCE {
            break;
        }
    }
    Ok(PuppetPose {
        mesh: mesh.clone(),
        positions,
        pins: snapped,
        steps,
    })
}
