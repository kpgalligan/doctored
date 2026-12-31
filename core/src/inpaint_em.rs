//! The pyramid and EM loop one component's fill runs through: build the
//! levels, solve coarse to fine, and hand back the inpainted window and the
//! region the membrane solve is to run over.
//!
//! `doc_inpaint` owns the document, the window and the caps; `patchmatch` owns
//! the arithmetic and every parameter; this is the loop that puts them
//! together, split out of `doc_inpaint` because a driver and a policy are two
//! things. Nothing here knows about `DrDocument`.
//!
//! `inpaint_em.rs` is the pyramid/EM driver. The loop, its
//! schedule and the reasons for it are `blood/inpaint_em.blood`'s; what stays here is a refusal's sentence.

use crate::blood;
use crate::doc_inpaint::{
    narrow_band_message, nothing_to_sample_message, search_cap_message, Caller,
    INPAINT_SEARCH_PIXELS,
};
use crate::inpaint_sample::Sample;
use crate::job_control::JobContext;
use crate::patchmatch::Plane;

/// The EM driver over one component's window: the inpainted colour (`C` channels a pixel: RGB, or a
/// CMYK document's four ink codes) and the solve region (the hole grown by one pixel). The colour
/// carries the hole and that one-pixel outer ring, both written by the vote, since the membrane's
/// boundary condition is read there.
///
/// `ring` is the band the fill may copy from, `fine_sdf` the window's [`hole_distance`] where the caller
/// has measured it, and `lift` the call's `doc_inpaint::inpaint_lift`: how many levels are skipped before
/// one searches. `Err` when no level can be reduced as far as the lift asks and it would search more than
/// [`INPAINT_SEARCH_PIXELS`], when there is nothing to copy from, and on a cancel.
pub(crate) fn inpaint_plane<S: Sample, const C: usize>(
    mut plane: Plane<S, C>,
    ring: f32,
    seed: u64,
    fine_sdf: Option<Vec<f32>>,
    caller: Caller,
    lift: u32,
    control: JobContext<'_>,
) -> Result<(Vec<S>, Vec<u8>), String> {
    let sizes = plane.sizes();
    let (mut sdf, measured) = plane.distance_memory(fine_sdf);
    let mut region = vec![0; plane.w * plane.h];
    let mut searched = 0;
    let answer = S::inpaint(
        &sizes,
        &mut plane.rgb,
        &plane.hole,
        &plane.data,
        plane.eligibility.as_deref().unwrap_or(&[]),
        &mut region,
        &mut sdf,
        measured,
        ring,
        seed,
        lift as usize,
        INPAINT_SEARCH_PIXELS,
        &mut searched,
        blood::host(&control),
    );
    blood::finished(answer)?;
    match answer {
        3 => Err(search_cap_message(caller, searched)),
        4 => Err(format!("source_mask leaves no complete {} px source patch around the selection; include a wider source region or reduce exclusions", crate::patchmatch::PATCH)),
        5 => Err(narrow_band_message(caller)),
        6 => Err(nothing_to_sample_message(caller)),
        _ => Ok((plane.rgb, region)),
    }
}

/// The signed distance to the hole's contour over a window: positive inside,
/// negative outside, from the crate's one exact Euclidean transform.
pub(crate) fn hole_distance(
    hole: &[bool],
    w: usize,
    h: usize,
    control: JobContext<'_>,
) -> Result<Vec<f32>, String> {
    let mut out = vec![0.0; w * h];
    blood::finished(blood::hole_distance(
        hole,
        w,
        h,
        &mut out,
        blood::host(&control),
    ))?;
    Ok(out)
}
