//! Persisted displacement lattice shared by byte and native u16 documents.
//! Nodes lie on the original plane's pixel-edge rectangle, in row-major order.
//!
//! The shared 2…16 lattice validates finite ±30000-pixel nodes and a per-cell Jacobian row-sum
//! contraction ≤0.5 before allocation. It maps original plane pixel-edge rectangles, inverts
//! destination centres in binary64, and uses `sampling::Kernel::weights_f64` through
//! `sampling_walk::warp_into`; existing affine/projective arithmetic is untouched. Identity is a
//! no-op, common integral translation shares original allocations, and filtered re-edits always
//! sample the retained originals. Pixel-target linked masks ride; unlinked masks stay; mask-only
//! works on raster/group/adjustment masks. Flat/PSD preflight discloses loss of editability.
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::icc::IccProfile;
use crate::job_control::JobContext;
use crate::precision_image::PrecisionImage;
use crate::precision_mask::PrecisionPlane;
use crate::sampling::Kernel;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WarpTarget {
    Pixels,
    Mask,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WarpFilter {
    Bilinear,
    Bicubic,
}

impl WarpFilter {
    pub(crate) fn kernel(self) -> Kernel {
        match self {
            Self::Bilinear => Kernel::Bilinear,
            Self::Bicubic => Kernel::Bicubic,
        }
    }
}

/// A plane's canvas rectangle: x, y, width and height.
pub(crate) type WarpRect = (i32, i32, u32, u32);

/// The rectangles of the planes one set samples: the target's, and on a
/// pixel target the linked mask's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct WarpRects {
    pub target: WarpRect,
    pub linked_mask: Option<WarpRect>,
}

/// A cell (its top-left node's column and row) and a component (0 for dx, 1
/// for dy) past the contraction bound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct WarpFault {
    pub column: usize,
    pub row: usize,
    pub component: usize,
}

/// The largest Jacobian row sum a cell may have.
const CONTRACTION_BOUND: f64 = 0.5;
/// The largest displacement a node may have, in either direction.
const MAX_DISPLACEMENT: f64 = 30_000.0;

#[derive(Clone, Debug)]
pub struct WarpField {
    pub columns: u32,
    pub rows: u32,
    pub displacements: Arc<Vec<[f64; 2]>>,
    pub filter: WarpFilter,
}

#[derive(Clone)]
pub struct WarpBinding<P, M> {
    pub field: Arc<WarpField>,
    pub target: WarpTarget,
    pub source_pixels: Option<P>,
    pub source_offset: (i32, i32),
    pub source_mask: Option<M>,
    pub source_mask_offset: (i32, i32),
    pub rendered_pixels: Option<P>,
    pub rendered_offset: (i32, i32),
    pub rendered_mask: Option<M>,
    pub rendered_mask_offset: (i32, i32),
    pub profile: Arc<IccProfile>,
    pub linked_mask: bool,
    pub mask_outside: u8,
}

pub type WarpBinding8 =
    WarpBinding<crate::layer_raster::LayerRaster, crate::gray_raster::GrayRaster>;
pub type WarpBinding16 = WarpBinding<PrecisionImage, PrecisionPlane>;

impl WarpBinding8 {
    pub(crate) fn record_resources(&self, inventory: &mut crate::resources::Inventory) {
        inventory.object(&*self.field, "warp_lattice", false);
        inventory.object(&*self.field.displacements, "warp_lattice", false);
        inventory.vec(&self.field.displacements, "warp_lattice", false);
        for p in [&self.source_pixels, &self.rendered_pixels]
            .into_iter()
            .flatten()
        {
            p.record_resources(inventory, "warp_pixels", false);
        }
        for m in [&self.source_mask, &self.rendered_mask]
            .into_iter()
            .flatten()
        {
            m.record_resources(inventory, "warp_masks", false);
        }
    }
}
impl WarpBinding16 {
    pub(crate) fn record_resources(&self, inventory: &mut crate::resources::Inventory) {
        inventory.object(&*self.field, "warp_lattice", false);
        inventory.object(&*self.field.displacements, "warp_lattice", false);
        inventory.vec(&self.field.displacements, "warp_lattice", false);
        for p in [&self.source_pixels, &self.rendered_pixels]
            .into_iter()
            .flatten()
        {
            p.record_resources(inventory);
        }
        for m in [&self.source_mask, &self.rendered_mask]
            .into_iter()
            .flatten()
        {
            m.record_resources(inventory);
        }
    }
}

#[derive(Clone, Debug)]
pub enum WarpEdit {
    Set {
        layer: usize,
        target: WarpTarget,
        field: WarpField,
        /// The background colour a clear pixel's entry is nearest on an
        /// Indexed document with no transparent index (#1 Indexed phase
        /// 3b, `indexed_paint::BACKGROUND_KEY`); read only there, ignored
        /// on every other document.
        indexed_background: Option<crate::precision_geometry::CropBackground>,
    },
    Clear {
        layer: usize,
    },
    Bake {
        layer: usize,
    },
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum WireEdit {
    Set {
        layer: usize,
        target: WarpTarget,
        columns: u32,
        rows: u32,
        displacements: Vec<[f64; 2]>,
        filter: WarpFilter,
        #[serde(default)]
        indexed_background: Option<crate::precision_geometry::CropBackground>,
    },
    Clear {
        layer: usize,
    },
    Bake {
        layer: usize,
    },
}

impl WarpEdit {
    pub fn parse(text: &str) -> Result<Self, String> {
        if text.len() > 64 * 1024 {
            return Err("warp request exceeds 64 KiB".into());
        }
        let wire: WireEdit =
            serde_json::from_str(text).map_err(|e| format!("invalid warp request: {e}"))?;
        Ok(match wire {
            WireEdit::Set {
                layer,
                target,
                columns,
                rows,
                displacements,
                filter,
                indexed_background,
            } => {
                let field = WarpField {
                    columns,
                    rows,
                    displacements: Arc::new(displacements),
                    filter,
                };
                field.validate()?;
                Self::Set {
                    layer,
                    target,
                    field,
                    indexed_background,
                }
            }
            WireEdit::Clear { layer } => Self::Clear { layer },
            WireEdit::Bake { layer } => Self::Bake { layer },
        })
    }

    pub fn layer(&self) -> usize {
        match self {
            Self::Set { layer, .. } | Self::Clear { layer } | Self::Bake { layer } => *layer,
        }
    }
}

impl WarpField {
    pub fn validate(&self) -> Result<(), String> {
        if !(2..=16).contains(&self.columns) || !(2..=16).contains(&self.rows) {
            return Err("warp lattice dimensions must each be in 2...16".into());
        }
        if self.displacements.len() != (self.columns * self.rows) as usize {
            return Err("warp displacement count differs from lattice dimensions".into());
        }
        if self
            .displacements
            .iter()
            .flat_map(|v| v.iter())
            .any(|v| !v.is_finite() || v.abs() > MAX_DISPLACEMENT)
        {
            return Err("warp displacement must be finite and within 30000 pixels".into());
        }
        Ok(())
    }

    pub(crate) fn normalize(&mut self) {
        Arc::make_mut(&mut self.displacements)
            .iter_mut()
            .for_each(|pair| {
                pair.iter_mut().for_each(|x| {
                    if *x == 0.0 {
                        *x = 0.0
                    }
                })
            });
    }

    pub(crate) fn identity(&self) -> bool {
        self.displacements
            .iter()
            .all(|v| v[0] == 0.0 && v[1] == 0.0)
    }

    pub(crate) fn translation(&self) -> Option<(i32, i32)> {
        let first = self.displacements.first()?;
        if first[0].fract() != 0.0 || first[1].fract() != 0.0 {
            return None;
        }
        if self.displacements.iter().all(|v| *v == *first) {
            Some((first[0] as i32, first[1] as i32))
        } else {
            None
        }
    }

    pub(crate) fn equivalent(&self, other: &Self) -> bool {
        self.columns == other.columns
            && self.rows == other.rows
            && self.filter == other.filter
            && self.displacements == other.displacements
    }

    pub(crate) fn node(&self, x: usize, y: usize) -> [f64; 2] {
        self.displacements[y * self.columns as usize + x]
    }

    /// One component's Jacobian row sum in the cell whose top-left node is
    /// (x, y), over `rect`: the worst partial derivative along each axis. It
    /// holds everywhere in the bilinear cell because each partial derivative
    /// is affine along its perpendicular coordinate. Every reading of the
    /// contraction bound compares this sum.
    fn cell_sum(&self, rect: WarpRect, x: usize, y: usize, component: usize) -> f64 {
        let sx = (self.columns - 1) as f64 / f64::from(rect.2);
        let sy = (self.rows - 1) as f64 / f64::from(rect.3);
        let a = self.node(x, y)[component];
        let b = self.node(x + 1, y)[component];
        let c = self.node(x, y + 1)[component];
        let d = self.node(x + 1, y + 1)[component];
        (b - a).abs().max((d - c).abs()) * sx + (c - a).abs().max((d - b).abs()) * sy
    }

    /// Every cell and component of a valid field past the bound over `rect`,
    /// row-major, dx before dy.
    pub(crate) fn contraction_faults(&self, rect: WarpRect) -> Vec<WarpFault> {
        let mut faults = Vec::new();
        for row in 0..self.rows as usize - 1 {
            for column in 0..self.columns as usize - 1 {
                for component in 0..2 {
                    if self.cell_sum(rect, column, row, component) > CONTRACTION_BOUND {
                        faults.push(WarpFault {
                            column,
                            row,
                            component,
                        });
                    }
                }
            }
        }
        faults
    }

    /// The values `node`'s `component` may take with every other displacement
    /// unchanged, so that each cell touching the node keeps the bound over
    /// every one of `rects`; `None` when no value does. Both ends keep the
    /// bound themselves.
    ///
    /// The excess over the bound is convex in the one displacement (a maximum
    /// of sums of maxima of absolute values), so a ternary search finds its
    /// minimum and the allowed values are one interval around it, whose ends
    /// are bisected on `cell_sum` itself instead of solved for.
    pub(crate) fn node_range(
        &self,
        rects: &[WarpRect],
        node: usize,
        component: usize,
    ) -> Option<[f64; 2]> {
        let columns = self.columns as usize;
        let (x, y) = (node % columns, node / columns);
        let cells_x = x.saturating_sub(1)..=x.min(columns - 2);
        let cells_y = y.saturating_sub(1)..=y.min(self.rows as usize - 2);
        let mut trial = self.clone();
        let mut excess = |value: f64| {
            Arc::make_mut(&mut trial.displacements)[node][component] = value;
            let mut worst = f64::NEG_INFINITY;
            for &rect in rects {
                for row in cells_y.clone() {
                    for column in cells_x.clone() {
                        worst = worst.max(trial.cell_sum(rect, column, row, component));
                    }
                }
            }
            worst - CONTRACTION_BOUND
        };
        let (mut low, mut high) = (-MAX_DISPLACEMENT, MAX_DISPLACEMENT);
        // Two thirds remain each time: 60000 pixels reach binary64's spacing
        // well inside 200 steps.
        for _ in 0..200 {
            let third = (high - low) / 3.0;
            if excess(low + third) <= excess(high - third) {
                high -= third;
            } else {
                low += third;
            }
        }
        let inside = low + (high - low) / 2.0;
        if excess(inside) > 0.0 {
            return None;
        }
        let mut end = |limit: f64| {
            if excess(limit) <= 0.0 {
                return limit;
            }
            let (mut allowed, mut refused) = (inside, limit);
            loop {
                let middle = allowed + (refused - allowed) / 2.0;
                if middle == allowed || middle == refused {
                    return allowed;
                }
                if excess(middle) <= 0.0 {
                    allowed = middle;
                } else {
                    refused = middle;
                }
            }
        };
        Some([end(-MAX_DISPLACEMENT), end(MAX_DISPLACEMENT)])
    }

    pub(crate) fn validate_for_rect(&self, rect: WarpRect) -> Result<(), String> {
        self.validate()?;
        if self.contraction_faults(rect).is_empty() {
            Ok(())
        } else {
            Err("warp field exceeds the non-folding contraction bound".into())
        }
    }

    /// The displaced lattice over `rect`, row-major: each node's point on the
    /// rectangle plus its displacement, in canvas pixels.
    pub(crate) fn points(&self, rect: WarpRect) -> Vec<[f64; 2]> {
        let at = |origin: i32, length: u32, node: u32, nodes: u32| {
            f64::from(origin) + f64::from(length) * f64::from(node) / f64::from(nodes - 1)
        };
        (0..self.rows)
            .flat_map(|y| (0..self.columns).map(move |x| (x, y)))
            .map(|(x, y)| {
                let d = self.node(x as usize, y as usize);
                [
                    at(rect.0, rect.2, x, self.columns) + d[0],
                    at(rect.1, rect.3, y, self.rows) + d[1],
                ]
            })
            .collect()
    }

    pub(crate) fn displacement(&self, rect: (i32, i32, u32, u32), p: [f64; 2]) -> [f64; 2] {
        let x = ((p[0] - f64::from(rect.0)) / f64::from(rect.2) * f64::from(self.columns - 1))
            .clamp(0.0, f64::from(self.columns - 1));
        let y = ((p[1] - f64::from(rect.1)) / f64::from(rect.3) * f64::from(self.rows - 1))
            .clamp(0.0, f64::from(self.rows - 1));
        let ix = (x.floor() as usize).min(self.columns as usize - 2);
        let iy = (y.floor() as usize).min(self.rows as usize - 2);
        let tx = x - ix as f64;
        let ty = y - iy as f64;
        let a = self.node(ix, iy);
        let b = self.node(ix + 1, iy);
        let c = self.node(ix, iy + 1);
        let d = self.node(ix + 1, iy + 1);
        [
            (a[0] * (1.0 - tx) + b[0] * tx) * (1.0 - ty) + (c[0] * (1.0 - tx) + d[0] * tx) * ty,
            (a[1] * (1.0 - tx) + b[1] * tx) * (1.0 - ty) + (c[1] * (1.0 - tx) + d[1] * tx) * ty,
        ]
    }

    pub(crate) fn inverse(
        &self,
        rect: (i32, i32, u32, u32),
        destination: [f64; 2],
        job: JobContext<'_>,
    ) -> Result<[f64; 2], String> {
        let mut p = destination;
        for i in 0..64 {
            job.every(i)?;
            let d = self.displacement(rect, p);
            let next = [destination[0] - d[0], destination[1] - d[1]];
            let residual = [
                (next[0] + self.displacement(rect, next)[0] - destination[0]).abs(),
                (next[1] + self.displacement(rect, next)[1] - destination[1]).abs(),
            ];
            if residual[0].max(residual[1]) <= 1e-10 {
                return Ok(next);
            }
            p = next;
        }
        Err("warp inverse did not converge within 64 iterations".into())
    }

    pub(crate) fn bounds(
        &self,
        rect: (i32, i32, u32, u32),
    ) -> Result<(i32, i32, u32, u32), String> {
        self.validate_for_rect(rect)?;
        let mut min = [f64::INFINITY; 2];
        let mut max = [f64::NEG_INFINITY; 2];
        for p in self.points(rect) {
            for c in 0..2 {
                min[c] = min[c].min(p[c]);
                max[c] = max[c].max(p[c]);
            }
        }
        let low = [min[0].floor(), min[1].floor()];
        let high = [max[0].ceil(), max[1].ceil()];
        if low
            .iter()
            .chain(high.iter())
            .any(|v| !v.is_finite() || *v < i32::MIN as f64 || *v > i32::MAX as f64)
        {
            return Err("warp destination exceeds signed coordinate bounds".into());
        }
        let w = high[0] - low[0];
        let h = high[1] - low[1];
        if w < 1.0 || h < 1.0 || w * h > crate::doc::MAX_PIXELS as f64 {
            return Err("warp destination exceeds the native pixel limit".into());
        }
        Ok((low[0] as i32, low[1] as i32, w as u32, h as u32))
    }

    pub(crate) fn json(
        &self,
        target: WarpTarget,
        rect: (i32, i32, u32, u32),
        linked: bool,
    ) -> Value {
        serde_json::json!({"target":target,"columns":self.columns,"rows":self.rows,
            "displacements":&*self.displacements,"filter":self.filter,
            "source_rect":[rect.0,rect.1,rect.2 as i64,rect.3 as i64],"linked_mask":linked})
    }
}
