//! The Rust kernel `blood/inpaint_em.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::doc_select_oracle::{offset_contour, signed_distance_from_membership};
use crate::inpaint_exemplar_oracle::exemplar_start;
use crate::inpaint_sample_oracle::Sample;
use crate::job_oracle::JobContext;
use crate::patchmatch_nnf_oracle::Nnf;
use crate::patchmatch_oracle::{self as patchmatch, Plane, PATCH};

const RING_MIN: f32 = 3.0 * PATCH as f32;
const COVERED_THRESHOLD: u8 = 128;
const INPAINT_SEARCH_PIXELS: u64 = 1_000_000;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Caller {
    Fill,
    SpotHeal,
}

fn search_cap_message(caller: Caller, pixels: u64) -> String {
    match caller {
        Caller::Fill => format!(
            "one part of the selection has {pixels} pixels to search at the smallest scale its \
             working box allows, because that box is too narrow to work at a smaller one; \
             content-aware fill searches at most {} pixels at one scale. Select less of that \
             part, or fill it in pieces.",
            INPAINT_SEARCH_PIXELS
        ),
        Caller::SpotHeal => format!(
            "one part of the stroke has {pixels} pixels to search at the smallest scale its \
             working box allows, because that box is too narrow to work at a smaller one; spot \
             healing searches at most {} pixels at one scale. Heal it in shorter strokes.",
            INPAINT_SEARCH_PIXELS
        ),
    }
}

fn nothing_to_sample_message(caller: Caller) -> String {
    match caller {
        Caller::Fill => "there is nothing to sample from: every pixel around the selection is \
                         transparent, part of the selection, or outside the canvas."
            .to_string(),
        Caller::SpotHeal => "there is nothing to sample from: every pixel around the stroke is \
                             transparent, part of it, or outside the canvas."
            .to_string(),
    }
}

fn narrow_band_message(caller: Caller) -> String {
    match caller {
        Caller::Fill => format!(
            "the band of picture around the selection is narrower than one source patch \
             ({PATCH} px), so there is no complete patch to copy from — leave at least {PATCH} \
             px of unselected picture around the region, or select less."
        ),
        Caller::SpotHeal => format!(
            "the band of picture around the stroke is narrower than one source patch \
             ({PATCH} px), so there is no complete patch to copy from — use a smaller brush, \
             or heal a spot with more picture around it."
        ),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn inpaint_plane<S: Sample, const C: usize>(
    plane: Plane<S, C>,
    ring: f32,
    seed: u64,
    mut fine_sdf: Option<Vec<f32>>,
    caller: Caller,
    lift: u32,
    most: u64,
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
        if searched > most {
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
    offset_contour(&mut region, plane.w, plane.h, 1.0, control)?;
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

pub fn hole_distance(
    hole: &[bool],
    w: usize,
    h: usize,
    control: JobContext<'_>,
) -> Result<Vec<f32>, String> {
    control.check()?;
    let mask: Vec<u8> = hole.iter().map(|c| if *c { 255 } else { 0 }).collect();
    signed_distance_from_membership(w, h, |i| mask[i] >= 128, control)
}

pub fn build_sources<S: Sample, const C: usize>(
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

pub fn mean_colour<S: Sample, const C: usize>(plane: &Plane<S, C>, mask: &[bool]) -> [S; C] {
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
