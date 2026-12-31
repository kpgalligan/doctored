//! The Quick Selection kernel: a sized brush, growth through similar
//! colour that stops at edges, and enclosed-hole fill. Free functions over a
//! Lab plane; `selection_tools::quick_samples` (byte and u16) is the adapter
//! that converts the captured projection and reserves the scratch.
//!
//! The stages, in order:
//!
//! 1. PRE-SMOOTHING (`smooth` s > 0). Each opaque Lab sample becomes the mean
//!    of the opaque samples in its (2s+1)² window, clipped to the canvas,
//!    whose squared distance from that sample's ORIGINAL value is at most
//!    `edge`. The gate is the growth's own step rule, and it is why this is
//!    not a plain box mean: a box mean puts the column beside a hard edge a
//!    third of the way to the other colour, far above `edge`, and the growth
//!    then stops one pixel short of the edge. Gated, a hard edge is not
//!    blurred across and noise within `edge` is averaged away. It runs in
//!    place over a ring of `s + 1` saved original rows (rows below the current
//!    one are still original).
//! 2. SEEDING. Every opaque pixel whose centre is within `radius` of a seed
//!    centre is selected and anchors its own growth, in seed order and then
//!    row-major. Radius 0 is the seed pixel alone. The summed disc boxes are
//!    bounded by `MAX_DISC_VISITS` ([`disc_visits`]).
//! 3. GROWTH. Bounded four-connected breadth-first growth: a neighbour joins
//!    when its local step from the claiming pixel is at most `edge` AND its
//!    distance from that pixel's anchor is at most `tolerance` (both squared
//!    ΔE76). The first claim wins; transparent pixels are barriers.
//! 4. HOLE FILL (`radius` > 0). A four-connected set of unselected opaque
//!    pixels is selected, with its own alpha as coverage, only when it holds
//!    at most ⌈π·radius²⌉ pixels (a brush dab's area: a larger gap is a region
//!    the user did not paint), touches no canvas border, and every
//!    four-neighbour outside the set is a selected pixel. A set with any
//!    transparent neighbour is therefore an island, never a hole.
//!
//! With `radius` 0 and `smooth` 0 only stage 3 runs from the seed pixels, and
//! the output and the checkpoint sequence are the earlier seed-only growth's.
//!
//! MEMORY. The caller reserves the larger of the two stages' peaks, plus 1 MiB: `max(n·(20 +
//! size_of::<T>()), 12·n + 12·w·min(s + 1, h))`. The first is growth: this Lab plane (12n), the
//! exact-capacity queue (8n) and the output. The second is pre-smoothing: the Lab plane and the
//! ring of `min(s + 1, h)` saved rows, which is freed before the queue and the output are allocated
//! (with `s` 0 there is no ring and the term is 12n). The Lab plane is dropped before stage 4,
//! whose alphas (n·size_of::<T>()), visited bitset (n/8) and component list (4n) live in that freed
//! budget.
//!
//! Pre-smoothing also holds which pixels of its window's rows are opaque, `min(2s + 1, h)` bytes a
//! column, out of that megabyte.
//!
//! The stages are Blood's (`blood/selection_quick.blood`); the Lab plane, the output and the queue
//! are lent to it, so what is dropped between them is dropped here.
use crate::blood;
use crate::blood_host::{codes, Codes, Hosted};
use crate::job_control::JobContext;
use crate::selection_tools::SelectionSample;

/// Parsed Quick Selection parameters. `tolerance` and `edge` are SQUARED ΔE76;
/// `radius` is in canvas pixels; `seeds` are row-major pixel indexes.
pub(crate) struct QuickParameters {
    pub tolerance: f32,
    pub edge: f32,
    pub radius: f32,
    pub smooth: u32,
    pub seeds: Vec<usize>,
}

/// The summed clipped disc boxes of `seeds`, or the refusal naming the brush
/// size (`2·radius + 1`) and the seed count when they pass
/// `MAX_DISC_VISITS`. Called before any pixel work.
pub(crate) fn disc_visits(
    dimensions: (u32, u32),
    seeds: &[usize],
    radius: f32,
) -> Result<u64, String> {
    let (w, h) = dimensions;
    let mut visits = 0;
    if blood::quick_disc_visits(&[w, h], seeds, radius, &mut visits) != blood::DONE {
        return Err(format!(
            "Quick Selection brush size {} with {} seeds exceeds the limit of 64 million brush pixels; use a smaller brush or fewer seeds",
            2.0 * radius + 1.0,
            seeds.len()
        ));
    }
    Ok(visits)
}

/// Stage 1 (module doc), in place.
pub(crate) fn smooth<T: SelectionSample>(
    colors: &mut [[f32; 3]],
    (w, h): (u32, u32),
    alpha_at: &impl Fn(usize) -> T,
    reach: usize,
    edge: f32,
    job: JobContext<'_>,
) -> Result<(), String> {
    let read = codes(|i| alpha_at(i).code() as u16);
    let host = Hosted::<Codes<u16>>::new(&read);
    let answer = blood::quick_smooth(
        colors,
        &[w, h],
        reach,
        edge,
        host.context(),
        blood::host(&job),
    );
    host.settle(answer).map(drop)
}

/// Stages 2 and 3 (module doc): the coverage, and each selected pixel with its anchor in the order
/// the growth claimed them.
#[allow(clippy::type_complexity)]
pub(crate) fn claimed<T: SelectionSample>(
    colors: &[[f32; 3]],
    dimensions: (u32, u32),
    alpha_at: &impl Fn(usize) -> T,
    parameters: &QuickParameters,
    job: JobContext<'_>,
) -> Result<(Vec<T>, Vec<[u32; 2]>), String> {
    let n = dimensions.0 as usize * dimensions.1 as usize;
    let mut out = vec![T::zero(); n];
    let mut queue = vec![[0; 2]; n];
    let mut count = 0;
    let read = codes(|i| alpha_at(i).code() as u16);
    let host = Hosted::<Codes<u16>>::new(&read);
    let answer = T::quick_grow(
        colors,
        dimensions,
        &parameters.seeds,
        [parameters.tolerance, parameters.edge, parameters.radius],
        &mut out,
        &mut queue,
        &mut count,
        host.context(),
        job,
    );
    host.settle(answer)?;
    queue.truncate(count);
    Ok((out, queue))
}

/// Stage 4 (module doc): a hole of at most `cap` pixels is filled with the source alpha. Select ▸
/// Focus Area shares the fill; it takes the
/// alphas as a plane, in the memory the Lab plane freed.
pub(crate) fn fill_holes<T: SelectionSample>(
    out: &mut [T],
    (w, h): (usize, usize),
    alpha_at: &impl Fn(usize) -> T,
    cap: usize,
    job: JobContext<'_>,
) -> Result<(), String> {
    let alpha: Vec<T> = (0..w * h).map(alpha_at).collect();
    blood::finished(T::fill_holes(out, (w, h), &alpha, cap, job))
}

/// Quick Selection over the Lab plane `colors` (one sample per canvas pixel,
/// row-major; samples at transparent pixels are never read as colour):
/// the module doc's four stages. `alpha_at(i)` is pixel `i`'s source alpha,
/// which becomes its coverage when selected. `Err`: the [`disc_visits`]
/// refusal, or a cancelled job.
pub(crate) fn grow<T: SelectionSample>(
    mut colors: Vec<[f32; 3]>,
    dimensions: (u32, u32),
    alpha_at: impl Fn(usize) -> T,
    parameters: &QuickParameters,
    job: JobContext<'_>,
) -> Result<Vec<T>, String> {
    let radius = parameters.radius;
    disc_visits(dimensions, &parameters.seeds, radius)?;
    if parameters.smooth > 0 {
        let reach = parameters.smooth as usize;
        smooth(
            &mut colors,
            dimensions,
            &alpha_at,
            reach,
            parameters.edge,
            job,
        )?;
    }
    let (mut out, _) = claimed(&colors, dimensions, &alpha_at, parameters, job)?;
    drop(colors);
    if radius > 0.0 {
        let mut cap = 0;
        blood::quick_hole_cap(radius, &mut cap);
        let size = (dimensions.0 as usize, dimensions.1 as usize);
        fill_holes(&mut out, size, &alpha_at, cap, job)?;
    }
    job.report(1.0, 5)?;
    Ok(out)
}
