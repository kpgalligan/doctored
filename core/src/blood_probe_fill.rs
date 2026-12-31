//! The fills', the heals' and the generated pictures' kernels for `core/tests/blood_fill.rs`,
//! `core/tests/blood_heal.rs` and `core/tests/blood_generate.rs`: each under plain types, with a job as its
//! control, and what an answer hides.

use crate::blood;
use crate::doc_inpaint::Caller;
use crate::inpaint_em;
use crate::job_control::{DrJobControl, JobContext};
use crate::patchmatch::Plane;
use crate::spot_heal_type::{synthesize, SpotHealParams, SpotHealType};

/// A fill's window: `c` colour samples a pixel, the hole, the pixels of real colour and the source mask.
#[derive(Clone, Debug)]
pub struct Window<S> {
    pub w: usize,
    pub h: usize,
    pub c: usize,
    pub rgb: Vec<S>,
    pub hole: Vec<bool>,
    pub data: Vec<bool>,
    pub eligibility: Option<Vec<bool>>,
}

impl<S> Window<S> {
    fn sizes(&self) -> [usize; 3] {
        [self.w, self.h, self.c]
    }

    fn permitted(&self) -> &[bool] {
        self.eligibility.as_deref().unwrap_or(&[])
    }

    fn plane<const C: usize>(self) -> Plane<S, C> {
        Plane {
            w: self.w,
            h: self.h,
            rgb: self.rgb,
            hole: self.hole,
            data: self.data,
            eligibility: self.eligibility,
        }
    }
}

/// What a whole synthesis is asked: the type, its parameters, the pixels of real colour under the stroke, the
/// ring, the seed, the distance where the caller has it, whether Content-Aware Fill asks, and the lift.
pub struct Ask<'a> {
    pub kind: SpotHealType,
    pub params: SpotHealParams,
    pub solid: Option<&'a [bool]>,
    pub ring: f32,
    pub seed: u64,
    pub sdf: Option<Vec<f32>>,
    pub fill: bool,
    pub lift: u32,
}

/// The fields a window's searches pass through: every target's offset and distance at each stage, one after another,
/// where each sweep left its streams, and each vote before its samples are rounded.
#[derive(Debug, PartialEq)]
pub struct Trace {
    pub off: Vec<[i32; 2]>,
    pub dist: Vec<f64>,
    pub left: Vec<u64>,
    pub votes: Vec<[f32; 4]>,
}

/// One step of the pyramid: the coarser level's colours, its hole, data and permission, the finer level in its blur, and
/// the finer level's colours with the hole prolongated.
pub struct Step<S> {
    pub coarse: Vec<f32>,
    pub masks: Vec<bool>,
    pub band: Vec<f32>,
    pub rgb: Vec<S>,
}

/// A sample type of the fills.
pub trait Cell: Copy + Sized {
    fn synthesize(
        window: Window<Self>,
        ask: Ask,
        control: &DrJobControl,
    ) -> Result<(Vec<Self>, Vec<u8>), String>;
    /// The coarsest level's start: the exemplar start held to `targets`, or at 0 the onion peel.
    fn start(
        window: Window<Self>,
        sdf: &[f32],
        ring: f32,
        targets: u64,
        control: &DrJobControl,
    ) -> Result<Vec<Self>, String>;
    fn step(window: Window<Self>, control: &DrJobControl) -> Result<Step<Self>, String>;
    /// The field over the window (from one over its half, unless `alone`), searched and voted `searches` times.
    fn trace(
        window: Window<Self>,
        seed: u64,
        searches: u32,
        alone: bool,
        control: &DrJobControl,
    ) -> Result<Trace, String>;
    /// Every pixel's priority and confidence on the exemplar start's front, NaN off it.
    fn front(window: &Window<Self>, filled: &[bool], conf: &[f32]) -> Vec<[f32; 2]>;
}

macro_rules! cells {
    ($sample:ty, $start:ident, $step:ident, $trace:ident, $front:ident) => {
        impl Cell for $sample {
            fn synthesize(
                window: Window<Self>,
                ask: Ask,
                control: &DrJobControl,
            ) -> Result<(Vec<Self>, Vec<u8>), String> {
                let job = JobContext::new(control);
                let caller = if ask.fill {
                    Caller::Fill
                } else {
                    Caller::SpotHeal
                };
                let (solid, ring, seed) = (ask.solid, ask.ring, ask.seed);
                let (kind, params, sdf, lift) = (ask.kind, ask.params, ask.sdf, ask.lift);
                if window.c == 4 {
                    let plane = window.plane::<4>();
                    return synthesize(
                        kind, params, plane, solid, ring, seed, sdf, caller, lift, job,
                    );
                }
                let plane = window.plane::<3>();
                synthesize(
                    kind, params, plane, solid, ring, seed, sdf, caller, lift, job,
                )
            }

            fn start(
                mut window: Window<Self>,
                sdf: &[f32],
                ring: f32,
                targets: u64,
                control: &DrJobControl,
            ) -> Result<Vec<Self>, String> {
                let job = JobContext::new(control);
                let answer = blood::$start(
                    &window.sizes(),
                    &mut window.rgb,
                    &window.hole,
                    &window.data,
                    window.eligibility.as_deref().unwrap_or(&[]),
                    sdf,
                    ring,
                    targets,
                    blood::host(&job),
                );
                blood::finished(answer)?;
                Ok(window.rgb)
            }

            fn step(
                mut window: Window<Self>,
                control: &DrJobControl,
            ) -> Result<Step<Self>, String> {
                let job = JobContext::new(control);
                let n = window.w.div_ceil(2) * window.h.div_ceil(2);
                let mut coarse = vec![0.0; n * window.c];
                let mut masks = vec![false; 3 * n];
                let mut band = vec![0.0; window.rgb.len()];
                let answer = blood::$step(
                    &window.sizes(),
                    &mut window.rgb,
                    &window.hole,
                    &window.data,
                    window.eligibility.as_deref().unwrap_or(&[]),
                    &mut coarse,
                    &mut masks,
                    &mut band,
                    blood::host(&job),
                );
                blood::finished(answer)?;
                Ok(Step {
                    coarse,
                    masks,
                    band,
                    rgb: window.rgb,
                })
            }

            fn trace(
                mut window: Window<Self>,
                seed: u64,
                searches: u32,
                alone: bool,
                control: &DrJobControl,
            ) -> Result<Trace, String> {
                let job = JobContext::new(control);
                // The most targets a window has, at each stage a search logs.
                let targets = (window.w + 6) * (window.h + 6);
                let stages = 2 + 6 * searches as usize;
                let mut trace = Trace {
                    off: vec![[0; 2]; targets * stages],
                    dist: vec![0.0; targets * stages],
                    left: vec![0; stages],
                    votes: vec![[0.0; 4]; window.w * window.h * searches as usize],
                };
                let mut counts = [0; 3];
                let answer = blood::$trace(
                    &window.sizes(),
                    &mut window.rgb,
                    &window.hole,
                    &window.data,
                    seed,
                    searches,
                    alone,
                    &mut trace.off,
                    &mut trace.dist,
                    &mut trace.left,
                    &mut trace.votes,
                    &mut counts,
                    blood::host(&job),
                );
                blood::finished(answer)?;
                trace.off.truncate(counts[0]);
                trace.dist.truncate(counts[0]);
                trace.left.truncate(counts[1]);
                trace.votes.truncate(counts[2]);
                Ok(trace)
            }

            fn front(window: &Window<Self>, filled: &[bool], conf: &[f32]) -> Vec<[f32; 2]> {
                let mut out = vec![[0.0; 2]; filled.len()];
                let sizes = window.sizes();
                blood::$front(&sizes, &window.rgb, &window.hole, filled, conf, &mut out);
                out
            }
        }
    };
}

cells!(
    u8,
    fill_start_u8,
    pyramid_step_u8,
    nnf_trace_u8,
    exemplar_front_u8
);
cells!(
    f32,
    fill_start_f32,
    pyramid_step_f32,
    nnf_trace_f32,
    exemplar_front_f32
);

/// Whether a hole's plane is coarsened, whether it can be, and its coarsest iterations when `searched` levels
/// search.
pub fn schedule(w: usize, h: usize, hole: &[bool], searched: usize) -> (bool, bool, u32) {
    let mut out = [0; 3];
    blood::pyramid_schedule(w, h, hole, searched, &mut out);
    (out[0] != 0, out[1] != 0, out[2])
}

pub fn hole_distance(
    hole: &[bool],
    size: (usize, usize),
    control: &DrJobControl,
) -> Result<Vec<f32>, String> {
    inpaint_em::hole_distance(hole, size.0, size.1, JobContext::new(control))
}

/// The exemplar start's distance of a source patch from a target's (corners `target` and `source`, `data` standing for
/// what is filled), then the variance and the mean squared difference of the repeat of a copy from `used`
/// `shift` away, where it can be judged.
pub fn exemplar_numbers(
    window: &Window<f32>,
    [target, source, used, shift]: [[i64; 2]; 4],
) -> (f64, Option<(f64, f64)>) {
    let (mut out, mut judged) = ([0.0; 3], false);
    blood::exemplar_numbers(
        &window.sizes(),
        &window.rgb,
        &window.hole,
        &window.data,
        window.permitted(),
        &[target, source, used, shift],
        &mut out,
        &mut judged,
    );
    (out[0], judged.then_some((out[1], out[2])))
}

/// Create Texture's trend over `pool`: the means, the two slopes and the centre.
pub fn trend(window: &Window<f32>, pool: &[[i64; 2]]) -> [f64; 14] {
    let mut out = [0.0; 14];
    blood::texture_trend(&window.sizes(), &window.rgb, pool, &mut out);
    out
}

/// Proximity Match's score of the offset `d`, NaN where it is no candidate.
pub fn proximity_score(
    window: &Window<f32>,
    targets: &[[i64; 2]],
    boundary: &[[i64; 2]],
    d: [i64; 2],
) -> f64 {
    let (sizes, mut out) = (window.sizes(), 0.0);
    blood::proximity_score(
        &sizes,
        &window.rgb,
        &window.data,
        targets,
        boundary,
        d[0],
        d[1],
        &mut out,
    );
    out
}

/// A component: its pixels in discovery order and its bounds.
pub type Part = (Vec<u32>, (u32, u32, u32, u32));

/// The covered set's components.
pub fn components(
    covered: &[bool],
    size: (usize, usize),
    control: &DrJobControl,
) -> Result<Vec<Part>, String> {
    let job = JobContext::new(control);
    let parts = crate::doc_heal::components_with_context(covered, size.0, size.1, job)?;
    Ok(parts.into_iter().map(|c| (c.pixels, c.bounds)).collect())
}

pub fn component_bound(
    covered: &[bool],
    size: (usize, usize),
    control: &DrJobControl,
) -> Result<u64, String> {
    crate::doc_heal::component_count_bound(covered, size.0, size.1, JobContext::new(control))
}

pub fn component_bound_bytes(
    coverage: &[u8],
    threshold: u8,
    size: (usize, usize),
    control: &DrJobControl,
) -> Result<u64, String> {
    let job = JobContext::new(control);
    crate::doc_heal::component_count_bound_bytes(coverage, threshold, size.0, size.1, job)
}

/// The coverage, the write weight and the straight source of a window.
pub type WindowPlanes = (Vec<u8>, Vec<u8>, Vec<u8>);

/// A component's three window planes; `window` is its corner and its size.
pub fn window_buffers(
    pixels: Vec<u32>,
    overlay: &[u8],
    canvas_w: usize,
    window: ((u32, u32), (usize, usize)),
    control: &DrJobControl,
) -> Result<WindowPlanes, String> {
    let component = crate::doc_heal::Component {
        pixels,
        bounds: (0, 0, 0, 0),
    };
    let job = JobContext::new(control);
    component.window_buffers(overlay, canvas_w, window.0, window.1, job)
}

/// `doc_select`'s contour offset, and the distance it moves by.
pub fn offset_contour(
    mask: &mut [u8],
    size: (usize, usize),
    offset: f32,
    control: &DrJobControl,
) -> Result<Vec<f32>, String> {
    let job = JobContext::new(control);
    let field = crate::doc_select::signed_distance_field_with_context(mask, size.0, size.1, job)?;
    crate::doc_select::offset_contour_with_context(mask, size.0, size.1, offset, job)?;
    Ok(field)
}

// ----------------------------------------------- the generated pictures --

type Rect = (u32, u32, u32, u32);

pub fn covered_rect(
    coverage: &[u16],
    width: u32,
    control: &DrJobControl,
) -> Result<Option<Rect>, String> {
    crate::remove_model::covered_rect(coverage, width, JobContext::new(control))
}

pub fn model_crop(covered: Rect, canvas: (u32, u32), side: u32) -> Rect {
    crate::remove_model::crop(covered, canvas, side)
}

/// The native mean's context, or, `square`, a model's input with its refusals.
#[allow(clippy::too_many_arguments)]
pub fn native(
    coverage: &[u16],
    width: u32,
    crop: Rect,
    frame: (u32, u32),
    square: bool,
    row: impl FnMut(u32) -> Result<Vec<[f32; 4]>, String>,
    image: &mut [f32],
    mask: &mut [f32],
    control: &DrJobControl,
) -> Result<(bool, f64), String> {
    let job = JobContext::new(control);
    if square {
        let side = frame.0;
        crate::remove_model::native_input(coverage, width, crop, side, row, image, mask, job)?;
        return Ok((true, 1.0));
    }
    let context =
        crate::remove_model::native_mean(coverage, width, crop, frame, row, image, mask, job)?;
    Ok((context.unmasked, context.context_alpha))
}

pub fn check_plane(plane: &[f32], control: &DrJobControl) -> Result<(), String> {
    crate::remove_model::check_plane(plane, JobContext::new(control))
}

pub fn model_fill_at(plane: &[f32], side: u32, crop: Rect, px: u32, py: u32) -> [f64; 3] {
    crate::remove_model::fill_at(plane, side, crop, px, py)
}

pub fn model_composite(c: f64, fill: [f64; 3], under: [f64; 4]) -> [f64; 4] {
    crate::remove_model::composite(c, fill, under)
}

pub fn pick_native(covered: Rect, sizes: &[(u32, u32)]) -> Result<(u32, u32), String> {
    crate::gen_fill::pick_native(covered, sizes)
}

pub fn gen_crop(covered: Rect, canvas: (u32, u32), native: (u32, u32)) -> Rect {
    crate::gen_fill::crop(covered, canvas, native)
}

pub fn encode_native(
    image: &[f32],
    mask: &[f32],
    cells: usize,
    control: &DrJobControl,
) -> Result<(Vec<u8>, Vec<u8>), String> {
    let (mut image_out, mut mask_out) = (vec![0; 4 * cells], vec![0; 4 * cells]);
    let job = JobContext::new(control);
    crate::gen_fill::encode_native(image, mask, cells, &mut image_out, &mut mask_out, job)?;
    Ok((image_out, mask_out))
}

pub fn gen_fill_row(
    result: &[u8],
    size: (u32, u32),
    crop: Rect,
    at: (u32, u32),
    count: usize,
) -> Vec<[f64; 3]> {
    let mut out = vec![[0.0; 3]; count];
    crate::gen_fill::fill_row(result, size, crop, at, &mut out);
    out
}

pub fn png_size(png: &[u8]) -> Option<(u32, u32)> {
    crate::gen_variations::png_size(png)
}

pub fn nonzero_rect(size: (u32, u32), set: impl Fn(usize) -> bool) -> Option<Rect> {
    crate::layer_rect::nonzero_rect(size, set)
}

/// A mask of the Align with Layer box: its samples above zero, its sizes, its corner, its outside coverage and whether
/// it is on.
pub struct AlignMask<'a> {
    pub covered: &'a dyn Fn(usize) -> bool,
    pub samples: u64,
    pub dimensions: (u32, u32),
    pub offset: (i32, i32),
    pub outside: u8,
    pub enabled: bool,
}

pub fn align_box(canvas: (u32, u32), mask: Option<AlignMask>) -> [i32; 4] {
    let mask = mask.map(|m| crate::fill_align_box::MaskCoverage {
        covered: m.covered,
        samples: m.samples,
        dimensions: m.dimensions,
        offset: m.offset,
        outside: m.outside,
        enabled: m.enabled,
    });
    crate::fill_align_box::align_box(canvas, mask)
}
