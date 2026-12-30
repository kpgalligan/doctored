//! The Smudge brush: the stroke drags the picture along its path.
//!
//! The walk runs over a premultiplied f32 FIELD covering the stroke's
//! footprint (`brush_coverage::footprint`). Dab 0 only anchors. The move from
//! dab `k − 1` to dab `k`, `δ = p_k − p_{k−1}`, is walked in `m = max(1,
//! ⌈|δ|⌉)` SUB-STEPS of `s = δ/m`, at most one pixel each, and sub-step `j` of
//! `1..=m` uses the dab `d_{k−1} + ((d_k − d_{k−1})·j)/m` (centre, diameter and
//! opacity; the product is taken before the division, so an integer move lands
//! on exact steps). Every pixel `q` of that dab's clipped box becomes
//!
//! ```text
//! old + a·(S(q − s) − old),   a = min(1, strength · coverage · opacity · weight(q))
//! ```
//!
//! with `S` a bilinear read of the field as the sub-step found it (positions
//! clamped to the field), `coverage` the dab's own (`BrushRequest::
//! dab_coverage`, classified for a hard tip exactly as the stroke rasterizer
//! classifies it) and `weight` the caller's selection. Each sub-step is staged
//! and then written, so a pixel never reads a neighbour the same sub-step has
//! already moved.
//!
//! WHY SUB-STEPS, AND WHY THE SAME `a` AT EACH. Moving the picture by a whole
//! Spacing step per dab leaves discrete copies with gaps between them. Walked a
//! pixel at a time with the same `a`, a pixel carries a fraction `a` of what
//! arrives at every sub-step, so its mean carry over the move is `a·δ`: the
//! smear is continuous, and the result depends on the path, not on how many
//! dabs the host laid along it (a straight move as 2 dabs 12 px apart and as
//! 13 dabs 1 px apart is the same 12 sub-steps). The per-sub-step amount
//! `a^(1/m)` would carry far more than the per-dab amount asks for (at
//! strength 0.5 over 12 sub-steps, a mean 11.3 of 12 px against 6).
//!
//! WORK. [`smudge_work`] first takes `BrushRequest::plan`'s refusals, then
//! bounds `Σ m` by `MAX_SMUDGE_WORK` before any sub-step is visited (a far move
//! is refused without being walked), then charges every sub-step
//! `dab_work + 1` — `plan`'s own per-dab charge, so a hard tip pays for its
//! classifier and band, not 64 samples a pixel — and refuses in its own
//! sentence above `MAX_SMUDGE_WORK` (256 million: the 8-bit stroke runs
//! synchronously on the canvas's final tick, so Smudge does not share the
//! brush job's 2 billion). The adapters call it before allocating.
//!
//! The walk and its charge are Blood's (`blood/retouch_smudge.blood`); the refusals and the stage are here.
use crate::blood;
use crate::brush_coverage::{BrushRequest, MAX_SMUDGE_WORK};
use crate::job_control::{JobContext, CANCELLED};
use crate::precision_image::reserved_vec;

const WORK_REFUSAL: &str =
    "smudge stroke exceeds 256 million work units; use a shorter stroke or a smaller brush";

/// The work units of [`smudge`] over a `dimensions` plane, refused before
/// anything is walked or allocated (module doc, WORK).
pub(crate) fn smudge_work(
    request: &BrushRequest,
    dimensions: (u32, u32),
    dabs: &[f64],
) -> Result<u64, String> {
    request.plan(dimensions, dabs)?;
    let mut work = 0;
    let (request, (w, h)) = (std::slice::from_ref(request), dimensions);
    if blood::smudge_work(request, w, h, dabs, MAX_SMUDGE_WORK, &mut work) != blood::DONE {
        return Err(WORK_REFUSAL.into());
    }
    Ok(work)
}

/// A bound on the pixels of the stage [`smudge`] holds beside the field: the
/// largest sub-step box. A sub-step's diameter lies between its two dabs', so
/// its box is at most `(⌈d_max⌉ + 2)²`, and never more than the field.
pub(crate) fn smudge_stage_pixels(field_pixels: u64, dabs: &[f64]) -> u64 {
    let mut out = 0;
    blood::smudge_stage_pixels(field_pixels, dabs, &mut out);
    out
}

/// The selection a stroke is confined by: canvas-sized coverage of either depth (empty for none),
/// the canvas's size and the smudged plane's offset on it. A plane pixel weighs its sample in
/// [0, 1], 0 outside the canvas, and 1 without a selection.
pub struct Selection<'a> {
    pub samples: Samples<'a>,
    pub offset: (i32, i32),
    pub canvas: (u32, u32),
}

pub enum Samples<'a> {
    Bytes(&'a [u8]),
    Wide(&'a [u16]),
}

/// Smudges `field` — premultiplied samples over `rect = [x0, y0, x1, y1)` of a
/// plane, row-major — along `dabs` (packed x / y / diameter / opacity, in that
/// plane's coordinates) at `strength` in [0, 1], weighed by `selection`.
/// Sub-step boxes are
/// clipped to `rect`; nothing outside it is read or written. The caller has
/// admitted the stroke through [`smudge_work`] and quantizes the field once
/// when this returns.
pub(crate) fn smudge(
    field: &mut [[f32; 4]],
    rect: [usize; 4],
    request: &BrushRequest,
    dabs: &[f64],
    strength: f64,
    selection: &Selection<'_>,
    job: JobContext<'_>,
) -> Result<(), String> {
    if u32::try_from(rect[2].max(rect[3])).is_err() {
        return Err("smudge field exceeds the supported range".into());
    }
    let pixels = smudge_stage_pixels(field.len() as u64, dabs) as usize;
    let mut stage: Vec<[f32; 4]> = reserved_vec(pixels)?;
    stage.resize(pixels, [0.0; 4]);
    let (bytes, wide): (&[u8], &[u16]) = match selection.samples {
        Samples::Bytes(bytes) => (bytes, &[]),
        Samples::Wide(wide) => (&[], wide),
    };
    let answer = blood::smudge(
        field,
        &mut stage,
        &rect,
        std::slice::from_ref(request),
        dabs,
        strength,
        bytes,
        wide,
        &[selection.offset.0.into(), selection.offset.1.into()],
        &[selection.canvas.0, selection.canvas.1],
        blood::host(&job),
    );
    if answer == blood::CANCELLED {
        return Err(CANCELLED.into());
    }
    Ok(())
}
