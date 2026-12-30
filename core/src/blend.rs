//! The blend-mode table and all blend math: the W3C separable and
//! non-separable blend functions, the Dissolve dither, the shared f32 W3C
//! compositing kernel the projection loops run, and the shared straight-alpha
//! source-over/erase pixel primitives. `doc` drives these from its
//! projection; `ops` and `doc_select` route their per-pixel paint math
//! through the primitives here so every paint path shares one
//! implementation. Also home to the Rec. 709 luma coefficients and to `lum`'s
//! 30/59/11 weights in hundredths (`LUM100`).
//!
//! `composite_source_frozen`, THE frozen-alpha rule (Preserve Transparency / Lock Transparency,
//! `lerp(Cb, B(Cb, Cs), sa)` on a semi-transparent pixel with its alpha kept, alpha 0
//! untouched) every paint path at 8, 16 and 32 bits routes through.
//!
//! The math is Blood's (`blood/blend.blood`, under the same names, with each rule's reasons and
//! measurements); this module is its Rust face. What stays here is the mode as documents hold it
//! ([`BlendMode`]), the constants unported kernels read, and [`Separable`] / [`NonSeparable`],
//! which carry a blend function still in Rust (the float and Lab variants) into a Blood kernel.

use crate::blood;
use crate::job_control::{JobContext, CANCELLED};
use crate::ops::CompositeMode;

/// Rec. 709 luma coefficients — the ONE copy, shared by `ops`,
/// `ops_filters`, `adjust` and `doc`.
pub(crate) const LUMA_R: f32 = 0.2126;
pub(crate) const LUMA_G: f32 = 0.7152;
pub(crate) const LUMA_B: f32 = 0.0722;

/// The Rec. 709 luma of RGBA16 codes as a u16 code — the ONE implementation
/// of the typed selection's `luminance` kind (`precision_selection`) and of
/// a CMYK document's composite luminosity (`cmyk_select`). Alpha is not read.
pub fn luma_code(p: [u16; 4]) -> u16 {
    let mut out = 0;
    blood::luma_code(&p, &mut out);
    out
}

/// [`lum`]'s 0.30 / 0.59 / 0.11 weights in hundredths — `lum` is the master
/// copy; this is the same triple as whole numbers, for the one caller that
/// rounds the luma of 8-bit codes to a code (`plane_swatch::plane_ink_u8`):
/// integer weights make that rounding exact, where the f32 sum of a `.5` luma
/// could land on either side. `adjust_math::threshold`'s continuous form
/// sums over them in f64, so a grey's luma is the grey itself.
pub(crate) const LUM100: [u32; 3] = [30, 59, 11];

/// The 30/59/11 luma of one pixel's codes on an integer grid, rounded half
/// up to that grid: `(9830 r + 19334 g + 3604 b + 16384) >> 15`. 8-bit codes
/// give an 8-bit code and 15-bit values a 15-bit value.
pub fn lum_fixed(c: [u32; 3]) -> u32 {
    let mut out = 0;
    blood::lum_fixed(&c, &mut out);
    out
}

/// The blend-mode set, mirroring `DrBlendMode` in the C header: 0-13 and
/// 15-22 are separable (per-channel W3C formulas), 23-26 non-separable
/// (whole-RGB-triple SetLum/SetSat math), and Dissolve (14) replaces alpha
/// compositing with a deterministic per-canvas-position dither. Pass Through
/// (27) is the odd one out: it is not a blend function at all but a GROUP's
/// declaration that it has no footprint of its own (see `doc_group`), which
/// is why [`BlendMode::is_group_only`] exists and every pixel-blending entry
/// point refuses it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum BlendMode {
    Normal = 0,
    Multiply = 1,
    Screen = 2,
    Overlay = 3,
    SoftLight = 4,
    HardLight = 5,
    Darken = 6,
    Lighten = 7,
    Difference = 8,
    Exclusion = 9,
    ColorDodge = 10,
    ColorBurn = 11,
    Addition = 12,
    Subtract = 13,
    Dissolve = 14,
    LinearBurn = 15,
    DarkerColor = 16,
    LighterColor = 17,
    VividLight = 18,
    LinearLight = 19,
    PinLight = 20,
    HardMix = 21,
    Divide = 22,
    Hue = 23,
    Saturation = 24,
    Color = 25,
    Luminosity = 26,
    /// A GROUP whose children composite straight onto the backdrop below the
    /// group instead of into a private buffer — "Pass Through", and the
    /// default for a new group. Meaningless on a raster layer, which
    /// is why the setter refuses to put it on one.
    PassThrough = 27,
}

impl BlendMode {
    /// Maps a raw `DrBlendMode` value coming across the FFI. 28 (Behind) and
    /// 29 (Clear) are paint-only codes, not layer modes, and stay `None` here:
    /// the Brush, Fill and Stroke entry points read them through
    /// `paint_mode::PaintBlend::from_c`.
    pub fn from_c(value: i32) -> Option<Self> {
        match value {
            0 => Some(BlendMode::Normal),
            1 => Some(BlendMode::Multiply),
            2 => Some(BlendMode::Screen),
            3 => Some(BlendMode::Overlay),
            4 => Some(BlendMode::SoftLight),
            5 => Some(BlendMode::HardLight),
            6 => Some(BlendMode::Darken),
            7 => Some(BlendMode::Lighten),
            8 => Some(BlendMode::Difference),
            9 => Some(BlendMode::Exclusion),
            10 => Some(BlendMode::ColorDodge),
            11 => Some(BlendMode::ColorBurn),
            12 => Some(BlendMode::Addition),
            13 => Some(BlendMode::Subtract),
            14 => Some(BlendMode::Dissolve),
            15 => Some(BlendMode::LinearBurn),
            16 => Some(BlendMode::DarkerColor),
            17 => Some(BlendMode::LighterColor),
            18 => Some(BlendMode::VividLight),
            19 => Some(BlendMode::LinearLight),
            20 => Some(BlendMode::PinLight),
            21 => Some(BlendMode::HardMix),
            22 => Some(BlendMode::Divide),
            23 => Some(BlendMode::Hue),
            24 => Some(BlendMode::Saturation),
            25 => Some(BlendMode::Color),
            26 => Some(BlendMode::Luminosity),
            27 => Some(BlendMode::PassThrough),
            _ => None,
        }
    }

    /// The `DrBlendMode` value for the FFI.
    pub fn to_c(self) -> i32 {
        self as i32
    }

    /// True for a mode that means something only on a GROUP entry. A
    /// pass-through group is never composited as a unit, so the compositor
    /// never asks it for a blend function; everything that blends real
    /// pixels — the layer blend-mode setter, the paint blends, Apply Image
    /// and Calculations — refuses it rather than quietly behaving as Normal.
    pub fn is_group_only(self) -> bool {
        matches!(self, BlendMode::PassThrough)
    }
}

// --------------------------------------------------------- blend functions --

/// Added to a mode's value for its 8-bit variant (`blood/blend_exports.blood`).
const BYTE: i32 = 32;

/// A per-channel blend function `B(cb, cs)`: Blood's, by its code, or one still in Rust.
#[derive(Clone, Copy)]
pub enum Separable {
    Blood(i32),
    Rust(fn(f32, f32) -> f32),
}

impl Separable {
    pub fn at(self, cb: f32, cs: f32) -> f32 {
        match self {
            Separable::Blood(code) => {
                let mut out = 0.0;
                blood::blend_separable(code, cb, cs, &mut out);
                out
            }
            Separable::Rust(f) => f(cb, cs),
        }
    }
}

/// A whole-RGB-triple blend function `B(Cb, Cs)`, as [`Separable`].
#[derive(Clone, Copy)]
pub enum NonSeparable {
    Blood(i32),
    Rust(fn([f32; 3], [f32; 3]) -> [f32; 3]),
}

impl NonSeparable {
    pub fn at(self, cb: [f32; 3], cs: [f32; 3]) -> [f32; 3] {
        match self {
            NonSeparable::Blood(code) => {
                let mut out = [0.0; 3];
                blood::blend_nonseparable(code, &cb, &cs, &mut out);
                out
            }
            NonSeparable::Rust(f) => f(cb, cs),
        }
    }
}

fn separable(mode: BlendMode, cb: f32, cs: f32) -> f32 {
    Separable::Blood(mode.to_c()).at(cb, cs)
}

pub fn b_multiply(cb: f32, cs: f32) -> f32 {
    separable(BlendMode::Multiply, cb, cs)
}

pub fn b_screen(cb: f32, cs: f32) -> f32 {
    separable(BlendMode::Screen, cb, cs)
}

pub fn b_color_dodge(cb: f32, cs: f32) -> f32 {
    separable(BlendMode::ColorDodge, cb, cs)
}

pub fn b_color_burn(cb: f32, cs: f32) -> f32 {
    separable(BlendMode::ColorBurn, cb, cs)
}

pub fn b_addition(cb: f32, cs: f32) -> f32 {
    separable(BlendMode::Addition, cb, cs)
}

pub fn b_linear_burn(cb: f32, cs: f32) -> f32 {
    separable(BlendMode::LinearBurn, cb, cs)
}

pub fn b_vivid_light(cb: f32, cs: f32) -> f32 {
    separable(BlendMode::VividLight, cb, cs)
}

pub fn b_linear_light(cb: f32, cs: f32) -> f32 {
    separable(BlendMode::LinearLight, cb, cs)
}

pub fn b_hard_mix(cb: f32, cs: f32) -> f32 {
    separable(BlendMode::HardMix, cb, cs)
}

/// The 8-bit variant of [`b_linear_light`]: `b + 2s − 256` on the two codes, clamped.
pub fn b_linear_light8(cb: f32, cs: f32) -> f32 {
    Separable::Blood(BlendMode::LinearLight.to_c() | BYTE).at(cb, cs)
}

/// The 8-bit variant of [`b_vivid_light`], on the two codes. Lab's 8-bit
/// Vivid Light is a separate measured form (`lab_blend::vivid_int8`,
/// truncated).
pub fn b_vivid_light8(cb: f32, cs: f32) -> f32 {
    Separable::Blood(BlendMode::VividLight.to_c() | BYTE).at(cb, cs)
}

/// The W3C non-separable machinery's luminosity, on the spec's 0.3/0.59/0.11 weights.
pub fn lum(c: [f32; 3]) -> f32 {
    let mut out = 0.0;
    blood::lum(&c, &mut out);
    out
}

/// Which branches of ClipColor ([`set_lum_within`]) fired: `low` when the triple's
/// minimum was below 0, `high` when its maximum was above the ceiling. Black
/// & White's Tint reads them to add Photoshop's floor (`adjust_mix`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Clipped {
    pub low: bool,
    pub high: bool,
}

impl Clipped {
    fn from_bits(bits: u32) -> Self {
        Clipped {
            low: bits & 1 != 0,
            high: bits & 2 != 0,
        }
    }
}

/// SetLum with ClipColor's upper bound at `ceiling`: shifts the triple to
/// luminosity `l`, then clips: pulls out-of-gamut channels back toward the triple's
/// luminosity, preserving it (1.0 is the W3C spec's ceiling).
pub fn set_lum_within(c: [f32; 3], l: f32, ceiling: f32) -> ([f32; 3], Clipped) {
    let (mut out, mut bits) = ([0.0; 3], 0);
    blood::set_lum_within(&c, l, ceiling, &mut out, &mut bits);
    (out, Clipped::from_bits(bits))
}

/// SetLum: shifts the triple to luminosity `l`, then clips into gamut.
pub fn set_lum(c: [f32; 3], l: f32) -> [f32; 3] {
    set_lum_within(c, l, 1.0).0
}

pub fn sat(c: [f32; 3]) -> f32 {
    let mut out = 0.0;
    blood::sat(&c, &mut out);
    out
}

/// SetSat: rescales the triple to saturation `s` — min channel to 0, max to
/// `s`, mid proportionally between them (spec pseudocode).
pub fn set_sat(c: [f32; 3], s: f32) -> [f32; 3] {
    let mut out = [0.0; 3];
    blood::set_sat(&c, s, &mut out);
    out
}

/// How a blend mode participates in compositing: per-channel `B(cb, cs)`,
/// whole-RGB-triple `B(Cb, Cs)`, or the Dissolve dither (which replaces the
/// compositing formula entirely).
#[derive(Clone, Copy)]
pub enum BlendKind {
    Separable(Separable),
    NonSeparable(NonSeparable),
    Dissolve,
}

impl BlendKind {
    /// Blood's kind of `code`, whose class is Blood's to say.
    fn from_code(code: i32) -> Self {
        let mut class = 0;
        blood::blend_class(code, &mut class);
        match class {
            0 => BlendKind::Separable(Separable::Blood(code)),
            1 => BlendKind::NonSeparable(NonSeparable::Blood(code)),
            _ => BlendKind::Dissolve,
        }
    }

    /// `B(Cb, Cs)` of a triple, for a Blood kernel that calls back; Dissolve has none and answers
    /// the source.
    pub(crate) fn blended(self, cb: [f32; 3], cs: [f32; 3]) -> [f32; 3] {
        match self {
            BlendKind::Separable(f) => std::array::from_fn(|c| f.at(cb[c], cs[c])),
            BlendKind::NonSeparable(f) => f.at(cb, cs),
            BlendKind::Dissolve => cs,
        }
    }
}

/// `kind` as a Blood kernel takes it: Blood's code and 0, or 0 and the address
/// `blood::drb_host_blend` calls a Rust function through, good while `kind` is borrowed.
fn crossing(kind: &BlendKind) -> (i32, u64) {
    match kind {
        BlendKind::Separable(Separable::Blood(code))
        | BlendKind::NonSeparable(NonSeparable::Blood(code)) => (*code, 0),
        BlendKind::Dissolve => (BlendMode::Dissolve.to_c(), 0),
        BlendKind::Separable(Separable::Rust(_))
        | BlendKind::NonSeparable(NonSeparable::Rust(_)) => {
            (0, std::ptr::from_ref(kind) as usize as u64)
        }
    }
}

/// `B(Cb, Cs) = Cb`, the kind of the paint-only Behind mode (`paint_mode`): in the W3C step it is
/// destination-over. Not a `BlendMode`: no layer can carry it.
pub const BEHIND: BlendKind =
    BlendKind::Separable(Separable::Blood(crate::paint_mode::BEHIND_CODE));

/// The blend behavior for a mode (Blood's table, resolved once per layer rather
/// than per pixel).
pub fn blend_kind(mode: BlendMode) -> BlendKind {
    BlendKind::from_code(mode.to_c())
}

/// The kind a layer's blend composites with in an 8-bit RGB document: with
/// `encoded` (no linear-light transfer) Darker Color and Lighter Color compare
/// their lumas as codes, and Vivid Light, Linear Light and Divide blend on
/// codes; everything else, and all five under
/// `linear_light`, is [`blend_kind`]. A blended byte paint walk (Brush, Fill,
/// Stroke, the blended overlay) takes it too, since it lands what a layer in
/// that mode would flatten to; gradients, Fade and effect inks keep
/// [`blend_kind`].
pub fn blend_kind_byte(mode: BlendMode, encoded: bool) -> BlendKind {
    BlendKind::from_code(mode.to_c() | if encoded { BYTE } else { 0 })
}

/// Deterministic Dissolve threshold for a canvas position, in [0, 1).
/// Murmur3-style integer mix of the coordinates; canvas-absolute so the
/// dither pattern is stable for a given position regardless of layer offset
/// or projection window.
/// The same hash dithers the gradient map, the layer-style gradients and
/// Indexed Noise.
pub fn dissolve_threshold(x: i64, y: i64) -> f32 {
    let mut out = 0.0;
    blood::dissolve_threshold(x, y, &mut out);
    out
}

// ------------------------------------------------- shared pixel kernels --

/// One W3C compositing step of a straight-color source (`cs`, effective
/// alpha `sa` > 0, both in [0, 1]) onto accumulator pixel `acc[ai]` — THE
/// inner loop shared by `doc`'s layer and clip-group compositors.
///
/// Dissolve skips the compositing formula: the source shows fully opaque
/// with probability `sa` (its effective alpha), decided by the deterministic
/// canvas-absolute threshold at `canvas_xy`; otherwise the backdrop pixel
/// stays untouched.
pub fn composite_source_into(
    acc: &mut [[f32; 4]],
    ai: usize,
    cs: [f32; 3],
    sa: f32,
    kind: BlendKind,
    canvas_xy: (i64, i64),
) {
    let (code, function) = crossing(&kind);
    let (x, y) = canvas_xy;
    blood::composite_source_into(acc, ai, &cs, sa, code, function, x, y);
}

/// The W3C compositing step over ANY channel count, once the blend function
/// has been evaluated: `dst` is straight colour planes then alpha,
/// `cs` the source colour and `blended` `B(Cb, Cs)` per plane
/// (`cs.len() == blended.len() == dst.len() - 1`), `sa` > 0 the source's
/// effective alpha. `cmyk_composite` runs it on the four inks.
pub fn composite_blended(dst: &mut [f32], cs: &[f32], blended: &[f32], sa: f32) {
    blood::composite_blended(dst, cs, blended, sa);
}

/// [`composite_blended`] with the source's coverage split from its blend
/// strength — `blend_fill`'s form Fb (#2): `sa_bare` weights the source
/// where the backdrop is empty and `sa_over` weights the blend over
/// the backdrop.
pub fn composite_blended_split(
    dst: &mut [f32],
    cs: &[f32],
    blended: &[f32],
    sa_bare: f32,
    sa_over: f32,
) {
    blood::composite_blended_split(dst, cs, blended, sa_bare, sa_over);
}

/// [`composite_source_into`] onto ONE straight pixel whose alpha is frozen —
/// Preserve Transparency and Lock Transparency, and the ONE copy of
/// that rule every paint path at every depth routes through.
pub fn composite_source_frozen(
    px: &mut [f32; 4],
    cs: [f32; 3],
    sa: f32,
    kind: BlendKind,
    canvas_xy: (i64, i64),
) {
    let (code, function) = crossing(&kind);
    let (x, y) = canvas_xy;
    let px = std::slice::from_mut(px);
    blood::composite_source_frozen(px, &cs, sa, code, function, x, y);
}

/// Composites an accumulator-ALIGNED straight f32 buffer (same size, same
/// origin as `acc`) onto `acc` with one blend mode and opacity — the clip
/// group's final step, and the styled clip base's. Per pixel
/// `sa = buf alpha * opacity`; pixels at alpha 0 are skipped, so colour a
/// clipped layer left outside the footprint at forced alpha 0 never shows.
/// `origin` keeps Dissolve's dither canvas-absolute.
#[allow(clippy::too_many_arguments)]
pub(crate) fn composite_buffer_into(
    acc: &mut [[f32; 4]],
    buf: &[[f32; 4]],
    acc_w: u32,
    acc_h: u32,
    origin: (i32, i32),
    kind: BlendKind,
    opacity: f32,
    job: JobContext<'_>,
) -> Result<(), String> {
    let (code, function) = crossing(&kind);
    let (x, y) = origin;
    let job = blood::host(&job);
    let answer =
        blood::composite_buffer_into(acc, buf, acc_w, acc_h, x, y, code, function, opacity, job);
    if answer == blood::CANCELLED {
        return Err(CANCELLED.into());
    }
    Ok(())
}

/// The shared straight-alpha source-over write: composites a source with
/// effective alpha `sa` and PREMULTIPLIED f32 color `scp` (straight color
/// times `sa`, all in [0, 1]) onto the straight RGBA8 pixel `dp`. Callers
/// have already handled `sa <= 0` and a vanishing output alpha, so the
/// division is safe.
pub fn source_over_rgba8(dp: &mut [u8], scp: [f32; 3], sa: f32) {
    blood::source_over_rgba8(dp, &scp, sa);
}

/// Per-pixel core of the layer paint path — the ONE implementation of
/// premultiplied-overlay compositing: `DrDocument::painting_layer` maps a
/// canvas-frame overlay through a layer offset onto it.
/// (`doc_select`'s straight-source painter shares [`source_over_rgba8`].)
/// `dp` is a straight-alpha RGBA8 pixel, `sp` a premultiplied overlay pixel,
/// `a` the pre-clamped global alpha.
pub(crate) fn paint_pixel(dp: &mut [u8], sp: [u8; 4], mode: CompositeMode, a: f32) {
    blood::paint_pixel(dp, &sp, mode == CompositeMode::Erase, a);
}

/// Shared eraser coverage rule. RGB, including latent transparent RGB, is
/// untouched; each storage boundary owns its established final quantization.
pub fn erase_alpha(destination: f32, coverage: f32) -> f32 {
    let mut out = 0.0;
    blood::erase_alpha(destination, coverage, &mut out);
    out
}

/// Shared adjustment-opacity interpolation. Alpha stays exact. Callers skip k<=0 and
/// noncontributing backdrop pixels; destructive edits pass k=1, which copies `effective` verbatim.
pub fn mix_adjusted_rgb(out: &mut [f32; 4], effective: [f32; 3], k: f32) {
    blood::mix_adjusted_rgb(out, &effective, k);
}

/// Gate an evaluated pass-through backdrop against its original straight RGBA
/// value. Shared by the legacy and typed group renderers: [`gate_planes`] on one pixel.
pub fn gate_source_into(out: &mut [f32; 4], evaluated: [f32; 4], t: f32) {
    gate_planes(&mut out[..], &evaluated, t);
}

/// The gate over ANY channel count: `out` and `evaluated` are straight colour
/// planes then alpha, of one length, interpolated premultiplied by `t`. `cmyk_composite::gate`
/// runs it on the four inks.
pub fn gate_planes(out: &mut [f32], evaluated: &[f32], t: f32) {
    blood::gate_planes(out, evaluated, t);
}
