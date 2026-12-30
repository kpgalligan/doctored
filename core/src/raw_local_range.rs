//! Luminance and colour range of a RAW local: a second coverage, in 0…1, that
//! multiplies the local's shape coverage.
//!
//! # Which pixels the range reads, and in which space
//!
//! The range reads the BASE development: the camera-only global render, before
//! any local, the manual vignette, optics and grain. Each base sample goes
//! through the base's own profile to CIE L*a*b* against the D50 PCS white
//! (`lab.rs` has the pipeline), and the laws below are written on that Lab.
//!
//! Why the base and not the picture being built: a local's exposure or white
//! balance must not move its own selection. Read from the mixed result, a
//! local that darkens the highlights would push them out of a highlight range
//! and select less on the next render.
//!
//! Why Lab and not the encoded samples: the same bounds then select the same
//! tones whether the development is sRGB, Display P3, Adobe RGB or ProPhoto,
//! whose encodings of one colour differ. L* and the Euclidean distance in
//! L*a*b* (ΔE*ab) are also perceptually even, so a falloff width means the same
//! at any tone; a width in encoded or linear units would be wide in the shadows
//! and narrow in the highlights, or the reverse.
//!
//! # The laws
//!
//! `l` is L*/100 (so 0 ≤ l ≤ 1, see [`lab`]), `d` the Euclidean distance in
//! L*a*b* from the range's colour, and `s(t) = t²(3 − 2t)`, the smoothstep
//! `raw_local_coverage::radial` uses for its soft edge.
//!
//! - Luminance: 1 for `low ≤ l ≤ high`. Below `low`: 0 when `low_falloff` is 0,
//!   else `s(clamp((l − low + low_falloff) / low_falloff, 0, 1))`. Above `high`:
//!   0 when `high_falloff` is 0, else `1 − s(clamp((l − high) / high_falloff, 0, 1))`.
//! - Colour: 1 for `d ≤ amount`; 0 for `d ≥ amount + falloff` or `falloff` 0;
//!   else `1 − s((d − amount) / falloff)`.
//! - `invert` gives `1 − value`. A range's coverage is the product of its
//!   present components.
//!
//! The range is evaluated per pixel and is not blurred: a local's feather and
//! density act on its shape.
//!
//! The laws, the bounds and the Lab are Blood's (`blood/raw_local_range.blood`); a sample's way to XYZ is
//! the base's profile's, and so stays here.
use crate::blood;
use crate::icc_transform::MatrixTrc;
use serde::Deserialize;

/// Side of the square of base pixels a sampled colour is the mean of. Five
/// averages out sensor noise and demosaic texture at one click without
/// reaching across a small feature.
pub(crate) const SAMPLE_WINDOW: u32 = 5;

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LuminanceRange {
    pub low: f64,
    pub high: f64,
    pub low_falloff: f64,
    pub high_falloff: f64,
    pub invert: bool,
}
#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ColorRange {
    pub lab: [f64; 3],
    pub amount: f64,
    pub falloff: f64,
    pub invert: bool,
}
#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalRange {
    #[serde(default)]
    pub luminance: Option<LuminanceRange>,
    #[serde(default)]
    pub color: Option<ColorRange>,
}

/// The two ranges as Blood reads them.
#[repr(C)]
pub(crate) struct LuminanceRecord {
    low: f64,
    high: f64,
    low_falloff: f64,
    high_falloff: f64,
    invert: u64,
}
#[repr(C)]
pub(crate) struct ColorRecord {
    lab: [f64; 3],
    amount: f64,
    falloff: f64,
    invert: u64,
}

impl LocalRange {
    fn records(&self) -> (Option<LuminanceRecord>, Option<ColorRecord>) {
        let luminance = self.luminance.map(|r| LuminanceRecord {
            low: r.low,
            high: r.high,
            low_falloff: r.low_falloff,
            high_falloff: r.high_falloff,
            invert: r.invert.into(),
        });
        let color = self.color.map(|r| ColorRecord {
            lab: r.lab,
            amount: r.amount,
            falloff: r.falloff,
            invert: r.invert.into(),
        });
        (luminance, color)
    }
    /// Refuses a range with no component, a non-finite number, bounds outside
    /// `0 ≤ low ≤ high ≤ 1`, a luminance falloff outside 0…1, a colour outside
    /// L 0…100 and a, b −256…256, or an amount or colour falloff outside 0…200.
    pub fn validate(&self) -> Result<(), String> {
        let (luminance, color) = self.records();
        let mut valid = false;
        blood::local_range_valid(luminance.as_slice(), color.as_slice(), &mut valid);
        if !valid {
            return Err("invalid local range bounds, falloff, amount or colour".into());
        }
        Ok(())
    }
    /// The range's coverage of one base sample's Lab ([`lab`]), in 0…1: the
    /// product of its present components (module doc).
    pub(crate) fn coverage(&self, lab: [f32; 3]) -> f32 {
        let (luminance, color) = self.records();
        let mut out = 0.0;
        blood::local_range_coverage(luminance.as_slice(), color.as_slice(), &lab, &mut out);
        out
    }
}

/// One base sample as CIE L*a*b* against the D50 PCS white, through the base's
/// own profile, with L* clamped to 0…100. a* and b* are untouched.
pub(crate) fn lab(model: &MatrixTrc, rgb: [u16; 3]) -> [f32; 3] {
    clamped(xyz_of(model, rgb))
}

fn xyz_of(model: &MatrixTrc, rgb: [u16; 3]) -> [f32; 3] {
    model.to_pcs_xyz(rgb.map(|c| f32::from(c) / 65535.0))
}

fn clamped(xyz: [f32; 3]) -> [f32; 3] {
    let mut out = [0.0; 3];
    blood::local_range_lab(&xyz, &mut out);
    out
}

/// [`lab`] for a base that is already LINEAR light in the profile's primaries
/// (a 32-bit float development's samples): the profile's matrix with no tone
/// curve, then the same Lab and the same L* clamp. A sample above white reads
/// L* 100 and one below zero L* 0, so every extended-range sample has an `l`
/// in 0…1 and a hard `high` of 1 keeps the highlights the float development
/// holds above white; a* and b* are untouched and stay finite for any finite
/// sample.
pub(crate) fn lab_linear(model: &MatrixTrc, rgb: [f32; 3]) -> [f32; 3] {
    clamped(model.linear_to_pcs(rgb.map(f64::from)).map(|v| v as f32))
}

/// The mean of [`lab`] over the [`SAMPLE_WINDOW`] square about the pixel `at`
/// on a plane of `dimensions`, clipped to the frame: the colour a range's
/// Sample Colour click stores. `sample(x, y)` is the base's u16 RGB there;
/// `at` is inside the frame. Develop's `raw_range_sample` (16-bit base) and
/// the Develop Filter's `sample` colour (`develop_filter_masks`) both read it.
pub(crate) fn window_mean(
    model: &MatrixTrc,
    dimensions: (u32, u32),
    at: (u32, u32),
    sample: impl Fn(u32, u32) -> [u16; 3],
) -> [f64; 3] {
    let (w, h) = dimensions;
    let (cx, cy) = at;
    let reach = SAMPLE_WINDOW / 2;
    let mut samples = Vec::new();
    for py in cy.saturating_sub(reach)..=(cy + reach).min(h - 1) {
        for px in cx.saturating_sub(reach)..=(cx + reach).min(w - 1) {
            samples.push(xyz_of(model, sample(px, py)));
        }
    }
    let mut out = [0.0; 3];
    blood::local_range_mean(&samples, &mut out);
    out
}
