//! Puppet Warp's mesh: the triangle mesh Edit ▸ Puppet Warp builds
//! over a layer's opaque pixels (or over the selection's float), its options,
//! and the point queries the pins use. Free functions and one value type over
//! a membership callback; `doc_puppet`, `precision_puppet` and
//! `selected_pixels_puppet` are the adapters.
//!
//! THE MASK. A pixel is in when the caller's `opaque` says so (alpha > 0, and
//! for a float coverage > 0 too). The mask is the opaque set's bounding box
//! grown by `|e| + 1` pixels (`e` the Expansion), so the plane always has an
//! outside ring, offset by `e` through `doc_select::offset_contour_with_context`
//! (the selection's Expand/Contract, one implementation of the contour
//! offset), and a byte of at least 128 counts as in. The offset keeps an
//! outside pixel whose centre lies within `e + ½` px of an opaque centre, so
//! a positive Expansion pads the mesh past anti-aliased edges and a negative
//! one pulls it in. Expansion 0 skips the offset: the SDF's 50% contour of a
//! binary mask is the mask itself, so the result is the same.
//!
//! THE GRID. With `m` the mask's pixel count and `t` the Density's target
//! cell count (Fewer Points 300, Normal 1000, More Points 3000), the spacing
//! is the integer `h = max(4, ⌈√(m / t)⌉)`: about `t` cells over a compact
//! shape, never finer than 4 px, because a cell smaller than the bicubic
//! kernel's reach buys no detail and only multiplies the solve. While the
//! mesh would have more than [`MAX_MESH_VERTICES`] vertices, `h` grows by a
//! quarter (rounded up), which bounds the solver's dense envelope however
//! thin or scattered the shape. Square cells of side `h` are anchored at the
//! MASK's bounding box (after the offset), so the float form and the mesh
//! export build the same mesh from the same pixels whatever rectangle the
//! caller scanned. A cell is kept when it holds a mask pixel; it splits along
//! its top-left–bottom-right diagonal when `i + j` is even and along the
//! other one when odd, the alternating pattern that keeps the mesh free of a
//! preferred shear direction. The kept cells' corners are the vertices,
//! numbered row by row; every mask pixel's centre lies strictly inside its
//! cell, so inside the mesh.
//!
//! LOCATE AND SNAP. [`PuppetMesh::locate`] answers the first rest triangle
//! (in index order) whose closed area holds a point, from the one to four
//! cells whose closed squares hold it; [`PuppetMesh::snap`] the nearest
//! vertex of that triangle, ties to the lower index.
//!
//! The grid, the mesh and the point queries are `blood/puppet_mesh.blood`'s. Rust keeps the options, the
//! memory plan, the finished mesh, and THE MASK: its walk reads the caller's `opaque`, its offset is
//! `doc_select`'s.
use std::sync::Arc;

use serde_json::{json, Value};

use crate::blood::{self, DONE};
use crate::doc_select::offset_contour_with_context;
use crate::job_control::{JobContext, CANCELLED};
use crate::precision_image::reserved_vec;

/// A canvas rectangle `(x, y, w, h)`.
pub type Rect = (i64, i64, u32, u32);

/// A [`Rect`] as Blood reads it.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct Place {
    x: i64,
    y: i64,
    w: u32,
    h: u32,
}

impl From<Rect> for Place {
    fn from((x, y, w, h): Rect) -> Self {
        Self { x, y, w, h }
    }
}

impl Place {
    pub(crate) fn rect(self) -> Rect {
        (self.x, self.y, self.w, self.h)
    }
}

/// The offset mask's bounding box, plane-local and inclusive, for Blood.
#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(crate) struct MaskBox {
    x0: u64,
    y0: u64,
    x1: u64,
    y1: u64,
}

/// What Blood answers of a finished mesh beside its vertices, triangles and cells.
#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(crate) struct MeshFrame {
    /// Canvas position of corner (0, 0).
    origin: [f64; 2],
    spacing: f64,
    bounds: Place,
    vertices: u64,
    cells: u64,
}

/// The most vertices a mesh keeps; see the module doc. At 3000 the solver's
/// envelope is at most 36 MB however the vertices are ordered
/// (`puppet_arap::SOLVER_BYTES`), and a solve stays interactive.
pub(crate) const MAX_MESH_VERTICES: usize = 3000;
/// The finest cell side, in pixels, for the memory plan (module doc; `blood/puppet_mesh.blood` lays
/// with the same).
const MIN_SPACING: u32 = 4;
/// The largest Expansion magnitude, in pixels.
pub(crate) const MAX_EXPANSION: i32 = 100;
/// Bookkeeping on top of [`mesh_plan_bytes`]'s per-pixel terms.
const MESH_BOOKKEEPING: u64 = 1024 * 1024;

const DENSITY_REFUSAL: &str = "Puppet Warp density must be fewer, normal or more.";
const EXPANSION_REFUSAL: &str =
    "Puppet Warp expansion must be a whole number of pixels from -100 to 100.";

/// The options bar's Density.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Density {
    Fewer,
    Normal,
    More,
}

impl Density {
    /// The target cell count; see the module doc.
    fn target(self) -> u64 {
        match self {
            Density::Fewer => 300,
            Density::Normal => 1000,
            Density::More => 3000,
        }
    }

    /// `"fewer" | "normal" | "more"`; absent or null is Normal.
    pub(crate) fn parse(value: Option<&Value>) -> Result<Self, String> {
        match value {
            None | Some(Value::Null) => Ok(Density::Normal),
            Some(Value::String(s)) => match s.as_str() {
                "fewer" => Ok(Density::Fewer),
                "normal" => Ok(Density::Normal),
                "more" => Ok(Density::More),
                _ => Err(DENSITY_REFUSAL.into()),
            },
            Some(_) => Err(DENSITY_REFUSAL.into()),
        }
    }
}

/// Density and Expansion: everything the mesh depends on besides the pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MeshOptions {
    pub density: Density,
    pub expansion: i32,
}

/// A whole number within `±limit`, or `None`. JSON writes `2` and `2.0` for
/// the same number, so an integral float is accepted.
pub(crate) fn whole(value: &Value, limit: i64) -> Option<i64> {
    let n = match value.as_i64() {
        Some(n) => n,
        None => {
            let f = value.as_f64()?;
            if !f.is_finite() || f.fract() != 0.0 || f.abs() > limit as f64 {
                return None;
            }
            f as i64
        }
    };
    // A range test, not `n.abs()`, which overflows on `i64::MIN`.
    (-limit..=limit).contains(&n).then_some(n)
}

impl MeshOptions {
    /// Density (default Normal) and Expansion (default 2 px).
    pub(crate) fn parse(
        density: Option<&Value>,
        expansion: Option<&Value>,
    ) -> Result<Self, String> {
        let density = Density::parse(density)?;
        let expansion = match expansion {
            None | Some(Value::Null) => 2,
            Some(v) => whole(v, i64::from(MAX_EXPANSION)).ok_or(EXPANSION_REFUSAL)? as i32,
        };
        Ok(Self { density, expansion })
    }

    /// The mesh exports' `{"density":…,"expansion":…}`, strict.
    pub(crate) fn from_json(text: &str) -> Result<Self, String> {
        let value: Value = serde_json::from_str(text)
            .map_err(|e| format!("invalid puppet warp mesh options: {e}"))?;
        let object = value
            .as_object()
            .ok_or("puppet warp mesh options must be a JSON object")?;
        if let Some(key) = object
            .keys()
            .find(|k| !matches!(k.as_str(), "density" | "expansion"))
        {
            return Err(format!(
                "invalid puppet warp mesh options: unknown field `{key}`"
            ));
        }
        Self::parse(object.get("density"), object.get("expansion"))
    }

    fn grow(self) -> u32 {
        self.expansion.unsigned_abs() + 1
    }
}

/// The empty-mesh refusal.
pub(crate) fn empty_refusal(expansion: i32) -> String {
    format!("Puppet Warp needs pixels to mesh, and there are none at expansion {expansion} px.")
}

/// The working memory [`build`] can need for a scan of `rect`: the u8 mask
/// over `rect` grown by `|e| + 1`, the offset's two f32 distance planes when
/// `e ≠ 0`, the kept-cell and corner lists at the finest spacing (24 bytes
/// a cell), the
/// distance transform's line scratch, and bookkeeping. The mask is built over
/// the opaque bounding box, never larger than `rect`, so this bounds it.
pub(crate) fn mesh_plan_bytes(rect: Rect, options: &MeshOptions) -> Result<u64, String> {
    let g = u64::from(options.grow());
    let w = u64::from(rect.2) + 2 * g;
    let h = u64::from(rect.3) + 2 * g;
    let plane = w.checked_mul(h).ok_or("puppet warp mesh plan overflow")?;
    let distances = if options.expansion != 0 { plane * 8 } else { 0 };
    let cells = (w / u64::from(MIN_SPACING) + 2) * (h / u64::from(MIN_SPACING) + 2) * 24;
    let lines = w.max(h) * 24;
    Ok(plane
        .saturating_add(distances)
        .saturating_add(cells)
        .saturating_add(lines)
        .saturating_add(MESH_BOOKKEEPING))
}

/// The outward-rounded bounding box of `points` (at least 1 × 1).
pub fn outward_bounds(points: &[[f64; 2]]) -> Rect {
    let mut out = Place::default();
    blood::outward_bounds(points, &mut out);
    out.rect()
}

struct MeshData {
    vertices: Vec<[f64; 2]>,
    triangles: Vec<[u32; 3]>,
    /// Canvas position of corner (0, 0).
    origin: [f64; 2],
    spacing: f64,
    /// Kept cells `[row, column]`, row-major; cell `k` owns triangles `2k`
    /// and `2k + 1`.
    cells: Vec<[u32; 2]>,
    rect: Rect,
}

/// A built mesh: cheap to clone (the pose keeps one).
#[derive(Clone)]
pub struct PuppetMesh {
    data: Arc<MeshData>,
}

/// Build the mesh of the opaque pixels of `rect` (`opaque(x, y)` in
/// rect-local pixels). Refuses an empty mask by name.
pub(crate) fn build(
    rect: Rect,
    opaque: impl Fn(u32, u32) -> bool,
    options: &MeshOptions,
    job: JobContext<'_>,
) -> Result<PuppetMesh, String> {
    // Pass 1: the opaque bounding box, rect-local, inclusive.
    let mut found: Option<(u32, u32, u32, u32)> = None;
    for y in 0..rect.3 {
        job.check()?;
        let mut first = None;
        let mut last = 0;
        for x in 0..rect.2 {
            job.every(x as usize)?;
            if opaque(x, y) {
                first.get_or_insert(x);
                last = x;
            }
        }
        if let Some(first) = first {
            found = Some(match found {
                None => (first, y, last, y),
                Some((x0, y0, x1, _)) => (x0.min(first), y0, x1.max(last), y),
            });
        }
    }
    let (bx0, by0, bx1, by1) = found.ok_or_else(|| empty_refusal(options.expansion))?;
    let g = options.grow();
    let pw = (bx1 - bx0 + 1) as usize + 2 * g as usize;
    let ph = (by1 - by0 + 1) as usize + 2 * g as usize;
    // Pass 2: the u8 mask over the box grown by g.
    let mut mask: Vec<u8> = reserved_vec(pw * ph)?;
    for py in 0..ph {
        job.check()?;
        let ly = i64::from(by0) + py as i64 - i64::from(g);
        for px in 0..pw {
            let lx = i64::from(bx0) + px as i64 - i64::from(g);
            let inside = lx >= 0
                && ly >= 0
                && lx < i64::from(rect.2)
                && ly < i64::from(rect.3)
                && opaque(lx as u32, ly as u32);
            mask.push(if inside { 255 } else { 0 });
        }
    }
    if options.expansion != 0 {
        offset_contour_with_context(&mut mask, pw, ph, options.expansion as f32, job)?;
    }
    let (mut extent, mut count, mut spacing) = (MaskBox::default(), 0, 0);
    let host = blood::host(&job);
    let target = options.density.target();
    let answer = blood::mesh_extent(
        &mask,
        pw,
        ph,
        target,
        host,
        &mut extent,
        &mut count,
        &mut spacing,
    );
    if answer == blood::CANCELLED {
        return Err(CANCELLED.into());
    }
    if count == 0 {
        return Err(empty_refusal(options.expansion));
    }
    // The first spacing keeps the most cells: one a mask pixel, or every cell of the box.
    let across = |low: u64, high: u64| (high - low) / u64::from(spacing) + 1;
    let every = across(extent.x0, extent.x1).saturating_mul(across(extent.y0, extent.y1));
    let mut cells: Vec<[u32; 2]> = Vec::new();
    let most = every.min(count) as usize;
    cells
        .try_reserve_exact(most)
        .map_err(|_| "could not allocate the puppet warp mesh")?;
    cells.resize(most, [0; 2]);
    let base = [
        rect.0 + i64::from(bx0) - i64::from(g),
        rect.1 + i64::from(by0) - i64::from(g),
    ];
    let extent = [extent];
    finish(cells, |cells, vertices, triangles, frame| {
        let answer = blood::mesh_build(
            &mask, pw, &extent, &base, spacing, cells, vertices, triangles, host, frame,
        );
        if answer == blood::CANCELLED {
            return Err(CANCELLED.into());
        }
        debug_assert_eq!(answer, DONE);
        Ok(())
    })
}

/// The full grid over `rect` (Perspective Warp's extension): every
/// cell kept, square cells of side `h = max(4, ⌈√(area / t)⌉)` (`t` the
/// Density's target) anchored at the rect's top-left and grown by a quarter
/// while the grid would pass [`MAX_MESH_VERTICES`], split by [`build`]'s
/// rule. The last row and column of cells may overhang the rect.
pub fn grid(rect: Rect, density: Density) -> Result<PuppetMesh, String> {
    if rect.2 == 0 || rect.3 == 0 {
        return Err("a mesh grid needs a non-empty rect".into());
    }
    let cells = vec![[0; 2]; MAX_MESH_VERTICES];
    finish(cells, |cells, vertices, triangles, frame| {
        let target = density.target();
        blood::mesh_grid(&[rect.into()], target, cells, vertices, triangles, frame);
        Ok(())
    })
}

/// The mesh `lay` writes: its cells, vertices, triangles and frame. A cell owns its top-left
/// vertex, so there are never more cells than vertices.
fn finish(
    mut cells: Vec<[u32; 2]>,
    lay: impl FnOnce(
        &mut [[u32; 2]],
        &mut [[f64; 2]],
        &mut [[u32; 3]],
        &mut MeshFrame,
    ) -> Result<(), String>,
) -> Result<PuppetMesh, String> {
    let mut vertices = vec![[0.0; 2]; MAX_MESH_VERTICES];
    let mut triangles = vec![[0; 3]; 2 * MAX_MESH_VERTICES];
    let mut frame = MeshFrame::default();
    lay(&mut cells, &mut vertices, &mut triangles, &mut frame)?;
    vertices.truncate(frame.vertices as usize);
    vertices.shrink_to_fit();
    cells.truncate(frame.cells as usize);
    cells.shrink_to_fit();
    triangles.truncate(2 * cells.len());
    triangles.shrink_to_fit();
    Ok(PuppetMesh {
        data: Arc::new(MeshData {
            vertices,
            triangles,
            origin: frame.origin,
            spacing: frame.spacing,
            cells,
            rect: frame.bounds.rect(),
        }),
    })
}

impl PuppetMesh {
    pub fn vertices(&self) -> &[[f64; 2]] {
        &self.data.vertices
    }

    pub fn triangles(&self) -> &[[u32; 3]] {
        &self.data.triangles
    }

    /// The cell side in pixels.
    pub fn spacing(&self) -> f64 {
        self.data.spacing
    }

    /// The canvas position of corner (0, 0).
    pub(crate) fn origin(&self) -> [f64; 2] {
        self.data.origin
    }

    /// The kept cells `[row, column]`, row-major.
    pub(crate) fn cells(&self) -> &[[u32; 2]] {
        &self.data.cells
    }

    /// The first rest triangle (index order) whose closed area holds `p`.
    pub fn locate(&self, p: [f64; 2]) -> Option<usize> {
        let d = &self.data;
        let (mut out, mut found) = (0, false);
        blood::mesh_locate(&d.origin, d.spacing, &d.cells, &p, &mut out, &mut found);
        found.then_some(out)
    }

    /// The nearest vertex of [`Self::locate`]'s triangle, ties to the lower
    /// index.
    pub fn snap(&self, p: [f64; 2]) -> Option<usize> {
        let t = self.locate(p)?;
        let mut out = 0;
        blood::mesh_snap(&self.data.vertices, &self.data.triangles[t], &p, &mut out);
        Some(out)
    }

    /// `{"vertices":[[x,y]],"triangles":[[a,b,c]],"rect":[x,y,w,h]}`.
    pub fn describe(&self) -> Value {
        let d = &self.data;
        json!({
            "vertices": d.vertices,
            "triangles": d.triangles,
            "rect": [d.rect.0, d.rect.1, d.rect.2, d.rect.3],
        })
    }
}
