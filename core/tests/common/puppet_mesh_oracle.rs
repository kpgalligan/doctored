//! The Rust kernel `blood/puppet_mesh.blood` replaced, kept as its oracle: the core's own code as it stood.

use std::sync::Arc;

use serde_json::{json, Value};

use doctored_core::blood::probe::align::offset_contour;
use doctored_core::job_control::DrJobControl;

use crate::job_oracle::{reserved_vec, JobContext};

/// A canvas rectangle `(x, y, w, h)`.
pub type Rect = (i64, i64, u32, u32);

/// The most vertices a mesh keeps; see the module doc. At 3000 the solver's
/// envelope is at most 36 MB however the vertices are ordered
/// (`puppet_arap::SOLVER_BYTES`), and a solve stays interactive.
pub const MAX_MESH_VERTICES: usize = 3000;
/// The finest cell side, in pixels; see the module doc.
const MIN_SPACING: u32 = 4;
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
}

/// Density and Expansion: everything the mesh depends on besides the pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MeshOptions {
    pub density: Density,
    pub expansion: i32,
}

impl MeshOptions {
    fn grow(self) -> u32 {
        self.expansion.unsigned_abs() + 1
    }
}

/// The empty-mesh refusal.
pub fn empty_refusal(expansion: i32) -> String {
    format!("Puppet Warp needs pixels to mesh, and there are none at expansion {expansion} px.")
}

/// The outward-rounded bounding box of `points` (at least 1 × 1).
pub fn outward_bounds(points: &[[f64; 2]]) -> Rect {
    let mut low = [f64::INFINITY; 2];
    let mut high = [f64::NEG_INFINITY; 2];
    for p in points {
        for k in 0..2 {
            low[k] = low[k].min(p[k]);
            high[k] = high[k].max(p[k]);
        }
    }
    let x0 = low[0].floor() as i64;
    let y0 = low[1].floor() as i64;
    let x1 = (high[0].ceil() as i64).max(x0 + 1);
    let y1 = (high[1].ceil() as i64).max(y0 + 1);
    (
        x0,
        y0,
        u32::try_from(x1 - x0).unwrap_or(u32::MAX),
        u32::try_from(y1 - y0).unwrap_or(u32::MAX),
    )
}

struct MeshData {
    vertices: Vec<[f64; 2]>,
    triangles: Vec<[u32; 3]>,
    /// Canvas position of corner (0, 0).
    origin: [f64; 2],
    spacing: f64,
    /// Kept cells `(row, column)`, row-major; cell `k` owns triangles `2k`
    /// and `2k + 1`.
    cells: Vec<(u32, u32)>,
    rect: Rect,
}

/// A built mesh: cheap to clone (the pose keeps one).
#[derive(Clone)]
pub struct PuppetMesh {
    data: Arc<MeshData>,
}

/// Build the mesh of the opaque pixels of `rect` (`opaque(x, y)` in
/// rect-local pixels). Refuses an empty mask by name.
pub fn build(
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
        // The core's own offset; the job sees its checkpoints as it did inside the walk.
        let control = DrJobControl::default();
        offset_contour(&mut mask, (pw, ph), options.expansion as f32, &control)?;
        for _ in 0..control.checkpoints() {
            job.check()?;
        }
    }
    // The offset mask's bounding box and count, plane-local.
    let mut count = 0u64;
    let (mut mx0, mut my0, mut mx1, mut my1) = (usize::MAX, usize::MAX, 0, 0);
    for y in 0..ph {
        job.check()?;
        for x in 0..pw {
            if mask[y * pw + x] >= 128 {
                count += 1;
                mx0 = mx0.min(x);
                mx1 = mx1.max(x);
                my0 = my0.min(y);
                my1 = my1.max(y);
            }
        }
    }
    if count == 0 {
        return Err(empty_refusal(options.expansion));
    }
    let inside = |x: usize, y: usize| mask[y * pw + x] >= 128;
    let target = options.density.target();
    let mut h = ((count as f64 / target as f64).sqrt().ceil() as u32).max(MIN_SPACING);
    let (cells, corners) = loop {
        let cells = kept_cells(h as usize, (mx0, my0, mx1, my1), &inside, job)?;
        let corners = corner_rows(&cells, ((my1 - my0) / h as usize + 1) as u32);
        let total: usize = corners.iter().map(|(_, cols)| cols.len()).sum();
        if total <= MAX_MESH_VERTICES {
            break (cells, corners);
        }
        h = (h * 5).div_ceil(4);
    };
    drop(mask);
    let origin = [
        (rect.0 + i64::from(bx0) - i64::from(g) + mx0 as i64) as f64,
        (rect.1 + i64::from(by0) - i64::from(g) + my0 as i64) as f64,
    ];
    Ok(assemble(origin, f64::from(h), cells, &corners))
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
    let count = u64::from(rect.2) * u64::from(rect.3);
    let mut h = ((count as f64 / density.target() as f64).sqrt().ceil() as u32).max(MIN_SPACING);
    let (columns, rows) = loop {
        let columns = rect.2.div_ceil(h);
        let rows = rect.3.div_ceil(h);
        if (columns as usize + 1) * (rows as usize + 1) <= MAX_MESH_VERTICES {
            break (columns, rows);
        }
        h = (h * 5).div_ceil(4);
    };
    let cells: Vec<(u32, u32)> = (0..rows)
        .flat_map(|j| (0..columns).map(move |i| (j, i)))
        .collect();
    let corners = corner_rows(&cells, rows);
    Ok(assemble(
        [rect.0 as f64, rect.1 as f64],
        f64::from(h),
        cells,
        &corners,
    ))
}

/// The vertices (row by row) and the two triangles of each kept cell, split
/// by the module doc's alternating rule: [`build`]'s and [`grid`]'s shared
/// assembly.
fn assemble(
    origin: [f64; 2],
    spacing: f64,
    cells: Vec<(u32, u32)>,
    corners: &[(usize, Vec<u32>)],
) -> PuppetMesh {
    let mut vertices = Vec::new();
    for (row, (_, cols)) in corners.iter().enumerate() {
        for &col in cols {
            vertices.push([
                origin[0] + f64::from(col) * spacing,
                origin[1] + row as f64 * spacing,
            ]);
        }
    }
    let index = |row: u32, col: u32| -> u32 {
        let (base, cols) = &corners[row as usize];
        let at = cols.binary_search(&col).expect("a kept cell's corner");
        (*base + at) as u32
    };
    let mut triangles = Vec::with_capacity(cells.len() * 2);
    for &(j, i) in &cells {
        let tl = index(j, i);
        let tr = index(j, i + 1);
        let bl = index(j + 1, i);
        let br = index(j + 1, i + 1);
        if (i + j).is_multiple_of(2) {
            triangles.push([tl, tr, br]);
            triangles.push([tl, br, bl]);
        } else {
            triangles.push([tl, tr, bl]);
            triangles.push([tr, br, bl]);
        }
    }
    let rect = outward_bounds(&vertices);
    PuppetMesh {
        data: Arc::new(MeshData {
            vertices,
            triangles,
            origin,
            spacing,
            cells,
            rect,
        }),
    }
}

/// The kept cells at spacing `h` over the mask box (plane-local, inclusive),
/// row-major.
fn kept_cells(
    h: usize,
    (mx0, my0, mx1, my1): (usize, usize, usize, usize),
    inside: &impl Fn(usize, usize) -> bool,
    job: JobContext<'_>,
) -> Result<Vec<(u32, u32)>, String> {
    let ncx = (mx1 - mx0) / h + 1;
    let ncy = (my1 - my0) / h + 1;
    let mut cells = Vec::new();
    let mut hit = vec![false; ncx];
    for j in 0..ncy {
        job.check()?;
        hit.iter_mut().for_each(|v| *v = false);
        let y0 = my0 + j * h;
        let y1 = (y0 + h - 1).min(my1);
        for y in y0..=y1 {
            for x in mx0..=mx1 {
                if inside(x, y) {
                    hit[(x - mx0) / h] = true;
                }
            }
        }
        for (i, &kept) in hit.iter().enumerate() {
            if kept {
                cells
                    .try_reserve(1)
                    .map_err(|_| "could not allocate the puppet warp mesh")?;
                cells.push((j as u32, i as u32));
            }
        }
    }
    Ok(cells)
}

/// Each corner row's first vertex index and its sorted columns.
fn corner_rows(cells: &[(u32, u32)], rows: u32) -> Vec<(usize, Vec<u32>)> {
    let mut out: Vec<(usize, Vec<u32>)> = (0..=rows).map(|_| (0, Vec::new())).collect();
    for &(j, i) in cells {
        for r in [j, j + 1] {
            let cols = &mut out[r as usize].1;
            cols.push(i);
            cols.push(i + 1);
        }
    }
    let mut base = 0;
    for (start, cols) in &mut out {
        cols.sort_unstable();
        cols.dedup();
        *start = base;
        base += cols.len();
    }
    out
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

    /// The first rest triangle (index order) whose closed area holds `p`.
    pub fn locate(&self, p: [f64; 2]) -> Option<usize> {
        let d = &self.data;
        let fx = (p[0] - d.origin[0]) / d.spacing;
        let fy = (p[1] - d.origin[1]) / d.spacing;
        if !fx.is_finite() || !fy.is_finite() {
            return None;
        }
        let (ix, iy) = (fx.floor(), fy.floor());
        let columns = if fx == ix { [ix - 1.0, ix] } else { [ix, ix] };
        let rows = if fy == iy { [iy - 1.0, iy] } else { [iy, iy] };
        let mut best: Option<usize> = None;
        for &j in &rows {
            for &i in &columns {
                if i < 0.0 || j < 0.0 || i > f64::from(u32::MAX) || j > f64::from(u32::MAX) {
                    continue;
                }
                let key = (j as u32, i as u32);
                let Ok(k) = d.cells.binary_search(&key) else {
                    continue;
                };
                let (u, v) = (fx - i, fy - j);
                let even = (key.0 + key.1).is_multiple_of(2);
                let (first, second) = if even {
                    (v <= u, u <= v)
                } else {
                    (u + v <= 1.0, u + v >= 1.0)
                };
                let hit = if first {
                    Some(2 * k)
                } else if second {
                    Some(2 * k + 1)
                } else {
                    None
                };
                if let Some(t) = hit {
                    best = Some(best.map_or(t, |b| b.min(t)));
                }
            }
        }
        best
    }

    /// The nearest vertex of [`Self::locate`]'s triangle, ties to the lower
    /// index.
    pub fn snap(&self, p: [f64; 2]) -> Option<usize> {
        let t = self.locate(p)?;
        let mut best: Option<(f64, usize)> = None;
        for &v in &self.data.triangles[t] {
            let q = self.data.vertices[v as usize];
            let d = (q[0] - p[0]).powi(2) + (q[1] - p[1]).powi(2);
            let better = match best {
                None => true,
                Some((bd, bv)) => d < bd || d == bd && (v as usize) < bv,
            };
            if better {
                best = Some((d, v as usize));
            }
        }
        best.map(|(_, v)| v)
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
