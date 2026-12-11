//! The pyramid and EM loop one component's fill runs through: build the
//! levels, solve coarse to fine, and hand back the inpainted window and the
//! region the membrane solve is to run over.
//!
//! `doc_inpaint` owns the document, the window and the caps; `patchmatch` owns
//! the arithmetic and every parameter; this is the loop that puts them
//! together, split out of `doc_inpaint` because a driver and a policy are two
//! things. Nothing here knows about `DrDocument`.
//!
//! `inpaint_em.rs` is the pyramid/EM driver.

use crate::doc_inpaint::{
    narrow_band_message, nothing_to_sample_message, search_cap_message, Caller,
    INPAINT_SEARCH_PIXELS,
};
use crate::doc_select::signed_distance_field_with_context;
use crate::inpaint_exemplar::exemplar_start;
use crate::inpaint_plan::RING_MIN;
use crate::inpaint_sample::Sample;
use crate::job_control::JobContext;
use crate::patchmatch::{self, Plane, PATCH};
use crate::patchmatch_nnf::Nnf;
use crate::poisson::COVERED_THRESHOLD;

/// The EM driver: a pyramid over `plane`, solved coarse to fine, returning
/// the inpainted colour (`C` channels a pixel: RGB, or a CMYK document's four
/// ink codes) and the solve region (the hole grown by one pixel).
///
/// The returned RGB carries the hole AND that one-pixel outer ring, both
/// written by the vote. The ring is what makes the colour adaptation
/// possible: the membrane's boundary condition is `destination − source` on
/// the region's contour, so the source has to carry the inpaint's own
/// extension there, or the mismatch would be zero and the solve would have
/// nothing to correct.
///
/// The pyramid is as deep as `patchmatch::should_coarsen` says, and a level it
/// refuses is offered to [`framing_level`], which looks for the sources of a
/// hole whose box is the window. A searched level with a coarser field makes
/// its first match in that level's blur ([`enter_level`]) and votes it before
/// its EM iterations begin.
///
/// The coarsest level of a pyramid deeper than one level starts from
/// `inpaint_exemplar::exemplar_start`: patches copied into the hole in
/// priority order, so a line that crosses the hole is placed in the start
/// instead of left to a blur, under a work bound measured against the
/// target-iterations the searched levels are scheduled for
/// ([`scheduled_search_targets`]). A single-level fill, and a start over that
/// bound, begins from `patchmatch::onion_peel`.
///
/// `lift` is the call's `doc_inpaint::inpaint_lift`; 0 is the schedule above
/// and nothing else. With `lift > 0` (the call covers over a megapixel):
///
/// - **Forced depth.** The pyramid is built `lift + 1` levels deep on
///   `patchmatch::coarsenable` alone, past `should_coarsen`'s margin test, so
///   a hole whose box touches all four edges of its window still gets the
///   levels its lift needs. Past those, `should_coarsen` and then
///   [`framing_level`] decide as before.
/// - **Lifted levels.** With `first = min(lift, depth − 1)`, the levels finer
///   than `first` do no search: each prolongates the coarser estimate, takes
///   the coarser field doubled (`Nnf::new`, which measures every target once)
///   and votes once. Only when the coarser level left no field — it was
///   starved and skipped — does a lifted level run one `search` from a random
///   field before that vote, because a vote needs a field. Level `first` and
///   everything coarser run their ordinary schedule.
/// - **The search guard.** A plane that cannot be reduced `lift` times
///   (`depth − 1 < lift`: its window is under four patches wide at the level
///   it stopped at) and still holds more than `INPAINT_SEARCH_PIXELS` hole
///   pixels at that level is refused with `search_cap_message` before any
///   search, so no level searches more than that many.
pub(crate) fn inpaint_plane<S: Sample, const C: usize>(
    plane: Plane<S, C>,
    ring: f32,
    seed: u64,
    mut fine_sdf: Option<Vec<f32>>,
    caller: Caller,
    lift: u32,
    control: JobContext<'_>,
) -> Result<(Vec<S>, Vec<u8>), String> {
    control.check()?;
    let lift = lift as usize;
    let mut levels = vec![plane];
    while levels.len() < patchmatch::MAX_LEVELS {
        control.check()?;
        let last = &levels[levels.len() - 1];
        let coarse = if patchmatch::should_coarsen(last)
            || (levels.len() <= lift && patchmatch::coarsenable(last))
        {
            patchmatch::reduce(last, control)?
        } else if let Some(coarse) = framing_level(last, control)? {
            coarse
        } else {
            break;
        };
        levels.push(coarse);
    }
    let depth = levels.len();
    // The finest level that searches. Everything finer is lifted.
    let first = lift.min(depth - 1);
    if depth - 1 < lift {
        let searched = levels[first].hole.iter().filter(|h| **h).count() as u64;
        if searched > INPAINT_SEARCH_PIXELS {
            return Err(search_cap_message(caller, searched));
        }
    }
    // The share of this call's progress the searched levels report over. All
    // of it at lift 0, so those reports are what they always were. A lifted
    // call keeps a fifth for its lifted levels: each costs one distance and
    // one vote per target against the searched level's dozen sweeps over a
    // quarter as many, which is the same order, not a multiple of it.
    let searched_share = if first == 0 { 1.0 } else { 0.8 };
    // What the exemplar start's work bound is measured against, before any
    // level's colours move (the holes, and so the counts, never do).
    let search_targets = if depth > 1 {
        scheduled_search_targets(&levels, first)
    } else {
        0
    };
    let mut coarser: Option<Nnf<S, C>> = None;
    let mut voted: Vec<[S; C]> = Vec::new();
    for level in (0..depth).rev() {
        control.check()?;
        let (fine, rest) = levels.split_at_mut(level + 1);
        let plane = &mut fine[level];
        // The caller has already measured the finest level's contour; every
        // coarser one is its own. The loop runs coarsest FIRST, so the take
        // has to be guarded rather than filtered — taking unconditionally and
        // filtering afterwards dropped the caller's vector on the first
        // iteration and recomputed the full-resolution transform at level 0.
        let sdf = match if level == 0 { fine_sdf.take() } else { None } {
            Some(sdf) => sdf,
            None => hole_distance(&plane.hole, plane.w, plane.h, control)?,
        };
        // The ring is measured in THIS level's pixels and never narrower than
        // three patches: a band thinner than a patch has no admissible origin
        // at all, so the coarse levels of a deep pyramid would starve.
        let level_ring = (ring / (1 << level) as f32).max(RING_MIN);
        let (sources, valid) = build_sources(plane, &sdf, level_ring, control)?;
        if level + 1 == depth {
            let fallback = mean_colour(plane, &valid);
            if depth > 1 {
                exemplar_start(plane, &sources, &sdf, fallback, search_targets, control)?;
            } else {
                patchmatch::onion_peel(plane, &sdf, fallback, control)?;
            }
        } else {
            patchmatch::prolongate(&rest[0], plane, control)?;
        }
        if sources.is_empty() && level == 0 {
            // Two different nothings, and the caller can act on the
            // difference: no pixel to copy from at all, or pixels whose band
            // is thinner than one patch. `valid` is the plane the ring
            // widening ended on — by here it has already grown to the whole
            // window — so a non-empty one means the second.
            return Err(if plane.eligibility.is_some() {
                format!("source_mask leaves no complete {} px source patch around the selection; include a wider source region or reduce exclusions", patchmatch::PATCH)
            } else if valid.iter().any(|v| *v) {
                narrow_band_message(caller)
            } else {
                nothing_to_sample_message(caller)
            });
        }
        let seeded = coarser.is_some();
        let entered = seeded && level >= first;
        let at = (seed, level as u32);
        let built = match coarser.as_ref() {
            Some(field) if entered => enter_level((&rest[0], field), plane, sources, at, control)?,
            field => Nnf::new(plane, sources, at.0, at.1, field, control)?,
        };
        let Some(mut nnf) = built else {
            // Nothing to do at this level: either the reduction erased the
            // hole, or the hole leaves no room for a complete source patch at
            // this scale. Either way its estimate — the masked mean, or the
            // coarsest level's start — is what the next finer level starts
            // from, and a COARSE level is an accelerator, never a requirement.
            coarser = None;
            continue;
        };
        let hole = Plane::<S, C>::indices(&plane.hole);
        if entered {
            // `enter_level`'s match, voted from the level's own pixels.
            vote_into(&nnf, plane, &hole, &mut voted, control)?;
        }
        if level < first {
            // A lifted level: the coarser field, doubled and measured by
            // `Nnf::new`, voted once. No search unless there is no coarser
            // field to stand on.
            let done =
                searched_share + (1.0 - searched_share) * (first - 1 - level) as f64 / first as f64;
            control.report(done, 3)?;
            if !seeded {
                nnf.search(plane, control)?;
            }
            vote_into(&nnf, plane, &hole, &mut voted, control)?;
            coarser = Some(nnf);
            continue;
        }
        let iterations = level_iterations(plane, level, depth, first);
        for iteration in 0..iterations {
            // Geometric pixel work: finer levels receive proportionally more progress.
            let done = searched_share
                * (4f64.powi(-((level - first) as i32)) / 4.0)
                * (1.0 + 3.0 * iteration as f64 / iterations as f64);
            control.report(done, 3)?;
            nnf.search(plane, control)?;
            vote_into(&nnf, plane, &hole, &mut voted, control)?;
        }
        coarser = Some(nnf);
    }

    let plane = &levels[0];
    let mut region: Vec<u8> = plane
        .hole
        .iter()
        .map(|c| if *c { 255 } else { 0 })
        .collect();
    crate::doc_select::offset_contour_with_context(&mut region, plane.w, plane.h, 1.0, control)?;
    let mut source = plane.rgb.clone();
    if let Some(nnf) = coarser.as_ref() {
        let write: Vec<u32> = region
            .iter()
            .enumerate()
            .filter_map(|(i, r)| (*r >= COVERED_THRESHOLD).then_some(i as u32))
            .collect();
        voted.resize(write.len(), [S::default(); C]);
        nnf.vote(plane, &write, &mut voted[..write.len()], control)?;
        for (k, &p) in write.iter().enumerate() {
            let i = p as usize * C;
            source[i..i + C].copy_from_slice(&voted[k]);
        }
    }
    Ok((source, region))
}

/// The EM iterations searched level `level` of a pyramid `depth` deep runs,
/// `first` being the finest level that searches. The coarsest level's count
/// follows the hole it was left with: a pyramid stopped by its margins leaves
/// one wider than 10 iterations settle (`patchmatch::coarsest_iterations`).
/// `depth − first` levels search, which is what bounds that count.
fn level_iterations<S: Sample, const C: usize>(
    plane: &Plane<S, C>,
    level: usize,
    depth: usize,
    first: usize,
) -> u32 {
    if level + 1 == depth {
        patchmatch::coarsest_iterations(plane, depth - first)
    } else {
        patchmatch::em_iterations(depth - 1 - level, depth)
    }
}

/// The target-iterations a pyramid's searched levels (`first` and coarser)
/// are scheduled for: each level's hole pixels × [`level_iterations`]. The
/// exemplar start's work bound is a multiple of it.
fn scheduled_search_targets<S: Sample, const C: usize>(
    levels: &[Plane<S, C>],
    first: usize,
) -> u64 {
    let depth = levels.len();
    (first..depth)
        .map(|level| {
            let plane = &levels[level];
            let hole = plane.hole.iter().filter(|h| **h).count() as u64;
            hole * u64::from(level_iterations(plane, level, depth, first))
        })
        .sum()
}

/// The field a searched level starts from when it has a coarser one: `field`
/// doubled, measured and searched once in `patchmatch::coarse_band`, the
/// level's colours at the resolution of the level above it. The caller votes
/// it into the hole from the level's own pixels before the first EM
/// iteration. `None` is [`Nnf::new`]'s, and `plane` then has its own colours
/// back as it does with a field.
///
/// The level's first estimate is the coarser fill upsampled, and that is a
/// blur. Measured against the level's own pixels, the closest match to a blur
/// is the smoothest source there is, not the right one: sand for a hole in a
/// bush. The vote copies it, and every later search is measured against that
/// copy and keeps it, so the whole fill came back smooth. In the blurred
/// colours the sources are as smooth as the estimate, and what decides is
/// content; the first estimate the EM loop sees is then made of real pixels.
///
/// On stems 2 px wide under a sign-shaped hole (`content_aware_quality`) the
/// hole's mean 5 × 5 variance is 0.99 of the hidden picture's at 8 bits and
/// 0.95 at 16. Measured when the coarsest level started from the onion peel
/// (before `inpaint_exemplar`), it was 0.84 and 0.86, against 0.26 and 0.21
/// without this step.
///
/// The search is not optional, at the finest level or above it. A doubled
/// offset is even, so voting the doubled field as it stands places every
/// source to two pixels. On a smooth, structured field (a 200 px hole,
/// `content_aware_tests`) the mean reconstruction error is 4.82 codes against
/// a bound of 6. Measured on the onion-peel start, it was 6.17 codes voting the
/// doubled field, and 6.16 with the search at the finest level only, against
/// 5.18 with it at every level and 4.99 without this step.
///
/// The step is taken once per level and not per iteration: after the vote the
/// estimate is as sharp as the sources, and the full-resolution distance is
/// the better judge. A lifted level does not take it. It runs no search, and
/// the one measurement of its doubled field only weighs the vote.
fn enter_level<S: Sample, const C: usize>(
    (coarse, field): (&Plane<S, C>, &Nnf<S, C>),
    plane: &mut Plane<S, C>,
    sources: patchmatch::Sources,
    (seed, level): (u64, u32),
    control: JobContext<'_>,
) -> Result<Option<Nnf<S, C>>, String> {
    let band = patchmatch::coarse_band(coarse, plane, control)?;
    let own = std::mem::replace(&mut plane.rgb, band);
    let mut entry = Nnf::new(plane, sources, seed, level, Some(field), control)?;
    if let Some(nnf) = entry.as_mut() {
        nnf.search(plane, control)?;
        // The next search is the first one in the level's own colours.
        nnf.cool();
    }
    plane.rgb = own;
    Ok(entry)
}

/// One M-step written back: votes the hole's colours from the level's own
/// pixels through `nnf`, then replaces the estimate with them. `hole` is the
/// hole's raster-ordered index list and `voted` a buffer the caller keeps
/// between calls.
fn vote_into<S: Sample, const C: usize>(
    nnf: &Nnf<S, C>,
    plane: &mut Plane<S, C>,
    hole: &[u32],
    voted: &mut Vec<[S; C]>,
    control: JobContext<'_>,
) -> Result<(), String> {
    voted.resize(hole.len(), [S::default(); C]);
    nnf.vote(plane, hole, voted, control)?;
    for (colour, &p) in voted.iter().zip(hole) {
        let i = p as usize * C;
        plane.rgb[i..i + C].copy_from_slice(colour);
    }
    Ok(())
}

/// The next coarser level of a plane whose hole frames the window, when the
/// picture has the sources for one; `None` leaves the pyramid where it is.
///
/// `patchmatch::should_coarsen` reads the sources off the margins between the
/// hole's BOX and the window's edges. A hole that runs along the window's
/// edges has no margins whatever it leaves inside its box: a transparent
/// border around a picture, the corner wedges of a rotated canvas, or the two
/// strips an alignment leaves in opposite corners, joined along the canvas
/// edge by the resampled frame's 1 px anti-aliased line. Each was filled at
/// full resolution only, where a target in the middle of a 40 px strip sees
/// nothing but the onion peel's straight extension of the strip's rim, and
/// the single-level schedule's ten iterations do not leave it: the fill was
/// that extension, streaks across the strip (`content_aware_quality`). So
/// this asks for the sources themselves. Four conditions, each for a reason
/// of its own:
///
/// 1. `patchmatch::coarsenable`: the plane can be halved and still hold a
///    hole and a patch, as for every other level.
/// 2. All four margins are under [`PATCH`]. No side of the box holds a source
///    patch, so the margins say nothing about the sources. A margin of a
///    patch or more is `should_coarsen`'s to judge, its refusal included: the
///    per-axis rule stops a pyramid on purpose, and a hole within two patches
///    of every border has only that thin frame to copy from.
/// 3. Some complete patch lies wholly in the hole: a target that sees no
///    known pixel, which is the one thing a coarser level is for. A 3 px
///    scratch from corner to corner has none. Every one of its targets is
///    matched on real pixels at full resolution, and a pyramid would only
///    start it from a blur.
/// 4. The reduced plane still holds `patchmatch::min_origins` complete source
///    patches, over the pixels that carry colour and are permitted as
///    sources. That is the count `build_sources` widens its ring for, so a
///    level that meets it searches a real set and one that does not would be
///    filled from a handful of patches, or skipped.
///
/// The reduced plane and not the plane itself, in 4, because halving is what
/// takes sources away. And not the reduced hole's own margins, which looks
/// like the simpler test: `patchmatch::reduce` makes the last coarse pixel of
/// an odd side from that edge line alone, so on a canvas of odd size the 1 px
/// line is still there at every level, and two strips in opposite corners
/// span the canvas without it.
fn framing_level<S: Sample, const C: usize>(
    fine: &Plane<S, C>,
    control: JobContext<'_>,
) -> Result<Option<Plane<S, C>>, String> {
    if !patchmatch::coarsenable(fine) {
        return Ok(None);
    }
    let Some((x0, y0, x1, y1)) = fine.hole_box() else {
        return Ok(None);
    };
    let widest = x0.max(y0).max(fine.w - 1 - x1).max(fine.h - 1 - y1);
    if widest >= PATCH || patchmatch::sources(&fine.hole, fine.w, fine.h, control)?.is_empty() {
        return Ok(None);
    }
    let coarse = patchmatch::reduce(fine, control)?;
    let valid: Vec<bool> = match &coarse.eligibility {
        Some(permitted) => coarse
            .data
            .iter()
            .zip(permitted)
            .map(|(d, p)| *d && *p)
            .collect(),
        None => coarse.data.clone(),
    };
    let origins = patchmatch::sources(&valid, coarse.w, coarse.h, control)?.len();
    let floor = patchmatch::min_origins(coarse.hole.iter().filter(|h| **h).count());
    Ok((origins >= floor).then_some(coarse))
}

/// The signed distance to the hole's contour over a window: positive inside,
/// negative outside, from `doc_select::signed_distance_field` — the crate's
/// ONE exact Euclidean transform, and the reason neither the ring nor the
/// onion peel needs a second one.
pub(crate) fn hole_distance(
    hole: &[bool],
    w: usize,
    h: usize,
    control: JobContext<'_>,
) -> Result<Vec<f32>, String> {
    control.check()?;
    let mask: Vec<u8> = hole.iter().map(|c| if *c { 255 } else { 0 }).collect();
    signed_distance_field_with_context(&mask, w, h, control)
}

/// The admissible sources of one level, widening the ring while the origins
/// are starved (rule 3 of `doc_inpaint`'s ring rules), with the valid plane it came
/// from. The set can come back EMPTY — a coarse level whose hole leaves no
/// room for a complete patch — which only the finest level may refuse on.
fn build_sources<S: Sample, const C: usize>(
    plane: &Plane<S, C>,
    sdf: &[f32],
    ring: f32,
    control: JobContext<'_>,
) -> Result<(patchmatch::Sources, Vec<bool>), String> {
    let floor = patchmatch::min_origins(plane.hole.iter().filter(|h| **h).count());
    let span = (plane.w + plane.h) as f32;
    let mut ring = ring;
    loop {
        control.check()?;
        let valid: Vec<bool> = plane
            .data
            .iter()
            .zip(sdf)
            .enumerate()
            .map(|(i, (d, s))| *d && *s >= -ring && plane.eligibility.as_ref().is_none_or(|e| e[i]))
            .collect();
        let sources = patchmatch::sources(&valid, plane.w, plane.h, control)?;
        if sources.len() >= floor || ring >= span {
            return Ok((sources, valid));
        }
        ring *= 2.0;
    }
}

/// The mean colour of the pixels a mask marks — the onion peel's last resort
/// for a hole that reaches no known pixel at all.
fn mean_colour<S: Sample, const C: usize>(plane: &Plane<S, C>, mask: &[bool]) -> [S; C] {
    let mut sum = [0f64; C];
    let mut count = 0u64;
    for (i, inside) in mask.iter().enumerate() {
        if !*inside {
            continue;
        }
        count += 1;
        for (s, v) in sum.iter_mut().zip(&plane.rgb[i * C..i * C + C]) {
            *s += f64::from(v.number());
        }
    }
    if count == 0 {
        return [S::default(); C];
    }
    std::array::from_fn(|c| S::mean(sum[c], count))
}
