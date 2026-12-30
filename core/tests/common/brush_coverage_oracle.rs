//! The Rust kernel `blood/brush_coverage.blood` replaced, kept as its oracle: the core's own code as it
//! stood, with the ellipse and the segment distance it calls.

use crate::brush_texture_oracle::BrushTexture;
use crate::job_oracle::{reserved_vec, JobContext};
use serde::Deserialize;

pub const MAX_BRUSH_DABS: usize = 50_000;
/// The work one native brush job may plan: 2·10⁹, the figure of the
/// interactive budget (`precision_render::MAX_WORK_UNITS`), about 70 soft
/// 5,000 px dabs on a 100 MP canvas. It was 256 million before.
pub const MAX_BRUSH_WORK: u64 = 2_000_000_000;
/// The work one Smudge stroke may plan: the figure `MAX_BRUSH_WORK`
/// had before it was raised. Smudge walks its stroke a pixel at a time
/// (`retouch_smudge`: one whole dab per sub-step), and the canvas runs the
/// 8-bit stroke synchronously on its final tick, so it keeps the bound that
/// was sized for a synchronous stroke rather than the brush job's. With the
/// tool's largest tip, 200 px, that is about 6,270 px of travel soft
/// (40,805 units a sub-step) and 1,650 px hard (155,109).
pub const MAX_SMUDGE_WORK: u64 = 256_000_000;
/// [`MAX_BRUSH_WORK`]'s refusal. Kept: a stroke is gesture input the
/// canvas rasterizes on every tick, so the sentence says what to do instead.
pub const WORK_REFUSAL: &str =
    "native brush exceeds 2 billion footprint work units; use a shorter stroke or a smaller brush";
/// Normalized-d classification margin, 2^-16. Covers TWICE the f64 error bound of the
/// normalized distance over the validated domain — canvas coordinates <= 1e8 (doc::MAX_PIXELS),
/// minor radius radius*roundness >= 0.005 (classified dabs have d[2] >= 1, roundness >= 0.01):
/// |Δq| per component <= (√2·2^-27 + (2+√2)(r+1)·2^-53) / (r·roundness) < 2.2e-6, so
/// |Δd| < 3.1e-6 per evaluation and 2·3.1e-6 < 2^-16 with headroom (module doc states this).
pub const HARD_EDGE_MARGIN: f64 = 1.52587890625e-5;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrushRequest {
    version: u32,
    hardness: f64,
    roundness: f64,
    angle_degrees: f64,
    pixel: bool,
    #[serde(default = "one")]
    opacity: f64,
    /// The Pencil's tip: coverage cut at one half (module doc, THE ALIASED TIP).
    #[serde(default)]
    aliased: bool,
}
pub struct BrushPlan {
    pub output_samples: usize,
    pub work_units: u64,
}
/// One dab's geometry in the frame `sample` evaluates.
struct Tip<'a> {
    d: &'a [f64],
    radius: f64,
    minor: f64,
    sin: f64,
    cos: f64,
}
/// A classified hard pixel.
#[derive(PartialEq)]
enum Class {
    Interior,
    Exterior,
    Band,
}
impl Tip<'_> {
    /// SoftBrush's positive tip angle is counterclockwise on screen. In y-down
    /// canvas coordinates its inverse rotates by +angle.
    fn frame(&self, x: f64, y: f64) -> [f64; 2] {
        let (dx, dy) = (x - self.d[0], y - self.d[1]);
        [self.cos * dx - self.sin * dy, self.sin * dx + self.cos * dy]
    }
    fn sample(&self, x: f64, y: f64, hardness: f64) -> f64 {
        radial(
            self.frame(x, y),
            [0.; 2],
            [self.radius, self.minor],
            hardness,
        )
    }
    /// The frame point `radial` divides: its `hypot` is `radial`'s `d`.
    fn normalized(&self, x: f64, y: f64) -> [f64; 2] {
        let p = self.frame(x, y);
        [p[0] / self.radius, p[1] / self.minor]
    }
    /// The module doc's classification of pixel `(x, y)` of a hard dab with
    /// `d[2] >= 1`.
    fn classify(&self, x: usize, y: usize) -> Class {
        let (left, top) = (x as f64, y as f64);
        let (right, bottom) = (left + 1., top + 1.);
        let q = [
            self.normalized(left, top),
            self.normalized(right, top),
            self.normalized(right, bottom),
            self.normalized(left, bottom),
        ];
        if q.iter().all(|p| p[0].hypot(p[1]) <= 1. - HARD_EDGE_MARGIN) {
            return Class::Interior;
        }
        let d = self.d;
        let contains = left <= d[0] && d[0] <= right && top <= d[1] && d[1] <= bottom;
        if !contains
            && (0..4)
                .map(|i| distance([0.; 2], q[i], q[(i + 1) % 4]))
                .fold(f64::INFINITY, f64::min)
                >= 1. + HARD_EDGE_MARGIN
        {
            Class::Exterior
        } else {
            Class::Band
        }
    }
}
impl BrushRequest {
    pub fn parse(text: &str) -> Result<Self, String> {
        let request: Self =
            serde_json::from_str(text).map_err(|e| format!("invalid native brush request: {e}"))?;
        if request.version != 1
            || !unit(request.hardness)
            || !unit(request.opacity)
            || !request.roundness.is_finite()
            || !(0.01..=1.).contains(&request.roundness)
            || !request.angle_degrees.is_finite()
            || !(-180. ..=180.).contains(&request.angle_degrees)
        {
            return Err("native brush requires version1 and normalized valid geometry".into());
        }
        if request.aliased && request.hardness < 1. {
            return Err("native brush aliased tip requires hardness 1".into());
        }
        Ok(request)
    }
    pub fn plan(&self, dimensions: (u32, u32), dabs: &[f64]) -> Result<BrushPlan, String> {
        let count = dimensions.0 as usize * dimensions.1 as usize;
        // The ordering guard: refuse an over-long or ragged list before `footprint` walks it
        // (`validate_dabs` below repeats the check).
        check_count(dabs)?;
        let field = footprint(dimensions, dabs).map_or(0, area);
        let mut work = count as u64 + field;
        validate_dabs(dabs, |d| {
            work += self.dab_work(dimensions, d);
            if work > MAX_BRUSH_WORK {
                return Err(WORK_REFUSAL.into());
            }
            Ok(())
        })?;
        if work > MAX_BRUSH_WORK {
            return Err(WORK_REFUSAL.into());
        }
        Ok(BrushPlan {
            output_samples: count,
            work_units: work,
        })
    }
    /// `rasterize_shaped` with an optional texture and the canvas coordinate
    /// of the output's pixel (0, 0): output pixel (x, y) reads the texture's
    /// factor at canvas (x + ox, y + oy) (module doc, THE TEXTURED STROKE).
    /// Refuses a texture on a pixel or aliased request.
    pub fn rasterize_textured(
        &self,
        dimensions: (u32, u32),
        dabs: &[f64],
        shapes: Option<&[f64]>,
        texture: Option<(&BrushTexture, (i64, i64))>,
        job: JobContext<'_>,
    ) -> Result<Vec<u16>, String> {
        let plan = self.plan(dimensions, dabs)?;
        let (field, bounds) = self.field(dimensions, dabs, shapes, texture, (0., 0.9), job)?;
        self.quantized(dimensions, plan.output_samples, &field, bounds, job)
    }
    /// The canvas u16 coverage of `field` over its footprint `bounds`: each
    /// pixel's one quantization, 0 outside the footprint. `samples` is the
    /// plan's output count (`rasterize_textured`'s loop, pulled out for the
    /// coloured stroke, module doc).
    pub fn quantized(
        &self,
        dimensions: (u32, u32),
        samples: usize,
        field: &[f64],
        bounds: [usize; 4],
        job: JobContext<'_>,
    ) -> Result<Vec<u16>, String> {
        let [fx0, fy0, fx1, fy1] = bounds;
        let fw = fx1 - fx0;
        let (width, height) = (dimensions.0 as usize, dimensions.1 as usize);
        let mut output = reserved_vec(samples)?;
        let mut i = 0;
        for y in 0..height {
            for x in 0..width {
                job.every(i)?;
                i += 1;
                let value = if (fx0..fx1).contains(&x) && (fy0..fy1).contains(&y) {
                    field[(y - fy0) * fw + (x - fx0)]
                } else {
                    0.
                };
                output.push(self.quantize(value));
            }
        }
        job.check()?;
        Ok(output)
    }
    /// The stroke's binary64 coverage over its footprint, before the one
    /// quantization, and the footprint `[x0, y0, x1, y1)` (all zero when no dab
    /// writes): `rasterize_textured`'s accumulation (module doc), its shapes and
    /// texture already checked by the caller. Each dab's progress is reported
    /// along `progress`'s `(start, end)`; `rasterize_textured` passes `(0, 0.9)`.
    #[allow(clippy::type_complexity)]
    pub fn field(
        &self,
        dimensions: (u32, u32),
        dabs: &[f64],
        shapes: Option<&[f64]>,
        texture: Option<(&BrushTexture, (i64, i64))>,
        progress: (f64, f64),
        job: JobContext<'_>,
    ) -> Result<(Vec<f64>, [usize; 4]), String> {
        self.field_with(
            dimensions,
            dabs,
            shapes,
            texture,
            progress,
            job,
            |_, _, _| {},
        )
    }
    /// [`Self::field`] that calls `each(field index, dab index, coverage)`
    /// after every written pixel, `coverage` the value the accumulation
    /// just took (shape, texture and deposit included): the coloured
    /// stroke's hook (module doc, THE COLOURED STROKE).
    #[allow(clippy::type_complexity, clippy::too_many_arguments)]
    pub fn field_with(
        &self,
        dimensions: (u32, u32),
        dabs: &[f64],
        shapes: Option<&[f64]>,
        texture: Option<(&BrushTexture, (i64, i64))>,
        progress: (f64, f64),
        job: JobContext<'_>,
        mut each: impl FnMut(usize, usize, f64),
    ) -> Result<(Vec<f64>, [usize; 4]), String> {
        let bounds_of = footprint(dimensions, dabs).unwrap_or([0; 4]);
        let [fx0, fy0, fx1, fy1] = bounds_of;
        let fw = fx1 - fx0;
        let samples = fw * (fy1 - fy0);
        let mut field = reserved_vec(samples)?;
        for i in 0..samples {
            job.every(i)?;
            field.push(0_f64);
        }
        let (sin, cos) = self.angle_degrees.to_radians().sin_cos();
        for (di, d) in dabs.as_chunks::<4>().0.iter().enumerate() {
            job.check()?;
            if d[2] == 0. || d[3] == 0. {
                continue;
            }
            let [x0, y0, x1, y1] = bounds(d, dimensions);
            let tip = match shapes {
                None => self.tip(d, sin, cos, self.roundness),
                Some(s) => {
                    let (sin, cos) = s[2 * di].to_radians().sin_cos();
                    self.tip(d, sin, cos, s[2 * di + 1])
                }
            };
            let classified = self.classifies() && d[2] >= 1.;
            for y in y0..y1 {
                job.check()?;
                for x in x0..x1 {
                    job.every(x)?;
                    let mut coverage = if !classified {
                        self.evaluate(&tip, x, y)
                    } else {
                        match tip.classify(x, y) {
                            Class::Interior => 1.,
                            Class::Exterior => continue,
                            Class::Band => self.evaluate(&tip, x, y),
                        }
                    } * d[3];
                    if let Some((texture, (ox, oy))) = texture {
                        coverage *= texture
                            .factor((x as i64).saturating_add(ox), (y as i64).saturating_add(oy));
                    }
                    let at = (y - fy0) * fw + (x - fx0);
                    let old = &mut field[at];
                    *old += coverage * (1. - *old);
                    each(at, di, coverage);
                }
            }
            let done = (di + 1) as f64 / (dabs.len() / 4).max(1) as f64;
            job.report(progress.0 + done * (progress.1 - progress.0), 3)?;
        }
        Ok((field, bounds_of))
    }
    /// Pixels of `dab`'s clipped box the classifier sends to the 8x8 loop (0 for pixel/soft dabs;
    /// the whole clipped box for hard dabs with 0 < d[2] < 1).
    #[doc(hidden)]
    pub fn band_count(&self, dimensions: (u32, u32), dab: &[f64]) -> u64 {
        if dab.len() < 4 || !self.classifies() || dab[2] == 0. || dab[3] == 0. {
            return 0;
        }
        let [x0, y0, x1, y1] = bounds(dab, dimensions);
        if dab[2] < 1. {
            return (x1 - x0) as u64 * (y1 - y0) as u64;
        }
        let (sin, cos) = self.angle_degrees.to_radians().sin_cos();
        let tip = self.tip(dab, sin, cos, self.roundness);
        (y0..y1)
            .flat_map(|y| (x0..x1).map(move |x| (x, y)))
            .filter(|&(x, y)| tip.classify(x, y) == Class::Band)
            .count() as u64
    }
    /// `(sin, cos)` of the tip angle, as `rasterize` computes it once per
    /// stroke: the pair `dab_coverage` takes.
    pub fn rotation(&self) -> (f64, f64) {
        self.angle_degrees.to_radians().sin_cos()
    }
    /// One dab's coverage of pixel `(x, y)`, before the dab's opacity, exactly
    /// as `rasterize` computes it: a hard dab of diameter ≥ 1 is classified
    /// (1 inside, 0 outside, the 8×8 sum on the band), every other dab runs
    /// `evaluate`. For the per-dab walks that cannot use the accumulated
    /// stroke field (`retouch_smudge`).
    pub fn dab_coverage(&self, dab: &[f64], rotation: (f64, f64), x: usize, y: usize) -> f64 {
        let tip = self.tip(dab, rotation.0, rotation.1, self.roundness);
        if self.classifies() && dab[2] >= 1. {
            match tip.classify(x, y) {
                Class::Interior => 1.,
                Class::Exterior => 0.,
                Class::Band => self.evaluate(&tip, x, y),
            }
        } else {
            self.evaluate(&tip, x, y)
        }
    }
    /// `plan`'s charge for one dab (module doc, MONOTONICITY): 0 for a zero
    /// dab, its clipped box for a pixel-mode or soft dab, and `min(64·box,
    /// box + 64·band_bound)` for a hard one.
    pub fn dab_work(&self, dimensions: (u32, u32), dab: &[f64]) -> u64 {
        if dab[2] == 0. || dab[3] == 0. {
            return 0;
        }
        let [x0, y0, x1, y1] = bounds(dab, dimensions);
        let pixels = (x1 - x0) as u64 * (y1 - y0) as u64;
        if self.classifies() {
            (64 * pixels).min(pixels + 64 * band_bound(dab[2]))
        } else {
            pixels
        }
    }
    /// Hard dabs (hardness 1, not pixel mode) integrate 8x8 and are classified.
    fn classifies(&self) -> bool {
        !self.pixel && self.hardness >= 1.
    }
    fn tip<'a>(&self, d: &'a [f64], sin: f64, cos: f64, roundness: f64) -> Tip<'a> {
        let radius = d[2] / 2.;
        Tip {
            d,
            radius,
            minor: radius * roundness,
            sin,
            cos,
        }
    }
    /// THE per-pixel coverage expression, before the dab's opacity: the
    /// reference and the product both call it. An aliased tip cuts it at
    /// one half (module doc, THE ALIASED TIP).
    fn evaluate(&self, tip: &Tip<'_>, x: usize, y: usize) -> f64 {
        let coverage = self.continuous(tip, x, y);
        if !self.aliased {
            coverage
        } else if coverage >= 0.5 {
            1.
        } else {
            0.
        }
    }
    fn continuous(&self, tip: &Tip<'_>, x: usize, y: usize) -> f64 {
        let d = tip.d;
        if self.pixel {
            // Pixel mode integrates an axis-aligned square exactly;
            // diameter1 at a pixel center is one full native sample.
            let radius = tip.radius;
            let overlap =
                |p: f64, c: f64| ((p + 1.).min(c + radius) - p.max(c - radius)).clamp(0., 1.);
            overlap(x as f64, d[0]) * overlap(y as f64, d[1])
        } else if self.hardness < 1. {
            tip.sample(x as f64 + 0.5, y as f64 + 0.5, self.hardness)
        } else {
            // Fixed 8x8 area integration is an explicit version1
            // hard-edge approximation, independent of byte brushes.
            let mut sum = 0.;
            for sy in 0..8 {
                for sx in 0..8 {
                    sum += tip.sample(
                        x as f64 + (sx as f64 + 0.5) / 8.,
                        y as f64 + (sy as f64 + 0.5) / 8.,
                        self.hardness,
                    );
                }
            }
            sum / 64.
        }
    }
    /// The stroke's one rounding: the accumulated field at the request's
    /// opacity, as a u16 code (`background_eraser` quantizes its field here too).
    pub fn quantize(&self, value: f64) -> u16 {
        (value.clamp(0., 1.) * self.opacity * 65535.).round() as u16
    }
}
/// The tuple-count cap, then each dab's geometry, calling `each` after each
/// valid dab (so a charge refusal on dab k precedes a geometry refusal on
/// dab k + 1, as before).
fn validate_dabs(
    dabs: &[f64],
    mut each: impl FnMut(&[f64]) -> Result<(), String>,
) -> Result<(), String> {
    check_count(dabs)?;
    for d in dabs.as_chunks::<4>().0 {
        // A finite explicit geometry ceiling prevents huge off-canvas
        // coordinates from saturating integer conversions silently.
        if d.iter().any(|v| !v.is_finite())
            || d[0].abs() > 1_000_000_000.
            || d[1].abs() > 1_000_000_000.
            || !(0. ..=1_000_000.).contains(&d[2])
            || !unit(d[3])
        {
            return Err("native brush dab coordinates, diameter or opacity are invalid".into());
        }
        each(d)?;
    }
    Ok(())
}
fn check_count(dabs: &[f64]) -> Result<(), String> {
    if !dabs.len().is_multiple_of(4) || dabs.len() / 4 > MAX_BRUSH_DABS {
        return Err(
            "native brush exceeds 50000 dabs or has incomplete tuples; use a shorter stroke or wider spacing"
                .into(),
        );
    }
    Ok(())
}
/// ceil(4*pi*a*rho + pi*rho^2), a = diameter/2, rho = sqrt(2) + HARD_EDGE_MARGIN*a (the Steiner bound, module doc).
#[doc(hidden)]
pub fn band_bound(diameter: f64) -> u64 {
    let a = diameter / 2.;
    let rho = std::f64::consts::SQRT_2 + HARD_EDGE_MARGIN * a;
    (4. * std::f64::consts::PI * a * rho + std::f64::consts::PI * rho * rho).ceil() as u64
}
/// [x0, y0, x1, y1) = union of `bounds` over dabs with d[2] > 0 && d[3] > 0; None when that union is empty.
#[doc(hidden)]
pub fn footprint(dimensions: (u32, u32), dabs: &[f64]) -> Option<[usize; 4]> {
    dabs.as_chunks::<4>()
        .0
        .iter()
        .filter(|d| d[2] > 0. && d[3] > 0.)
        .map(|d| bounds(d, dimensions))
        .filter(|b| b[0] < b[2] && b[1] < b[3])
        .reduce(|a, b| {
            [
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[2].max(b[2]),
                a[3].max(b[3]),
            ]
        })
}
fn area(f: [usize; 4]) -> u64 {
    (f[2] - f[0]) as u64 * (f[3] - f[1]) as u64
}
fn unit(v: f64) -> bool {
    v.is_finite() && (0. ..=1.).contains(&v)
}
fn one() -> f64 {
    1.
}
/// One dab's box `[x0, y0, x1, y1)` clipped to the canvas.
pub fn bounds(d: &[f64], (w, h): (u32, u32)) -> [usize; 4] {
    let radius = d[2] / 2.;
    [
        (d[0] - radius).floor().clamp(0., f64::from(w)) as usize,
        (d[1] - radius).floor().clamp(0., f64::from(h)) as usize,
        (d[0] + radius).ceil().clamp(0., f64::from(w)) as usize,
        (d[1] + radius).ceil().clamp(0., f64::from(h)) as usize,
    ]
}

pub fn radial(p: [f64; 2], center: [f64; 2], radius: [f64; 2], hardness: f64) -> f64 {
    let d = ((p[0] - center[0]) / radius[0]).hypot((p[1] - center[1]) / radius[1]);
    if d <= hardness {
        1.0
    } else if d >= 1.0 {
        0.0
    } else {
        let t = (d - hardness) / (1.0 - hardness);
        1.0 - t * t * (3.0 - 2.0 * t)
    }
}

pub fn distance(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let length = dx * dx + dy * dy;
    let t = if length == 0.0 {
        0.0
    } else {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / length).clamp(0.0, 1.0)
    };
    (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
}
