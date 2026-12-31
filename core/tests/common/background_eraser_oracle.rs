//! The Rust kernel `blood/background_eraser.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::brush_coverage_oracle::{bounds, footprint, BrushRequest, MAX_SMUDGE_WORK};
use crate::job_oracle::{reserved_vec, Job, JobContext};
use crate::lab_select_oracle::{LabGrid, LabWandRange};
use crate::selection_region_oracle::flood;
use crate::selection_similar_oracle::{keys, ReferenceRange};

/// `precision_image`'s.
const BOOKKEEPING_BYTES: u64 = 1024 * 1024;

/// [`MAX_SMUDGE_WORK`]'s refusal for this tool.
const WORK_REFUSAL: &str =
    "background eraser exceeds 256 million work units; use a shorter stroke or a smaller brush";

/// Which pixels under the tip a dab may reach (module doc, **Limits**).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limits {
    Contiguous,
    Discontiguous,
}

/// Where each dab's reference colour comes from (module doc, **The rule**).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sampling {
    Continuous,
    Once,
    Swatch,
}

/// What the kernel reads of the request.
pub struct BackgroundEraserRequest {
    pub tolerance: u16,
    pub limits: Limits,
    pub sampling: Sampling,
}

/// The like-colour predicate a document compares on (module doc).
#[derive(Clone, Copy, Debug)]
pub enum LikeRule {
    /// The wand's key form on the keys of straight u16 codes (R, G and B as their
    /// nearest bytes, `selection_similar::keys`).
    Rgb,
    /// A Lab document's wand key on its stored codes.
    Lab(LabGrid),
}

/// One reference colour's range under `rule`.
pub enum Matcher {
    Rgb(ReferenceRange),
    Lab(LabWandRange, LabGrid),
}

/// `p` with its alpha read as full (module doc).
fn opaque(p: [u16; 4]) -> [u16; 4] {
    [p[0], p[1], p[2], u16::MAX]
}

impl Matcher {
    pub fn new(rule: LikeRule, reference: [u16; 4]) -> Self {
        match rule {
            // The seed is keyed as the wand's is (`selection_region::grow`); `admits`
            // keys the pixel itself.
            LikeRule::Rgb => Self::Rgb(ReferenceRange::from_seed(keys(opaque(reference)))),
            LikeRule::Lab(grid) => {
                Self::Lab(LabWandRange::from_seed(opaque(reference), grid), grid)
            }
        }
    }
    pub fn admits(&self, p: [u16; 4], tolerance: u16) -> bool {
        match self {
            Self::Rgb(range) => range.admits(opaque(p), tolerance),
            Self::Lab(range, grid) => range.admits(opaque(p), tolerance, *grid),
        }
    }
}

/// The swatch and protect colours as compare codes (alpha ignored).
#[derive(Clone, Copy, Debug, Default)]
pub struct ReferenceCodes {
    pub swatch: Option<[u16; 4]>,
    pub protect: Option<[u16; 4]>,
}

/// What one stroke will cost: the work units (module doc, **Work**), the
/// footprint `[x0, y0, x1, y1)` (`None` when no dab reaches the canvas), and
/// the kernel's own scratch: the field and the placed samples over the
/// footprint, and the largest dab box's tip, walk plane and queue.
pub struct Plan {
    pub work_units: u64,
    pub footprint: Option<[usize; 4]>,
    pub scratch_bytes: u64,
}

/// The plan of a stroke over a `dimensions` canvas: the brush's own checks
/// (`BrushRequest::plan`: the dab count and geometry), then this tool's work
/// bound, refused by name past [`MAX_SMUDGE_WORK`].
pub fn plan(brush: &BrushRequest, dimensions: (u32, u32), dabs: &[f64]) -> Result<Plan, String> {
    brush.plan(dimensions, dabs)?;
    let area = |b: [usize; 4]| (b[2] - b[0]) as u64 * (b[3] - b[1]) as u64;
    let footprint = footprint(dimensions, dabs);
    let mut work = footprint.map_or(0, area);
    let mut largest = 0;
    for d in dabs.as_chunks::<4>().0 {
        if d[2] == 0. || d[3] == 0. {
            continue;
        }
        let pixels = area(bounds(d, dimensions));
        largest = largest.max(pixels);
        work = work.saturating_add(brush.dab_work(dimensions, d) + pixels);
        if work > MAX_SMUDGE_WORK {
            return Err(WORK_REFUSAL.into());
        }
    }
    Ok(Plan {
        work_units: work,
        footprint,
        scratch_bytes: 4 * BOOKKEEPING_BYTES
            + footprint.map_or(0, area) * 16
            + largest * (8 + 1 + 4),
    })
}

/// Footprint-sized straight codes of a layer of `layer` dimensions placed at
/// canvas `offset`, row-major, `[0; 4]` (transparent) where the layer does not
/// reach: `run(ly, lx0, lx1, out)` appends the `lx1 − lx0` codes of layer row
/// `ly`'s columns `lx0..lx1`.
pub fn placed(
    footprint: [usize; 4],
    layer: (u32, u32),
    offset: (i32, i32),
    mut run: impl FnMut(u32, u32, u32, &mut Vec<[u16; 4]>) -> Result<(), String>,
    job: JobContext<'_>,
) -> Result<Vec<[u16; 4]>, String> {
    let [fx0, fy0, fx1, fy1] = footprint.map(|v| v as i64);
    let (lw, lh) = (i64::from(layer.0), i64::from(layer.1));
    let (ox, oy) = (i64::from(offset.0), i64::from(offset.1));
    let row = (fx1 - fx0) as usize;
    let mut out = reserved_vec(row * (fy1 - fy0) as usize)?;
    for y in fy0..fy1 {
        job.check()?;
        let start = out.len();
        let ly = y - oy;
        let lx0 = (fx0 - ox).clamp(0, lw);
        let lx1 = (fx1 - ox).clamp(0, lw);
        if (0..lh).contains(&ly) && lx0 < lx1 {
            out.resize(start + (lx0 + ox - fx0) as usize, [0; 4]);
            run(ly as u32, lx0 as u32, lx1 as u32, &mut out)?;
        }
        out.resize(start + row, [0; 4]);
    }
    Ok(out)
}

/// The stroke's unquantized coverage field over `footprint` (from [`plan`]),
/// row-major: the module doc's rule over `samples`, the layer's straight codes
/// placed over the same footprint ([`placed`]), compared by `rule` with the
/// request's tolerance and its `references` as compare codes.
#[allow(clippy::too_many_arguments)]
pub fn field(
    request: &BackgroundEraserRequest,
    brush: &BrushRequest,
    dimensions: (u32, u32),
    dabs: &[f64],
    footprint: [usize; 4],
    samples: &[[u16; 4]],
    rule: LikeRule,
    references: ReferenceCodes,
    job: JobContext<'_>,
) -> Result<Vec<f64>, String> {
    let [fx0, fy0, fx1, fy1] = footprint;
    let fw = fx1 - fx0;
    if samples.len() != fw * (fy1 - fy0) {
        return Err("background eraser samples differ from the footprint".into());
    }
    let mut field = reserved_vec(samples.len())?;
    field.resize(samples.len(), 0_f64);
    let tolerance = request.tolerance;
    let protect = references.protect.map(|p| Matcher::new(rule, p));
    let rotation = brush.rotation();
    let (w, h) = (dimensions.0 as usize, dimensions.1 as usize);
    let mut once: Option<[u16; 4]> = None;
    let count = (dabs.len() / 4).max(1);
    for (di, d) in dabs.as_chunks::<4>().0.iter().enumerate() {
        job.check()?;
        if d[2] == 0. || d[3] == 0. {
            continue;
        }
        let [x0, y0, x1, y1] = bounds(d, dimensions);
        if x0 >= x1 || y0 >= y1 {
            continue;
        }
        let local = |x: usize, y: usize| (y - fy0) * fw + (x - fx0);
        let (hx, hy) = (d[0].floor(), d[1].floor());
        let hot = (hx >= 0. && hy >= 0. && (hx as usize) < w && (hy as usize) < h)
            .then_some((hx as usize, hy as usize))
            .filter(|&(x, y)| (x0..x1).contains(&x) && (y0..y1).contains(&y));
        let hot_sample = hot.map(|(x, y)| samples[local(x, y)]).filter(|p| p[3] != 0);
        let reference = match request.sampling {
            Sampling::Continuous => hot_sample,
            Sampling::Once => {
                once = once.or(hot_sample);
                once
            }
            Sampling::Swatch => references.swatch,
        };
        let Some(reference) = reference else {
            continue;
        };
        let like = Matcher::new(rule, reference);
        let admits = |p: [u16; 4]| {
            p[3] != 0
                && like.admits(p, tolerance)
                && !protect.as_ref().is_some_and(|m| m.admits(p, tolerance))
        };
        // The dab's tip over its clipped box, before its opacity.
        let (bw, bh) = (x1 - x0, y1 - y0);
        let mut tip = reserved_vec(bw * bh)?;
        for y in y0..y1 {
            job.check()?;
            for x in x0..x1 {
                tip.push(brush.dab_coverage(d, rotation, x, y));
            }
        }
        let inside = |k: usize| tip[k] > 0. && admits(samples[local(x0 + k % bw, y0 + k / bw)]);
        let reached: Option<Vec<u8>> = match request.limits {
            Limits::Discontiguous => None,
            Limits::Contiguous => {
                let Some((x, y)) = hot else { continue };
                let seed = (y - y0) * bw + (x - x0);
                if !inside(seed) {
                    continue;
                }
                Some(flood(
                    (bw as u32, bh as u32),
                    [seed],
                    inside,
                    true,
                    JobContext::new(&Job::default()),
                )?)
            }
        };
        for k in 0..bw * bh {
            job.every(k)?;
            let admitted = match &reached {
                Some(mask) => mask[k] != 0,
                None => inside(k),
            };
            if admitted {
                let c = tip[k] * d[3];
                let old = &mut field[local(x0 + k % bw, y0 + k / bw)];
                *old += c * (1. - *old);
            }
        }
        job.report((di + 1) as f64 / count as f64 * 0.9, 3)?;
    }
    Ok(field)
}
