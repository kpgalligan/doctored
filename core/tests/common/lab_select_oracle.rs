//! The Rust kernel `blood/lab_select.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::job_oracle::JobContext;
use crate::selection_region_oracle::{flood, reference};
use crate::selection_similar_oracle::{
    grid15, grid15_byte, halved_bounds, halved_keys, is_reference, nearest, trimmed, NO_REFERENCE,
    TRIM_DIVISOR,
};

/// `lab_blend`'s.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabGrid {
    Eight,
    Sixteen,
}

/// A Lab colour-distance rule (module doc). Only the shipped one exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabRule {
    /// The largest per-channel difference in L\*, a\* and b\* units (take1's C2).
    Units,
}

/// Sampled Color Range's rule on a Lab document (module doc, **The take**).
pub const RANGE_RULE: LabRule = LabRule::Units;

/// L\*, a\*, b\* of one stored sample: the ICC v4 16-bit Lab encoding
/// (`lab_document`'s module doc, the master), L\* = 100·v/65535 and a\*,
/// b\* = 255·v/65535 − 128. Alpha is ignored.
pub fn units(p: [u16; 4]) -> [f32; 3] {
    let unit = |v: u16| f32::from(v) / 65535.0;
    [
        100.0 * unit(p[0]),
        255.0 * unit(p[1]) - 128.0,
        255.0 * unit(p[2]) - 128.0,
    ]
}

/// The inverse of [`units`]: L\* clamped to 0…100 and a\*/b\* to −128…127,
/// each rounded to its nearest u16 code (a non-finite unit reads as 0).
pub fn codes(lab: [f32; 3]) -> [u16; 3] {
    let code = |unit: f32| {
        let unit = if unit.is_finite() { unit } else { 0.0 };
        (unit.clamp(0.0, 1.0) * 65535.0).round() as u16
    };
    [
        code(lab[0].clamp(0.0, 100.0) / 100.0),
        code((lab[1].clamp(-128.0, 127.0) + 128.0) / 255.0),
        code((lab[2].clamp(-128.0, 127.0) + 128.0) / 255.0),
    ]
}

/// The distance between two L\*a\*b\* colours by `rule`, in L\*a\*b\* units.
pub fn distance(rule: LabRule, a: [f32; 3], b: [f32; 3]) -> f32 {
    match rule {
        LabRule::Units => a
            .into_iter()
            .zip(b)
            .map(|(x, y)| (x - y).abs())
            .fold(0.0, f32::max),
    }
}

/// One stored code as the wand's 8-bit Lab byte on `grid` (module doc, **The
/// wand**): the nearest byte of the ×257 grid at 8 bits; at 16 Photoshop's
/// 15-bit grid (L\* channel 0 at 32768 steps, a\*/b\* at 32640), rounded half
/// up, then reduced to a byte with its rounding offset 16384
/// (`selection_similar`'s `grid15` and `grid15_byte`).
fn wand_byte(v: u16, channel: usize, grid: LabGrid) -> i32 {
    match grid {
        LabGrid::Eight => i32::from(nearest(v)),
        LabGrid::Sixteen => {
            let steps: u64 = if channel == 0 { 32768 } else { 32640 };
            grid15_byte(grid15(v, steps))
        }
    }
}

/// The wand's key of one Lab sample (module doc, **The wand**): L8, a8, b8,
/// the halved cyclic differences q1, q2, q3 (`selection_similar`'s
/// `halved_keys`, the one key form RGB shares) and the u16 alpha.
pub fn wand_key(p: [u16; 4], grid: LabGrid) -> [i32; 7] {
    let [l, a, b, q1, q2, q3] = halved_keys([0, 1, 2].map(|c| wand_byte(p[c], c, grid)));
    [l, a, b, q1, q2, q3, i32::from(p[3])]
}

/// The per-key bounds of a u16 `tolerance` (module doc): t = the host's
/// ×257 tolerance read back to 0…255 by rounding, ± t on the three channels,
/// ± ⌊t/2⌋ on q1–q3 (`halved_bounds`), and the u16 tolerance itself on alpha.
fn bounds(tolerance: u16) -> [i32; 7] {
    let [l, a, b, q1, q2, q3] = halved_bounds(i32::from(nearest(tolerance)));
    [l, a, b, q1, q2, q3, i32::from(tolerance)]
}

/// The [min, max] of the references' wand keys (module doc): one seed for the
/// wand and the bucket; for Similar and Grow, every at-least-half-selected
/// pixel's keys, each trimmed on its own ([`LabWandRange::from_reference`]).
pub struct LabWandRange {
    pub min: [i32; 7],
    pub max: [i32; 7],
}

impl LabWandRange {
    /// The range of the single reference `seed`.
    pub fn from_seed(seed: [u16; 4], grid: LabGrid) -> Self {
        let key = wand_key(seed, grid);
        Self { min: key, max: key }
    }

    /// Similar's and Grow's range (module doc, **Similar and Grow**): over
    /// every reference pixel (`selection_similar`'s half-selected rule), each
    /// key's values sorted and ⌊N/[`TRIM_DIVISOR`]⌋ of them dropped from EACH
    /// end, every key on its own; `None` when no pixel is a reference.
    pub fn from_reference(
        pixel: &impl Fn(usize) -> [u16; 4],
        coverage: &[u16],
        grid: LabGrid,
        job: JobContext<'_>,
    ) -> Result<Option<Self>, String> {
        // A count per value: the six byte keys lie in 0…255 (`wand_key`),
        // alpha in 0…65535, so the trim reads histograms rather than holding
        // every reference's key.
        let mut bytes = vec![[0u64; 256]; 6];
        let mut alpha = vec![0u64; 65536];
        let mut n = 0u64;
        for (i, &c) in coverage.iter().enumerate() {
            job.every(i)?;
            if !is_reference(c) {
                continue;
            }
            let key = wand_key(pixel(i), grid);
            for (counts, &v) in bytes.iter_mut().zip(&key) {
                // Always in range; the clamp only keeps an index from panicking.
                counts[v.clamp(0, 255) as usize] += 1;
            }
            alpha[key[6].clamp(0, 65535) as usize] += 1;
            n += 1;
        }
        if n == 0 {
            return Ok(None);
        }
        let trim = n / TRIM_DIVISOR;
        let mut min = [0; 7];
        let mut max = [0; 7];
        for (k, counts) in bytes.iter().enumerate() {
            (min[k], max[k]) = trimmed(counts, trim);
        }
        (min[6], max[6]) = trimmed(&alpha, trim);
        Ok(Some(Self { min, max }))
    }

    /// True when every key of `p` lies within the range widened by
    /// [`bounds`] of `tolerance`.
    pub fn admits(&self, p: [u16; 4], tolerance: u16, grid: LabGrid) -> bool {
        let bound = bounds(tolerance);
        wand_key(p, grid)
            .iter()
            .enumerate()
            .all(|(k, &v)| v >= self.min[k] - bound[k] && v <= self.max[k] + bound[k])
    }
}

/// The Lab wand / bucket region from the single seed (module doc): the
/// reference is the seed or its `sample_size` box mean over the u16 codes
/// (`selection_region::reference`), then [`LabWandRange::from_seed`] through
/// `selection_region::flood`, global or contiguous.
#[allow(clippy::too_many_arguments)]
pub fn grow(
    dimensions: (u32, u32),
    pixel: impl Fn(usize) -> [u16; 4],
    seed: (u32, u32),
    tolerance: u16,
    contiguous: bool,
    sample_size: u32,
    grid: LabGrid,
    job: JobContext<'_>,
) -> Result<Vec<u16>, String> {
    let range = LabWandRange::from_seed(reference(dimensions, &pixel, seed, sample_size)?, grid);
    let start = seed.1 as usize * dimensions.0 as usize + seed.0 as usize;
    flood(
        dimensions,
        [start],
        |i| range.admits(pixel(i), tolerance, grid),
        contiguous,
        job,
    )
}

/// Select ▸ Similar (global) or Grow (`contiguous`, four-connected from every
/// reference the range admits) on Lab codes (module doc):
/// `selection_similar::similar`'s semantics over
/// [`LabWandRange::from_reference`]. Err with that module's refusal when no
/// pixel is at least half selected, or when `coverage` is not canvas-sized.
pub fn similar(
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
    let range = LabWandRange::from_reference(&pixel, coverage, grid, job)?.ok_or(NO_REFERENCE)?;
    let seeds = coverage
        .iter()
        .enumerate()
        .filter(|&(i, &c)| is_reference(c) && range.admits(pixel(i), tolerance, grid))
        .map(|(i, _)| i);
    flood(
        dimensions,
        seeds,
        |i| range.admits(pixel(i), tolerance, grid),
        contiguous,
        job,
    )
}
