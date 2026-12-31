//! The Remove tool's model engine (M3a): the pixel math around a local
//! inpainting model that runs on a square crop at its native size. The
//! adapters (`doc_remove_model`) read the plate and the layer; the host runs
//! the model between the two halves:
//!
//! 1. INPUT. The crop around the stroke ([`crop`]), the native mask (a cell
//!    is 1 when any canvas pixel its footprint touches is covered) and the
//!    native image (the exact area-weighted mean of the plate over the cell's
//!    footprint, premultiplied and divided by the mean alpha) — [`native_input`]
//!    over [`native_mean`], which Generative Fill (`gen_fill`) shares at a
//!    non-square native size.
//! 2. APPLY. The fill read back from the model's plane at each covered
//!    canvas pixel ([`fill_at`]) and composited over the layer by the
//!    coverage ([`composite`]).
//!
//! Every value is display-encoded RGB in 0…1, the plate's own encoding: the
//! model was trained on encoded photographs, and the composite is the paint
//! tools' coverage mix, which works in the layer's encoding.
//!
//! The pixel math is `blood/remove_model.blood`'s; here are the sizes, the refusals and the plan.

use std::cell::RefCell;

use crate::blood;
use crate::blood_host::{Hosted, PlateRows};
use crate::job_control::JobContext;

/// The model's native side the host may ask for: 64 is the smallest crop a
/// convolutional inpainter still has context in, 1024 twice MI-GAN's 512 so
/// a larger model needs no new export.
pub(crate) const SIDES: std::ops::RangeInclusive<u32> = 64..=1024;
/// The refusal of a hole with no context around it: over
/// a transparent surround the model would paint an opaque blob from nothing.
pub(crate) const NOTHING_TO_SAMPLE: &str =
    "there is nothing to sample from: every pixel around the stroke is transparent.";
/// The refusal of a hole that covers every cell of the crop (a Select All
/// hole, or a stroke wider than the canvas): the model would invent the whole
/// crop from no context, and the transparency sentence would name a cause
/// that is not there.
pub(crate) const NO_CONTEXT: &str =
    "the hole covers the whole crop: there is no picture around it to fill from";
/// The refusal of a coverage with no sample above 0.
pub(crate) const NO_COVERAGE: &str = "the stroke covers no pixel of the picture";
/// The refusal of a model plane holding a NaN or an infinity.
pub(crate) const NOT_FINITE: &str = "remove model output is not finite";

/// `side` inside [`SIDES`], else the refusal.
pub(crate) fn check_side(side: u32) -> Result<(), String> {
    if SIDES.contains(&side) {
        Ok(())
    } else {
        Err(format!(
            "remove model side must be {}…{}",
            SIDES.start(),
            SIDES.end()
        ))
    }
}

/// A canvas rect `(x, y, w, h)`.
pub(crate) type Rect = (u32, u32, u32, u32);

/// The bounding box of the samples of `coverage` (a `width`-wide canvas)
/// above 0; `None` when there is none. Polls `job` every few thousand
/// samples.
pub(crate) fn covered_rect(
    coverage: &[u16],
    width: u32,
    job: JobContext<'_>,
) -> Result<Option<Rect>, String> {
    let (mut rect, mut found) = ([[0; 4]], false);
    let job = blood::host(&job);
    blood::finished(blood::covered_rect(
        coverage, width, &mut rect, &mut found, job,
    ))?;
    Ok(found.then_some(rect[0].into()))
}

/// The square crop the model runs on, around the covered rect `covered` on a
/// `canvas`: `s = max(side, ⌈2·L⌉)` with `L` the rect's longer side, so the
/// hole fills at most half the crop's width and the model sees at least as
/// much context as hole; clipped to the canvas and centred on the rect,
/// slid inside the canvas. Because `s ≥ L` and the slide is clamped, the
/// crop always contains the covered rect. A canvas smaller than `side` is
/// the whole canvas, resampled UP to the native size.
pub(crate) fn crop(covered: Rect, canvas: (u32, u32), side: u32) -> Rect {
    let mut out = [[0; 4]];
    blood::model_crop(&[covered.into()], &[canvas.0, canvas.1], side, &mut out);
    out[0].into()
}

/// The kernel's own working set on a `width` × `height` canvas for a model
/// of native `side`, writing `bytes_per_pixel` bytes a layer pixel (4 byte,
/// 8 u16), beside the plate (the adapters add it):
///
/// - the three native planes the host keeps live across the job: image
///   `3·side²` f32, mask `side²` f32 and the model's plane `3·side²` f32 —
///   28 bytes a cell;
/// - [`native_input`]'s accumulator, four f64 per cell, and its mask flags —
///   33 bytes a cell;
/// - the write-back: the covered rect read off the layer and the tiles
///   rewritten from it, each at most the canvas at `bytes_per_pixel` since
///   the plan sees no coverage;
/// - `new_layer`: the canvas-sized layer the fill lands on, one more canvas
///   at `bytes_per_pixel`.
///
/// The crop's own rows (one row of the plate at a time) and the per-axis
/// footprint tables are O(width + height + side) and ride in the 1 KiB
/// per-side slack below.
pub(crate) fn scratch_bytes(
    width: u32,
    height: u32,
    side: u32,
    bytes_per_pixel: u64,
    new_layer: bool,
) -> u64 {
    let cells = u64::from(side) * u64::from(side);
    let n = u64::from(width) * u64::from(height);
    let bpp = bytes_per_pixel;
    let planes = 28 * cells;
    let accumulate = 33 * cells;
    let write_back = 2 * n * bpp;
    let layer = if new_layer { n * bpp } else { 0 };
    let slack = 1024 * (u64::from(side) + u64::from(width) + u64::from(height));
    planes + accumulate + write_back + layer + slack
}

/// What [`native_mean`] found around the hole: `unmasked` when some cell is
/// left at 0 in the mask, and `context_alpha`, the plate's summed alpha
/// weight over those cells.
pub(crate) struct NativeContext {
    pub unmasked: bool,
    pub context_alpha: f64,
}

/// The native input of a `side`² model over `crop` on a canvas `width`
/// wide: [`native_mean`] at `(side, side)`, refusing a hole with no context.
/// `Err(NO_CONTEXT)` when the mask leaves no cell at 0, and
/// `Err(NOTHING_TO_SAMPLE)` when the plate's alpha sums to 0 over every cell
/// it does leave at 0: either way the model would invent the whole crop from
/// no context.
#[allow(clippy::too_many_arguments)]
pub(crate) fn native_input(
    coverage: &[u16],
    width: u32,
    crop: Rect,
    side: u32,
    row: impl FnMut(u32) -> Result<Vec<[f32; 4]>, String>,
    image_out: &mut [f32],
    mask_out: &mut [f32],
    job: JobContext<'_>,
) -> Result<(), String> {
    let cells = side as usize * side as usize;
    if image_out.len() != 3 * cells || mask_out.len() != cells || crop.2 == 0 || crop.3 == 0 {
        return Err("invalid remove model input buffers".into());
    }
    let context = native_mean(
        coverage,
        width,
        crop,
        (side, side),
        row,
        image_out,
        mask_out,
        job,
    )
    .map_err(|e| {
        if e == ROW_LENGTH {
            "remove model plate row has the wrong length".to_string()
        } else {
            e
        }
    })?;
    if !context.unmasked {
        return Err(NO_CONTEXT.into());
    }
    if context.context_alpha <= 0.0 {
        return Err(NOTHING_TO_SAMPLE.into());
    }
    Ok(())
}

/// [`native_mean`]'s refusal of a plate row that is not `crop.2` samples.
const ROW_LENGTH: &str = "native plate row has the wrong length";

/// The native mean of the plate over `crop` on a canvas `width` wide, at a
/// `native = (nw, nh)` frame: `mask_out` (`nw·nh`, row-major, 1.0 where any
/// canvas pixel the cell's footprint touches has coverage above 0) and
/// `image_out` (`3·nw·nh`, channel-major R, G, B, row-major each: the exact
/// area-weighted mean of the plate over the cell's fractional footprint,
/// premultiplied and divided by the mean alpha, 0 where the alpha sums to 0).
///
/// `row(r)` answers the plate's straight unit samples of crop row `r` (canvas
/// row `crop.1 + r`), `crop.2` of them, so the plate is read one row at a
/// time whatever its depth.
///
/// Separable: each row is reduced across into one value per cell column,
/// then added down into the cells whose footprint holds the row with the
/// row's vertical weight (`blood/remove_model.blood`). The caller decides what a hole with no context
/// means from the answered [`NativeContext`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn native_mean(
    coverage: &[u16],
    width: u32,
    crop: Rect,
    native: (u32, u32),
    row: impl FnMut(u32) -> Result<Vec<[f32; 4]>, String>,
    image_out: &mut [f32],
    mask_out: &mut [f32],
    job: JobContext<'_>,
) -> Result<NativeContext, String> {
    let (nw, nh) = native;
    let cells = nw as usize * nh as usize;
    if image_out.len() != 3 * cells || mask_out.len() != cells || crop.2 == 0 || crop.3 == 0 {
        return Err("invalid native input buffers".into());
    }
    let row = RefCell::new(row);
    let rows = |r: u32, out: &mut [[f32; 4]]| -> Result<(), String> {
        let samples = (row.borrow_mut())(r)?;
        if samples.len() != out.len() {
            return Err(ROW_LENGTH.into());
        }
        out.copy_from_slice(&samples);
        Ok(())
    };
    let host = Hosted::<PlateRows>::new(&rows);
    let (mut unmasked, mut context_alpha) = (false, 0.0);
    let answer = blood::native_mean(
        coverage,
        width,
        &[crop.into()],
        &[nw, nh],
        host.context(),
        image_out,
        mask_out,
        &mut unmasked,
        &mut context_alpha,
        blood::host(&job),
    );
    host.settle(answer)?;
    Ok(NativeContext {
        unmasked,
        context_alpha,
    })
}

/// `Err(NOT_FINITE)` when any sample of `plane` is a NaN or an infinity.
pub(crate) fn check_plane(plane: &[f32], job: JobContext<'_>) -> Result<(), String> {
    let mut finite = false;
    let answer = blood::plane_finite(plane, &mut finite, blood::host(&job));
    blood::finished(answer)?;
    if finite {
        Ok(())
    } else {
        Err(NOT_FINITE.into())
    }
}

/// The model's fill at canvas pixel `(px, py)`: its `side`² channel-major
/// `plane` read as opaque `[r, g, b, 1]` with `sampling_radial`'s exact read
/// (bilinear, the pixel centre mapped into the crop's native frame),
/// clamped to 0…1. Bilinear, not the cell the pixel falls in: when the crop
/// is resampled down to the native size a nearest read would print the
/// cells as blocks across the hole.
pub(crate) fn fill_at(plane: &[f32], side: u32, crop: Rect, px: u32, py: u32) -> [f64; 3] {
    let mut out = [0.0; 3];
    blood::model_fill_at(plane, side, &[crop.into()], px, py, &mut out);
    out
}

/// The fill `fill` laid over the straight unit pixel `under` at coverage
/// `c` (0 < c ≤ 1): `A = c + (1 − c)·a0`, `RGB = (c·f + (1 − c)·a0·rgb0)/A` —
/// source-over of the fill at alpha `c`, so a fully covered pixel becomes the
/// opaque fill and a soft edge mixes into what was there. On a new layer
/// (`under` transparent) it is the fill at alpha `c`.
pub(crate) fn composite(c: f64, fill: [f64; 3], under: [f64; 4]) -> [f64; 4] {
    let mut out = [0.0; 4];
    blood::model_composite(c, &fill, &under, &mut out);
    out
}
