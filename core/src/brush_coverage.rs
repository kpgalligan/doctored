//! Version-one ordered native brush footprints. Binary64 dab geometry is
//! separate from the bounded request envelope; source-over coverage is rounded
//! only after the complete stroke. Soft ellipses share RAW-local smoothstep.
//!
//! Since 13A-6c-1 the binary64 field spans the stroke's FOOTPRINT `F` — the
//! union of the clipped dab boxes of every dab with nonzero diameter and
//! opacity — instead of the canvas, and a hard dab (hardness 1, not pixel
//! mode, diameter ≥ 1) CLASSIFIES each box pixel before integrating it:
//! INTERIOR pixels take coverage `1.0·d[3]`, EXTERIOR pixels are skipped, and
//! only the BAND between them runs the 8×8 sum. `evaluate` is the ONE per-pixel
//! coverage expression (pixel overlap / soft centre sample / hard 8×8 sum) and
//! `raw_local_coverage::radial` stays the ONE coverage evaluator; the retained
//! canvas-field path `reference_rasterize` (`#[doc(hidden)]`, tests only) calls
//! the same `evaluate` on every box pixel.
//!
//! EXACTNESS. Outside `F` no dab writes, so the reference's field is 0 there
//! and quantizes to 0, which the product writes directly. Inside `F` the
//! accumulation `old += c·(1 − old)` runs per pixel in dab order on both paths,
//! so it suffices that every product coverage `c` equals the reference's bit
//! for bit. Pixel, soft and sub-1-px hard pixels call `evaluate` itself. For a
//! classified hard pixel the four corners are mapped into the normalized frame
//! with `sample`'s own expressions (`cos·dx − sin·dy`, `sin·dx + cos·dy`,
//! divided by `[radius, radius·roundness]`, the distance their `hypot`), so
//! every classifier evaluation and every 8×8 sample carries the same error
//! bound. `radial` at hardness 1 returns 1.0 for computed `d ≤ 1` and 0.0 for
//! computed `d > 1`.
//! - INTERIOR iff all four corners have computed `d ≤ 1 − ε`. The normalized
//!   distance is a norm of an affine image of the pixel, hence convex, so every
//!   sample's TRUE `d` is at most the largest corner's, and its computed `d` is
//!   at most `1 − ε + 2·δ < 1`: all 64 samples return 1.0, the sum is exactly
//!   64.0 and `64.0/64.0·d[3] = 1.0·d[3]` bit for bit.
//! - EXTERIOR iff (a) the dab centre is NOT in the closed pixel square
//!   (comparisons only; the affine map is a bijection, so this is exactly "the
//!   origin lies outside the closed parallelogram P the pixel maps to") AND (b)
//!   the origin's distance to P's four edges (`artwork_coverage::distance`,
//!   min over the segments) is `≥ 1 + ε`. With the origin outside the convex
//!   P, its nearest point of P lies on the boundary, so every point of P — and
//!   so every sample — has true `d ≥ 1 + ε − δ` and computed
//!   `d ≥ 1 + ε − 2·δ > 1`: all samples return 0.0, `c = 0` and `old += 0·(1 − old)` is an
//!   identity on the field, so the write is skipped. Condition (a) is
//!   necessary: a pixel containing a sub-pixel dab or a needle has P around the
//!   origin and every edge far from it.
//! - Otherwise the pixel is BAND and runs `evaluate`.
//!
//! THE MARGIN. `ε = HARD_EDGE_MARGIN = 2^-16`. Over the validated domain —
//! canvas coordinates ≤ 1e8 (`doc::MAX_PIXELS`), and a classified dab has
//! `d[2] ≥ 1`, `roundness ≥ 0.01`, so its minor radius `r·roundness ≥ 0.005`
//! — a mapped component's error is `|Δq| ≤ (√2·2^-27 + (2 + √2)(r + 1)·2^-53)
//! / (r·roundness) < 2.2e-6` (the subtraction `x − d[0]` of values ≤ 1e8, the
//! rotation's two products and sum over `|dx|, |dy| ≤ r + 1`, the division),
//! so the normalized distance carries `δ < 3.1e-6` per evaluation (a
//! `hypot` of two such components) and `2·δ < 6.2e-6 < 2^-16 ≈ 1.53e-5` with
//! headroom. Hard dabs with `0 < d[2] < 1` are NOT classified (the minor
//! radius may fall below 0.005, outside the bound's domain): their clipped box
//! is at most 2×2 and every pixel runs `evaluate`.
//!
//! MONOTONICITY. `plan` charges `n + |F|` up front (F is computed before the
//! dab loop), then per dab: 0 for a zero dab (diameter or opacity 0), `box`
//! for a pixel-mode or soft dab, and `min(64·box, box + 64·band_bound(d[2]))`
//! for a hard one (`box` for the classifier, 64 per band pixel). The
//! pre-13A-6c-1 plan charged `2n` up front and `box·(64 | 1)` for every dab.
//! `|F| ≤ n` and each dab's charge is at most its old one, so at every dab
//! prefix the running total is at most the old running total: nothing the old
//! plan accepted is refused, and both caps and both sentences were unchanged
//! by it. The work cap `MAX_BRUSH_WORK` is now 2·10⁹ (256 million
//! before), so a 5,000 px brush can lay about 70 soft dabs on a 100 MP canvas,
//! and its sentence names the new figure; the 50,000-dab cap is as it was.
//! Scratch is `4·BOOKKEEPING_BYTES + 8·|F| + 2·n + 8·dabs.len()` (the field
//! over F, the u16 output), at most the old `12n` term.
//!
//! THE BAND BOUND. Let C be the dab's ellipse (semi-major `a = d[2]/2`) and
//! P a band pixel of a classified dab. P is not INTERIOR, so some corner lies
//! outside the (1 − ε)-ellipse; P is not EXTERIOR, so either P contains the
//! centre (while some corner lies outside the (1 − ε)-ellipse) or some edge
//! comes within normalized distance 1 + ε of the origin, i.e. P meets the
//! closed (1 + ε)-ellipse. Either way, P being connected, it meets the annulus
//! between the (1 − ε)- and (1 + ε)-ellipses, which lies inside `C ⊕ disc(ε·a)`
//! and outside `C ⊖ disc(ε·a)` (support functions: `(1 ± ε)·h_C` is within
//! `ε·a` of `h_C` because `h_C ≤ a`). A unit cell has diameter √2, so every
//! cell meeting that annulus lies in `(C ⊕ disc(ρ)) \ (C ⊖ disc(ρ))`,
//! `ρ = √2 + ε·a`, and the cells are disjoint: their count is at most
//! `area(C ⊕ disc ρ) − area(C ⊖ disc ρ) ≤ (A + Pρ + πρ²) − (A − Pρ) = 2Pρ + πρ²`
//! (Steiner for the dilation; `A − Pρ` bounds the erosion of a convex set),
//! with the perimeter `P ≤ 2πa`: `band_bound(d) = ceil(4πaρ + πρ²)`. The
//! computed tests move the annulus by `δ` (above), far inside the counting
//! slack; the suite pins `band_count ≤ band_bound`. For `d[2] < 1` the box is
//! at most 4 cells and `band_bound ≥ ceil(2π) = 7`.
//!
//! Soft ellipses share RAW-local smoothstep; hard ellipses declare an 8×8 area approximation, pixel
//! mode exact square overlap. Ordered coverage accumulates continuously, optional global opacity
//! precedes its sole u16 round, and caller output stages atomically. Legacy byte and unversioned
//! request arithmetic remains unchanged. Since 13A-6c-1 `brush_coverage::rasterize` accumulates its
//! f64 field over the stroke's FOOTPRINT (the union of the nonzero dabs' clipped boxes) and
//! classifies each pixel of a hard dab of diameter ≥ 1 exactly — INTERIOR (all four corners within
//! the `1 − HARD_EDGE_MARGIN` ellipse) takes `1.0·d[3]`, EXTERIOR (centre outside the closed pixel
//! AND every parallelogram edge at normalized distance ≥ `1 + HARD_EDGE_MARGIN`, via
//! `artwork_coverage::distance`) is skipped — so only the edge BAND runs the 8×8 sum through
//! `evaluate`, the ONE per-pixel expression; `plan` charges `n + |F|` plus `min(64·box, box +
//! 64·band_bound)` per hard dab, never above the pre-13A-6c-1 figure. The `#[doc(hidden)]`
//! canvas-field path `reference_rasterize` (with `band_count` / `band_bound` / `footprint`) is the
//! `tests/bounded_brush_footprint.rs` oracle; this module doc is the exactness, margin,
//! monotonicity and band-bound argument.
//!
//! THE ALIASED TIP (the Pencil). A request with `aliased: true` (hardness 1 only) cuts each
//! pixel's coverage, before the dab's opacity, to 1 where `evaluate` gives at least one half
//! and to 0 below: the 8×8 sum's 32 of 64 samples, pixel mode's half square. The cut lives in
//! `evaluate`, so the product, the reference and `dab_coverage` share it, and it agrees with the
//! classifier (INTERIOR's 1 and EXTERIOR's 0 are fixed points of the cut), so the exactness
//! argument above holds unchanged. A half is the rule because it keeps a dab's painted area the
//! hard dab's area to within its band: a pixel more than half inside is painted, one more than
//! half outside is not. The dab's opacity, the source-over accumulation and the one quantization
//! are untouched, so a deposit-1 aliased stroke is two-valued (0 or the request's opacity) and
//! a pressure-opacity one accumulates as any other. `plan` is unchanged: the cut costs nothing
//! beyond the band sum it already charges. Absent, the key keeps every earlier request's bytes.
//!
//! THE SHAPED STROKE (brush dynamics' tip shape). `rasterize_shaped` is `rasterize`'s one loop
//! with `(sin, cos, roundness)` taken per dab from a `shapes` list (angle, roundness per dab)
//! instead of once from the request; `rasterize` is the `None` call, so its bits are unchanged.
//! Every pair's roundness is checked at 0.01 or more (`check_shapes`), so the classification
//! argument above holds per dab, and `bounds`, `dab_work` and `band_bound` read the diameter
//! only, so `plan` stays an upper bound for any shape. Pixel and aliased requests refuse shapes:
//! a snapped square or a Pencil dab has no shape to vary.
//!
//! THE TEXTURED STROKE (brush dynamics' texture, `brush_texture`). `rasterize_textured` is the
//! same one loop with an optional texture and the canvas coordinate of the output's pixel (0, 0):
//! each written pixel's coverage `c · d[3]` is multiplied by the texture's factor at its canvas
//! pixel, `1 − depth·(1 − t)`, before the accumulation, which with the quantization is
//! unchanged. Only written pixels multiply (INTERIOR's 1, the band's and every unclassified
//! `evaluate`); EXTERIOR still skips, since `0 · factor` writes nothing either. `rasterize_shaped`
//! is the `None` call, which executes no multiply, so its bits are unchanged. The factor is one
//! bilinear read per written pixel, inside the unit `plan` already charges for it, so `plan` is
//! unchanged. Pixel and aliased requests refuse a texture (`brush_texture::TEXTURED_TIP_REFUSAL`).
//!
//! THE DUAL STROKE (brush dynamics' dual brush, `brush_dual`). `field` is `rasterize_textured`'s
//! accumulation before its quantization, returned over its footprint with the footprint's box;
//! `rasterize_textured` quantizes it as it always did, so its bits are unchanged. The dual
//! stroke takes the first tip's field `F1` (shapes and texture included) and the second tip's
//! `F2` (no shapes, no texture) from this one function and writes `quantize(F1 · F2)`: the
//! product precedes the one rounding, and a pixel outside either footprint is 0.
//!
//! THE COLOURED STROKE (brush dynamics' colour, `brush_colour`). `field_with` is `field` with a
//! hook called after each written pixel with its field index, its dab and the coverage `c` the
//! accumulation took; `field` is its no-op call, so its bits are unchanged. The coloured stroke
//! accumulates each dab's ink beside the field, `P += c·(ink − P)`, from that hook, and quantizes
//! the field through `quantized`, `rasterize_textured`'s own loop pulled out, so its coverage is
//! the uncoloured stroke's bit for bit.
//!
//! The geometry, the classifier, the field and its quantization are Blood's
//! (`blood/brush_coverage.blood`, under the same names); the requests, the plan's checks and the
//! buffers are here.
use crate::blood;
use crate::brush_texture::{BrushTexture, TEXTURED_TIP_REFUSAL};
use crate::job_control::{JobContext, CANCELLED};
use crate::precision_image::{pixel_count, reserved_vec, BOOKKEEPING_BYTES};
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
pub(crate) const WORK_REFUSAL: &str =
    "native brush exceeds 2 billion footprint work units; use a shorter stroke or a smaller brush";
/// A shaped stroke's list refusal (`check_shapes`); a NULL list refuses with it too.
pub const SHAPES_REFUSAL: &str =
    "native brush shapes hold an angle from -180 to 180 and a roundness from 0.01 to 1 per dab";
/// A shaped stroke on a pixel or aliased request (`check_shapes`).
const SHAPED_TIP_REFUSAL: &str = "native brush shapes require a stamped tip that is not aliased";
/// Normalized-d classification margin, 2^-16 (`blood/brush_coverage.blood` has the copy the
/// classifier reads). Covers TWICE the f64 error bound of the
/// normalized distance over the validated domain — canvas coordinates <= 1e8 (doc::MAX_PIXELS),
/// minor radius radius*roundness >= 0.005 (classified dabs have d[2] >= 1, roundness >= 0.01):
/// |Δq| per component <= (√2·2^-27 + (2+√2)(r+1)·2^-53) / (r·roundness) < 2.2e-6, so
/// |Δd| < 3.1e-6 per evaluation and 2·3.1e-6 < 2^-16 with headroom (module doc states this).
pub const HARD_EDGE_MARGIN: f64 = 1.52587890625e-5;
/// A parsed request, in the layout Blood shares.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[repr(C)]
pub struct BrushRequest {
    version: u32,
    hardness: f64,
    roundness: f64,
    angle_degrees: f64,
    #[serde(deserialize_with = "flag")]
    pixel: u32,
    #[serde(default = "one")]
    opacity: f64,
    /// The Pencil's tip: coverage cut at one half (module doc, THE ALIASED TIP).
    #[serde(default, deserialize_with = "flag")]
    aliased: u32,
}
pub struct BrushPlan {
    pub scratch_bytes: u64,
    pub output_samples: usize,
    pub work_units: u64,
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
        if request.aliased != 0 && request.hardness < 1. {
            return Err("native brush aliased tip requires hardness 1".into());
        }
        Ok(request)
    }
    pub fn plan(&self, dimensions: (u32, u32), dabs: &[f64]) -> Result<BrushPlan, String> {
        let count = pixel_count(dimensions.0, dimensions.1)?;
        // The ordering guard: refuse an over-long or ragged list before `footprint` walks it.
        check_count(dabs)?;
        let field = footprint(dimensions, dabs).map_or(0, area);
        let start = count as u64 + field;
        let mut work = 0;
        let (request, (w, h)) = (std::slice::from_ref(self), dimensions);
        match blood::brush_work(request, w, h, dabs, start, MAX_BRUSH_WORK, &mut work) {
            blood::DONE => {}
            INVALID_DAB => return Err(DAB_REFUSAL.into()),
            _ => return Err(WORK_REFUSAL.into()),
        }
        if work > MAX_BRUSH_WORK {
            return Err(WORK_REFUSAL.into());
        }
        Ok(BrushPlan {
            scratch_bytes: 4 * BOOKKEEPING_BYTES
                + field * 8
                + count as u64 * 2
                + dabs.len() as u64 * 8,
            output_samples: count,
            work_units: work,
        })
    }
    pub(crate) fn rasterize(
        &self,
        dimensions: (u32, u32),
        dabs: &[f64],
        job: JobContext<'_>,
    ) -> Result<Vec<u16>, String> {
        self.rasterize_shaped(dimensions, dabs, None, job)
    }
    /// The shaped stroke's refusals (module doc, THE SHAPED STROKE): a pixel or
    /// aliased request, and a `shapes` list that is not one finite pair per dab
    /// with the angle in −180…180 and the roundness in 0.01…1.
    pub(crate) fn check_shapes(&self, dabs: &[f64], shapes: &[f64]) -> Result<(), String> {
        if self.pixel != 0 || self.aliased != 0 {
            return Err(SHAPED_TIP_REFUSAL.into());
        }
        // A NaN or infinite value lies in neither closed range.
        let pair = |s: &[f64; 2]| (-180. ..=180.).contains(&s[0]) && (0.01..=1.).contains(&s[1]);
        if shapes.len() != dabs.len() / 2 || !shapes.as_chunks::<2>().0.iter().all(pair) {
            return Err(SHAPES_REFUSAL.into());
        }
        Ok(())
    }
    /// `rasterize` with one `(angle_degrees, roundness)` pair per dab from
    /// `shapes`, or the request's for every dab when `None` (module doc, THE
    /// SHAPED STROKE). `shapes` must have passed `check_shapes`.
    pub(crate) fn rasterize_shaped(
        &self,
        dimensions: (u32, u32),
        dabs: &[f64],
        shapes: Option<&[f64]>,
        job: JobContext<'_>,
    ) -> Result<Vec<u16>, String> {
        self.rasterize_textured(dimensions, dabs, shapes, None, job)
    }
    /// `rasterize_shaped` with an optional texture and the canvas coordinate
    /// of the output's pixel (0, 0): output pixel (x, y) reads the texture's
    /// factor at canvas (x + ox, y + oy) (module doc, THE TEXTURED STROKE).
    /// Refuses a texture on a pixel or aliased request.
    pub(crate) fn rasterize_textured(
        &self,
        dimensions: (u32, u32),
        dabs: &[f64],
        shapes: Option<&[f64]>,
        texture: Option<(&BrushTexture, (i64, i64))>,
        job: JobContext<'_>,
    ) -> Result<Vec<u16>, String> {
        let plan = self.plan(dimensions, dabs)?;
        if let Some(shapes) = shapes {
            self.check_shapes(dabs, shapes)?;
        }
        if texture.is_some() && !self.stamped() {
            return Err(TEXTURED_TIP_REFUSAL.into());
        }
        let (field, bounds) = self.field(dimensions, dabs, shapes, texture, (0., 0.9), job)?;
        self.quantized(dimensions, plan.output_samples, &field, bounds, job)
    }
    /// The canvas u16 coverage of `field` over its footprint `bounds`: each
    /// pixel's one quantization, 0 outside the footprint. `samples` is the
    /// plan's output count (`rasterize_textured`'s loop, pulled out for the
    /// coloured stroke, module doc).
    pub(crate) fn quantized(
        &self,
        dimensions: (u32, u32),
        samples: usize,
        field: &[f64],
        bounds: [usize; 4],
        job: JobContext<'_>,
    ) -> Result<Vec<u16>, String> {
        let mut output = reserved_vec(samples)?;
        output.resize(samples, 0);
        let (request, (w, h)) = (std::slice::from_ref(self), dimensions);
        let host = blood::host(&job);
        let answer = blood::brush_quantized(request, w, h, field, &bounds, host, &mut output);
        if answer == blood::CANCELLED {
            return Err(CANCELLED.into());
        }
        Ok(output)
    }
    /// The stroke's binary64 coverage over its footprint, before the one
    /// quantization, and the footprint `[x0, y0, x1, y1)` (all zero when no dab
    /// writes): `rasterize_textured`'s accumulation (module doc), its shapes and
    /// texture already checked by the caller. Each dab's progress is reported
    /// along `progress`'s `(start, end)`; `rasterize_textured` passes `(0, 0.9)`.
    #[allow(clippy::type_complexity)]
    pub(crate) fn field(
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
            &[],
            &mut [],
        )
    }
    /// [`Self::field`] that also lays `inks` (three values a dab) into `ink`
    /// (three a footprint pixel, zeroed) by the coverage the accumulation
    /// takes at each written pixel (shape, texture and deposit included): the
    /// coloured stroke (module doc, THE COLOURED STROKE). Both are empty for
    /// a stroke without colour.
    #[allow(clippy::type_complexity, clippy::too_many_arguments)]
    pub(crate) fn field_with(
        &self,
        dimensions: (u32, u32),
        dabs: &[f64],
        shapes: Option<&[f64]>,
        texture: Option<(&BrushTexture, (i64, i64))>,
        progress: (f64, f64),
        job: JobContext<'_>,
        inks: &[f64],
        ink: &mut [f64],
    ) -> Result<(Vec<f64>, [usize; 4]), String> {
        let bounds_of = footprint(dimensions, dabs).unwrap_or([0; 4]);
        let [fx0, fy0, fx1, fy1] = bounds_of;
        let samples = (fx1 - fx0) * (fy1 - fy0);
        let mut field = reserved_vec(samples)?;
        field.resize(samples, 0_f64);
        let (placed, texels, (ox, oy)): (&[_], &[f32], _) = match texture {
            Some((texture, origin)) => (texture.placed(), texture.texels(), origin),
            None => (&[], &[], (0, 0)),
        };
        let answer = blood::brush_field(
            std::slice::from_ref(self),
            dimensions.0,
            dimensions.1,
            dabs,
            shapes.unwrap_or(&[]),
            placed,
            texels,
            ox,
            oy,
            &[progress.0, progress.1],
            blood::host(&job),
            &bounds_of,
            &mut field,
            inks,
            ink,
        );
        if answer == blood::CANCELLED {
            return Err(CANCELLED.into());
        }
        Ok((field, bounds_of))
    }
    /// The pre-13A-6c-1 path: canvas-sized f64 field, every dab's box, 8x8 on every hard pixel,
    /// same accumulation and quantization, geometry validated, NO work cap (tests only).
    #[doc(hidden)]
    pub fn reference_rasterize(
        &self,
        dimensions: (u32, u32),
        dabs: &[f64],
    ) -> Result<Vec<u16>, String> {
        let count = pixel_count(dimensions.0, dimensions.1)?;
        check_count(dabs)?;
        // The dabs' geometry alone: no charge passes the largest cap.
        let (request, (w, h)) = (std::slice::from_ref(self), dimensions);
        if blood::brush_work(request, w, h, dabs, 0, u64::MAX, &mut 0) == INVALID_DAB {
            return Err(DAB_REFUSAL.into());
        }
        let mut output = reserved_vec(count)?;
        output.resize(count, 0);
        blood::brush_reference(request, w, h, dabs, &mut output);
        Ok(output)
    }
    /// Pixels of `dab`'s clipped box the classifier sends to the 8x8 loop (0 for pixel/soft dabs;
    /// the whole clipped box for hard dabs with 0 < d[2] < 1).
    #[doc(hidden)]
    pub fn band_count(&self, dimensions: (u32, u32), dab: &[f64]) -> u64 {
        let mut out = 0;
        let (request, (w, h)) = (std::slice::from_ref(self), dimensions);
        blood::brush_band_count(request, w, h, dab, &mut out);
        out
    }
    /// `(sin, cos)` of the tip angle, as `rasterize` computes it once per
    /// stroke: the pair `dab_coverage` takes.
    pub(crate) fn rotation(&self) -> (f64, f64) {
        let (mut sin, mut cos) = (0.0, 0.0);
        blood::brush_rotation(std::slice::from_ref(self), &mut sin, &mut cos);
        (sin, cos)
    }
    /// One dab's coverage of pixel `(x, y)`, before the dab's opacity, exactly
    /// as `rasterize` computes it: a hard dab of diameter ≥ 1 is classified
    /// (1 inside, 0 outside, the 8×8 sum on the band), every other dab runs
    /// `evaluate`. For the per-dab walks that cannot use the accumulated
    /// stroke field (`retouch_smudge`).
    pub(crate) fn dab_coverage(
        &self,
        dab: &[f64],
        rotation: (f64, f64),
        x: usize,
        y: usize,
    ) -> f64 {
        let mut out = 0.0;
        let (request, (sin, cos)) = (std::slice::from_ref(self), rotation);
        blood::brush_dab_coverage(request, dab, sin, cos, x, y, &mut out);
        out
    }
    /// `plan`'s charge for one dab (module doc, MONOTONICITY): 0 for a zero
    /// dab, its clipped box for a pixel-mode or soft dab, and `min(64·box,
    /// box + 64·band_bound)` for a hard one.
    pub(crate) fn dab_work(&self, dimensions: (u32, u32), dab: &[f64]) -> u64 {
        let mut out = 0;
        let (request, (w, h)) = (std::slice::from_ref(self), dimensions);
        blood::brush_dab_work(request, w, h, dab, &mut out);
        out
    }
    /// A stamped tip: neither the pixel brush's snapped square nor the Pencil's
    /// aliased cut, the tips a texture or a dual brush may modulate.
    pub(crate) fn stamped(&self) -> bool {
        self.pixel == 0 && self.aliased == 0
    }
    /// The stroke's one rounding: the accumulated field at the request's
    /// opacity, as a u16 code (`background_eraser` quantizes its field here too).
    pub(crate) fn quantize(&self, value: f64) -> u16 {
        let mut out = 0;
        blood::brush_quantize(std::slice::from_ref(self), value, &mut out);
        out
    }
}
/// `blood::brush_work`'s answer for a dab whose geometry is refused.
const INVALID_DAB: i32 = 3;
const DAB_REFUSAL: &str = "native brush dab coordinates, diameter or opacity are invalid";
/// The tuple-count cap.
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
    let mut out = 0;
    blood::brush_band_bound(diameter, &mut out);
    out
}
/// [x0, y0, x1, y1) = union of `bounds` over dabs with d[2] > 0 && d[3] > 0; None when that union is empty.
#[doc(hidden)]
pub fn footprint(dimensions: (u32, u32), dabs: &[f64]) -> Option<[usize; 4]> {
    let (mut out, mut found) = ([0; 4], false);
    blood::brush_footprint(dimensions.0, dimensions.1, dabs, &mut out, &mut found);
    found.then_some(out)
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
/// A JSON bool as the 0 or 1 the shared layout holds.
fn flag<'de, D: serde::Deserializer<'de>>(value: D) -> Result<u32, D::Error> {
    bool::deserialize(value).map(u32::from)
}
/// One dab's box `[x0, y0, x1, y1)` clipped to the canvas.
pub(crate) fn bounds(d: &[f64], (w, h): (u32, u32)) -> [usize; 4] {
    let mut out = [0; 4];
    blood::brush_bounds(d, w, h, &mut out);
    out
}
