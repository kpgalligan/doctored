//! The Rust kernel `blood/selection_region.blood` replaced, kept as its oracle: the core's own code as it stood, with the box mean of `blood/ops_stats.blood`.

use crate::job_oracle::JobContext;
use crate::selection_similar_oracle::{
    grid15, grid15_byte, keys, nearest, ReferenceRange, SelectionSample,
};
use std::collections::VecDeque;

/// The Magic Wand Sample Size list: Point Sample, then the 3, 5, 11, 31, 51
/// and 101 by 101 Average boxes, in popup order (module doc).
pub const WAND_SAMPLE_SIZES: [u32; 7] = [1, 3, 5, 11, 31, 51, 101];

/// The wand's reference codes at `seed` (module doc, **Sample Size**): the
/// seed pixel for 1, else the box mean, or the refusal of a size outside
/// [`WAND_SAMPLE_SIZES`].
pub fn reference<T: SelectionSample>(
    dimensions: (u32, u32),
    pixel: impl Fn(usize) -> [T; 4],
    seed: (u32, u32),
    sample_size: u32,
) -> Result<[T; 4], String> {
    let (w, h) = dimensions;
    if seed.0 >= w || seed.1 >= h {
        return Err("wand seed is outside the canvas".into());
    }
    if !WAND_SAMPLE_SIZES.contains(&sample_size) {
        return Err("wand sample_size must be 1, 3, 5, 11, 31, 51 or 101".into());
    }
    let start = seed.1 as usize * w as usize + seed.0 as usize;
    if sample_size == 1 {
        return Ok(pixel(start));
    }
    block_mean(
        dimensions,
        pixel,
        i64::from(seed.0),
        i64::from(seed.1),
        sample_size / 2,
    )
    .ok_or_else(|| "wand seed is outside the canvas".to_string())
}

/// The wand / bucket region from the single seed: global, or flooded
/// four-connected from it when `contiguous`. A pixel is admitted when its
/// keys each lie within their bound of the reference's
/// (`ReferenceRange::admits`) — the seed's, or those of its `sample_size`
/// box mean (module doc).
pub fn grow<T: SelectionSample>(
    dimensions: (u32, u32),
    pixel: impl Fn(usize) -> [T; 4],
    seed: (u32, u32),
    tolerance: T,
    contiguous: bool,
    sample_size: u32,
    job: JobContext<'_>,
) -> Result<Vec<T>, String> {
    let keyed = |i: usize| keys(pixel(i));
    let range = ReferenceRange::from_seed(reference(dimensions, keyed, seed, sample_size)?);
    let start = seed.1 as usize * dimensions.0 as usize + seed.0 as usize;
    flood(
        dimensions,
        [start],
        |i| range.admits(pixel(i), tolerance),
        contiguous,
        job,
    )
}

/// Full coverage wherever `admit` holds. Global (`contiguous` false) tests
/// every pixel; contiguous marks every seed full, admitted or not, then walks
/// four-neighbours from them. Diagonal-only neighbours are never reached.
pub fn flood<T: SelectionSample>(
    dimensions: (u32, u32),
    seeds: impl IntoIterator<Item = usize>,
    admit: impl Fn(usize) -> bool,
    contiguous: bool,
    job: JobContext<'_>,
) -> Result<Vec<T>, String> {
    let (w, h) = dimensions;
    let n = w as usize * h as usize;
    let mut out = vec![T::zero(); n];
    let full = T::quantize(T::MAX as f32);
    if !contiguous {
        for (i, v) in out.iter_mut().enumerate() {
            job.every(i)?;
            if admit(i) {
                *v = full;
            }
        }
        return Ok(out);
    }
    let mut queue = VecDeque::new();
    for start in seeds {
        if out[start].code() == 0. {
            out[start] = full;
            queue.push_back(start as u32);
        }
    }
    let mut head = 0;
    while let Some(index) = queue.pop_front() {
        job.every(head)?;
        if head & 65535 == 0 {
            job.report(head as f64 / n as f64, 6)?;
        }
        head += 1;
        let (x, y) = (index % w, index / w);
        for (nx, ny) in [
            (x.wrapping_sub(1), y),
            (x + 1, y),
            (x, y.wrapping_sub(1)),
            (x, y + 1),
        ] {
            if nx >= w || ny >= h {
                continue;
            }
            let next = ny as usize * w as usize + nx as usize;
            if out[next].code() == 0. && admit(next) {
                out[next] = full;
                queue.push_back(next as u32);
            }
        }
    }
    job.check()?;
    Ok(out)
}

/// One straight CMYKA16 sample as the wand's RGBA16 codes (module doc, **Ink**): the naive
/// `(1 − ink)(1 − K)` per plate as a byte at the document's depth — the 8-bit product of the
/// inks' bytes, or at 16 bits the product on the 32768-step grid read to a byte — returned on
/// the ×257 grid, so `selection_similar::keys` reads that byte back exactly; alpha as it is.
pub fn ink_as_rgb(p: [u16; 5], depth_bits: u32) -> [u16; 4] {
    let [c, m, y, k, a] = p;
    let plate = |v: u16| -> u16 {
        let byte = if depth_bits <= 8 {
            let (v8, k8) = (u32::from(nearest(v)), u32::from(nearest(k)));
            ((255 - v8) * (255 - k8) + 127) / 255
        } else {
            let (iv, ik) = (grid15(v, 32768), grid15(k, 32768));
            // round((32768 − iv)(32768 − ik) / 32768), ties up.
            let r15 = (2 * (32768 - iv) * (32768 - ik) + 32768) / 65536;
            grid15_byte(r15) as u32
        };
        (257 * byte) as u16
    };
    [plate(c), plate(m), plate(y), a]
}

/// The CMYK wand / bucket region from the single seed (module doc, **Ink**):
/// `grow`'s rule over [`ink_as_rgb`] of straight CMYKA16 samples at the
/// document's `depth_bits`, through the same [`flood`]; a `sample_size` box
/// averages those naive RGB bytes.
#[allow(clippy::too_many_arguments)]
pub fn grow_ink(
    dimensions: (u32, u32),
    pixel: impl Fn(usize) -> [u16; 5],
    seed: (u32, u32),
    tolerance: u16,
    contiguous: bool,
    sample_size: u32,
    depth_bits: u32,
    job: JobContext<'_>,
) -> Result<Vec<u16>, String> {
    let keyed = |i: usize| keys(ink_as_rgb(pixel(i), depth_bits));
    let range = ReferenceRange::from_seed(reference(dimensions, keyed, seed, sample_size)?);
    let start = seed.1 as usize * dimensions.0 as usize + seed.0 as usize;
    flood(
        dimensions,
        [start],
        |i| range.admits(ink_as_rgb(pixel(i), depth_bits), tolerance),
        contiguous,
        job,
    )
}

/// THE box mean: per channel, the truncating integer mean of the
/// `(2*reach + 1)` square about (x, y) over the pixels of a `dimensions`
/// plane that lie inside it (out-of-bounds pixels are dropped, never
/// replicated). `pixel` answers the row-major sample `i`. The sums are u64,
/// so a 101x101 box of 16-bit codes cannot overflow. `None` when no pixel of
/// the box is inside. [`sample_mean`] (the eyedropper and the samplers) and
/// the Magic Wand's Sample Size (`selection_region::grow`) are its callers.
pub fn block_mean<T: SelectionSample>(
    dimensions: (u32, u32),
    pixel: impl Fn(usize) -> [T; 4],
    x: i64,
    y: i64,
    reach: u32,
) -> Option<[T; 4]> {
    let (w, h) = (i64::from(dimensions.0), i64::from(dimensions.1));
    let r = i64::from(reach);
    let (x0, x1) = ((x - r).max(0), (x + r).min(w - 1));
    let (y0, y1) = ((y - r).max(0), (y + r).min(h - 1));
    if x0 > x1 || y0 > y1 {
        return None;
    }
    let mut sum = [0u64; 4];
    for py in y0..=y1 {
        for px in x0..=x1 {
            let sample = pixel((py * w + px) as usize);
            for (slot, v) in sum.iter_mut().zip(sample) {
                *slot += v.code() as u64;
            }
        }
    }
    let count = ((x1 - x0 + 1) * (y1 - y0 + 1)) as u64;
    Some(sum.map(|v| T::quantize((v / count) as f32)))
}
