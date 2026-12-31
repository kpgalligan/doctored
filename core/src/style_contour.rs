//! Layer-style CONTOUR: the Contour picker on
//! Drop Shadow, Inner Shadow, Outer Glow, Inner Glow, Satin and Bevel &
//! Emboss (its Gloss Contour, and the Contour sub-panel that reshapes the
//! bevel's height), with Anti-aliased and the glows' and the bevel
//! contour's Range. A contour is a curve `C` over the effect's 0..255
//! plane byte: the ten presets are 256-entry tables MEASURED in Photoshop,
//! a custom curve is the natural spline through its points.
//!
//! # The model
//!
//! [`effect_lut`] (and [`below_lut`], [`bevel_contour_lut`]) turn (contour,
//! range) into ONE byte table `L`: `L[c] = round(T(255 · R(c / 255)))`,
//! with `T` the curve's 256 values and `R` the range rule (when the effect
//! has a Range), capped on a Below effect (Extent below). A table equal to
//! the identity is `None`, and every caller then skips its pass, so a
//! default style renders bit for bit as it did before contours existed.
//! The pass is applied IN PLACE on the effect's own u8 plane
//! ([`map_plane_with_job`]) at the site each effect's kernel names —
//! no new plane, so the typed `style_scratch` plan and `Effect::reach` are
//! unchanged — and since every depth (8, 16, 32 bits and CMYK ink) renders
//! its effects through the one u8 plane renderer
//! (`style_render::render_effects_with_job`), the contour reaches each of
//! them with no depth-specific code. The map is per pixel and reads nothing
//! global, so a sub-plane re-render (`style_cache`) stays exact.
//!
//! - **Presets** (`PRESET_TABLES`): each preset's Drop Shadow (size 250,
//!   spread 0, Anti-aliased off, a straight edge) read against its Linear
//!   twin pixel by pixel in Photoshop 26.10.0 (`contour_take.py`, take1):
//!   entry `c` is the mean reading over the pixels whose twin code is `c`;
//!   where that reading sits on the Below cap (Cone - Inverted and Rolling
//!   Slope - Descending under about 30) the entry is the least-squares line
//!   through the first 16 codes under it.
//! - **Custom curves**: [`adjust_curves::Spline`], the Curves adjustment's
//!   natural cubic, run by run between corner points (a corner ends one run
//!   and starts the next), flat past the end points, clamped to 0..255.
//! - **Extent** ([`below_lut`]): a Below effect (drop shadow, outer glow)
//!   draws `min(C(R(v)), k R(v))` on its own plane `v` — in Photoshop every
//!   contoured shadow reads the same bytes in its tail whatever its curve —
//!   so a curve with `C(0) > 0` (Cone - Inverted) fades out with the plane
//!   instead of filling the pad, the contour never draws past the effect's
//!   reach, and the render does not depend on `pad`. The cap is part of the
//!   table, so the map stays one lookup per pixel. Interior planes are
//!   mapped everywhere and multiplied by the coverage after.
//! - **Gloss** ([`map_gloss`]): the bevel's signed shading `d` in -1..1 maps
//!   to `2 C((d + 1) / 2) - 1`, before it splits into the highlight and the
//!   shadow halves; its support is the union of the two pre-gloss bytes
//!   against [`SUPPORT_MIN`] (`style_fx_bevel_emboss`).
//! - **Anti-aliased** is carried (sheet, JSON, `.rz`, PSD `AntA`) but draws
//!   nothing: take1's AA rows read the AA-off table.
//! - **Residuals** (take1; `contour_take.py` and the 10C status doc): the
//!   gloss and the bevel contour ship the take's best fits, which missed its
//!   bound. The satin's site (each shifted copy, before the combine) is
//!   `style_fx_satin`'s since #2 part 3, confirmed on a fresh take.
//!
//! [`adjust_curves::Spline`]: crate::adjust_curves::Spline
//!
//! The tables, the curves and the passes are Blood's (`blood/style_contour.blood`).

use crate::blood;
use crate::job_control::JobContext;

/// The most points a custom curve may hold.
pub const MAX_CONTOUR_POINTS: usize = 16;

/// The ten contours of the default picker, in its order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContourPreset {
    Linear,
    Cone,
    ConeInverted,
    Gaussian,
    HalfRound,
    Ring,
    RingDouble,
    RollingSlopeDescending,
    RoundedSteps,
    Sawtooth1,
}

impl ContourPreset {
    /// Every preset, in the picker's (and the tables') order.
    pub const ALL: [ContourPreset; 10] = [
        ContourPreset::Linear,
        ContourPreset::Cone,
        ContourPreset::ConeInverted,
        ContourPreset::Gaussian,
        ContourPreset::HalfRound,
        ContourPreset::Ring,
        ContourPreset::RingDouble,
        ContourPreset::RollingSlopeDescending,
        ContourPreset::RoundedSteps,
        ContourPreset::Sawtooth1,
    ];

    fn index(self) -> usize {
        self as usize
    }
}

/// One custom-curve point, both coordinates in 0..=255; `corner` ends a
/// smooth run (Photoshop's `Cnty` false).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContourPoint {
    pub x: f32,
    pub y: f32,
    pub corner: bool,
}

const UNUSED: ContourPoint = ContourPoint {
    x: 0.0,
    y: 0.0,
    corner: false,
};

/// A custom curve held inline (no heap, so a style's resource accounting is
/// unchanged): the first `len` of `points`, sorted by `x` with distinct `x`
/// values, 2..=16 of them; the unused slots are zero so equality compares
/// only what the curve holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContourCurve {
    pub points: [ContourPoint; MAX_CONTOUR_POINTS],
    pub len: u8,
}

impl ContourCurve {
    /// The curve through `points`, which must already be sorted by `x` with
    /// distinct values and number 2..=16 (what `style_contour_json` makes of
    /// any input); `None` otherwise.
    pub fn new(points: &[ContourPoint]) -> Option<ContourCurve> {
        if !(2..=MAX_CONTOUR_POINTS).contains(&points.len())
            || points
                .windows(2)
                .any(|w| !matches!(w[0].x.partial_cmp(&w[1].x), Some(std::cmp::Ordering::Less)))
        {
            return None;
        }
        let mut out = [UNUSED; MAX_CONTOUR_POINTS];
        out[..points.len()].copy_from_slice(points);
        Some(ContourCurve {
            points: out,
            len: points.len() as u8,
        })
    }

    /// The points the curve holds.
    pub fn points(&self) -> &[ContourPoint] {
        &self.points[..usize::from(self.len).min(MAX_CONTOUR_POINTS)]
    }
}

/// An effect's contour: a preset or a custom curve. The default is Linear.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Contour {
    Preset(ContourPreset),
    Custom(ContourCurve),
}

impl Default for Contour {
    fn default() -> Self {
        Contour::Preset(ContourPreset::Linear)
    }
}

impl Contour {
    /// Whether this is the Linear preset (the default).
    pub fn is_linear(&self) -> bool {
        *self == Contour::Preset(ContourPreset::Linear)
    }
}

/// The glows' and the bevel contour's default Range: 0.5 (50 %),
/// at which every range rule is the identity.
pub const DEFAULT_RANGE: f32 = 0.5;

/// The gloss contour's support (module doc, Gloss): a pixel's gloss is
/// mapped only where one of its two pre-gloss bytes reaches this. The
/// take's EXTENT winner (`contour_take.py`, which missed: a Below effect
/// uses the cap instead, [`BELOW_CAP_DROP_SHADOW`]). `blood/style_contour.blood` has the same number.
pub(crate) const SUPPORT_MIN: u8 = 8;

/// The Below cap's slope on the drop shadow's own plane (module doc,
/// Extent): `min(C(R(v)), k R(v))`. Fitted on take1's tails (the REFIT in
/// `contour_take.py`, a hypothesis until a fresh take confirms it): every
/// contoured drop shadow reads the same bytes there whatever its curve,
/// about 8.25 times the shadow's blur (k 8.0 and 8.5 fit worse).
pub(crate) const BELOW_CAP_DROP_SHADOW: f64 = 8.25;

/// The cap on the outer glow's own plane: half the drop shadow's, because
/// the glow plane is twice the shadow's blur at the same size and
/// the cap follows the blur (take1: og_linear = 2 ds_linear).
pub(crate) const BELOW_CAP_OUTER_GLOW: f64 = BELOW_CAP_DROP_SHADOW / 2.0;

/// The bevel contour's SITE for the bevels that keep today's kernel (the
/// Chisels outside the Chisel law; a Smooth bevel's measured law maps its
/// unit height before the shading and softens the shading instead,
/// `style_bevel_smooth`, and the Chisel law maps its softened height,
/// `style_bevel_chisel`, #2):
/// true maps the height before `soften`. The two
/// sites scored the same to the code in the take, so the site that keeps
/// the render independent of the pad wins: AFTER. Mapped before, a contour
/// with `C(0) > 0` lifts the zero ground to a plateau reaching the plane
/// border, and the soften blur's zero-padded right and bottom edges
/// (Soften > 6, a downsampled blur) dip it there into a line the Below
/// halves draw.
pub(crate) const BEVEL_BEFORE_SOFTEN: bool = false;

/// A [`ContourPoint`] as Blood takes it: `corner` is 1 or 0.
#[derive(Clone, Copy, Default)]
#[repr(C)]
struct PointRecord {
    x: f32,
    y: f32,
    corner: u32,
}

/// A [`Contour`] as Blood takes it: a preset by its place, or [`CUSTOM`] and the curve's first `count` points.
#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct ContourRecord {
    preset: u32,
    count: u32,
    points: [PointRecord; MAX_CONTOUR_POINTS],
}

/// [`ContourRecord`]'s `preset` for a custom curve, past the presets' places.
const CUSTOM: u32 = ContourPreset::ALL.len() as u32;

impl From<&Contour> for ContourRecord {
    fn from(contour: &Contour) -> Self {
        let mut record = ContourRecord {
            preset: CUSTOM,
            count: 0,
            points: [PointRecord::default(); MAX_CONTOUR_POINTS],
        };
        match contour {
            Contour::Preset(preset) => record.preset = preset.index() as u32,
            Contour::Custom(curve) => {
                record.count = curve.points().len() as u32;
                for (slot, p) in record.points.iter_mut().zip(curve.points()) {
                    *slot = PointRecord {
                        x: p.x,
                        y: p.y,
                        corner: p.corner.into(),
                    };
                }
            }
        }
        record
    }
}

/// A Range as Blood takes it: none is NaN, since a Range that is not finite reads as none.
fn given(range: Option<f32>) -> f32 {
    range.unwrap_or(f32::NAN)
}

/// `lut` read piecewise linearly at the fractional code `at`, clamped to
/// 0..=255.
pub(crate) fn read_lut(lut: &[u8; 256], at: f64) -> f64 {
    let mut out = 0.0;
    blood::contour_read_lut(lut, at, &mut out);
    out
}

/// The table of `contour` under `range`, capped at `cap` times its input where that is above 0; `None` when it is
/// the identity.
fn table(contour: &Contour, range: Option<f32>, cap: f64) -> Option<[u8; 256]> {
    let (mut lut, mut found) = ([0; 256], false);
    blood::contour_effect_lut(&[contour.into()], given(range), cap, &mut lut, &mut found);
    found.then_some(lut)
}

/// The ONE byte table an Interior effect's contour applies (module doc);
/// `None` when it is the identity, so the caller skips the pass. `range` is
/// the glow's Range (0.01..=1) where it has one. `anti_aliased` draws
/// nothing (Blood's `build`).
pub(crate) fn effect_lut(
    contour: &Contour,
    _anti_aliased: bool,
    range: Option<f32>,
) -> Option<[u8; 256]> {
    table(contour, range, 0.0)
}

/// A Below effect's table (module doc, Extent): [`effect_lut`] capped at
/// `cap` times the LUT's own input, so the contour fades out with the plane
/// and never draws past the effect's reach.
pub(crate) fn below_lut(
    contour: &Contour,
    _anti_aliased: bool,
    range: Option<f32>,
    cap: f64,
) -> Option<[u8; 256]> {
    table(contour, range, cap)
}

/// The Below cap alone (module doc, Extent): `round(min(255, k R(v)))` per
/// plane value, the bound [`below_lut`] holds its table to. The noise
/// (`style_noise`) holds a Below effect's grain to it too.
pub(crate) fn below_cap_table(range: Option<f32>, cap: f64) -> [u8; 256] {
    let mut out = [0; 256];
    blood::contour_below_cap(given(range), cap, &mut out);
    out
}

/// The bevel Contour sub-panel's table: its Range follows the bevel's own
/// rule (`max(0, 1 - (1 - x) / 2r)`).
pub(crate) fn bevel_contour_lut(
    contour: &Contour,
    _anti_aliased: bool,
    range: f32,
) -> Option<[u8; 256]> {
    let (mut lut, mut found) = ([0; 256], false);
    blood::contour_bevel_lut(&[contour.into()], range, &mut lut, &mut found);
    found.then_some(lut)
}

/// Maps `plane` through `lut` in place, one row of `w` at a time (polling
/// `job` per row). `support`: `None` maps every pixel; `Some(s)` maps where
/// `s >= SUPPORT_MIN` and writes 0 elsewhere.
pub(crate) fn map_plane_with_job(
    plane: &mut [u8],
    w: u32,
    lut: &[u8; 256],
    support: Option<&[u8]>,
    job: JobContext<'_>,
) -> Result<(), String> {
    let (supported, host) = (support.is_some(), blood::host(&job));
    let support = support.unwrap_or(&[]);
    blood::finished(blood::contour_map_plane(
        plane, w, lut, supported, support, host,
    ))
}

/// Maps the unit plane `plane` (0..=1) through `lut` in place: each `v`
/// becomes `read_lut(lut, 255 · clamp(v, 0, 1)) / 255`, the table read
/// piecewise linearly as [`map_gloss`] reads it (a NaN reads as 0). One row
/// of `w` at a time, polling `job` per row. A Smooth bevel's contour site
/// (`style_bevel_smooth`, #2).
pub(crate) fn map_unit_plane_with_job(
    plane: &mut [f32],
    w: u32,
    lut: &[u8; 256],
    job: JobContext<'_>,
) -> Result<(), String> {
    blood::finished(blood::contour_map_unit_plane(
        plane,
        w,
        lut,
        blood::host(&job),
    ))
}

/// The gloss contour on the bevel's signed shading `d` in -1..=1 (module
/// doc): `2 C((d + 1) / 2) - 1`, `C` read piecewise linearly from `lut`.
/// A non-finite `d` stays as it is (the bevel shades it to nothing).
pub(crate) fn map_gloss(d: f32, lut: &[u8; 256]) -> f32 {
    let mut out = 0.0;
    blood::contour_map_gloss(d, lut, &mut out);
    out
}
