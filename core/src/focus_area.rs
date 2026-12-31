//! Select ▸ Focus Area's pixel math (`designs/focus-area.md`): byte coverage
//! of the in-focus part of one straight RGBA8 picture.
//!
//! 1. **Measure.** `focus_stack`'s two-band score, the one Stack Images
//!    ranks frames by, over Rec. 709 luma (`blend::LUMA_*`): local detail
//!    energy in unit² per pixel, 0 where the picture is transparent.
//! 2. **Floor.** Energy below `FLOOR` is no detail at all: a flat area can
//!    be in focus or not and nothing in it says which, so the measure never
//!    selects it (step 4 may).
//! 3. **Threshold.** In `ln(score)` from `ln(FLOOR)` to the picture's largest:
//!    `range` 0…100 puts the cut that fraction of the way up, so a lower
//!    `range` selects more. Without one, Auto is Otsu's cut over a
//!    `BINS`-bin histogram of the opaque pixels above the floor, reported as
//!    `100·(k + 1)/BINS` — a dyadic fraction, so the reported `range` maps
//!    back onto the very same cut and a recorded step replays bit for bit.
//!    When Otsu's two classes' mean `ln(score)` differ by less than
//!    `ONE_CLASS`, the picture is one class (in focus everywhere it has
//!    detail, or nowhere) and Auto takes range 0. No pixel above the floor:
//!    nothing is selected, and Auto reports 100.
//! 4. **Regions.** One majority vote over the stack's own vote box (a pixel
//!    is selected when more than half of the opaque pixels in its box are; a
//!    tie keeps its own), then every unselected opaque region that touches
//!    neither the canvas border nor a transparent pixel is filled
//!    (`selection_quick::fill_holes`, uncapped): a sharp subject's smooth
//!    interior belongs to it. Coverage is the source alpha.
//! 5. **Edge.** `soften_edge` feathers by the coarse band's radius
//!    (`gaussian_plane::feather`), then caps each pixel by its alpha, so a
//!    transparent pixel stays outside.
//!
//! The kernel is Blood's (`blood/focus_area.blood`), which has the constants; its planes are
//! allocated here.
use crate::blood;
use crate::focus_stack::Bands;
use crate::job_control::JobContext;
use crate::precision_image::filled;
use crate::sampling_box::BoxRows;
use crate::selection_tools::object;
use serde_json::Value;

/// A parsed request: `range` None is Auto.
pub(crate) struct FocusAreaParams {
    pub(crate) range: Option<f64>,
    pub(crate) soften_edge: bool,
}

/// Strict JSON `{range?: 0..100, soften_edge?: bool}`.
pub(crate) fn parse(json: &str) -> Result<FocusAreaParams, String> {
    let map = object(json, &["range", "soften_edge"])?;
    // Read in binary64, not through `selection_tools::number`'s binary32, so
    // a range the reply reported comes back as the very same cut.
    let range = match map.get("range") {
        None | Some(Value::Null) => None,
        Some(value) => match value.as_f64() {
            Some(range) if (0.0..=100.0).contains(&range) => Some(range),
            _ => return Err("range must be a number from 0 to 100".into()),
        },
    };
    let soften_edge = match map.get("soften_edge") {
        None => true,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err("soften_edge must be true or false".into()),
    };
    Ok(FocusAreaParams { range, soften_edge })
}

/// Scratch bytes beyond the output plane: the score (4), the two box sums
/// (16, one at a time with the vote plane, 1), the hole fill's component
/// list and bitset (8 and 1/8), the feather's plane (4), plus the sharpness
/// rings.
pub(crate) fn plan(size: (u32, u32)) -> u64 {
    let n = u64::from(size.0) * u64::from(size.1);
    n.saturating_mul(4 + 16 + 1 + 8 + 4 + 1)
        .saturating_add(crate::focus_stack::sharpness_ring_bytes(size))
        .saturating_add(1 << 20)
}

/// Focus Area's coverage over `rgba` (straight RGBA8, `size`), and the
/// `range` it used.
pub(crate) fn focus_area(
    rgba: &[u8],
    size: (u32, u32),
    params: &FocusAreaParams,
    job: JobContext<'_>,
) -> Result<(Vec<u8>, f64), String> {
    let (w, h) = (size.0 as usize, size.1 as usize);
    let n = w * h;
    if n == 0 || rgba.len() != n * 4 {
        return Err("focus area source does not match its dimensions".into());
    }
    job.reserve(plan(size))?;
    let mut score = filled(n, 0.0f32)?;
    let (coarse, vote) = {
        let mut bands = Bands::at(size)?;
        blood::finished(blood::focus_area_measure(
            rgba,
            size.0,
            size.1,
            &mut score,
            &mut bands.ring,
            &mut bands.rings,
            blood::host(&job.range(0.0, 0.6)),
        ))?;
        (bands.coarse, bands.vote)
    };
    let mut chosen = filled(n, 0u8)?;
    let (mut range, mut found) = (100.0, false);
    blood::finished(blood::focus_area_choose(
        rgba,
        &score,
        params.range.as_slice(),
        &mut range,
        &mut chosen,
        &mut found,
        blood::host(&job),
    ))?;
    if !found {
        // No detail anywhere: nothing says any of it is in focus.
        return Ok((chosen, params.range.unwrap_or(100.0)));
    }
    drop(score);
    job.report(0.7, 6)?;
    // The vote: selected and opaque counts over the box.
    let mut coverage = filled(n, 0u8)?;
    {
        let mut ring = filled(BoxRows::ring_len(w, h, vote), 0.0f64)?;
        let (mut selected, mut opaque) = (filled(n, 0.0f64)?, filled(n, 0.0f64)?);
        blood::finished(blood::focus_area_vote(
            rgba,
            &chosen,
            w,
            h,
            vote,
            &mut ring,
            &mut selected,
            &mut opaque,
            &mut coverage,
            blood::host(&job),
        ))?;
    }
    drop(chosen);
    job.report(0.8, 6)?;
    blood::finished(blood::focus_area_finish(
        rgba,
        size.0,
        size.1,
        params.soften_edge,
        coarse as f32,
        &mut coverage,
        blood::host(&job),
    ))?;
    Ok((coverage, range))
}
