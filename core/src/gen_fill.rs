//! Generative Fill's compositing kernel (M3b): the pixel math around a
//! cloud image-edit provider that answers a picture at one of its native
//! sizes. The adapters (`doc_gen_fill`) read the plate and build the layer;
//! the host sends the request between the two halves:
//!
//! 1. FRAME. The native size whose aspect is nearest the covered rect's
//!    ([`pick_native`]) and the crop around the rect at that aspect
//!    ([`crop`]).
//! 2. INPUT. The crop resampled to the native size by
//!    `remove_model::native_mean` (the exact area-weighted mean, and a cell
//!    is in the hole when any covered pixel lies in its footprint), then
//!    encoded as the two RGBA8 pictures the provider takes ([`encode_native`]):
//!    the image is transparent on the hole, so an API that reads its edit
//!    area from the image's alpha (OpenAI's GPT Image) generates there.
//! 3. APPLY. The provider's picture read back at each pixel of the covered
//!    rect ([`fill_row`]), opaque; the selection's own coverage becomes the
//!    new layer's mask, so nothing outside it changes.
//!
//! Generative Expand reuses all three steps: its coverage is
//! [`transparency_coverage`] of the composite's alpha, so the hole is the
//! area Canvas Size added and the frame, input and apply are Fill's.
//!
//! Every value stays in the document's encoding: the provider sees and
//! answers display-encoded pictures, so there is no colour conversion either
//! way.
//!
//! The pixel math is `blood/gen_fill.blood`'s; here are the sizes, the refusals and the plan.

use std::ops::RangeInclusive;

use crate::blood;
use crate::job_control::JobContext;
use crate::remove_model::Rect;

/// The native sides a provider may declare: 64 is the smallest picture an
/// image model still has context in, 2048 the largest side any provider the
/// ADR surveys answers.
pub(crate) const NATIVE_SIDES: RangeInclusive<u32> = 64..=2048;
/// The sides of a provider's answer the apply accepts: it is resampled onto
/// the crop whatever its size, so any picture up to twice the largest native
/// side reads back.
pub(crate) const RESULT_SIDES: RangeInclusive<u32> = 1..=4096;

/// `native` inside [`NATIVE_SIDES`] on both axes, else the refusal.
pub(crate) fn check_native(native: (u32, u32)) -> Result<(), String> {
    if NATIVE_SIDES.contains(&native.0) && NATIVE_SIDES.contains(&native.1) {
        Ok(())
    } else {
        Err(format!(
            "generative fill native size must be {}…{} on each side",
            NATIVE_SIDES.start(),
            NATIVE_SIDES.end()
        ))
    }
}

/// The native size among `sizes` whose aspect ratio is nearest `covered`'s:
/// least `|ln(aspect(size) / aspect(covered))|`, the first winning a tie, so
/// a wide rect is sent wide and a tall one tall. `Err` for no size or a size
/// outside [`NATIVE_SIDES`].
pub(crate) fn pick_native(covered: Rect, sizes: &[(u32, u32)]) -> Result<(u32, u32), String> {
    if sizes.is_empty() {
        return Err("generative fill needs at least one native size".into());
    }
    for &size in sizes {
        check_native(size)?;
    }
    let pairs: Vec<[u32; 2]> = sizes.iter().map(|&size| size.into()).collect();
    let mut best = 0;
    blood::pick_native(&[covered.into()], &pairs, &mut best);
    Ok(sizes[best])
}

/// The crop sent at `native` around `covered` on a `canvas`: `k = max(1,
/// 2w/nw, 2h/nh)`, the scale that makes the crop at least twice the rect on
/// each axis (so the provider sees at least as much context as hole); then
/// `k' = max(w/nw, h/nh, min(k, W/nw, H/nh))`, the largest scale at or under
/// `k` that the canvas holds on both axes, but never one that no longer
/// covers the rect; `cw = min(W, ⌈k'·nw⌉)`, `ch = min(H, ⌈k'·nh⌉)`, centred
/// on the rect and slid inside the canvas (`remove_model::crop`'s rule).
/// Shrinking the scale rather than clipping one axis keeps the crop at the
/// native aspect, so the provider's picture is not stretched back onto it
/// (a tall rect against a short canvas, Generative Expand's frame); only a
/// rect wider (or taller) than the canvas allows at that aspect forces a
/// clip. `k' ≥ w/nw` and `k' ≥ h/nh` give `cw ≥ w` and `ch ≥ h`, and the
/// slide is clamped, so the crop always contains the rect and never leaves
/// the canvas (the GVAR reader requires `inside(crop, raster)`). A crop
/// smaller than the native size (`k = 1` on a small hole) is resampled UP.
pub(crate) fn crop(covered: Rect, canvas: (u32, u32), native: (u32, u32)) -> Rect {
    let mut out = [[0; 4]];
    let (canvas, native) = ([canvas.0, canvas.1], [native.0, native.1]);
    blood::gen_crop(&[covered.into()], &canvas, &native, &mut out);
    out[0].into()
}

/// Generative Expand's coverage of a pixel whose composite alpha is `alpha`
/// (u16, a byte alpha × 257): `65535 − α`, so a pixel the picture leaves
/// fully transparent is wholly in the hole, an opaque one wholly kept, and an
/// anti-aliased edge partly both. The new layer's mask is this coverage, so
/// the composite over an opaque pixel is the picture unchanged.
pub(crate) fn transparency_coverage(alpha: u16) -> u16 {
    u16::MAX - alpha
}

/// The two pictures the provider takes, from `native_mean`'s planes over
/// `cells` cells (`image` channel-major `3·cells`, `mask` `cells`):
/// `image_out` RGBA8 (the mean RGB rounded to bytes, alpha 0 on a hole cell
/// and 255 on a kept cell) and `mask_out` RGBA8, where a hole cell is
/// (255, 255, 255, 0) — the transparent pixels an image-edit API fills — and
/// a kept cell (0, 0, 0, 255). The image's alpha follows the hole because
/// GPT Image masking is prompt-based and reads transparent image pixels as
/// the edit area too: an opaque black Expand border came back black. The RGB
/// stays the mean, for a provider that is sent the image opaque. Polls `job`
/// every few thousand cells.
pub(crate) fn encode_native(
    image: &[f32],
    mask: &[f32],
    cells: usize,
    image_out: &mut [u8],
    mask_out: &mut [u8],
    job: JobContext<'_>,
) -> Result<(), String> {
    if image.len() != 3 * cells
        || mask.len() != cells
        || image_out.len() != 4 * cells
        || mask_out.len() != 4 * cells
    {
        return Err("invalid generative fill input buffers".into());
    }
    let job = blood::host(&job);
    blood::finished(blood::encode_native(image, mask, image_out, mask_out, job))
}

/// The provider's fill at the canvas pixels from `(x, y)` along its row, one for each of `out`: its
/// straight RGBA8 `result` of `size` read as opaque with `sampling_radial`'s exact read (bilinear,
/// each pixel centre mapped into the crop's frame at the result's size), in 0…1. A provider may answer
/// a size other than the one asked for, so the frame is the result's own.
pub(crate) fn fill_row(
    result: &[u8],
    size: (u32, u32),
    crop: Rect,
    (x, y): (u32, u32),
    out: &mut [[f64; 3]],
) {
    blood::gen_fill_row(result, &[size.0, size.1], &[crop.into()], x, y, out);
}

/// The kernel's own working set on a `width` × `height` canvas at `native`,
/// writing `bytes_per_pixel` bytes a layer pixel (4 byte, 8 u16) and
/// `mask_bytes` a mask sample (1 byte, 2 u16), beside the plate (the
/// adapters add it):
///
/// - `native_mean`'s planes, image `3·cells` f32 and mask `cells` f32 — 16
///   bytes a cell;
/// - its accumulator, four f64 per cell, and its mask flags — 33 bytes a cell;
/// - the two RGBA8 pictures `encode_native` writes — 8 bytes a cell;
/// - the new canvas-sized layer at `bytes_per_pixel` and its mask at
///   `mask_bytes`;
/// - per stored variation (`variations`), its PNG
///   (`drdc_save_plan::byte_png_bound` at the native size, the master
///   bound) and its decoded RGBA8 copy, `4·cells`.
///
/// The crop's own rows and the per-axis footprint tables are O(width +
/// height + nw + nh) and ride in the 1 KiB per-side slack.
pub(crate) fn scratch_bytes(
    width: u32,
    height: u32,
    native: (u32, u32),
    bytes_per_pixel: u64,
    mask_bytes: u64,
    variations: u64,
) -> u64 {
    let cells = u64::from(native.0) * u64::from(native.1);
    let n = u64::from(width) * u64::from(height);
    let planes = 16 * cells;
    let accumulate = 33 * cells;
    let outputs = 8 * cells;
    let layer = n.saturating_mul(bytes_per_pixel);
    let mask = n.saturating_mul(mask_bytes);
    let slack =
        1024 * (u64::from(native.0) + u64::from(native.1) + u64::from(width) + u64::from(height));
    let stored = crate::drdc_save_plan::byte_png_bound(native, 4)
        .unwrap_or(u64::MAX)
        .saturating_add(4 * cells)
        .saturating_mul(variations);
    (planes + accumulate + outputs + layer + mask + slack).saturating_add(stored)
}
