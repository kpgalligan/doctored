//! KERNEL: the Art History Brush — a click turns into a set of
//! seeded, stylized strokes, each coloured from the History Brush's source
//! state at its start and painted through the caller's composite.
//!
//! The request is the tool's options: a Style (one of ten), the Area (px)
//! the strokes start in, the Tolerance (%) that keeps them where the source
//! differs from the current pixels, the Opacity, the blend mode (one of
//! seven) and the seed. The brush tip and the dabs are `dr_brush_u16`'s.
//! Everything here is in CANVAS coordinates; the adapters
//! (`doc_art_history`, `cmyk_art_history`) read the samples and write the
//! layer.
//!
//! # Clicks
//!
//! The first dab is a click, then every dab at least `max(area/2, its
//! diameter, 1)` px from the last click: a drag lays fresh clusters as it
//! moves, never a cluster per spacing step. Click `k` draws stroke `s` from
//! `SplitMix64::at(seed, k, s, 0)`, a positional stream, so a dab prefix is
//! a stroke prefix: the canvas's growing stroke and the committed one agree.
//!
//! # A click's strokes
//!
//! `N = clamp(round(ν·(A/D)²), 1, 64)` strokes (`N = 1` at `A = 0`), `D` the
//! click dab's diameter and `ν` the style's density (the table, fitted to
//! Photoshop's whole-stroke counts per click). Each starts uniform in the
//! disc of radius `A/2` about the click and is skipped (its draws still
//! consumed) when the source there is `None` (off the canvas or the source
//! layer), or when the premultiplied max-channel `|source − current| × 100 <
//! tolerance` (Photoshop's take: no stroke STARTS where the states agree,
//! though one may run into such a region). Its colour is the source at the
//! start pixel, ONE colour for the whole stroke (take1: every whole stroke
//! of Photoshop's is one exact colour, the source at one end of it); its
//! alpha is the source's alpha × the click dab's opacity × the request's
//! opacity.
//!
//! The path steps `D/4` for `L·D·(1 + u)` px, `u` uniform in ±0.2 (Tight) or
//! ±0.5 (Loose). The heading at each step is `base + jitter + curl`: jitter
//! is drawn once a stroke (±`TIGHT_JITTER_DEGREES` Tight,
//! ±`LOOSE_JITTER_DEGREES` Loose); the curl offset starts at 0 and adds
//! `CURL_SIGN·κ/4` a step, so a curl style turns `κ` radians per brush
//! diameter of travel, always the same way, on top of the base. Every style
//! with a path, Tight and Loose alike, takes its base from the source's
//! iso-LUMINANCE direction (`iso_luma_direction`: the minor eigenvector of
//! the luma structure tensor around the step, oriented so the brighter side
//! lies on the stroke's right; take1 found Photoshop's straight strokes
//! along the luma contours, every one travelling the same way). The first
//! non-flat reading sets the base; later readings are sign-continued from
//! it, so a stroke never reverses; a flat tensor holds the previous base,
//! and a stroke whose every reading is flat keeps its random base. Each step
//! is one dab of diameter `D`, opacity 1.
//!
//! # Painting
//!
//! Every stroke is generated before any pixel is painted (the tolerance
//! compares against the layer BEFORE the call). A stroke paints the field
//! `max over its dabs of BrushRequest::dab_coverage` over its box, at
//! `alpha = field · stroke alpha · gate`, through the caller's composite, in
//! stroke order; the max, not the brush's accumulation, because a stroke is
//! one opaque mark whose overlapping dabs must not darken its own interior.
//! The work is `Σ dab_work` over every stroke dab, refused above
//! `MAX_BRUSH_WORK` before anything is painted.
//!
//! The generation and a stroke's painting are Blood's (`blood/art_history_stroke.blood`), the styles' numbers
//! with them; a layer's luminance, selection and composite cross as codes. What stays here is the
//! request, the refusals and the loop over the strokes, whose field may fail to allocate.
use serde::Deserialize;
use std::cell::RefCell;

use crate::blend::{BlendKind, BlendMode};
use crate::blood;
use crate::blood_host::{Hosted, Strokes};
use crate::brush_coverage::{BrushRequest, MAX_BRUSH_WORK};
use crate::job_control::JobContext;
use crate::precision_image::reserved_vec;

/// The blend modes the Art History Brush offers: Normal, Darken,
/// Lighten, Hue, Saturation, Color and Luminosity (`DrBlendMode` values).
pub(crate) const BLEND_MODES: [u32; 7] = [0, 6, 7, 23, 24, 25, 26];
pub(crate) const BLEND_MODE_REFUSAL: &str = "art history brush blend_mode must be Normal, Darken, Lighten, Hue, Saturation, Color or Luminosity";
const STYLE_REFUSAL: &str = "art history brush style must be tight_short, tight_medium, tight_long, loose_medium, loose_long, dab, tight_curl, tight_curl_long, loose_curl or loose_curl_long";
const WORK_REFUSAL: &str = "art history brush exceeds 2 billion work units; use a smaller Area, a shorter stroke or a smaller brush";
/// The Area's ceiling, in pixels: the field takes 0–500.
const MAX_AREA: f64 = 500.;

/// The ten Styles, in the order of `blood/art_history_stroke.blood`'s table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ArtStyle {
    TightShort,
    TightMedium,
    TightLong,
    LooseMedium,
    LooseLong,
    Dab,
    TightCurl,
    TightCurlLong,
    LooseCurl,
    LooseCurlLong,
}

/// Each Style's wire name.
const NAMES: [(ArtStyle, &str); 10] = [
    (ArtStyle::TightShort, "tight_short"),
    (ArtStyle::TightMedium, "tight_medium"),
    (ArtStyle::TightLong, "tight_long"),
    (ArtStyle::LooseMedium, "loose_medium"),
    (ArtStyle::LooseLong, "loose_long"),
    (ArtStyle::Dab, "dab"),
    (ArtStyle::TightCurl, "tight_curl"),
    (ArtStyle::TightCurlLong, "tight_curl_long"),
    (ArtStyle::LooseCurl, "loose_curl"),
    (ArtStyle::LooseCurlLong, "loose_curl_long"),
];

impl ArtStyle {
    fn named(name: &str) -> Option<Self> {
        NAMES.iter().find(|r| r.1 == name).map(|r| r.0)
    }
}

/// The table's largest `L`: what the plans size the longest stroke by.
pub(crate) fn max_length() -> f64 {
    let mut largest = 0.;
    blood::art_max_length(&mut largest);
    largest
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Wire {
    version: u32,
    style: String,
    area: f64,
    tolerance: f64,
    opacity: f64,
    blend_mode: u32,
    seed: u64,
}

/// The tool's options (module doc): `area` in px, `tolerance` in percent,
/// `opacity` in 0…1, `blend_mode` one of [`BLEND_MODES`], `seed` a `u32`.
pub(crate) struct ArtHistoryRequest {
    pub style: ArtStyle,
    pub area: f64,
    pub tolerance: f64,
    pub opacity: f64,
    pub blend_mode: u32,
    pub seed: u64,
}

impl ArtHistoryRequest {
    /// `{"version":1,"style":S,"area":0..500,"tolerance":0..100,
    /// "opacity":0..1,"blend_mode":M,"seed":0..4294967295}`, unknown fields
    /// refused; each bad value is refused by name.
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        let wire: Wire = serde_json::from_str(text)
            .map_err(|e| format!("invalid art history brush request: {e}"))?;
        if wire.version != 1 {
            return Err("art history brush request requires version 1".into());
        }
        let style = ArtStyle::named(&wire.style).ok_or(STYLE_REFUSAL)?;
        if !wire.area.is_finite() || !(0. ..=MAX_AREA).contains(&wire.area) {
            return Err("art history brush area must be 0 to 500 px".into());
        }
        if !wire.tolerance.is_finite() || !(0. ..=100.).contains(&wire.tolerance) {
            return Err("art history brush tolerance must be 0 to 100".into());
        }
        if !wire.opacity.is_finite() || !(0. ..=1.).contains(&wire.opacity) {
            return Err("art history brush opacity must be 0 to 1".into());
        }
        if !BLEND_MODES.contains(&wire.blend_mode) {
            return Err(BLEND_MODE_REFUSAL.into());
        }
        if wire.seed > u64::from(u32::MAX) {
            return Err("art history brush seed must be 0 to 4294967295".into());
        }
        Ok(Self {
            style,
            area: wire.area,
            tolerance: wire.tolerance,
            opacity: wire.opacity,
            blend_mode: wire.blend_mode,
            seed: wire.seed,
        })
    }

    /// The part of the request `blood/art_history_stroke.blood` reads.
    fn record(&self) -> [ArtRecord; 1] {
        [ArtRecord {
            style: self.style as u64,
            area: self.area,
            tolerance: self.tolerance,
            opacity: self.opacity,
            seed: self.seed,
        }]
    }
}

/// [`ArtHistoryRequest`] as Blood holds it.
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct ArtRecord {
    style: u64,
    area: f64,
    tolerance: f64,
    opacity: f64,
    seed: u64,
}

/// One generated stroke: its straight colour (last component alpha), its
/// alpha (module doc) and its dabs `[x, y, diameter, opacity]` in canvas
/// coordinates.
pub(crate) struct ArtStroke<const C: usize> {
    pub color: [f32; C],
    pub alpha: f32,
    pub dabs: Vec<[f64; 4]>,
}

/// One canvas-positioned part of a layer: straight unit samples, the last component alpha.
pub(crate) struct Part<const C: usize> {
    /// The part's canvas rect: left, top, width, height.
    pub rect: (i64, i64, u32, u32),
    pub samples: Vec<[f32; C]>,
}

/// A rect as Blood takes one.
fn sides((x, y, w, h): (i64, i64, u32, u32)) -> [i64; 4] {
    [x, y, i64::from(w), i64::from(h)]
}

/// How a colour mode reads the premultiplied luminance a stroke's heading follows on the source
/// (`blood/art_history_stroke.blood`'s `Luma`, in its order).
#[derive(Clone, Copy, Debug)]
pub enum Luma {
    /// Straight RGB: `blend::lum` (the one luminosity) times alpha.
    Rgb,
    /// Straight ink: the same of its naive RGB, times alpha.
    Ink,
    /// An 8-bit Lab document's samples: L\*, the first of them, times alpha.
    Lab,
}

/// The two parts a click reads: the source state's and the layer's own,
/// and the premultiplied luminance a stroke's heading reads on the source.
pub(crate) struct Pair<const C: usize> {
    pub source: Part<C>,
    pub current: Part<C>,
    pub luma: Luma,
}

/// How far from a click dab's centre a stroke can reach, plus the tensor
/// window around its last step and a pixel of margin: the adapters read the
/// layer and the source within this of the dabs' bounding box.
pub(crate) fn reach(req: &ArtHistoryRequest, dabs: &[f64]) -> f64 {
    let mut out = 0.;
    blood::art_reach(&req.record(), dabs, &mut out);
    out
}

/// A bound on the dabs [`generate`] can return for `req` and `dabs`, which
/// the plans charge before anything is generated.
pub(crate) fn dab_bound(req: &ArtHistoryRequest, dabs: &[f64]) -> u64 {
    let mut out = 0;
    blood::art_dab_bound(&req.record(), dabs, &mut out);
    out
}

/// Every stroke of every click of `dabs` (packed `dr_brush_u16` tuples in
/// canvas coordinates), in paint order (module doc). An empty list paints
/// nothing.
pub(crate) fn generate<const C: usize>(
    req: &ArtHistoryRequest,
    dabs: &[f64],
    samples: &Pair<C>,
) -> Result<Vec<ArtStroke<C>>, String> {
    let out: RefCell<Vec<ArtStroke<C>>> = RefCell::default();
    let take = |color: &[f32], alpha: f32, stroke: &[[f64; 4]]| {
        let mut dabs = reserved_vec(stroke.len())?;
        dabs.extend_from_slice(stroke);
        out.borrow_mut().push(ArtStroke {
            color: std::array::from_fn(|c| color[c]),
            alpha,
            dabs,
        });
        Ok(())
    };
    let host = Hosted::<Strokes>::new(&take);
    let answer = blood::art_generate(
        &req.record(),
        dabs,
        C,
        &sides(samples.source.rect),
        samples.source.samples.as_flattened(),
        &sides(samples.current.rect),
        samples.current.samples.as_flattened(),
        samples.luma as i32,
        host.context(),
    );
    host.settle(answer)?;
    Ok(out.into_inner())
}

/// The selection over a canvas `width` pixels wide, as bytes or as words; with neither, everything is
/// selected.
#[derive(Clone, Copy, Default)]
pub(crate) struct Gate<'a> {
    pub bytes: &'a [u8],
    pub words: &'a [u16],
    pub width: usize,
}

/// A layer's samples as Blood paints a stroke into them, over its box of the rect.
pub(crate) trait Painted: Sized {
    /// What its composite blends by.
    type Blend: Copy;
    #[allow(clippy::too_many_arguments)]
    fn paint(
        brush: &BrushRequest,
        rect: [i64; 4],
        stroke: (&[[f64; 4]], &Self, f32),
        bounds: [usize; 4],
        field: &mut [f32],
        pixels: &mut [Self],
        gate: Gate<'_>,
        blend: Self::Blend,
        frozen: bool,
    ) -> bool;
}

/// [`Painted`] by one of Blood's two exports.
macro_rules! painted {
    ($pixel:ty, $blend:ty, $export:ident, $code:expr) => {
        impl Painted for $pixel {
            type Blend = $blend;
            fn paint(
                brush: &BrushRequest,
                rect: [i64; 4],
                (dabs, color, alpha): (&[[f64; 4]], &Self, f32),
                bounds: [usize; 4],
                field: &mut [f32],
                pixels: &mut [Self],
                gate: Gate<'_>,
                blend: Self::Blend,
                frozen: bool,
            ) -> bool {
                let mut touched = false;
                blood::$export(
                    std::slice::from_ref(brush),
                    &rect,
                    dabs,
                    color,
                    alpha,
                    &bounds,
                    field,
                    pixels,
                    gate.bytes,
                    gate.words,
                    gate.width,
                    $code(blend),
                    u32::from(frozen),
                    &mut touched,
                );
                touched
            }
        }
    };
}

painted!([f32; 4], BlendKind, art_paint_rgb, BlendKind::code);
painted!([f32; 5], BlendMode, art_paint_ink, BlendMode::to_c);

/// Paints `strokes` into `pixels`, the row-major samples of `rect = (x, y,
/// w, h)` in canvas coordinates, through `blend`'s composite (each pixel's alpha kept when `frozen`)
/// at `alpha = field · stroke alpha · gate(x, y)` (module doc).
/// Refuses, before painting, work past `MAX_BRUSH_WORK`. `Ok(true)` when
/// any pixel was composited.
#[allow(clippy::too_many_arguments)]
pub(crate) fn paint<const C: usize>(
    strokes: &[ArtStroke<C>],
    brush: &BrushRequest,
    rect: (i64, i64, u32, u32),
    pixels: &mut [[f32; C]],
    gate: Gate<'_>,
    blend: <[f32; C] as Painted>::Blend,
    frozen: bool,
    job: JobContext<'_>,
) -> Result<bool, String>
where
    [f32; C]: Painted,
{
    let rect = sides(rect);
    let mut work = 0_u64;
    for stroke in strokes {
        let brush = std::slice::from_ref(brush);
        if blood::art_stroke_work(brush, &rect, &stroke.dabs, MAX_BRUSH_WORK, &mut work)
            != blood::DONE
        {
            return Err(WORK_REFUSAL.into());
        }
    }
    let mut field: Vec<f32> = Vec::new();
    let mut touched = false;
    for (n, stroke) in strokes.iter().enumerate() {
        job.check()?;
        let (mut bounds, mut found) = ([0; 4], false);
        blood::art_stroke_box(&rect, &stroke.dabs, &mut bounds, &mut found);
        if !found {
            continue;
        }
        let count = (bounds[2] - bounds[0]) * (bounds[3] - bounds[1]);
        field.clear();
        field
            .try_reserve(count)
            .map_err(|_| "could not allocate the art history stroke field".to_string())?;
        field.resize(count, 0.);
        touched |= <[f32; C]>::paint(
            brush,
            rect,
            (&stroke.dabs, &stroke.color, stroke.alpha),
            bounds,
            &mut field,
            pixels,
            gate,
            blend,
            frozen,
        );
        job.report(n as f64 / strokes.len() as f64 * 0.9, 3)?;
    }
    Ok(touched)
}
