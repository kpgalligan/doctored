//! The Rust kernel `blood/selection_similar.blood` replaced, kept as its oracle: the core's own code as it stood, with the sample and the byte it reads.

use crate::job_oracle::{reserved_vec, JobContext};
use crate::selection_region_oracle::flood;

/// `precision_quantize`'s.
pub fn nearest(value: u16) -> u8 {
    ((u32::from(value) + 128) / 257) as u8
}

/// `selection_tools`' sample.
pub trait SelectionSample: Copy {
    const MAX: u64;
    fn zero() -> Self;
    fn code(self) -> f32;
    fn quantize(value: f32) -> Self;
}
impl SelectionSample for u8 {
    const MAX: u64 = 255;
    fn zero() -> Self {
        0
    }
    fn code(self) -> f32 {
        f32::from(self)
    }
    fn quantize(value: f32) -> Self {
        value.round() as u8
    }
}
impl SelectionSample for u16 {
    const MAX: u64 = 65535;
    fn zero() -> Self {
        0
    }
    fn code(self) -> f32 {
        f32::from(self)
    }
    fn quantize(value: f32) -> Self {
        value.round() as u16
    }
}

/// The refusal of Grow and Similar (and the Lab forms in `lab_select`) when
/// no pixel is a reference ([`is_reference`]).
pub const NO_REFERENCE: &str =
    "No pixel is more than half selected, so there is no colour to match.";

/// The per-key [min, max] of the reference pixels' [`projections`].
pub struct ReferenceRange {
    pub min: [i32; 7],
    pub max: [i32; 7],
}

/// The colour keys of one byte triple (module doc): the three channels and
/// the halved cyclic differences ⌊(c1 − c0 + 255)/2⌋, ⌊(c2 − c1 + 255)/2⌋,
/// ⌊(c0 − c2 + 255)/2⌋. The ONE implementation: RGB's, the naive RGB of a
/// CMYK ink, and Lab's L8, a8, b8 (`lab_select::wand_key`). Each sum lies in
/// 0…510, so `/ 2` is the floor and every key lies in 0…255.
pub fn halved_keys([c0, c1, c2]: [i32; 3]) -> [i32; 6] {
    [
        c0,
        c1,
        c2,
        (c1 - c0 + 255) / 2,
        (c2 - c1 + 255) / 2,
        (c0 - c2 + 255) / 2,
    ]
}

/// The bounds of [`halved_keys`] for a byte tolerance `t`: ± t on the three
/// channels, ± ⌊t/2⌋ on the halved differences (module doc).
pub fn halved_bounds(t: i32) -> [i32; 6] {
    [t, t, t, t / 2, t / 2, t / 2]
}

/// One colour code as the byte the predicate compares (module doc,
/// **Resolution**): a byte is its own; a u16 code is its nearest byte,
/// `precision_quantize::nearest`. Widening a byte by ×257 first makes both
/// one expression, exact for every byte.
pub fn byte_key<T: SelectionSample>(c: T) -> i32 {
    let wide = c.code() as u64 * (65535 / T::MAX);
    i32::from(nearest(wide as u16))
}

/// The codes a pixel is compared on (module doc, **Resolution**): R, G and
/// B as bytes ([`byte_key`]), alpha in its own codes. The wand's Sample Size
/// box averages these (`selection_region::reference`).
pub fn keys<T: SelectionSample>(p: [T; 4]) -> [u16; 4] {
    let [r, g, b] = [p[0], p[1], p[2]].map(|c| byte_key(c) as u16);
    [r, g, b, p[3].code() as u16]
}

/// The keys a pixel is compared on, from its [`keys`]: [`halved_keys`] of
/// R, G and B, then alpha in its own codes (module doc).
pub fn projections(keys: [u16; 4]) -> [i32; 7] {
    let [r, g, b, a] = keys.map(i32::from);
    let [c0, c1, c2, q1, q2, q3] = halved_keys([r, g, b]);
    [c0, c1, c2, q1, q2, q3, a]
}

/// The index of alpha in [`projections`].
const ALPHA: usize = 6;

/// One u16 code on the 15-bit grid of `steps` steps, round(v · steps /
/// 65535) with ties up (module doc, **Resolution**: the grid Photoshop's
/// 16-bit store holds; `lab_select`'s wand and a 16-bit CMYK plate read it).
pub fn grid15(v: u16, steps: u64) -> u64 {
    (2 * u64::from(v) * steps + 65535) / 131070
}

/// A code of the 32768-step grid as its nearest byte, ⌊(i·255 + 16384) /
/// 32768⌋ (Lab's 16-bit wand byte; a 16-bit CMYK plate's).
pub fn grid15_byte(i: u64) -> i32 {
    ((i * 255 + 16384) / 32768) as i32
}

/// A reference pixel is at least half selected: byte 128, u16 32768, each
/// counting one in N whatever its coverage. `lab_similar_60_take.py`'s take1
/// measured the cut on Lab at 8 and 16 bits and on 8-bit RGB: a tail at
/// coverage 128 counts and one at 127 does not, and no coverage-weighted count
/// met (`lab_select`'s module doc). It matches the "more than half selected"
/// wording of the refusal ([`NO_REFERENCE`]).
pub fn is_reference<T: SelectionSample>(coverage: T) -> bool {
    coverage.code() >= T::MAX.div_ceil(2) as f32
}

/// Similar's and Grow's trim (module doc, **The reference range**, and
/// `lab_select`'s, **Similar and Grow**): of N references, each key drops
/// its ⌊N/10⌋ lowest and ⌊N/10⌋ highest values. The takes' scene-B rects pin
/// the divisor: a 60-value tail of 600 references is dropped and a 109-value
/// tail of 1089 kept, which no other share between 9.77 % and 10.06 % (Lab's
/// take1 interval) does.
pub const TRIM_DIVISOR: u64 = 10;

/// The smallest and largest value of histogram `counts` once `trim` values
/// are dropped from each end. `trim` is under half the total
/// (⌊N/10⌋ ≤ ⌊(N − 1)/2⌋ for every N ≥ 1), so a value is left at each end.
pub fn trimmed(counts: &[u64], trim: u64) -> (i32, i32) {
    let mut seen = 0;
    let mut low = 0;
    for (v, &c) in counts.iter().enumerate() {
        seen += c;
        if seen > trim {
            low = v;
            break;
        }
    }
    seen = 0;
    let mut high = low;
    for (v, &c) in counts.iter().enumerate().rev() {
        seen += c;
        if seen > trim {
            high = v;
            break;
        }
    }
    (low as i32, high as i32)
}

impl ReferenceRange {
    /// The range of the single reference whose [`keys`] are `seed` (a
    /// pixel's, or a Sample Size box's mean of them): the wand's and the
    /// bucket's predicate, every key within its bound of the seed's own.
    pub fn from_seed(seed: [u16; 4]) -> Self {
        let v = projections(seed);
        Self { min: v, max: v }
    }

    /// Similar's and Grow's range over every reference pixel
    /// ([`is_reference`]), each key on its own: its values' [min, max] once
    /// ⌊N/[`TRIM_DIVISOR`]⌋ of the N values are dropped from EACH end
    /// (module doc, **The reference range**). None when no pixel is a
    /// reference.
    pub fn from_reference<T: SelectionSample>(
        pixel: &impl Fn(usize) -> [T; 4],
        coverage: &[T],
        job: JobContext<'_>,
    ) -> Result<Option<Self>, String> {
        // A count per value of each key, so the trim reads histograms rather
        // than holding every reference's keys: the six colour keys in 0…255
        // ([`halved_keys`]), alpha in 0…MAX. At 16 bits that is 6·256 +
        // 65536 counts (0.54 MB, the alpha histogram as Lab's), whatever the
        // canvas; at 8 bits 14 KB.
        let size = |k: usize| if k == ALPHA { T::MAX as usize + 1 } else { 256 };
        let mut starts = [0usize; 8];
        for k in 0..7 {
            starts[k + 1] = starts[k] + size(k);
        }
        let mut counts = reserved_vec(starts[7])?;
        counts.resize(starts[7], 0u64);
        let mut n = 0u64;
        for (i, &c) in coverage.iter().enumerate() {
            job.every(i)?;
            if !is_reference(c) {
                continue;
            }
            for (k, v) in projections(keys(pixel(i))).into_iter().enumerate() {
                // Always in range for T's codes; the clamp only keeps an
                // index from panicking.
                let at = v.clamp(0, (size(k) - 1) as i32);
                counts[starts[k] + at as usize] += 1;
            }
            n += 1;
        }
        if n == 0 {
            return Ok(None);
        }
        let dropped = n / TRIM_DIVISOR;
        let mut min = [0; 7];
        let mut max = [0; 7];
        for k in 0..7 {
            (min[k], max[k]) = trimmed(&counts[starts[k]..starts[k + 1]], dropped);
        }
        Ok(Some(Self { min, max }))
    }

    /// True when every key of `p`'s [`keys`] lies within the range widened
    /// by its bound: [`halved_bounds`] of `tolerance` read as a byte
    /// ([`byte_key`]) on the six colour keys, `tolerance` itself on alpha
    /// (module doc, **Resolution**).
    pub fn admits<T: SelectionSample>(&self, p: [T; 4], tolerance: T) -> bool {
        let colour = halved_bounds(byte_key(tolerance));
        let alpha = tolerance.code() as i32;
        projections(keys(p)).iter().enumerate().all(|(k, &v)| {
            let bound = if k == ALPHA { alpha } else { colour[k] };
            v >= self.min[k] - bound && v <= self.max[k] + bound
        })
    }
}

/// The admitted region at full coverage (the caller adds it to the current
/// selection): global, or flooded four-connected from every reference pixel
/// the range admits when `contiguous` (module doc, **Grow's seeds**). A partly
/// covered pixel that is admitted comes back full; one that is not, a
/// reference included, keeps its own coverage through the caller's union.
pub fn similar<T: SelectionSample>(
    dimensions: (u32, u32),
    pixel: impl Fn(usize) -> [T; 4],
    coverage: &[T],
    tolerance: T,
    contiguous: bool,
    job: JobContext<'_>,
) -> Result<Vec<T>, String> {
    let (w, h) = dimensions;
    if coverage.len() != w as usize * h as usize {
        return Err("selection mask length does not match the canvas".into());
    }
    let range = ReferenceRange::from_reference(&pixel, coverage, job)?.ok_or(NO_REFERENCE)?;
    let seeds = coverage
        .iter()
        .enumerate()
        .filter(|&(i, &c)| is_reference(c) && range.admits(pixel(i), tolerance))
        .map(|(i, _)| i);
    flood(
        dimensions,
        seeds,
        |i| range.admits(pixel(i), tolerance),
        contiguous,
        job,
    )
}
