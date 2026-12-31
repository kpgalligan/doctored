//! Perspective Warp's planes: the request's quads, their joins, the
//! straighten entries and each plane's homography. Free functions and value
//! types; `perspective_mesh` meshes a resolved [`Layout`], `perspective_warp`
//! extends it over the layer, and the adapters (`doc_perspective_warp`,
//! `precision_perspective_warp`, `selected_pixels_perspective`,
//! `ffi_perspective_warp`) parse through [`PerspectiveSpec::parse`].
//!
//! A QUAD is four corners `from` (where the plane stands in the layer) and
//! four `to` (where it goes), in canvas pixels, any consistent winding. Edge
//! `k` runs from corner `k` to corner `k + 1 mod 4`. With `e_k` that edge's
//! vector, every turn `z_k = e_k × e_{k+1}` must have one sign and
//! `|z_k| > 1e-6·|e_k||e_{k+1}|` (a convex quad with no three corners in a
//! line; the scale-free bound refuses a turn under about 1e-6 radians), else
//! the rest quad is degenerate and the warped one folds. A warped quad must
//! also turn the same way as its rest quad.
//!
//! JOINS. Scanning quads, then corners, a corner whose `from` equals an
//! earlier vertex's is that vertex (compared exactly, as the UI's snap writes
//! the same numbers), and its `to` must equal that vertex's too. A pair of
//! vertices that is a side of two or more quads is a SHARED EDGE: the planes
//! meet there, and `perspective_mesh` keeps them continuous along it.
//!
//! STRAIGHTEN. Each entry names a quad's edge and a direction; the first
//! entry per vertex pair that resolves is kept (a dropped `near_*` entry
//! leaves the pair to a later one, which is how the options bar's Straighten
//! Both asks for either axis). With θ the warped edge's angle folded to
//! [0°, 180°), `auto` resolves to horizontal within `STRAIGHTEN_DEGREES` of
//! 0° or 180°, to vertical within it of 90°, and otherwise to θ ("as drawn",
//! which moves nothing); `near_horizontal`/`near_vertical` resolve only to
//! their own axis and are otherwise dropped; `horizontal`, `vertical` and a
//! number of degrees are taken as given. Horizontal edges are grouped by
//! shared vertices (union-find) and each group gets one y: the anchor's (the
//! pin the UI is dragging) when it is in the group, else the group's mean in
//! vertex order; vertical groups likewise in x. Then each angle entry, in
//! list order, projects its endpoint(s) onto the line of its direction
//! through the anchor endpoint, or through the edge's midpoint.
//!
//! THE MAPS. A plane's forward map is `to ∘ from⁻¹` and its inverse
//! `from ∘ to⁻¹`, both composed from `doc_perspective::solve_rect_to_quad`
//! (the one homography solve) over the unit square, each scaled so its
//! homogeneous w is positive at its quad's centroid.
//!
//! A request is resolved by `blood/perspective_plane.blood`. Rust keeps the request, the refusals'
//! wording and the resolved layout.
use serde_json::{json, Value};

use crate::blood;

/// The most quads a request carries.
pub(crate) const MAX_QUADS: usize = 64;
/// The most straighten entries a request carries.
pub(crate) const MAX_STRAIGHTEN: usize = 256;
/// The largest coordinate magnitude a corner may name, in canvas pixels.
const MAX_COORDINATE: f64 = 1_000_000.0;
/// The fields text's byte cap, the strict request bound.
pub(crate) const FIELDS_LIMIT: usize = 64 * 1024;

/// One quad of the request, as Blood reads it.
#[derive(Clone, Debug, PartialEq)]
#[repr(C)]
pub struct PlaneQuad {
    pub from: [f64; 8],
    pub to: [f64; 8],
}

/// The codes of a direction the request names.
const AUTO: u64 = 0;
const NEAR_HORIZONTAL: u64 = 1;
const NEAR_VERTICAL: u64 = 2;
const HORIZONTAL: u64 = 3;
const VERTICAL: u64 = 4;
const DEGREES: u64 = 5;

/// One straighten entry, for Blood: of the request, `direction` one of the codes above, or resolved,
/// 0 horizontal, 1 vertical, 2 a line at `degrees` (clockwise on the y-down canvas) or 3 `auto`'s
/// "as drawn", the edge's own angle, so nothing moves.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Straighten {
    pub quad: usize,
    pub edge: usize,
    pub direction: u64,
    pub degrees: f64,
}

impl Straighten {
    /// A resolved entry's direction.
    fn describe(&self) -> Value {
        match self.direction {
            0 => json!("horizontal"),
            1 => json!("vertical"),
            _ => json!(self.degrees),
        }
    }
}

/// How many of each a layout has.
#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(crate) struct LayoutSize {
    vertices: usize,
    shared_edges: usize,
    straighten: usize,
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
    /// The entries kept, resolved.
    pub straighten: Vec<Straighten>,
    pub forward: Vec<[f64; 9]>,
    pub inverse: Vec<[f64; 9]>,
}

fn degenerate(i: usize) -> String {
    format!(
        "Perspective Warp quad {i} is degenerate: its corners must form a convex quad with no three in a line."
    )
}

pub(crate) fn folds(i: usize) -> String {
    format!(
        "Perspective Warp quad {i} folds: its warped corners must form a convex quad with no three in a line, turning the same way."
    )
}

fn straighten_refusal(s: usize) -> String {
    format!(
        "Perspective Warp straighten {s} must name a quad, an edge from 0 to 3 and a direction."
    )
}

const ANCHOR_REFUSAL: &str = "Perspective Warp anchor must be a quad corner.";

fn corners(value: Option<&Value>) -> Option<[f64; 8]> {
    let list = value?.as_array()?;
    if list.len() != 8 {
        return None;
    }
    let mut out = [0.0; 8];
    for (slot, v) in out.iter_mut().zip(list) {
        let f = v.as_f64()?;
        if !f.is_finite() || f.abs() > MAX_COORDINATE {
            return None;
        }
        *slot = f;
    }
    Some(out)
}

/// A whole number from 0 to `limit` inclusive (an integral float accepted).
fn index(value: Option<&Value>, limit: usize) -> Option<usize> {
    let v = value?;
    let n = match v.as_u64() {
        Some(n) => n,
        None => {
            let f = v.as_f64()?;
            if !(f >= 0.0 && f.fract() == 0.0 && f <= limit as f64) {
                return None;
            }
            f as u64
        }
    };
    usize::try_from(n).ok().filter(|&n| n <= limit)
}

/// A direction's code and its degrees.
fn wanted(value: Option<&Value>) -> Option<(u64, f64)> {
    let named = |code| Some((code, 0.0));
    match value {
        None | Some(Value::Null) => named(AUTO),
        Some(Value::String(s)) => match s.as_str() {
            "auto" => named(AUTO),
            "near_horizontal" => named(NEAR_HORIZONTAL),
            "near_vertical" => named(NEAR_VERTICAL),
            "horizontal" => named(HORIZONTAL),
            "vertical" => named(VERTICAL),
            _ => None,
        },
        Some(v) => v.as_f64().filter(|f| f.is_finite()).map(|d| (DEGREES, d)),
    }
}

impl PerspectiveSpec {
    /// The strict parse of the request's `quads`, `straighten` and (layout
    /// and preview only) `anchor`. Refuses by name.
    pub(crate) fn parse(
        quads: Option<&Value>,
        straighten: Option<&Value>,
        anchor: Option<&Value>,
    ) -> Result<Self, String> {
        let list = match quads {
            Some(Value::Array(list)) => list.as_slice(),
            _ => &[][..],
        };
        if list.is_empty() {
            return Err("Perspective Warp needs at least one quad.".into());
        }
        if list.len() > MAX_QUADS {
            return Err(format!("Perspective Warp takes at most {MAX_QUADS} quads."));
        }
        let quads = list
            .iter()
            .enumerate()
            .map(|(i, value)| {
                let refusal = || {
                    format!(
                        "Perspective Warp quad {i} needs from and to as eight finite numbers within 1000000."
                    )
                };
                let object = value.as_object().ok_or_else(refusal)?;
                if object.keys().any(|k| !matches!(k.as_str(), "from" | "to")) {
                    return Err(refusal());
                }
                Ok(PlaneQuad {
                    from: corners(object.get("from")).ok_or_else(refusal)?,
                    to: corners(object.get("to")).ok_or_else(refusal)?,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let entries = match straighten {
            None | Some(Value::Null) => &[][..],
            Some(Value::Array(list)) => list.as_slice(),
            Some(_) => return Err(straighten_refusal(0)),
        };
        if entries.len() > MAX_STRAIGHTEN {
            return Err(format!(
                "Perspective Warp takes at most {MAX_STRAIGHTEN} straighten entries."
            ));
        }
        let straighten = entries
            .iter()
            .enumerate()
            .map(|(s, value)| {
                let object = value.as_object().ok_or_else(|| straighten_refusal(s))?;
                if object
                    .keys()
                    .any(|k| !matches!(k.as_str(), "quad" | "edge" | "direction"))
                {
                    return Err(straighten_refusal(s));
                }
                let quad = index(object.get("quad"), quads.len() - 1);
                let edge = index(object.get("edge"), 3);
                let wanted = wanted(object.get("direction"));
                match (quad, edge, wanted) {
                    (Some(quad), Some(edge), Some((direction, degrees))) => Ok(Straighten {
                        quad,
                        edge,
                        direction,
                        degrees,
                    }),
                    _ => Err(straighten_refusal(s)),
                }
            })
            .collect::<Result<Vec<_>, String>>()?;
        let anchor = match anchor {
            None | Some(Value::Null) => None,
            Some(v) => {
                let list = v
                    .as_array()
                    .filter(|l| l.len() == 2)
                    .ok_or(ANCHOR_REFUSAL)?;
                let x = list[0].as_f64().filter(|f| f.is_finite());
                let y = list[1].as_f64().filter(|f| f.is_finite());
                match (x, y) {
                    (Some(x), Some(y)) => Some([x, y]),
                    _ => return Err(ANCHOR_REFUSAL.into()),
                }
            }
        };
        Ok(Self {
            quads,
            straighten,
            anchor,
        })
    }

    /// The layout and preview fields `{"quads","straighten"?,"anchor"?}`,
    /// strict, at most 64 KiB.
    pub(crate) fn from_fields(text: &str) -> Result<Self, String> {
        if text.len() > FIELDS_LIMIT {
            return Err("perspective warp fields exceed 64 KiB".into());
        }
        let value: Value = serde_json::from_str(text)
            .map_err(|e| format!("invalid perspective warp fields: {e}"))?;
        let object = value
            .as_object()
            .ok_or("invalid perspective warp fields: they must be a JSON object")?;
        if let Some(key) = object
            .keys()
            .find(|k| !matches!(k.as_str(), "quads" | "straighten" | "anchor"))
        {
            return Err(format!(
                "invalid perspective warp fields: unknown field `{key}`"
            ));
        }
        Self::parse(
            object.get("quads"),
            object.get("straighten"),
            object.get("anchor"),
        )
    }

    /// Validate, join, straighten and solve; see the module doc.
    pub(crate) fn resolve(&self) -> Result<Layout, String> {
        let count = self.quads.len();
        let mut out = Layout {
            vertices: vec![[[0.0; 2]; 2]; 4 * count],
            quads: vec![[0; 4]; count],
            shared_edges: vec![[0; 2]; 4 * count],
            straighten: vec![Straighten::default(); self.straighten.len()],
            forward: vec![[0.0; 9]; count],
            inverse: vec![[0.0; 9]; count],
        };
        let (mut size, mut blame) = (LayoutSize::default(), [0usize; 2]);
        let answer = blood::plane_resolve(
            &self.quads,
            &self.straighten,
            self.anchor.as_ref().map_or(&[], |p| &p[..]),
            &mut out.vertices,
            &mut out.quads,
            &mut out.shared_edges,
            &mut out.straighten,
            &mut out.forward,
            &mut out.inverse,
            &mut size,
            &mut blame,
        );
        let [j, i] = blame;
        match answer {
            3 => return Err(degenerate(j)),
            4 => return Err(folds(j)),
            5 => {
                return Err(format!(
                    "Perspective Warp quads {j} and {i} share a corner but warp it to different points."
                ))
            }
            6 => return Err(ANCHOR_REFUSAL.into()),
            _ => {}
        }
        out.vertices.truncate(size.vertices);
        out.shared_edges.truncate(size.shared_edges);
        out.straighten.truncate(size.straighten);
        Ok(out)
    }
}

impl Layout {
    /// Every vertex goes where it stands.
    pub(crate) fn is_identity(&self) -> bool {
        self.vertices.iter().all(|v| v[0] == v[1])
    }

    /// `{"vertices":[{"from","to"}],"quads","shared_edges",
    /// "straighten":[{"quad","edge","direction"}],"identity"}`.
    pub(crate) fn describe(&self) -> Value {
        let vertices: Vec<Value> = self
            .vertices
            .iter()
            .map(|v| json!({"from": v[0], "to": v[1]}))
            .collect();
        let straighten: Vec<Value> = self
            .straighten
            .iter()
            .map(|s| json!({"quad": s.quad, "edge": s.edge, "direction": s.describe()}))
            .collect();
        json!({
            "vertices": vertices,
            "quads": self.quads,
            "shared_edges": self.shared_edges,
            "straighten": straighten,
            "identity": self.is_identity(),
        })
    }
}
