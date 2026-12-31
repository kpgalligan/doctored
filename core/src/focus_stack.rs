//! Focus stacking's pixel math (Edit ▸ Auto-Blend Layers ▸ Stack Images):
//! which frame is sharpest at each canvas pixel ([`winners`]) and the
//! Laplacian-pyramid blend of the frames through that choice ([`blend`]).
//!
//! Free functions over one canvas rectangle. A frame is only ever a row
//! reader ([`ReadRow`]): nothing here holds a frame, so the working set does
//! not grow with the frame count, and the adapters (`doc_auto_blend`,
//! `precision_auto_blend`) decide what a sample is (a byte or u16 code over
//! its range, or a float document's retouch code).
//!
//! # The sharpness score
//!
//! Luma is the caller's `luma` weights over R, G and B (Rec. 709 on an RGB
//! document; a Lab document's L\* alone, `lab_stack::LIGHTNESS_LUMA`).
//! Per frame: luma, minus its alpha-weighted box mean, squared, box-mean
//! smoothed (again alpha-weighted), times the pixel's own alpha. That is run
//! at two radii and summed. The alpha weighting is what keeps the edge
//! between picture and transparency from counting as detail: a transparent
//! pixel's RGB never enters a mean, so a frame is not "sharp" along its own
//! outline or around a hole. A pixel a frame does not cover (alpha 0) can
//! never be won by it, whatever the score.
//!
//! The labels then take one majority vote over a box, so a pixel takes the
//! label most of its neighbourhood chose (a tie keeps its own), restricted to
//! frames that cover it. Every box sum is `sampling_box::BoxRows`, the one
//! sliding box sum.
//!
//! # The blend
//!
//! One member and one colour channel at a time: the member's channel is
//! reduced level by level (`sampling::resize_fields`, the one field resize,
//! both ways), each Laplacian level is weighted by the same level of the
//! member's 0/1 mask and added to the channel's accumulator pyramid, and the
//! accumulator is collapsed into the output. Where a frame is transparent its
//! sample is first mixed toward the hard composite (the winner's colour) by
//! `1 − alpha`, so the hidden RGB of a transparent pixel never enters.
//!
//! # Working set, in bytes per canvas pixel
//!
//! `winners`: the label plane (1), the running best score (4) and one frame's
//! fine-band score (4), 9 in all, plus the rings of four `BoxRows` and a
//! luma/alpha delay. `blend`: the output (16), the labels it borrows (1), the
//! channel's accumulator pyramid (4 × 4/3), the member's level and the next
//! one (4 + 1), the member's mask level (4), the expanded next level (4) and
//! `resize_fields`' own intermediate (2), 37.4 in all, plus one row.
//! [`WINNERS_BYTES_PER_PIXEL`] and [`BLEND_BYTES_PER_PIXEL`] are what the
//! plans charge instead: each is set by the admission drive's measurement of
//! the whole edit (see each constant).
//!
//! The kernel is Blood's (`blood/focus_stack.blood`), which has its constants; the planes and rings
//! are allocated here.

use crate::blood;
use crate::blood_host::{Frames, Hosted};
use crate::job_control::JobContext;
use crate::precision_image::filled;
use crate::sampling_box::BoxRows;

/// The label of a pixel no frame covers.
pub(crate) const NO_WINNER: u8 = u8::MAX;

/// A label is one byte and [`NO_WINNER`] takes its last value.
pub(crate) const MAX_FRAMES: usize = 255;

/// `(frame, canvas row y, out)`: one canvas row of straight RGBA, alpha
/// 0…1, zeros outside the frame's rect.
pub(crate) type ReadRow<'a> = &'a Frames<'a>;

/// What [`winners_plan`] charges per canvas pixel. The live planes are 9
/// bytes (module doc), and that is what the footprint reads while the frames
/// are scored. The constant is 35 because, when no blend follows, it and the
/// adapters' mask planes are the whole plan of the edit, and the admission
/// drive holds that plan to 1.25 times the peak of the whole call. That peak
/// is not inside [`winners`], whose planes are the same 9 bytes at every
/// depth: it reads 16 to 24 bytes a pixel over the masks, and in the 8-bit
/// case, sampled every 20 ms, it comes after [`winners`] has returned, while
/// the masks are set and the edited document's display is prepared. A plan
/// that blends takes the larger of the two charges, which is
/// [`BLEND_BYTES_PER_PIXEL`]'s. A miss in the drive raises this constant.
///
/// MEASUREMENT (the drive and the conditions of the record below, with
/// `seamless` off, so the call scores the frames and sets the masks; read
/// with this constant at 35, after all three cases missed at 12, at 0.723,
/// 0.706 and 0.836 ×):
///   8-bit, eight 6000 × 4000 layers: plan 1,038,600,000; E 673,268,192 /
///     673,120,736 / 673,497,568; 1.542 ×
///   16-bit, eight 6000 × 4000 layers: plan 1,230,600,000; E 961,495,736 /
///     961,413,816 / 961,495,736; 1.280 ×
///   float, four 4032 × 3024 layers: plan 526,788,864; E 294,568,104 /
///     294,715,560 / 294,486,184; 1.787 ×
/// E is 28.1, 40.1 and 24.2 bytes a pixel, of which the mask planes are 8,
/// 16 and 8. 34 is the least constant that holds 1.25 in the 16-bit case
/// (1.255 ×); 35 leaves it more than a run's spread. Since the adapters
/// charge each mask plane at 5/4 (`doc_auto_blend::mask_charge`) the three
/// plans above read 1,086,600,000, 1,326,600,000 and 551,174,400 by
/// arithmetic (1.613, 1.380 and 1.870 ×).
///
/// A mask plane carries its own quarter, and this constant is at least 1.25
/// times the rest of the peak, so the plan holds 1.25 × at any frame count.
/// Measured at 32 frames (the same drive, 2000 × 1500 jpeg8 layers, case
/// `masks-16-32x`): plan 346,240,000; E 265,830,640 / 265,535,728 /
/// 265,896,176; 1.302 ×, E 88.6 bytes a pixel of which the masks are 64.
///
/// Auto-Blend's Panorama with `seamless` off charges this constant too
/// (`doc_auto_blend::kernel_plan`). MEASUREMENT (2026-10-16,
/// the same drive's `panorama-masks-` cases: four 6000 × 4000 jpeg8 frames
/// stepped 4400 px along a 19200 × 4000 strip; baseline twins E ≤ 16,384):
///   8-bit: plan 3,093,120,000; E 1,940,686,192 / 1,940,768,160 /
///     1,940,669,832; 1.594 ×
///   16-bit: plan 3,477,120,000; E 1,806,386,328 / 2,459,059,952 /
///     1,806,320,816; 1.414 ×
/// E is 25.3 and 32.0 bytes a canvas pixel, of which the masks are 4 and 8:
/// the constant holds, unchanged.
const WINNERS_BYTES_PER_PIXEL: u64 = 35;

/// What [`blend_plan`] charges per canvas pixel. The live planes are 37.4
/// bytes (module doc); the constant is 48 so the plan holds a 1.25 margin
/// over the measured peak with the adapters' new mask planes beside it. A
/// miss in the drive below raises this constant.
///
/// MEASUREMENT (`scripts/auto-blend-admission/measure.py`, a Release
/// app, a fresh process per case at an 8 GiB working limit,
/// `MallocLargeCache=0`, three runs; E is the interval's peak phys_footprint
/// over its start around one `auto_blend_layers` call with `seamless` on,
/// the reusable caches evicted first, each layer blurred everywhere but its
/// own strip so every frame is a member of the blend; every baseline twin
/// read E ≤ 28,262,424):
///   8-bit, eight 6000 × 4000 layers: plan 1,440,096,000; E 1,087,980,264 /
///     1,087,718,120 / 853,148,176; 1.324 ×
///   16-bit, eight 6000 × 4000 layers: plan 1,728,096,000; E 1,279,443,832 /
///     1,279,689,592 / 1,279,689,616; 1.350 ×
///   float, four 4032 × 3024 layers: plan 877,943,808; E 552,681,808 /
///     552,730,960 / 552,665,424; 1.588 ×
/// E is the kernel's 37.3 bytes a pixel plus the mask planes (8, 16 and 8
/// bytes a pixel in the three cases) to within 0.1%: the peak is inside
/// [`blend`], and the publication after it stays under it. Since the adapters
/// charge each mask plane at 5/4 (`doc_auto_blend::mask_charge`) those plans
/// read 1,488,096,000, 1,824,096,000 and 902,329,344 by arithmetic (1.368,
/// 1.425 and 1.632 ×).
///
/// A mask plane carries its own quarter and this constant is above 1.25
/// times the kernel's 37.3, so the plan holds 1.25 × at any frame count, where
/// a plane charged only its own bytes let it fall under past 21 frames at 8
/// bits, 18 at 16 and 34 at float. Measured at 32 frames (the same drive,
/// 2000 × 1500 jpeg8 layers, the float stack the scene and 32 of them):
///   8-bit `blend-8-32x`: plan 276,032,000; E 208,945,344 / 208,994,496 /
///     196,755,672; 1.321 ×
///   16-bit `blend-16-32x`: plan 408,032,000; E 305,332,488 / 305,234,184 /
///     305,234,184; 1.336 ×
///   float `blend-float-32x`: plan 432,032,000; E 306,577,672 / 306,610,440 /
///     274,301,192; 1.409 ×
/// E is 69.7, 101.8 and 102.2 bytes a pixel: the kernel's 37.3 plus 32 or 64
/// of masks.
///
/// Auto-Blend's Panorama with `seamless` charges this constant over its
/// gains and seams, plus the masks and the written-back frames
/// (`doc_auto_blend::kernel_plan`). MEASUREMENT (2026-10-16,
/// the same drive's `panorama-` cases; baseline twins E ≤ 16,384):
///   8-bit, four 6000 × 4000 frames on a 19200 × 4000 strip: plan
///     4,454,707,200; E 3,175,319,808 / 3,175,254,224 / 3,175,172,352; 1.403 ×
///   16-bit, the same: plan 5,222,707,200; E 3,482,192,344 / 2,829,322,112 /
///     3,482,274,264; 1.500 ×
///   float, four 4032 × 3024 frames on a 12528 × 3024 strip: plan
///     2,977,848,576; E 1,718,322,376 / 1,718,600,904 / 1,718,486,216; 1.733 ×
/// The constant holds, unchanged.
const BLEND_BYTES_PER_PIXEL: u64 = 48;

/// The smoothing box's radius over its band's radius (`blood/focus_stack.blood`), for the plan.
const SMOOTH_RATIO: u64 = 2;

/// The radii a canvas size is scored at, as Blood holds them: the fine band's, the coarse one's and
/// the vote's box.
#[repr(C)]
#[derive(Default)]
pub(crate) struct Radii {
    fine: usize,
    coarse: usize,
    vote: usize,
}

/// The radii at `size`, and what the coarse band is lent: the samples of its luma and alpha delay,
/// and the numbers of its box sums' rings.
fn radii(size: (u32, u32)) -> (Radii, usize, usize) {
    let (mut radii, mut delay, mut rings) = (Radii::default(), 0, 0);
    blood::focus_radii(size.0, size.1, &mut radii, &mut delay, &mut rings);
    (radii, delay, rings)
}

fn checked(size: (u32, u32), frames: usize) -> Result<(usize, usize, u64), String> {
    if size.0 == 0 || size.1 == 0 {
        return Err("focus stacking needs a non-empty canvas".into());
    }
    if frames == 0 || frames > MAX_FRAMES {
        return Err(format!(
            "focus stacking takes between 1 and {MAX_FRAMES} frames"
        ));
    }
    let pixels = u64::from(size.0) * u64::from(size.1);
    if usize::try_from(pixels).is_err() {
        return Err("focus stacking canvas exceeds addressable memory".into());
    }
    Ok((size.0 as usize, size.1 as usize, pixels))
}

/// The rings one band pass holds: four box sums, the luma/alpha delay and
/// its three row buffers.
fn band_ring_bytes(w: u64, h: u64, radius: u64) -> u64 {
    let smooth = radius * SMOOTH_RATIO;
    BoxRows::bytes(w, h, radius)
        .saturating_mul(2)
        .saturating_add(BoxRows::bytes(w, h, smooth).saturating_mul(2))
        .saturating_add((radius + smooth + 2).min(h).saturating_mul(w) * 8)
        .saturating_add(w.saturating_mul(16 + 8 + 4))
}

/// `(scratch bytes, work units)` of [`winners`]: the per-pixel constant times
/// the canvas plus the larger of the coarse band's rings and the vote's. The
/// work is three passes a frame (two bands and the vote). Auto-Blend's
/// Panorama plan takes these bytes too, as the per-canvas-pixel charge of the
/// masks-only peak that its capped analysis grid cannot carry
/// (`doc_auto_blend::kernel_plan`).
pub(crate) fn winners_plan(size: (u32, u32), frames: usize) -> Result<(u64, u64), String> {
    let (_, _, pixels) = checked(size, frames)?;
    let (w, h) = (u64::from(size.0), u64::from(size.1));
    let (radii, _, _) = radii(size);
    let rings = band_ring_bytes(w, h, radii.coarse as u64)
        .max(BoxRows::bytes(w, h, radii.vote as u64).saturating_add(w.saturating_mul(16)));
    Ok((
        pixels
            .saturating_mul(WINNERS_BYTES_PER_PIXEL)
            .saturating_add(rings),
        pixels.saturating_mul(3 * frames as u64),
    ))
}

/// The frame each canvas pixel takes, row-major: a frame index, or
/// [`NO_WINNER`] where no frame has alpha above 0. `winners[p] == k` implies
/// frame `k` has alpha above 0 at `p`. Equal scores keep the earlier frame.
/// `luma` weights R, G and B into the scored luma (module doc).
/// `Err` for a refused size, a refused allocation or a cancel.
pub(crate) fn winners(
    size: (u32, u32),
    frames: usize,
    read: ReadRow<'_>,
    luma: [f32; 3],
    job: JobContext<'_>,
) -> Result<Vec<u8>, String> {
    let (w, h, _) = checked(size, frames)?;
    let n = w * h;
    let (radii, delay, rings) = radii(size);
    let mut labels = filled(n, NO_WINNER)?;
    let mut best = filled(n, 0.0f32)?;
    {
        let mut score = filled(n, 0.0f32)?;
        let mut ring = filled(delay, [0.0f32; 2])?;
        let mut rings = filled(rings, 0.0f64)?;
        let host = Hosted::<Frames>::new(read);
        let answer = blood::focus_rank(
            size.0,
            size.1,
            frames,
            &luma,
            &mut labels,
            &mut best,
            &mut score,
            &mut ring,
            &mut rings,
            host.context(),
            blood::host(&job),
        );
        host.settle(answer)?;
    }
    let mut voted = filled(n, NO_WINNER)?;
    let mut ring = filled(BoxRows::ring_len(w, h, radii.vote), 0.0f64)?;
    let vote = job.range(2.0 / 3.0, 1.0);
    let host = Hosted::<Frames>::new(read);
    let answer = blood::focus_vote(
        w,
        h,
        frames,
        radii.vote,
        &labels,
        &mut best,
        &mut ring,
        &mut voted,
        host.context(),
        blood::host(&vote),
    );
    host.settle(answer)?;
    Ok(voted)
}

/// What one picture's sharpness (`blood/focus_stack.blood`) is lent beside its score: the coarse
/// band's delay and its box sums' rings. With them, the coarse band's radius and the vote's.
pub(crate) struct Bands {
    pub(crate) ring: Vec<[f32; 2]>,
    pub(crate) rings: Vec<f64>,
    pub(crate) coarse: usize,
    pub(crate) vote: usize,
}

impl Bands {
    pub(crate) fn at(size: (u32, u32)) -> Result<Self, String> {
        let (radii, delay, rings) = radii(size);
        Ok(Self {
            ring: filled(delay, [0.0; 2])?,
            rings: filled(rings, 0.0)?,
            coarse: radii.coarse,
            vote: radii.vote,
        })
    }
}

/// The scratch bytes of one picture's sharpness (`blood/focus_stack.blood`, `sharpness`) beyond its
/// output plane: the coarse band's rings.
pub(crate) fn sharpness_ring_bytes(size: (u32, u32)) -> u64 {
    band_ring_bytes(
        u64::from(size.0),
        u64::from(size.1),
        radii(size).0.coarse as u64,
    )
}

/// `(scratch bytes, work units)` of [`blend`]: the per-pixel constant times
/// the canvas plus one row. The work is three channels over every frame and
/// the uncovered member, whether or not this stack has one.
pub(crate) fn blend_plan(size: (u32, u32), frames: usize) -> Result<(u64, u64), String> {
    let (_, _, pixels) = checked(size, frames)?;
    Ok((
        pixels
            .saturating_mul(BLEND_BYTES_PER_PIXEL)
            .saturating_add(u64::from(size.0).saturating_mul(16)),
        pixels.saturating_mul(3 * (frames as u64 + 1)),
    ))
}

/// The frames blended through `winners` (what [`winners`] answered for the
/// same size, frames and reader): straight RGBA, row-major. Alpha is the
/// winner's alpha and a [`NO_WINNER`] pixel is `[0, 0, 0, 0]`. RGB may leave
/// the frames' own range by a little (a Laplacian sum overshoots at an
/// edge); the caller rounds it into its storage. `Err` for a label outside
/// the frames, a refused size or allocation, or a cancel.
pub(crate) fn blend(
    size: (u32, u32),
    frames: usize,
    winners: &[u8],
    read: ReadRow<'_>,
    job: JobContext<'_>,
) -> Result<Vec<[f32; 4]>, String> {
    let (w, h, _) = checked(size, frames)?;
    let n = w * h;
    if winners.len() != n {
        return Err("focus stack labels differ from the canvas".into());
    }
    // The hard composite: each pixel from its winner, zero where none.
    let mut out = filled(n, [0.0f32; 4])?;
    let (mut members, mut count) = ([0; 256], 0);
    let host = Hosted::<Frames>::new(read);
    let answer = blood::focus_composite(
        w,
        h,
        frames,
        winners,
        &mut out,
        &mut members,
        &mut count,
        host.context(),
        blood::host(&job),
    );
    if host.settle(answer)? != blood::DONE {
        return Err("focus stack label is outside the frames".into());
    }
    if count <= 1 {
        return Ok(out);
    }
    let mut samples = 0;
    blood::focus_pyramid_len(size.0, size.1, &mut samples);
    let mut pyramid = filled(samples, 0.0f32)?;
    let (mut image, mut mask) = (filled(n, 0.0f32)?, filled(n, 0.0f32)?);
    let host = Hosted::<Frames>::new(read);
    let answer = blood::focus_blend(
        size.0,
        size.1,
        winners,
        &members[..count],
        &mut out,
        &mut pyramid,
        &mut image,
        &mut mask,
        host.context(),
        blood::host(&job),
    );
    host.settle(answer)?;
    Ok(out)
}
