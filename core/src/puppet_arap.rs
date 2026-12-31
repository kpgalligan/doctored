//! Puppet Warp's pins and its as-rigid-as-possible solve. Free
//! functions and value types over a `puppet_mesh::PuppetMesh`; the adapters
//! (`doc_puppet`, `precision_puppet`, `selected_pixels_puppet`, `ffi_puppet`)
//! parse a request through [`PuppetSpec::parse`] and call [`solve`].
//!
//! THE PINS. A pin's `from` must lie in a rest triangle (else "pin i is
//! outside the mesh"); it snaps to that triangle's nearest vertex `v`
//! (`PuppetMesh::snap`). Its target is `to` itself when `from` IS `v`'s rest
//! position, else `v + (to − from)`, so a pin dragged by the UI from its
//! snapped vertex lands exactly where the pointer put it, and a request whose
//! `from` misses the vertex by a little still moves it by the drag. Two pins
//! on one vertex refuse. Pinned vertices are written, never solved, so each
//! lands on its target bit for bit.
//!
//! THE ENERGY. With `J_t` the 2×2 deformation gradient of rest triangle `t`
//! (the piecewise-affine map's Jacobian, linear in the deformed positions)
//! and `A_t` its rest area, the solve minimizes `E = Σ A_t‖J_t − T_t‖²_F`
//! by local–global alternation (Sorkine & Alexa's ARAP, on triangles as in
//! Igarashi's shape manipulation). The GLOBAL step is the linear
//! least-squares problem for fixed `T_t`: one symmetric positive definite
//! system (the cotangent Laplacian with the pinned and resting vertices
//! eliminated) shared by x and y, factored once per pinned set
//! (`blood/puppet_cholesky.blood`). A connected component of the mesh
//! with no pin stays at rest: its vertices are eliminated at their rest
//! positions, which is also what keeps the system definite. The LOCAL step
//! fits each `T_t` to `J_t`: the rotation `R(φ)` closest to `J_t`
//! (`φ = atan2(J₁₀ − J₀₁, J₀₀ + J₁₁)`) and the least-squares uniform scale
//! along it, `s = tr(R(φ)ᵀJ_t)/2` (for an unflipped triangle that is
//! `(σ₁ + σ₂)/2`, the mean singular value). Rigid takes `T = R`, Normal
//! `T = ((1 + s)/2)·R` (half way between rigid and similar), Distort
//! `T = s·R`, so Rigid resists every stretch, Distort only shear.
//!
//! ROTATION. A pin with a Fixed `rotate` (degrees, clockwise-positive on the
//! y-down canvas, which is the standard `R(φ)` there) forces `φ` on the
//! triangles at its vertex; where two Fixed pins share a triangle the lower
//! pin index wins. Auto leaves `φ` to the fit.
//!
//! CONVERGENCE. The first global step runs with every `T_t = I`; each later
//! one follows a local step, until no vertex moves by 1e-4 px or more, or 50
//! iterations. Every step is a deterministic function of (mesh, pins, mode),
//! so a preview and a commit of the same pins agree bit for bit.
//!
//! The snap, the system and the solve are `blood/puppet_arap.blood`'s, the factor
//! `blood/puppet_cholesky.blood`'s. Rust keeps the request, the refusals' wording, the memory the two
//! parts of a solve share and the finished pose.
use serde_json::{json, Value};

use crate::blood;
use crate::job_control::{JobContext, CANCELLED};
use crate::precision_image::reserved_vec;
use crate::puppet_mesh::{outward_bounds, whole, MeshOptions, PuppetMesh, MAX_MESH_VERTICES};

/// The most pins a request carries.
pub(crate) const MAX_PINS: usize = 256;
/// The solver's working memory at the vertex cap: the dense lower triangle
/// of an `n = MAX_MESH_VERTICES` envelope at 8 bytes, the worst any ordering
/// can store, plus 4 MiB for the triplets, gradients, positions and the RCM
/// bookkeeping (each `O(n + triangles)`).
pub(crate) const SOLVER_BYTES: u64 =
    8 * (MAX_MESH_VERTICES as u64 * (MAX_MESH_VERTICES as u64 + 1) / 2) + 4 * 1024 * 1024;
/// The largest coordinate magnitude a pin may name, in canvas pixels.
const MAX_COORDINATE: f64 = 1_000_000.0;
const MAX_DEPTH: i64 = 1000;
const MODE_REFUSAL: &str = "Puppet Warp mode must be rigid, normal or distort.";

const NOT_DEFINITE: &str = "the Puppet Warp mesh system is not positive definite";

/// The options bar's Mode, by its code in Blood.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Rigid,
    Normal,
    Distort,
}

impl Mode {
    /// `"rigid" | "normal" | "distort"`; absent or null is Normal.
    pub(crate) fn parse(value: Option<&Value>) -> Result<Self, String> {
        match value {
            None | Some(Value::Null) => Ok(Mode::Normal),
            Some(Value::String(s)) => match s.as_str() {
                "rigid" => Ok(Mode::Rigid),
                "normal" => Ok(Mode::Normal),
                "distort" => Ok(Mode::Distort),
                _ => Err(MODE_REFUSAL.into()),
            },
            Some(_) => Err(MODE_REFUSAL.into()),
        }
    }
}

/// One validated pin, canvas pixels, as Blood reads it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Pin {
    pub(crate) from: [f64; 2],
    pub(crate) to: [f64; 2],
    pub(crate) depth: i32,
    /// 1 for a Fixed rotation, 0 for Auto.
    pub(crate) fixed: u32,
    /// The Fixed rotation in degrees, 0 for Auto.
    pub(crate) rotate: f64,
}

impl Pin {
    /// `rotate` is a Fixed rotation in degrees; `None` is Auto.
    pub fn new(from: [f64; 2], to: [f64; 2], depth: i32, rotate: Option<f64>) -> Self {
        Self {
            from,
            to,
            depth,
            fixed: u32::from(rotate.is_some()),
            rotate: rotate.unwrap_or(0.0),
        }
    }
}

fn point(value: Option<&Value>) -> Option<[f64; 2]> {
    let list = value?.as_array()?;
    if list.len() != 2 {
        return None;
    }
    let mut out = [0.0; 2];
    for (slot, v) in out.iter_mut().zip(list) {
        let f = v.as_f64()?;
        if !f.is_finite() || f.abs() > MAX_COORDINATE {
            return None;
        }
        *slot = f;
    }
    Some(out)
}

/// The request's `pins`, each `{"from":[x,y],"to":[x,y],"depth":i,"rotate":deg|null}`
/// (`depth` 0 and `rotate` null when absent). Refuses by name.
pub(crate) fn pins(json: Option<&Value>) -> Result<Vec<Pin>, String> {
    let list = match json {
        None | Some(Value::Null) => &[][..],
        Some(Value::Array(list)) => list.as_slice(),
        Some(_) => return Err("Puppet Warp pins must be a list of pins.".into()),
    };
    if list.is_empty() {
        return Err("Puppet Warp needs at least one pin.".into());
    }
    if list.len() > MAX_PINS {
        return Err(format!("Puppet Warp takes at most {MAX_PINS} pins."));
    }
    list.iter()
        .enumerate()
        .map(|(i, value)| {
            let points = || {
                format!(
                    "Puppet Warp pin {i} needs from and to as two finite numbers within 1000000."
                )
            };
            let object = value.as_object().ok_or_else(points)?;
            if let Some(key) = object
                .keys()
                .find(|k| !matches!(k.as_str(), "from" | "to" | "depth" | "rotate"))
            {
                return Err(format!("Puppet Warp pin {i} has an unknown field `{key}`."));
            }
            let from = point(object.get("from")).ok_or_else(points)?;
            let to = point(object.get("to")).ok_or_else(points)?;
            let depth = match object.get("depth") {
                None | Some(Value::Null) => 0,
                Some(v) => whole(v, MAX_DEPTH).ok_or_else(|| {
                    format!("Puppet Warp pin {i} depth must be a whole number from -1000 to 1000.")
                })? as i32,
            };
            let rotate = match object.get("rotate") {
                None | Some(Value::Null) => None,
                Some(v) => Some(v.as_f64().filter(|f| f.is_finite()).ok_or_else(|| {
                    format!("Puppet Warp pin {i} rotate must be a finite angle in degrees or null.")
                })?),
            };
            Ok(Pin::new(from, to, depth, rotate))
        })
        .collect()
}

/// Every pin unmoved and unrotated: the warp is the identity.
pub(crate) fn is_identity(pins: &[Pin]) -> bool {
    pins.iter()
        .all(|p| p.to == p.from && (p.fixed == 0 || p.rotate == 0.0))
}

/// Everything a request says besides its target: mode, mesh options, pins.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PuppetSpec {
    pub(crate) mode: Mode,
    pub(crate) options: MeshOptions,
    pub(crate) pins: Vec<Pin>,
}

impl PuppetSpec {
    /// The shared strict parse of the request fields; pins first.
    pub(crate) fn parse(
        mode: Option<&Value>,
        density: Option<&Value>,
        expansion: Option<&Value>,
        pin_list: Option<&Value>,
    ) -> Result<Self, String> {
        let pins = pins(pin_list)?;
        let mode = Mode::parse(mode)?;
        let options = MeshOptions::parse(density, expansion)?;
        Ok(Self {
            mode,
            options,
            pins,
        })
    }

    pub(crate) fn is_identity(&self) -> bool {
        is_identity(&self.pins)
    }
}

/// A snapped pin in a pose.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct PosePin {
    pub(crate) vertex: usize,
    /// The vertex's rest position (the snapped `from`).
    pub(crate) from: [f64; 2],
    pub(crate) depth: i32,
}

/// A solved deformation of a mesh.
pub struct PuppetPose {
    mesh: PuppetMesh,
    positions: Vec<[f64; 2]>,
    pins: Vec<PosePin>,
}

/// One entry of the system's lower triangle, for Blood.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct Entry {
    pub(crate) row: u64,
    pub(crate) col: u64,
    pub(crate) value: f64,
}

/// One row of the system's factor, for Blood: its unknown, its first column and its offset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Row {
    pub(crate) old: u64,
    pub(crate) first: u64,
    pub(crate) start: u64,
}

/// Rest-triangle constants and a Fixed rotation, for Blood.
#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(crate) struct Element {
    area: f64,
    gradients: [[f64; 2]; 3],
    fixed: u64,
    phi: f64,
}

/// The unknowns, the matrix's entries and the factor's values.
#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(crate) struct SystemSize {
    count: u64,
    entries: u64,
    values: u64,
}

/// Snap the pins (refusing by name) and solve; see the module doc.
pub(crate) fn solve(
    mesh: &PuppetMesh,
    pins: &[Pin],
    mode: Mode,
    job: JobContext<'_>,
) -> Result<PuppetPose, String> {
    solve_counted(mesh, pins, mode, job).map(|(pose, _)| pose)
}

/// [`solve`], and how many global steps it took.
pub(crate) fn solve_counted(
    mesh: &PuppetMesh,
    pins: &[Pin],
    mode: Mode,
    job: JobContext<'_>,
) -> Result<(PuppetPose, u64), String> {
    let rest = mesh.vertices();
    let triangles = mesh.triangles();
    let n = rest.len();
    let mut positions = rest.to_vec();
    let mut snapped = vec![PosePin::default(); pins.len()];
    let mut free = vec![0; n];
    let mut elements = vec![Element::default(); triangles.len()];
    let mut lower = vec![Entry::default(); 6 * triangles.len()];
    let mut constant = vec![[0.0f64; 2]; n];
    let mut rows = vec![Row::default(); n];
    let (mut size, mut blame) = (SystemSize::default(), [0; 2]);
    let host = blood::host(&job);
    let answer = blood::puppet_prepare(
        &mesh.origin(),
        mesh.spacing(),
        mesh.cells(),
        rest,
        triangles,
        pins,
        &mut positions,
        &mut snapped,
        &mut free,
        &mut elements,
        &mut lower,
        &mut constant,
        &mut rows,
        host,
        &mut size,
        &mut blame,
    );
    let [j, i] = blame;
    match answer {
        blood::CANCELLED => return Err(CANCELLED.into()),
        3 => return Err(format!("Puppet Warp pin {j} is outside the mesh.")),
        4 => return Err(format!("Puppet Warp pins {j} and {i} share a mesh vertex.")),
        5 => return Err("puppet warp system entry out of range".into()),
        _ => {}
    }
    let mut steps = 0;
    if size.count > 0 {
        let count = size.count as usize;
        let mut values: Vec<f64> = reserved_vec(size.values as usize)?;
        values.resize(size.values as usize, 0.0);
        let answer = blood::puppet_solve(
            triangles,
            mode as u32,
            &free,
            &elements,
            &lower[..size.entries as usize],
            &constant[..count],
            &rows[..count],
            &mut values,
            &mut positions,
            host,
            &mut steps,
        );
        match answer {
            blood::CANCELLED => return Err(CANCELLED.into()),
            5 => return Err(NOT_DEFINITE.into()),
            6 => return Err("the Puppet Warp solve did not converge".into()),
            _ => {}
        }
    }
    let pose = PuppetPose {
        mesh: mesh.clone(),
        positions,
        pins: snapped,
    };
    Ok((pose, steps))
}

impl PuppetPose {
    pub(crate) fn mesh(&self) -> &PuppetMesh {
        &self.mesh
    }

    pub(crate) fn positions(&self) -> &[[f64; 2]] {
        &self.positions
    }

    pub(crate) fn pins(&self) -> &[PosePin] {
        &self.pins
    }

    /// `{"positions":[x0,y0,…],"pins":[{"vertex":k,"from":[x,y]}],"rect":[x,y,w,h]}`,
    /// `rect` the deformed vertices' outward-rounded box.
    pub(crate) fn describe(&self) -> Value {
        let flat: Vec<f64> = self.positions.iter().flatten().copied().collect();
        let pins: Vec<Value> = self
            .pins
            .iter()
            .map(|p| json!({"vertex": p.vertex, "from": p.from}))
            .collect();
        let r = outward_bounds(&self.positions);
        json!({"positions": flat, "pins": pins, "rect": [r.0, r.1, r.2, r.3]})
    }
}
