//! The warps', the crops' and Trim's kernels for `core/tests/blood_puppet.rs` and
//! `core/tests/blood_perspective.rs`: each under plain types, with a job as its control, and what an answer
//! hides.

use crate::blood;
use crate::crop_background;
use crate::doc_perspective::{solve_rect_to_quad, Homography};
use crate::doc_transform::Affine;
use crate::job_control::{DrJobControl, JobContext, CANCELLED};
use crate::perspective_crop::PerspectiveCropRequest;
use crate::perspective_warp;
use crate::precision_sampling::GeometryFilter;
use crate::puppet_arap;
use crate::puppet_mesh::{PuppetMesh, Rect};
use crate::puppet_render::{self, InverseMap, MapTriangle, PoseMap};

pub use crate::align_projection::LayerProjection;
pub use crate::perspective_mesh::{PlaneMesh, PlaneTriangle};
pub use crate::perspective_plane::{Layout, PerspectiveSpec, PlaneQuad, Straighten};
pub use crate::puppet_arap::{Entry, Mode, Pin, PuppetPose, Row};
pub use crate::trim_bounds::{trim_rect, Samples};

/// A lower-triangular factor: its rows (the unknown, the first column, the offset) and its values.
pub struct Factor {
    rows: Vec<Row>,
    pub values: Vec<f64>,
}

impl Factor {
    pub fn rows(&self) -> Vec<[u64; 3]> {
        let three = |r: &Row| [r.old, r.first, r.start];
        self.rows.iter().map(three).collect()
    }

    pub fn solve_in_place(&self, b: &mut [f64]) {
        blood::cholesky_solve(&self.rows, &self.values, b);
    }
}

/// Factors the `n × n` matrix whose lower triangle sums `lower`.
pub fn factor(
    n: usize,
    lower: &[(usize, usize, f64)],
    control: &DrJobControl,
) -> Result<Factor, String> {
    let entry = |&(row, col, value): &(usize, usize, f64)| Entry {
        row: row as u64,
        col: col as u64,
        value,
    };
    let lower: Vec<Entry> = lower.iter().map(entry).collect();
    let (mut rows, mut total) = (vec![Row::default(); n], 0);
    if blood::cholesky_order(&lower, &mut rows, &mut total) == 3 {
        return Err("puppet warp system entry out of range".into());
    }
    let mut values = vec![0.0; total];
    let job = JobContext::new(control);
    match blood::cholesky_factor(&rows, &lower, &mut values, blood::host(&job)) {
        blood::CANCELLED => Err(CANCELLED.into()),
        3 => Err("the Puppet Warp mesh system is not positive definite".into()),
        _ => Ok(Factor { rows, values }),
    }
}

/// The pose and the global steps it took.
pub fn solve(
    mesh: &PuppetMesh,
    pins: &[Pin],
    mode: Mode,
    control: &DrJobControl,
) -> Result<(PuppetPose, u64), String> {
    puppet_arap::solve_counted(mesh, pins, mode, JobContext::new(control))
}

pub fn positions(pose: &PuppetPose) -> &[[f64; 2]] {
    pose.positions()
}

/// Each snapped pin's vertex, rest position and depth.
pub fn snapped(pose: &PuppetPose) -> Vec<(usize, [f64; 2], i32)> {
    let three = |p: &puppet_arap::PosePin| (p.vertex, p.from, p.depth);
    pose.pins().iter().map(three).collect()
}

/// Where a pin goes: its two points, its depth and its Fixed rotation.
pub fn pin_parts(p: &Pin) -> ([f64; 2], [f64; 2], i32, Option<f64>) {
    (p.from, p.to, p.depth, (p.fixed != 0).then_some(p.rotate))
}

/// A map triangle: its corners, its three rest corners or its homography, and its tag.
#[derive(Clone, Copy, Debug)]
pub enum From {
    Rest([[f64; 2]; 3]),
    Projective([f64; 9]),
}

/// An inverse map.
pub struct Map(PoseMap);

/// A map's buckets: the box, the grid's corner, the cell side, the columns and rows, the offsets
/// and the entries.
pub type Grid = (Rect, [f64; 2], f64, (usize, usize), Vec<usize>, Vec<u32>);

impl Map {
    pub fn of(pose: &PuppetPose) -> Result<Map, String> {
        PoseMap::new(pose).map(Map)
    }

    pub fn from_triangles(
        triangles: &[([[f64; 2]; 3], From, u32)],
        cell: f64,
    ) -> Result<Map, String> {
        let record = |&(corners, from, tag): &([[f64; 2]; 3], From, u32)| {
            let mut source = [0.0; 9];
            let projective = match from {
                From::Rest(r) => {
                    source[..6].copy_from_slice(r.as_flattened());
                    0
                }
                From::Projective(h) => {
                    source = h;
                    1
                }
            };
            MapTriangle {
                corners,
                source,
                projective,
                tag,
            }
        };
        PoseMap::from_triangles(triangles.iter().map(record).collect(), cell).map(Map)
    }

    pub fn locate(&self, p: [f64; 2]) -> Option<(u32, [f64; 2])> {
        self.0.locate(p)
    }

    pub fn grid(&self) -> Grid {
        let g = &self.0.grid;
        (
            self.0.dest_rect(),
            g.origin,
            g.cell,
            (g.columns, g.rows),
            self.0.offsets.clone(),
            self.0.entries.clone(),
        )
    }

    /// `render` over four binary64 sums.
    pub fn render(
        &self,
        rects: (Rect, Rect),
        samples: &[[f32; 4]],
        control: &DrJobControl,
    ) -> Result<Vec<[f64; 4]>, String> {
        render(&self.0, rects, samples, control)
    }

    pub fn preview(
        &self,
        proxy: &crate::pixels::RgbaImage,
        source: Rect,
        coverage: Option<&[u8]>,
    ) -> Result<(crate::pixels::RgbaImage, [f64; 4]), String> {
        puppet_render::render_preview(&self.0, proxy, source, coverage)
    }
}

/// [`Map::render`] through a layer's projection.
pub fn render_projected(
    projection: &LayerProjection,
    rects: (Rect, Rect),
    samples: &[[f32; 4]],
    control: &DrJobControl,
) -> Result<Vec<[f64; 4]>, String> {
    render(projection, rects, samples, control)
}

fn render(
    map: &impl InverseMap,
    (source, dest): (Rect, Rect),
    samples: &[[f32; 4]],
    control: &DrJobControl,
) -> Result<Vec<[f64; 4]>, String> {
    let mut out = vec![[7.0; 4]; dest.2 as usize * dest.3 as usize];
    puppet_render::render(
        map,
        source,
        dest,
        |i| samples[i],
        |acc: &mut [f64; 4], p: [f32; 4], w| (0..4).for_each(|c| acc[c] += w * f64::from(p[c])),
        |acc| acc,
        |i, acc| out[i] = acc,
        JobContext::new(control),
    )?;
    Ok(out)
}

pub fn resolve(spec: &PerspectiveSpec) -> Result<Layout, String> {
    spec.resolve()
}

pub fn subdivisions(layout: &Layout) -> Vec<u32> {
    crate::perspective_mesh::subdivisions(layout)
}

pub fn plane_mesh(layout: &Layout) -> Result<PlaneMesh, String> {
    crate::perspective_mesh::build(layout)
}

pub fn extension_pins(
    layout: &Layout,
    plane: &PlaneMesh,
    mesh: &PuppetMesh,
    control: &DrJobControl,
) -> Result<(Vec<Pin>, Vec<u64>), String> {
    perspective_warp::extension_pins(layout, plane, mesh, JobContext::new(control))
}

pub fn warp_map(layout: &Layout, plane: &PlaneMesh, pose: &PuppetPose) -> Result<Map, String> {
    perspective_warp::map(layout, plane, pose).map(Map)
}

pub fn homography(rect: [f64; 4], quad: &[f64; 8]) -> Option<[f64; 9]> {
    solve_rect_to_quad((rect[0], rect[1], rect[2], rect[3]), quad).map(|h| h.0)
}

/// A homography's determinant and its visible-side inverse.
pub fn inverse(m: [f64; 9]) -> (f64, Option<[f64; 9]>) {
    (Homography(m).determinant(), Homography(m).visible_inverse())
}

pub fn quad_mean_scale(quad: [f64; 8], size: (u32, u32)) -> f64 {
    crate::style::quad_mean_scale(quad, size.0, size.1)
}

/// An affine map's determinant, its inverse's elements and where it takes `at`.
pub fn affine(m: [f64; 6], at: [f64; 2]) -> (f64, Option<[f64; 6]>, (f64, f64)) {
    let affine = Affine::from_array(m);
    let elements = |i: Affine| [i.a, i.b, i.c, i.d, i.tx, i.ty];
    (
        affine.determinant(),
        affine.inverse().map(elements),
        affine.apply(at[0], at[1]),
    )
}

/// A Perspective Crop's map, where its way back takes each of `points`, and its Scale Effects.
#[allow(clippy::type_complexity)]
pub fn crop(
    quad: [f64; 8],
    size: (u32, u32),
    points: &[[f64; 2]],
) -> (
    Result<[f64; 9], String>,
    Result<Vec<(f64, f64)>, String>,
    f64,
) {
    let request = PerspectiveCropRequest {
        quad,
        width: size.0,
        height: size.1,
        filter: GeometryFilter::Bilinear,
    };
    let back = request
        .destination_map()
        .map(|to| points.iter().map(|p| to(p[0], p[1])).collect());
    (request.source_map(), back, request.style_factor())
}

pub fn pad_rect(extent: Rect, matrix: [f64; 6], window: Rect) -> Result<Option<Rect>, String> {
    crop_background::pad_rect(extent, matrix, window)
}

macro_rules! pads {
    ($($name:ident: $sample:ty),*) => {
        $(pub fn $name(
            src: &[$sample],
            extent: Rect,
            to: Rect,
            fill: $sample,
        ) -> Result<Vec<$sample>, String> {
            crop_background::padded(src, extent, to, fill)
        })*
    };
}

pads!(padded8: [u8; 4], padded16: [u16; 4], padded32: [f32; 4], padded_cmyk: [u16; 5]);
