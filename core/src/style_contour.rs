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
//! `effect_lut` (and `below_lut`, `bevel_contour_lut`) turn (contour,
//! range) into ONE byte table `L`: `L[c] = round(T(255 · R(c / 255)))`,
//! with `T` the curve's 256 values and `R` the range rule (when the effect
//! has a Range), capped on a Below effect (Extent below). A table equal to
//! the identity is `None`, and every caller then skips its pass, so a
//! default style renders bit for bit as it did before contours existed.
//! The pass is applied IN PLACE on the effect's own u8 plane
//! (`map_plane`) at the site each effect's kernel names —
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
//! - **Extent** (`below_lut`): a Below effect (drop shadow, outer glow)
//!   draws `min(C(R(v)), k R(v))` on its own plane `v` — in Photoshop every
//!   contoured shadow reads the same bytes in its tail whatever its curve —
//!   so a curve with `C(0) > 0` (Cone - Inverted) fades out with the plane
//!   instead of filling the pad, the contour never draws past the effect's
//!   reach, and the render does not depend on `pad`. The cap is part of the
//!   table, so the map stays one lookup per pixel. Interior planes are
//!   mapped everywhere and multiplied by the coverage after.
//! - **Gloss** (`map_gloss`): the bevel's signed shading `d` in -1..1 maps
//!   to `2 C((d + 1) / 2) - 1`, before it splits into the highlight and the
//!   shadow halves; its support is the union of the two pre-gloss bytes
//!   against `SUPPORT_MIN` (`style_fx_bevel_emboss`).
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
