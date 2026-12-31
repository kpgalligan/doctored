//! HDR Toning, Merge to HDR, the stacks and Panorama's kernels, the gradients' field and the
//! stroke's distance, for `core/tests/blood_{tone,stacks,panorama,field}.rs`: each under plain
//! types, with a job as its control.

use serde_json::{Map, Value};

use crate::adjust_tone::{Exposure, ShadowsHighlights};
use crate::blood_host::{Frames, Hosted};
use crate::focus_area::FocusAreaParams;
use crate::focus_stack::{self, Bands};
use crate::gradient_field;
use crate::hdr_local_adaptation::{self as local, LocalAdaptation};
use crate::hdr_toning::{self, DisplayCurve, HdrMethod};
use crate::job_control::{DrJobControl, JobContext};
use crate::panorama_seam::{Bounds, Grid, SeamPreference};
use crate::selection_tools::SelectionSample;
use crate::{blood, equalize, focus_area, graph_cut, merge_hdr, panorama_gain, panorama_seam};
use crate::{selection_quick, stack_stat, style_stroke_distance as stroke};

pub use crate::gradient_field::{FieldStop, FieldStyle};
pub use crate::graph_cut::{CutGrid, Node};
pub use crate::hdr_local_adaptation::LogRange;
pub use crate::hdr_toning::Statistics;
pub use crate::merge_hdr::{Estimate, FrameRows, FrameSample, Ghost, Merged};
pub use crate::stack_stat::{StackMode, StackSample, StackScratch};

type Pixel = [f32; 4];

/// A stack's reader: canvas row `y` of a frame.
pub type Read<'a> = &'a dyn Fn(usize, u32, &mut [Pixel]);

/// A document's forward curve.
pub struct Curve<F>(pub F);

impl<F: Fn([f32; 3]) -> [f32; 3]> DisplayCurve for Curve<F> {
    fn encode(&self, rgb: [f32; 3]) -> [f32; 3] {
        (self.0)(rgb)
    }
}

/// A histogram of `levels` levels with `samples` added: its quantiles at `fractions`, and its
/// table.
#[allow(clippy::type_complexity)]
pub fn equalized(
    levels: usize,
    samples: &[(usize, f64)],
    fractions: &[f64],
) -> (Vec<Option<usize>>, Option<Vec<u16>>) {
    let mut histogram = equalize::Histogram::new(levels).expect("256 or 65536 levels");
    let mut bins = vec![0.0; levels];
    for &(level, weight) in samples {
        histogram.add(level, weight);
        blood::equalize_add(&mut bins, level, weight);
    }
    let quantile = |&fraction: &f64| {
        let (mut level, mut found) = (0, false);
        blood::equalize_quantile(&bins, fraction, &mut level, &mut found);
        found.then_some(level)
    };
    (fractions.iter().map(quantile).collect(), histogram.lut())
}

pub fn reinhard(rgb: [f32; 3], white: f32) -> [f32; 3] {
    crate::float_document::ToneMap::Reinhard { white }.apply(rgb)
}

/// A global method of HDR Toning; Exposure and Gamma with its stops, offset and gamma.
#[derive(Clone, Copy, Debug)]
pub enum Tone {
    Exposure([f32; 3]),
    Highlights,
    Equalize,
}

/// The method's statistics over `plane`, its table, and the plane through it.
pub fn toned(
    tone: Tone,
    plane: &[Pixel],
    curve: impl Fn([f32; 3]) -> [f32; 3],
) -> Result<(Statistics, Vec<u16>, Vec<Pixel>), String> {
    let method = match tone {
        Tone::Exposure([stops, offset, gamma]) => {
            HdrMethod::ExposureGamma(Exposure::new(stops, offset, gamma))
        }
        Tone::Highlights => HdrMethod::HighlightCompression,
        Tone::Equalize => HdrMethod::EqualizeHistogram,
    };
    let stats = hdr_toning::analyse(&method, || plane.iter().copied())?;
    let curve = Curve(curve);
    let mapped = hdr_toning::map_pixels(&method, &stats, &curve, plane.iter().copied()).collect();
    Ok((stats.statistics, stats.table, mapped))
}

pub fn log_range(plane: &[Pixel]) -> Result<LogRange, String> {
    local::log_range(|| plane.iter().copied())
}

pub fn local_histogram(plane: &[Pixel]) -> Result<(Vec<f64>, LogRange), String> {
    let (bins, range) = local::histogram(|| plane.iter().copied())?;
    Ok((bins.to_vec(), range))
}

/// Local Adaptation's epsilon level at a span.
pub fn local_epsilon(request: &Map<String, Value>, span: f32) -> Result<f64, String> {
    Ok(LocalAdaptation::parse(request)?.epsilon_level(span))
}

/// What Local Adaptation keeps of a plane, the plane through it, and the size its passes were told.
#[allow(clippy::type_complexity)]
pub fn local_adapted(
    request: &Map<String, Value>,
    plane: &[Pixel],
    size: (u32, u32),
    curve: impl Fn([f32; 3]) -> [f32; 3],
    control: &DrJobControl,
) -> Result<(LogRange, Vec<f32>, f32, Vec<Pixel>), String> {
    let la = LocalAdaptation::parse(request)?;
    let job = JobContext::new(control);
    let adapted = local::adapt(&la, || plane.iter().copied(), size, u64::MAX, job)?;
    let curve = Curve(curve);
    let mapped = local::map_pixels(&la, &adapted, &curve, plane.iter().copied()).collect();
    Ok((adapted.range, adapted.delta, adapted.floor, mapped))
}

/// The map alone, with a floor of its own.
pub fn local_mapped(
    request: &Map<String, Value>,
    range: LogRange,
    floor: f32,
    delta: Vec<f32>,
    plane: &[Pixel],
    curve: impl Fn([f32; 3]) -> [f32; 3],
) -> Result<Vec<Pixel>, String> {
    let la = LocalAdaptation::parse(request)?;
    let adapted = local::Adapted {
        range,
        delta,
        floor,
    };
    let curve = Curve(curve);
    Ok(local::map_pixels(&la, &adapted, &curve, plane.iter().copied()).collect())
}

/// `ShadowsHighlights::sliders`' numbers, for an oracle of it.
pub fn sliders(shadow: f64, highlight: f64) -> [f32; 7] {
    // SAFETY: the struct is seven `f32`s in C order.
    unsafe { std::mem::transmute(ShadowsHighlights::sliders(shadow, highlight, 0.0)) }
}

pub fn merge_weight(level: f32) -> f32 {
    let mut out = 0.0;
    blood::merge_weight(level, &mut out);
    out
}

pub fn estimate_evs(rows: &dyn FrameRows, control: &DrJobControl) -> Result<Estimate, String> {
    merge_hdr::estimate_evs(rows, JobContext::new(control))
}

pub fn merge(
    rows: &dyn FrameRows,
    evs: &[f64],
    reference: usize,
    deghost: bool,
    control: &DrJobControl,
) -> Result<Merged, String> {
    merge_hdr::merge(rows, evs, reference, deghost, JobContext::new(control))
}

/// Each frame's ghost test against the reference, which the merge only compares with.
pub fn ghosts(
    rows: &dyn FrameRows,
    exposure: &[f64],
    reference: usize,
    control: &DrJobControl,
) -> Result<Vec<Ghost>, String> {
    merge_hdr::ghost_tests(rows, exposure, reference, JobContext::new(control))
}

pub fn winners(
    size: (u32, u32),
    frames: usize,
    read: Read,
    luma: [f32; 3],
    control: &DrJobControl,
) -> Result<Vec<u8>, String> {
    focus_stack::winners(size, frames, read, luma, JobContext::new(control))
}

/// One picture's score.
pub fn sharpness(
    size: (u32, u32),
    read: Read,
    luma: [f32; 3],
    control: &DrJobControl,
) -> Result<(Vec<f32>, usize, usize), String> {
    let mut score = vec![0.0; size.0 as usize * size.1 as usize];
    let mut bands = Bands::at(size)?;
    let host = Hosted::<Frames>::new(read);
    let job = JobContext::new(control);
    let answer = blood::focus_sharpness(
        size.0,
        size.1,
        &luma,
        &mut score,
        &mut bands.ring,
        &mut bands.rings,
        host.context(),
        blood::host(&job),
    );
    host.settle(answer)?;
    Ok((score, bands.coarse, bands.vote))
}

pub fn focus_blend(
    size: (u32, u32),
    frames: usize,
    winners: &[u8],
    read: Read,
    control: &DrJobControl,
) -> Result<Vec<Pixel>, String> {
    focus_stack::blend(size, frames, winners, read, JobContext::new(control))
}

/// Focus Area at a range, or Auto.
pub fn focus_area(
    rgba: &[u8],
    size: (u32, u32),
    range: Option<f64>,
    soften_edge: bool,
    control: &DrJobControl,
) -> Result<(Vec<u8>, f64), String> {
    let params = FocusAreaParams { range, soften_edge };
    focus_area::focus_area(rgba, size, &params, JobContext::new(control))
}

/// What a Focus Area's mask hides: the cut at a range, or Auto's, and Otsu's variance and gap over
/// `within`; zeros where there is none.
pub fn focus_area_numbers(
    rgba: &[u8],
    score: &[f32],
    range: Option<f64>,
    within: [f64; 2],
) -> [f64; 3] {
    let mut out = [0.0; 3];
    let [low, high] = within;
    blood::focus_area_numbers(rgba, score, range.as_slice(), low, high, &mut out);
    out
}

pub fn fill_holes_u8(
    out: &mut [u8],
    size: (usize, usize),
    alpha: &[u8],
    cap: usize,
    control: &DrJobControl,
) -> Result<(), String> {
    fill(out, size, alpha, cap, control)
}

pub fn fill_holes_u16(
    out: &mut [u16],
    size: (usize, usize),
    alpha: &[u16],
    cap: usize,
    control: &DrJobControl,
) -> Result<(), String> {
    fill(out, size, alpha, cap, control)
}

fn fill<T: SelectionSample>(
    out: &mut [T],
    size: (usize, usize),
    alpha: &[T],
    cap: usize,
    control: &DrJobControl,
) -> Result<(), String> {
    selection_quick::fill_holes(out, size, &|i| alpha[i], cap, JobContext::new(control))
}

pub fn stack_row<P: StackSample>(
    mode: StackMode,
    rows: &[P],
    out: &mut [P],
    scratch: &mut StackScratch,
) -> bool {
    stack_stat::stack_row(mode, rows, out, scratch)
}

/// One pixel's float statistic in binary64.
pub fn stack_real(mode: StackMode, mut members: Vec<[f64; 4]>) -> [f64; 4] {
    let (mut order, mut out) = (vec![0.0; members.len()], [0.0; 4]);
    blood::stack_real_statistic(mode as i32, &mut members, &mut order, &mut out);
    out
}

/// The cut, and every node of the flow as it ended.
pub fn min_cut(grid: &CutGrid, control: &DrJobControl) -> Result<(Vec<bool>, Vec<Node>), String> {
    graph_cut::min_cut_with_context(grid, JobContext::new(control))
}

pub fn gains(
    size: (u32, u32),
    frames: usize,
    read: Read,
    control: &DrJobControl,
) -> Result<Vec<[f64; 3]>, String> {
    panorama_gain::precise_gains(size, frames, read, JobContext::new(control))
}

pub fn gained(gain: [f32; 3], row: &mut [Pixel]) {
    panorama_gain::gained(gain, row);
}

pub fn analysis_step(size: (u32, u32)) -> u32 {
    panorama_seam::analysis_step(size)
}

/// The seams preferring the centre, the upper frame or the lower one, by its place.
pub fn seams(
    size: (u32, u32),
    frames: usize,
    read: Read,
    luma: [f32; 3],
    preference: usize,
    control: &DrJobControl,
) -> Result<Vec<u8>, String> {
    let preference = [
        SeamPreference::Centre,
        SeamPreference::Upper,
        SeamPreference::Lower,
    ][preference];
    let job = JobContext::new(control);
    panorama_seam::preferring(size, frames, read, luma, preference, job)
}

/// A canvas cut on blocks `step` pixels a side.
fn blocks_of((w, h): (u32, u32), step: usize) -> Grid {
    let (w, h) = (w as usize, h as usize);
    Grid {
        step,
        w,
        h,
        gw: w.div_ceil(step),
        gh: h.div_ceil(step),
    }
}

/// One frame's blocks at a step: which are covered, and their colours.
#[allow(clippy::type_complexity)]
pub fn seam_blocks(
    size: (u32, u32),
    step: usize,
    read: Read,
    control: &DrJobControl,
) -> Result<(Vec<bool>, Vec<[f32; 3]>), String> {
    let grid = blocks_of(size, step);
    let n = grid.gw * grid.gh;
    let (mut covered, mut colour) = (vec![0; n], vec![[0.0; 3]; n]);
    let host = Hosted::<Frames>::new(read);
    let job = JobContext::new(control);
    let answer = blood::seam_frame_blocks(
        &[grid],
        0,
        &mut covered,
        &mut colour,
        host.context(),
        blood::host(&job),
    );
    host.settle(answer)?;
    Ok((covered.into_iter().map(|v| v != 0).collect(), colour))
}

/// A composite of blocks and the frame that meets it: the labels and colours, which blocks the
/// frame covers and its colours.
pub struct Meeting {
    pub size: (u32, u32),
    pub label: Vec<u8>,
    pub composite: Vec<[f32; 3]>,
    pub covered: Vec<bool>,
    pub colour: Vec<[f32; 3]>,
}

/// What a frame is cut by: the box's first column and row, the energy, the two depths and the grid.
pub struct SeamCosts {
    pub at: (usize, usize),
    pub energy: Vec<f32>,
    pub d_p: Vec<f32>,
    pub d_k: Vec<f32>,
    pub cut: CutGrid,
}

/// `None` where the frame meets nothing. `preference` is as in [`seams`].
pub fn seam_costs(
    of: &Meeting,
    luma: [f32; 3],
    preference: usize,
    control: &DrJobControl,
) -> Result<Option<SeamCosts>, String> {
    let grid = [blocks_of(of.size, 1)];
    let job = JobContext::new(control);
    let host = blood::host(&job);
    let covered: Vec<u8> = of.covered.iter().map(|&v| u8::from(v)).collect();
    let mut bounds = Bounds::default();
    let answer = blood::seam_overlap(&grid, &of.label, &covered, &mut bounds, host);
    blood::finished(answer)?;
    let m = bounds.w * bounds.h;
    if m == 0 {
        return Ok(None);
    }
    let (mut energy, mut d_p, mut d_k) = (vec![0.0; m], vec![0.0; m], vec![0.0; m]);
    let (mut outside, mut sides) = (vec![0; m], vec![0; m]);
    let (mut unary, mut right, mut down) = (vec![[0; 2]; m], vec![0; m], vec![0; m]);
    let (at, width, height) = ((bounds.x0, bounds.y0), bounds.w, bounds.h);
    let answer = blood::seam_costs(
        &grid,
        &[bounds],
        &of.label,
        &of.composite,
        &covered,
        &of.colour,
        &luma,
        preference as i32,
        &mut energy,
        &mut outside,
        &mut d_p,
        &mut d_k,
        &mut sides,
        &mut unary,
        &mut right,
        &mut down,
        host,
    );
    blood::finished(answer)?;
    let fixed = sides.iter().map(|&side| (side < 2).then_some(side == 1));
    let cut = CutGrid {
        width,
        height,
        fixed: fixed.collect(),
        unary,
        right,
        down,
    };
    Ok(Some(SeamCosts {
        at,
        energy,
        d_p,
        d_k,
        cut,
    }))
}

pub fn midpoint_fraction(f: f32, m: f32) -> f32 {
    gradient_field::midpoint_fraction(f, m)
}

pub fn round_midpoint(m: f32) -> f32 {
    gradient_field::round_midpoint(m)
}

pub fn parameter(point: [f64; 2], from: [f64; 2], to: [f64; 2], radial: bool) -> f64 {
    gradient_field::parameter(point, from, to, radial)
}

pub fn styled_parameter(point: [f64; 2], drag: [[f64; 2]; 2], style: FieldStyle) -> f64 {
    gradient_field::styled_parameter(point, drag[0], drag[1], style)
}

pub fn segment(stops: &[FieldStop], t: f32) -> Option<(usize, usize, f32)> {
    gradient_field::segment(stops.len(), t, |i| stops[i].position)
}

/// The Classic ramp and `smooth_color` in both bounds over the first `N` channels.
pub fn ramps<const N: usize>(stops: &[FieldStop], t: f32, k: f32) -> [[f32; N]; 3] {
    let position = |i: usize| stops[i].position;
    let midpoint = |i: usize| stops[i].midpoint;
    let color = |i: usize| std::array::from_fn(|c| stops[i].color[c]);
    let n = stops.len();
    let smooth = |bound| gradient_field::smooth_color(n, t, k, bound, position, midpoint, color);
    [
        gradient_field::classic_color(n, t, position, midpoint, color),
        smooth(gradient_field::ClassicBound::Unbounded),
        smooth(gradient_field::ClassicBound::Bracket),
    ]
}

pub fn classic_two(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    gradient_field::classic_two(a, b, t)
}

pub fn stop_color(stops: &[FieldStop], t: f32, style: FieldStyle, k: f32) -> [f32; 4] {
    gradient_field::stop_color(stops, t, style, k)
}

pub fn scalar_over(
    original: u16,
    stops: &[FieldStop],
    t: f32,
    opacity: f64,
    style: FieldStyle,
    k: f32,
) -> u16 {
    gradient_field::scalar_over(original, stops, t, opacity, style, k)
}

/// The seeded chamfer distance.
pub fn chamfer(
    coverage: &[u8],
    (w, h): (u32, u32),
    control: &DrJobControl,
) -> Result<Vec<f32>, String> {
    let mut d = vec![0.0; coverage.len()];
    let job = JobContext::new(control);
    let host = blood::host(&job);
    blood::finished(blood::chamfer_distance(
        coverage, w as usize, h as usize, &mut d, host,
    ))?;
    Ok(d)
}

pub fn contour(
    coverage: &[u8],
    (w, h): (u32, u32),
    to_inside: bool,
    control: &DrJobControl,
) -> Result<Vec<f32>, String> {
    let job = JobContext::new(control);
    stroke::contour_distance(coverage, w as usize, h as usize, to_inside, job)
}

/// The outside band, or the inside one.
pub fn corner_band(
    coverage: &[u8],
    (w, h): (u32, u32),
    size: f32,
    outside: bool,
    control: &DrJobControl,
) -> Result<Vec<u8>, String> {
    let job = JobContext::new(control);
    if outside {
        stroke::outside_corner_band(coverage, w, h, size, job)
    } else {
        let mut band = vec![0; coverage.len()];
        let (w, h, host) = (w as usize, h as usize, super::host(&job));
        super::finished(super::corner_band(
            coverage, w, h, size, false, &mut band, host,
        ))?;
        Ok(band)
    }
}

pub fn band_under_layer(sa: f32, layer_alpha: f32) -> f32 {
    let mut out = 0.0;
    super::band_under_layer(sa, layer_alpha, &mut out);
    out
}

pub fn inner_half_alpha(shape_alpha: f32, outer_alpha: f32, landed: f32) -> f32 {
    let mut out = 0.0;
    super::inner_half_alpha(shape_alpha, outer_alpha, landed, &mut out);
    out
}

pub fn coverage_byte(x: f32) -> u8 {
    crate::doc_select::coverage_byte(x)
}

pub fn multiply_planes(a: &mut [u8], b: &[u8]) {
    super::multiply_planes(a, b);
}
