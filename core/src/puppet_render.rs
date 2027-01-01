//! Puppet Warp's render: the piecewise-affine inverse map of a solved
//! pose, and the resample through it. Free functions over a
//! `puppet_arap::PuppetPose`; the adapters supply each depth's
//! accumulate/finish (the persisted warp's, `doc_warp` / `precision_warp`).
//!
//! THE MAP. Each deformed triangle draws at its depth: the depth of the pin
//! nearest its rest centroid (ties to the lower pin index). Triangles draw in
//! ascending (depth, index) order and the topmost one holding a point wins,
//! which is how Pin Depth decides what shows where the mesh overlaps itself.
//! The point's barycentric coordinates in that deformed triangle, applied to
//! the rest triangle, give the source point. A point outside every deformed
//! triangle maps to (−1e9, −1e9), where every tap misses, so it renders
//! transparent (or a mask's outside coverage). Containment is closed with a
//! 1e-9 barycentric slack, so a point on a shared edge is never lost between
//! its two triangles.
//!
//! Perspective Warp builds the same map from its own triangles
//! (`PoseMap::from_triangles`): a triangle may instead take its source
//! through a homography (`TriangleSource::Projective`), which is exact for
//! the straight-edged image of a plane, and carries a tag `locate` answers.
//!
//! THE RESAMPLE is `sampling::map_into` (the one binary64 tap walk) with the
//! Catmull-Rom kernel the persisted warp and Liquify use. The layer form's
//! destination is the deformed mesh's bounding box rounded outward, not
//! clipped to the canvas: everything a tap can reach lies inside the mesh.
//! The interactive preview resamples the workspace's RGBA8 proxy with the
//! bilinear kernel instead, because it runs on every pointer move and the
//! commit re-renders the layer at full size anyway.
//!
//! The map's draw order, its buckets, the point location and the walks are
//! `blood/puppet_render.blood`'s, so a render crosses for its samples alone. Rust holds the map, and the
//! samples' closures are the callers'.

use crate::blood;
use crate::doc_warp::{accumulate_rgba8, finish_rgba8};
use crate::job_control::JobContext;
use crate::pixels::RgbaImage;
use crate::puppet_arap::PuppetPose;
use crate::puppet_mesh::{Place, Rect};
use crate::sampling::walk_into;

/// The plan's working bytes per destination pixel on top of the stored
/// output (the per-pixel point location, the tiled adoption of the output).
///
/// Record (the Release app at `DR_WORKING_LIMIT_BYTES` 8 GiB, a fresh
/// instance per case, `MallocLargeCache=0`, E = `ri_interval_max_phys_footprint`
/// − pre around the one `puppet_warp` call, 3 runs + a baseline twin;
/// `scripts/puppet-warp-admission/measure.py`; Apple M2 Max, 96 GiB,
/// 2026-10-13): a 6000×4000 one-layer document of two-colour Clouds, four pins
/// held near the corners and one moved by (60, 40), so the warped layer is
/// 6113×4087. P is the core plan's `scratch_bytes` plus the host's 24n
/// projection (`PuppetWarpWork.prepareLayer`), declared before the runs.
/// - 8-bit: P 1,189,135,940; E 389,415,152 / 389,333,232 / 389,366,000 (3.054×).
/// - 16-bit: P 1,385,071,264; E 586,727,856 / 366,133,488 / 368,541,936 (2.361×).
/// - 32-bit float: P 2,176,707,784; E 785,220,160 / 784,990,760 / 785,121,832
///   (2.772×).
/// - The selection's float at 8 bits (a 4000×2400 selection, one pin held,
///   one moved), P the selected-pixels plan the host admits, 780,406,668 when
///   measured, 802,503,820 since the float's landing term also charges
///   [`MAP_BYTES`] (P + 22,097,152); E 380,764,448 / 380,666,144 /
///   380,797,216 (2.107×).
///
/// The baseline twins read E ≤ 98,304. Every case clears ⌈1.25 × max E⌉ at
/// this margin, so it stays 4. Perspective Warp widened
/// [`MAP_BYTES`]' per-triangle term from 1 to 2 MiB, which adds 1,048,576 to
/// each layer P above and only raises the ratios.
pub(crate) const MARGIN_BYTES_PER_PIXEL: u64 = 4;
/// The bucket grid's entry budget, for the memory plan (`blood/puppet_render.blood` fills with the
/// same); a pose whose triangles would overfill it takes coarser buckets.
const MAX_BUCKET_ENTRIES: u64 = 1_000_000;
/// A [`PoseMap`]'s working memory at most: the entries (4 bytes), the
/// offsets and the fill cursor (8 each) at the bucket budget, plus 2 MiB for
/// the per-triangle records, boxes and draw order (`O(triangles)`; a
/// [`MapTriangle`] carries a projective source as nine binary64s).
pub(crate) const MAP_BYTES: u64 = 20 * MAX_BUCKET_ENTRIES + 2 * 1024 * 1024;

/// An inverse map [`render`] resamples through: the source point of a
/// destination canvas point, or nothing where it renders transparent (or a
/// mask's outside coverage). [`PoseMap`] is Puppet Warp's and Perspective
/// Warp's; `align_projection::LayerProjection` is Auto-Align's Cylindrical
/// and Spherical reprojection. Blood knows each kind, so what a map gives is its whole walk.
pub(crate) trait InverseMap {
    /// Blood's walk of the source's and the destination's canvas rects through this map, over
    /// `planes` planes of the samples behind `context` (a `blood_host::Walk<f64>`); its status.
    fn walk(&self, rects: &[Place; 2], planes: usize, context: u64, job: u64) -> i32;
}

/// One deformed triangle of an inverse map, for Blood: its corners on the canvas, where
/// its points come from (its three rest corners, or a plane's homography), and a caller's tag
/// ([`PoseMap::locate`] answers it).
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub(crate) struct MapTriangle {
    pub(crate) corners: [[f64; 2]; 3],
    pub(crate) source: [f64; 9],
    pub(crate) projective: u32,
    pub(crate) tag: u32,
}

/// A map's bucket grid, for Blood: the triangles' outward-rounded box and its square cells.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub(crate) struct Buckets {
    pub(crate) dest: Place,
    pub(crate) origin: [f64; 2],
    pub(crate) cell: f64,
    pub(crate) columns: usize,
    pub(crate) rows: usize,
}

/// A preview's scales and size, for Blood.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub(crate) struct Preview {
    k: f64,
    scale: [f64; 2],
    size: [u32; 2],
}

/// An inverse map: deformed triangles in ascending draw order and a bucket
/// grid over them.
pub(crate) struct PoseMap {
    pub(crate) triangles: Vec<MapTriangle>,
    pub(crate) grid: Buckets,
    /// CSR: bucket `b`'s triangles are `entries[offsets[b]..offsets[b + 1]]`,
    /// in ascending draw order.
    pub(crate) offsets: Vec<usize>,
    pub(crate) entries: Vec<u32>,
}

impl PoseMap {
    /// A pose's map: each deformed triangle at its depth (see the module
    /// doc), sources at rest, tags the triangle indices.
    pub(crate) fn new(pose: &PuppetPose) -> Result<Self, String> {
        let mesh = pose.mesh();
        let mut records = vec![MapTriangle::default(); mesh.triangles().len()];
        blood::pose_triangles(
            mesh.vertices(),
            mesh.triangles(),
            pose.positions(),
            pose.pins(),
            &mut records,
        );
        Self::from_triangles(records, mesh.spacing())
    }

    /// The map of `triangles`, given in ascending draw order (the last one
    /// holding a point wins), bucketed at `cell` px (at least 1, doubled
    /// until the entries fit the budget).
    pub(crate) fn from_triangles(triangles: Vec<MapTriangle>, cell: f64) -> Result<Self, String> {
        let mut boxes = vec![[0.0; 4]; triangles.len()];
        let mut grid = Buckets::default();
        blood::map_buckets(&triangles, cell, &mut boxes, &mut grid);
        let mut offsets = vec![0usize; grid.columns * grid.rows + 1];
        blood::map_offsets(&[grid], &boxes, &mut offsets);
        let mut entries = vec![0u32; *offsets.last().unwrap_or(&0)];
        blood::map_entries(&[grid], &boxes, &offsets, &mut entries);
        Ok(Self {
            triangles,
            grid,
            offsets,
            entries,
        })
    }

    /// The deformed triangles' outward-rounded bounding box.
    pub(crate) fn dest_rect(&self) -> Rect {
        self.grid.dest.rect()
    }

    /// The topmost deformed triangle holding `p`: its tag and the source
    /// point, or `None` outside every triangle.
    pub(crate) fn locate(&self, p: [f64; 2]) -> Option<(u32, [f64; 2])> {
        let (mut tag, mut out, mut found) = (0, [0.0; 2], false);
        blood::map_locate(
            &self.triangles,
            &[self.grid],
            &self.offsets,
            &self.entries,
            &p,
            &mut tag,
            &mut out,
            &mut found,
        );
        found.then_some((tag, out))
    }
}

impl InverseMap for PoseMap {
    fn walk(&self, rects: &[Place; 2], planes: usize, context: u64, job: u64) -> i32 {
        blood::render_pose(
            &self.triangles,
            &[self.grid],
            &self.offsets,
            &self.entries,
            rects,
            planes,
            context,
            job,
        )
    }
}

/// Resample the plane standing at `source` into `dest` (both canvas rects)
/// through `map`; the arguments after them are `sampling::map_into`'s.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render<M: InverseMap + ?Sized, P: Copy, Q, const C: usize>(
    map: &M,
    source: Rect,
    dest: Rect,
    read: impl Fn(usize) -> P,
    accumulate: impl Fn(&mut [f64; C], P, f64),
    finish: impl Fn([f64; C]) -> Q,
    write: impl FnMut(usize, Q),
    job: JobContext<'_>,
) -> Result<(), String> {
    let rects = [source.into(), dest.into()];
    walk_into(
        |context, job| map.walk(&rects, C, context, job),
        read,
        accumulate,
        finish,
        write,
        job,
    )
}

/// The workspace preview: `proxy` (a picture of the canvas rect `source` at
/// any scale) through `map`, optionally times a proxy-sized `coverage`. The
/// answer is the picture and the canvas rect `[x, y, w, h]` it covers.
pub(crate) fn render_preview(
    map: &PoseMap,
    proxy: &RgbaImage,
    source: Rect,
    coverage: Option<&[u8]>,
) -> Result<(RgbaImage, [f64; 4]), String> {
    let (pw, ph) = proxy.dimensions();
    if pw == 0 || ph == 0 || source.2 == 0 || source.3 == 0 {
        return Err("the Puppet Warp preview needs a non-empty proxy and source".into());
    }
    if coverage.is_some_and(|c| c.len() != pw as usize * ph as usize) {
        return Err("the Puppet Warp preview coverage must be proxy-sized".into());
    }
    let dest = map.dest_rect();
    let mut preview = Preview::default();
    blood::preview_over(&[pw, ph], &[source.into(), dest.into()], &mut preview);
    let (k, [ow, oh]) = (preview.k, preview.size);
    let raw = proxy.as_raw();
    let mut out = vec![0u8; ow as usize * oh as usize * 4];
    let (ox, oy) = (dest.0 as f64, dest.1 as f64);
    walk_into(
        |context, _| {
            blood::render_preview(
                &map.triangles,
                &[map.grid],
                &map.offsets,
                &map.entries,
                &[preview],
                &[pw, ph],
                &[source.into()],
                context,
            )
        },
        |i| {
            let p = [raw[i * 4], raw[i * 4 + 1], raw[i * 4 + 2], raw[i * 4 + 3]];
            (p, coverage.map_or(1.0, |c| f64::from(c[i]) / 255.0))
        },
        |acc: &mut [f64; 4], (p, c), weight| accumulate_rgba8(acc, p, weight * c),
        finish_rgba8,
        |i, p| out[i * 4..i * 4 + 4].copy_from_slice(&p),
        JobContext::NONE,
    )?;
    let image =
        RgbaImage::from_raw(ow, oh, out).ok_or("the Puppet Warp preview dimensions are invalid")?;
    Ok((image, [ox, oy, f64::from(ow) / k, f64::from(oh) / k]))
}
