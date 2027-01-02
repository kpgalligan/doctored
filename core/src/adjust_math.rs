//! The pixel-math helpers the adjustment kernels share, and the ONE
//! destructive kernel `dr_image_adjust_op` runs.
//!
//! **This file is shared and append-only, ordered by first caller** — a
//! helper lands here with the op that first needs it, so nothing in it is
//! ever unused and `cargo clippy -D warnings` stays green at every step.
//! Present: the Rec. 709 luma (over `blend`'s `LUMA_*`, the one home for
//! those constants), the sRGB transfer function pair, [`apply_to_image`],
//! [`posterize`] and [`threshold`] (each the ONE kernel of its op),
//! and — added with the colour and mapping ops that first needed them — the
//! HSL round trip and [`decompose`]. There is
//! deliberately NO HSV pair: nothing in the core needs one (the Info
//! panel's HSB readout is display-only and computed host-side), and a
//! conversion with no caller is dead code at `cargo clippy -D warnings`.
//!
//! The per-pixel helpers are Blood's (`blood/adjust_math.blood`, under the same names, with the ones
//! only Blood kernels call: the hexcone, the two-sided slider curves and the CMYK round trip).
//!
//! # Why the sRGB transfer function specifically
//!
//! The shipped numeric Exposure/White Balance descriptions keep the sRGB
//! transfer pair below byte-exactly. Their explicit `document_v2` evaluation
//! uses `adjust_calibrated` and the shared ICC matrix/TRC forward encoder.
//! Both prepare an `Adjustment` before entering `apply_to_image`, so this
//! destructive loop and adjustment-layer compositing share the same kernel.

use crate::adjust::Adjustment;
use crate::blood;
use crate::pixels::RgbaImage;

/// Rec. 709 luma of a straight RGB triple in [0, 1] — the ONE luma in this
/// crate, over `blend`'s shared coefficients.
pub fn luma(rgb: [f32; 3]) -> f32 {
    let mut out = 0.0;
    blood::luma(&rgb, &mut out);
    out
}

/// The sRGB EOTF: one encoded channel in [0, 1] to light-linear.
pub fn srgb_to_linear(v: f32) -> f32 {
    let mut out = 0.0;
    blood::srgb_to_linear(v, &mut out);
    out
}

/// The sRGB OETF: light-linear back to an encoded channel, the input
/// clamped into [0, 1] first so an op that overshoots (Exposure's gain,
/// White Balance's out-of-gamut corner) lands on black or white rather than
/// on a NaN from a negative base.
pub fn linear_to_srgb(u: f32) -> f32 {
    let mut out = 0.0;
    blood::linear_to_srgb(u, &mut out);
    out
}

/// THE destructive kernel: `adjustment` applied to every pixel of `img`,
/// returning a new image with ALPHA COPIED UNTOUCHED. This is the identical
/// code path the compositor runs for an adjustment layer
/// (`composite_layer.blood`'s `adjustment_into`), which is what makes
/// `dr_image_adjust_op` and `add_adjustment_layer` incapable of drifting:
/// the guide plane is built once from THIS image and each pixel is mapped
/// through [`Adjustment::apply_at`] with its own position.
///
/// Two deliberate differences from the layer path, both written up in
/// `adjust`'s module doc as exceptions to invariant 1. A SPATIAL op reads
/// its neighbourhood from this image, while the layer reads it from the
/// backdrop below itself; the two agree on the same input and are different
/// pictures on different inputs. And the position handed to `apply_at` is
/// the position within THIS image, where the layer path hands the CANVAS
/// position, so `gradient_map`'s position-keyed dither lands on different
/// pixels when the layer's offset is not (0, 0) (`dither: false` makes the
/// two exact at any offset).
pub(crate) fn apply_to_image(adjustment: &Adjustment, img: &RgbaImage) -> RgbaImage {
    let (w, h) = img.dimensions();
    let raw = img.as_raw();
    let guide = adjustment.guide(w, h, &|i| {
        [
            f32::from(raw[i * 4]) / 255.0,
            f32::from(raw[i * 4 + 1]) / 255.0,
            f32::from(raw[i * 4 + 2]) / 255.0,
            f32::from(raw[i * 4 + 3]) / 255.0,
        ]
    });
    let mut out = img.clone();
    let width = i64::from(w);
    for (i, px) in out.pixels_mut().enumerate() {
        let rgb = [
            f32::from(px[0]) / 255.0,
            f32::from(px[1]) / 255.0,
            f32::from(px[2]) / 255.0,
        ];
        let xy = (i as i64 % width, i as i64 / width);
        // 0.0 for an op with no plane: `apply_at`'s guide argument is only
        // ever read by an op whose `guide` returned `Some`.
        let g = guide
            .as_ref()
            .map_or(0.0, |plane| plane.at(xy.0 as u32, xy.1 as u32));
        let adjusted = adjustment.apply_at(rgb, g, xy);
        for (dst, v) in px.0.iter_mut().zip(adjusted) {
            *dst = (v * 255.0).round() as u8;
        }
    }
    out
}

/// Posterize to `levels` (2…64) values at the depth whose code range is
/// `top`, measured against Photoshop 26.10.0 (#2; `scripts/photoshop-probe/
/// adjust_v1x_take.py` and `adjust_v1x_round2.py`, takes 1-4 of
/// `adjust-parity-v1x`):
///
/// * `top` 255 (8 bits): the code `c = round(v·255)` falls in the bin `k =
///   floor(c·n/256)` of `n` equal 256-code bins, and the output is the code
///   `floor(255·k/(n − 1))` (member P256·Ofloor). Exact on every 8-bit
///   component of takes 2, 3 and 4 (round 2's bound, ±1, met); the `n`-bin
///   rule on `v·n` it replaced missed by up to 128 codes (take3).
/// * `top` 1 (32-bit float, the Mapped display value): the continuous bin
///   `k = min(n − 1, floor(v·n))`, output `k/(n − 1)`.
/// * `top` 65535 (16 bits): the code first takes Photoshop's 15-bit grid,
///   `v15 = round(c·32768/65535)`, then `k = min(n − 1, floor(v15·n/
///   32768))` (member Q15a·Uexact), output `k/(n − 1)`. take2: within
///   2/65535 of every sample; the 16-bit `floor(c·n/65535)` misses a whole
///   level at bin edges.
///
/// The caller's encoder rounds the result to its codes. The ONE posterize:
/// the destructive filter and the adjustment layer both call it.
pub fn posterize(v: f32, levels: u32, top: u32) -> f32 {
    let mut out = 0.0;
    blood::posterize(v, levels, top, &mut out);
    out
}

/// Threshold at `level` (in [0, 1]) at the depth whose code range is `top`:
/// 1.0 (white) when the pixel's `0.30 r + 0.59 g + 0.11 b` luma reaches the
/// level, else 0.0, measured against Photoshop 26.10.0 (#2;
/// `scripts/photoshop-probe/adjust_render_2_take.py` and `_take2.py`, takes
/// 1-2 of `adjust-render-2`):
///
/// * `top` 255 (8 bits): `blend::lum_fixed` of the pixel's codes against the
///   level rounded to a code.
/// * `top` 65535 (16 bits): `blend::lum_fixed` of the pixel's 15-bit values
///   against `round(level·32768)`.
/// * `top` 1 (the 32-bit Mapped display value): the luma unrounded against
///   the level, summed in f64 over the whole-number weights (`LUM100`), so a
///   grey's luma is the grey itself bit for bit.
///
/// Rec. 709 luma, which this replaced, put 5.3 % of the phase-10 `thrs`
/// picture on the wrong side; the fixed-point form is exact on every
/// sample of take2 at both depths, the half-code ties included, where the
/// `LUM100` rounding of the same luma missed 6 ties of take1. The ONE
/// threshold: the destructive filter and the adjustment layer both call it.
pub fn threshold(rgb: [f32; 3], level: f32, top: u32) -> f32 {
    let mut out = 0.0;
    blood::threshold(&rgb, level, top, &mut out);
    out
}

/// [`posterize`] of every channel of a run, in one call.
pub(crate) fn posterize_run(rgb: &mut [[f32; 3]], levels: u32, top: u32) {
    blood::posterize_run(rgb.as_flattened_mut(), levels, top);
}

/// [`threshold`] of every colour of a run, on its three channels, in one call.
pub(crate) fn threshold_run(rgb: &mut [[f32; 3]], level: f32, top: u32) {
    blood::threshold_run(rgb.as_flattened_mut(), level, top);
}

// ------------------------------------------------------- the HSL family --

/// The standard hexcone RGB -> HSL: hue in DEGREES in [0, 360), saturation
/// and lightness in [0, 1]. A neutral pixel has no hue and reports 0 by the
/// usual convention; its callers test for a grey before they read it.
pub fn rgb_to_hsl(rgb: [f32; 3]) -> [f32; 3] {
    let mut out = [0.0; 3];
    blood::rgb_to_hsl(&rgb, &mut out);
    out
}

/// The inverse hexcone, HSL -> RGB. The hue is wrapped rather than refused,
/// so a caller may add a signed shift to it and hand the sum straight back.
/// Saturation and lightness are held in
/// [0, 1] and the chroma follows from them.
pub fn hsl_to_rgb(hsl: [f32; 3]) -> [f32; 3] {
    let mut out = [0.0; 3];
    blood::hsl_to_rgb(&hsl, &mut out);
    out
}

// ------------------------------------------ the hue-wheel decomposition --

/// The six-slot hue wheel's names, in the ONE order the decomposition's
/// slots, `black_and_white`'s weights, `hue_saturation`'s bands and
/// `selective_color`'s first six ranges all use — so the same word never
/// means a different slot in two schema rows.
pub(crate) const HUE_WHEEL: [&str; 6] = ["reds", "yellows", "greens", "cyans", "blues", "magentas"];

/// One pixel split into a neutral part plus AT MOST two adjacent hue
/// components — the model both `black_and_white` and `selective_color`
/// stand on, written once here (`core/CLAUDE.md`'s one-implementation rule).
///
/// `primary` and `secondary` index the six-slot hue wheel in the order both
/// ops name their parameters: 0 reds, 1 yellows, 2 greens, 3 cyans,
/// 4 blues, 5 magentas — so a primary is always even and a secondary always
/// odd. A neutral pixel has both amounts 0 and reports slots 0 and 1, which
/// no caller may read a meaning into.
#[repr(C)]
pub struct Decomposition {
    /// The R/G/B slot holding the maximum (0, 2 or 4).
    pub primary: usize,
    /// The C/M/Y slot the two largest channels form (1, 3 or 5).
    pub secondary: usize,
    /// `min(r, g, b)`: the white part no hue weight may tint.
    pub neutral: f32,
    /// `max - mid`: how much of the pixel is that pure primary.
    pub primary_amount: f32,
    /// `mid - min`: how much of the pixel is that pure secondary.
    pub secondary_amount: f32,
}

/// Decomposes one straight RGB triple in [0, 1] into [`Decomposition`].
///
/// The secondary is the C/M/Y the two largest channels make — red+green is
/// yellow, green+blue is cyan, red+blue is magenta — and the amounts
/// partition the chroma: `neutral + primary_amount + secondary_amount` is
/// the maximum channel.
pub fn decompose(rgb: [f32; 3]) -> Decomposition {
    let mut out = [Decomposition {
        primary: 0,
        secondary: 0,
        neutral: 0.0,
        primary_amount: 0.0,
        secondary_amount: 0.0,
    }];
    blood::decompose(&rgb, &mut out);
    let [parts] = out;
    parts
}
