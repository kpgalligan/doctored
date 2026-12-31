//! The Lab Color document's colour-selection rules (#1 phase 4b-ii): how
//! sampled Color Range measures a pixel's distance from a sample, and how the
//! Magic Wand, the Paint Bucket and Select ▸ Similar and Grow admit a pixel,
//! on a Lab document's codes. A kernel: it names no document type.
//!
//! **The take.** `scripts/photoshop-probe/lab_select_take.py`'s take1
//! (Photoshop 26.10.0, `lab-select-547/take1`, 8 and 16 bits) measured
//! sampled Color Range at Fuzziness 20, 50 and 100 on a scene of cells
//! stepped in L\*, a\* and b\* about a sampled field. The declared candidates
//! were the per-channel distance on the stored codes (C1), the per-channel
//! distance on L\*/a\*/b\* units (C2), ΔE76 (C3) and Grow/Similar's seven
//! projections on the codes (C4); a candidate met a case when its distance
//! from the sample separated every selected region from every unselected one.
//! C2 alone met all six cases (the ladders put a diagonal step of v units in
//! all three channels beside an a\* step of v, which separate C2 from ΔE76),
//! so Color Range ships [`LabRule::Units`]: the largest of |ΔL\*|, |Δa\*| and
//! |Δb\*|, compared with the tolerance in those same units.
//!
//! **The wand.** `scripts/photoshop-probe/lab_select_682_take.py`
//! re-scored take1's wand in place against eleven candidates and took a new
//! scene (field (60, −12, 18), t 15 and 25, 8 and 16 bits; `lab-select-682`)
//! with Select ▸ Similar and Grow run by `executeAction` of their events. The
//! gate was exact membership on every pixel. `wand_key` is the fit: three
//! 8-bit channel codes L8, a8, b8 and the halved cyclic differences q1 =
//! ⌊(a8 − L8 + 255)/2⌋, q2 = ⌊(b8 − a8 + 255)/2⌋, q3 = ⌊(L8 − b8 + 255)/2⌋,
//! a pixel admitted when the channels lie within ± t of the reference's and
//! q1–q3 within ± ⌊t/2⌋ (C6 at 8 bits, C9 at 16). The bytes are the rounded
//! stored byte on an 8-bit document, and on a 16-bit one Photoshop's 15-bit
//! Lab grid (L\* 32768 v/65535, a\*/b\* 32640 v/65535, rounded half up)
//! reduced to bytes, ⌊(i·255 + 16384)/32768⌋ — the 16-bit wand compares at
//! 8-bit resolution, which no form on the u16 codes matched (the best missed
//! 256 pixels). Both takes meet it exactly at both depths. t is the host's
//! tolerance read back from its ×257 form; alpha is a seventh bound in u16
//! codes (RGB's choice, not measured).
//!
//! **Similar and Grow.** Their references are every pixel at least half
//! selected (`selection_similar`'s rule), and the range is NOT the box of
//! all their keys: each of the seven keys' values over the N references,
//! sorted, loses ⌊N/10⌋ at each end, every key on its own
//! (`LabWandRange.from_reference`, `TRIM_DIVISOR`); what is left is
//! widened by the wand's bounds. Grow floods that admission four-connected
//! from the references it admits, Similar admits over the whole canvas. A pixel colour
//! that only a few references carry therefore widens nothing, as on a
//! dithered field, where the full box admitted a code more than the selected
//! colours do. `scripts/photoshop-probe/lab_select_5_take.py` (Photoshop
//! 26.10.0, `lab-select-5`) measured it with exact membership on every pixel:
//! take1 laid 37 reference rectangles of the field (120, 140, 110) with
//! 4-code variants in patterns, counts and sizes beside 1748 single-pixel
//! probes on rays from the field, t 15 and 25, at 8 and 16 bits. None of its
//! declared reference rules (every reference, box and block means, strides,
//! and count, share, percentile and sigma thresholds over triples or
//! channels) met it; its fitted boxes showed each key trimmed on its own,
//! and that trim at a share between 9.77 % and 10.06 % met every case. take2,
//! held out (field (135, 118, 147), the variants' signs flipped, t 13 and 27,
//! other counts and sizes), met it at ⌊N/10⌋ alone, at both depths; the
//! wand's take (`lab-select-682`) meets it too.
//!
//! **Partly selected and ragged references.**
//! `scripts/photoshop-probe/lab_similar_60_take.py` (Photoshop 26.10.0,
//! `lab-similar-60`; exact membership of every pixel that starts unselected,
//! the exact class OUT / PART / FULL of every other) loaded coverage planes as
//! the selection. take1 (8 and 16 bits, t 15 and 25, and an
//! 8-bit RGB control): of 2040 declared coverage rules (threshold 1…255,
//! counted or weighted by coverage, N over the references or over every
//! partly selected pixel, Grow seeded from the references or from every
//! selected pixel) only the shipped one met, so a pixel is a reference at
//! coverage 128 and not at 127, counts one in N whatever its coverage, and N
//! counts the references alone. The per-key ⌊N/10⌋ trim (shares 10.00 % to
//! 10.16 %) met feathered rectangles, anti-aliased and aliased elliptical
//! marquees and two hard ragged shapes whose N pins the share, each scored
//! from Photoshop's own starting coverage. Grow seeds only from the
//! references the range admits: one it does not admit is not made full and
//! seeds nothing, so it keeps its coverage (take1's references of a far
//! colour at coverage 200; take2's held-out scene, whose session stalled after
//! four jobs, left a moat reachable only through such a reference
//! unselected, and its finished jobs met the coverage rule too).
//! `lab_similar_60_alpha_take.py`'s K1 (`lab-similar-confirm-60/take1`,
//! held-out scene D, t 17 and 23) confirmed all three on 264 cases at 8 and
//! 16 bits and the RGB control's at 8 (the trim at shares 10.00 % to 10.15 %).
//! Its A2 (`lab-similar-alpha-60/take2`, 128 cases on a layer keeping its
//! transparency, Lab and RGB at 8 and 16 bits) met no alpha key: the field's
//! colour was admitted at every alpha probed (88 of 255 up), alpha 0 never,
//! and the alpha bound and trim here missed 124088 to 124868 pixels a depth.
//! One scene only: alpha stays as shipped until a held-out take (#60).
//!
//! The rules are Blood's (`blood/lab_select.blood`).

use crate::blood;
use crate::blood_host::{codes, Codes, Hosted};
use crate::job_control::JobContext;
use crate::lab_blend::LabGrid;
use crate::selection_region::check_wand;
use crate::selection_similar::{NOT_FOUND, NO_REFERENCE};

/// A Lab colour-distance rule (module doc). Only the shipped one exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LabRule {
    /// The largest per-channel difference in L\*, a\* and b\* units (take1's C2).
    Units,
}

/// Sampled Color Range's rule on a Lab document (module doc, **The take**).
pub(crate) const RANGE_RULE: LabRule = LabRule::Units;

/// L\*, a\*, b\* of one stored sample: the ICC v4 16-bit Lab encoding
/// (`lab_document`'s module doc, the master), L\* = 100·v/65535 and a\*,
/// b\* = 255·v/65535 − 128. Alpha is ignored.
pub(crate) fn units(p: [u16; 4]) -> [f32; 3] {
    let mut out = [0.0; 3];
    blood::lab_units(&p, &mut out);
    out
}

/// The distance between two L\*a\*b\* colours by `rule`, in L\*a\*b\* units.
pub(crate) fn distance(rule: LabRule, a: [f32; 3], b: [f32; 3]) -> f32 {
    let mut out = 0.0;
    blood::lab_distance(rule as i32, &a, &b, &mut out);
    out
}

/// The Lab wand / bucket region from the single seed (module doc): the
/// reference is the seed or its `sample_size` box mean over the u16 codes,
/// its keys' range flooded, global or contiguous.
#[allow(clippy::too_many_arguments)]
pub(crate) fn grow(
    dimensions: (u32, u32),
    pixel: impl Fn(usize) -> [u16; 4],
    seed: (u32, u32),
    tolerance: u16,
    contiguous: bool,
    sample_size: u32,
    grid: LabGrid,
    job: JobContext<'_>,
) -> Result<Vec<u16>, String> {
    check_wand(dimensions, seed, sample_size)?;
    let (w, h) = dimensions;
    let mut out = vec![0; w as usize * h as usize];
    let read = codes(pixel);
    let host = Hosted::<Codes<[u16; 4]>>::new(&read);
    let answer = blood::lab_wand(
        &[w, h],
        &[seed.0, seed.1],
        tolerance,
        contiguous,
        sample_size,
        grid as i32,
        &mut out,
        host.context(),
        blood::host(&job),
    );
    host.settle(answer)?;
    Ok(out)
}

/// Select ▸ Similar (global) or Grow (`contiguous`, four-connected from every
/// reference the range admits) on Lab codes (module doc):
/// `selection_similar::similar`'s semantics over the Lab range. Err with that
/// module's refusal when no pixel is at least half selected, or when
/// `coverage` is not canvas-sized.
pub(crate) fn similar(
    dimensions: (u32, u32),
    pixel: impl Fn(usize) -> [u16; 4],
    coverage: &[u16],
    tolerance: u16,
    contiguous: bool,
    grid: LabGrid,
    job: JobContext<'_>,
) -> Result<Vec<u16>, String> {
    let (w, h) = dimensions;
    if coverage.len() != w as usize * h as usize {
        return Err("selection mask length does not match the canvas".into());
    }
    let mut out = vec![0; coverage.len()];
    let read = codes(pixel);
    let host = Hosted::<Codes<[u16; 4]>>::new(&read);
    let answer = blood::lab_similar(
        &[w, h],
        coverage,
        tolerance,
        contiguous,
        grid as i32,
        &mut out,
        host.context(),
        blood::host(&job),
    );
    match host.settle(answer)? {
        NOT_FOUND => Err(NO_REFERENCE.into()),
        _ => Ok(out),
    }
}
