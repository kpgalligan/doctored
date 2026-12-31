//! The path kernels, for `core/tests/blood_{coverage,paths,path_trace,outlines}.rs`: each under plain types, with a job
//! as its control, and what an answer hides.

use crate::artwork_coverage::{self, rasterized};
use crate::artwork_ops_coverage::{self, codes};
use crate::artwork_window::{totals, Window};
use crate::blood;
use crate::blood_host::Lists;
use crate::job_control::{DrJobControl, JobContext};
use crate::landmark_region::{self, LandmarkRegion};
use crate::outline_envelope::Envelope;
use crate::path_along::{Along, Frame};
use crate::path_geometry::{PathHit, PathShape, Records, SubpathOp};
use crate::path_trace;
use crate::precision_image::pixel_count;
use crate::vector_mask_combine;

pub fn q4(v: f64) -> f64 {
    crate::style_json::q4_f64(v)
}

/// An outline: its verbs, its points and the operations its subpaths fold by, if it holds any.
#[derive(Clone, Debug, Default)]
pub struct Outline {
    pub commands: Vec<u8>,
    pub points: Vec<[f64; 2]>,
    pub ops: Option<Vec<SubpathOp>>,
}

/// The flattened outline's edges, each one's tag and the moves.
pub type Edges = (Vec<[[f64; 2]; 2]>, Vec<u32>, u32);

pub fn edges(o: &Outline, by_subpath: bool, control: &DrJobControl) -> Result<Edges, String> {
    let job = JobContext::new(control);
    let (answer, lists) = Lists::taken(|context| {
        let job = blood::host(&job);
        blood::artwork_outline(&o.commands, &o.points, by_subpath, context, job)
    })?;
    if answer != blood::DONE {
        return Err(artwork_coverage::refused(answer));
    }
    let mut tags: Vec<u32> = lists.counts.iter().map(|&t| t as u32).collect();
    let moves = tags.pop().unwrap_or_default();
    Ok((lists.points.as_chunks::<2>().0.to_vec(), tags, moves))
}

pub fn rasterize(
    o: &Outline,
    (width, height): (u32, u32),
    even_odd: bool,
    control: &DrJobControl,
) -> Result<Vec<u16>, String> {
    let job = JobContext::new(control);
    let (commands, points) = (&o.commands, &o.points);
    match &o.ops {
        None => artwork_coverage::rasterize(commands, points, width, height, even_odd, job),
        Some(ops) => {
            artwork_ops_coverage::rasterize_ops(commands, points, ops, width, height, even_odd, job)
        }
    }
}

/// The samples and what they hide (`artwork_coverage.export_scan`).
pub fn scan(o: &Outline, size: (u32, u32), even_odd: bool) -> Result<(Vec<u16>, Vec<f64>), String> {
    let n = pixel_count(size.0, size.1)?;
    let ops = o.ops.as_deref().map(codes).unwrap_or_default();
    let rule = u32::from(even_odd) | u32::from(o.ops.is_some()) << 1;
    let mut log = Vec::new();
    let samples = rasterized(n, |plane| {
        let size = [size.0, size.1];
        let scan = |context| {
            blood::artwork_scan(&o.commands, &o.points, &ops, rule, &size, plane, context)
        };
        let (answer, lists) = Lists::taken(scan).expect("nothing cancels a scan");
        log = lists.numbers;
        answer
    })?;
    Ok((samples, log))
}

pub fn coverage(
    shape: &PathShape,
    origin: (i32, i32),
    size: (u32, u32),
    anti_alias: bool,
    control: &DrJobControl,
) -> Result<Vec<u16>, String> {
    shape.coverage(origin, size.0, size.1, anti_alias, JobContext::new(control))
}

pub fn unbounded(shape: &PathShape) -> bool {
    shape.unbounded()
}

pub fn segment_counts(shape: &PathShape) -> Vec<u64> {
    let shape = Records::from(shape);
    let mut counts = vec![0; shape.subpaths.len()];
    blood::path_segment_counts(&shape.anchors, &shape.subpaths, &mut counts);
    counts
}

/// What `at` hits and the distance it is chosen by.
pub fn hit(shape: &PathShape, at: [f64; 2], tolerance: f64, handles: bool) -> (PathHit, f64) {
    shape.hit_at(at, tolerance, handles)
}

pub fn trace(
    coverage: &[u16],
    size: (u32, u32),
    tolerance: f64,
    control: &DrJobControl,
) -> Result<PathShape, String> {
    path_trace::trace(
        coverage,
        size.0,
        size.1,
        tolerance,
        JobContext::new(control),
    )
}

/// The traced anchors before the model stores them, three points each.
pub fn traced(coverage: &[u16], size: (u32, u32), tolerance: f64) -> Result<Vec<[f64; 2]>, String> {
    let lists = path_trace::traced(coverage, size, tolerance, false, JobContext::NONE)?;
    Ok(lists.points)
}

/// Each contour's own points.
pub fn contours(
    coverage: &[u16],
    size: (u32, u32),
    tolerance: f64,
) -> Result<Vec<Vec<[f64; 2]>>, String> {
    let lists = path_trace::traced(coverage, size, tolerance, true, JobContext::NONE)?;
    let mut from = 0;
    let contour = |&end: &usize| {
        let points = lists.points[from..end].to_vec();
        from = end;
        points
    };
    Ok(lists.counts.iter().map(contour).collect())
}

/// A measured subpath's points and lengths.
pub fn measured(along: &Along) -> (&[[f64; 2]], &[f64]) {
    (&along.points, &along.lengths)
}

pub fn frames_extended(along: &Along, distances: &[f64]) -> Vec<Frame> {
    along.framed(distances, true)
}

pub fn envelope_points(envelope: &Envelope, points: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut out = points.to_vec();
    blood::envelope_points(&[*envelope], &mut out);
    out
}

pub fn landmark_coverage(
    regions: &[LandmarkRegion],
    size: (u32, u32),
    control: &DrJobControl,
) -> Result<Vec<u16>, String> {
    landmark_region::landmark_coverage(regions, size.0, size.1, JobContext::new(control))
}

pub fn product(a: &[u16], b: &[u16]) -> Vec<u16> {
    let mut out = a.to_vec();
    landmark_region::product_into(&mut out, b);
    out
}

pub fn op_from_word(word: i16) -> Option<SubpathOp> {
    vector_mask_combine::op_from_word(word)
}

pub fn word_of(op: SubpathOp) -> i16 {
    let mut word = 0;
    blood::word_of_op(op as u8, &mut word);
    word
}

/// The window's pixels, and each of `at`'s index in it.
pub fn window(
    declared: Option<[i64; 4]>,
    raster: (u32, u32),
    per_pixel: usize,
    at: &[(usize, usize)],
) -> Result<(usize, Vec<Option<usize>>), String> {
    let window = Window::place(declared, raster, per_pixel)?;
    Ok((
        window.pixels(),
        at.iter().map(|&(x, y)| window.at(x, y)).collect(),
    ))
}

/// The totals of `windows`, each with whether it is intrinsic.
pub fn window_totals(
    windows: &[([i64; 4], bool)],
    raster: (u32, u32),
) -> Result<(usize, usize), String> {
    let placed = windows
        .iter()
        .map(|&(w, rgba)| Window::plane(Some(w), raster, rgba));
    let placed: Vec<_> = placed.collect::<Result<_, _>>()?;
    Ok(totals(placed.into_iter().flatten()))
}
