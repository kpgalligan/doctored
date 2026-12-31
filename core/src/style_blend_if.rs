//! Blend If (Layer Style > Blending Options > Blend If): a
//! per-pixel weight in `[0, 1]` that `style_composite` multiplies into a
//! layer pixel's alpha before it blends — the photographer's "this warm
//! adjustment only in the highlights", and the cheapest of the blending
//! options (no plane, no blur: two ramp lookups per pixel).
//!
//! **The ramp.** A split-slider pair `[lo0, lo1, hi0, hi1]` over the 8-bit
//! range, `lo0 <= lo1 <= hi0 <= hi1` (the parser enforces the order), maps
//! a channel value `v` to a weight:
//!
//! | `v`                | weight                    |
//! |--------------------|---------------------------|
//! | `v < lo0`          | 0                         |
//! | `lo0 <= v < lo1`   | `(v - lo0) / (lo1 - lo0)` |
//! | `lo1 <= v <= hi0`  | 1                         |
//! | `hi0 < v <= hi1`   | `(hi1 - v) / (hi1 - hi0)` |
//! | `v > hi1`          | 0                         |
//!
//! A JOINED pair is a hard edge: `lo0 == lo1` weights 1 from `lo0` up
//! (the second row is empty, so no division happens), `hi0 == hi1` weights
//! 0 above `hi0`. Splitting a handle with ⌥-drag in the dialog opens the
//! ramp rows, which softens the transition. The branch
//! guards make the two divisions safe by construction — each denominator is
//! strictly positive whenever its row is reached — and every row lands in
//! `[0, 1]`, so even a ramp handed in out of order (nothing produces one,
//! but the function must not care) yields a valid weight.
//!
//! **The channel value.** Ramps are defined over 8-bit values, so the
//! straight `0..1` colour is scaled to `0..=255` and ROUNDED to the nearest
//! integer: the source pixel is 8-bit already and the rounding only undoes
//! the `/255 * 255` float error that would otherwise put a pixel of exactly
//! `lo0` on the wrong side of a hard edge; the backdrop is an f32 composite,
//! and rounding evaluates it as the 8-bit pixel it becomes when the
//! projection quantizes, so a hard edge at 100 splits the same pixels
//! Photoshop's does. Gray is the luminosity `0.30 r + 0.59 g + 0.11 b` of
//! the triple as stored (`blend::lum`, the W3C weights' one home) — fitted to
//! Photoshop 26.10.0 (`scripts/photoshop-probe/style_v1x_take.py`):
//! exact on the A4 hard Underlying row at 8 bits and within 0.05 code on every
//! 16- and 32-bit receipt row, where the Rec. 709 luma missed by up to 116 and
//! 191 codes on chromatic pixels. Red / green / blue read one channel. The
//! value is clamped to `[0, 255]` after scaling because the three
//! coefficients sum to 1 only in decimal — in f32 a pure white pixel can come
//! out a hair above 255, which a full ramp `[0, 0, 255, 255]` would otherwise
//! weight 0.
//!
//! **Two ramps, one weight.** `source_weight` = this-layer ramp on the
//! layer pixel's own colour × underlying ramp on the composite BENEATH the
//! layer. "Underlying" is the accumulator pixel as stored at the moment the
//! layer starts drawing — the snapshot `style_composite` takes before the
//! layer's own Below effects, because the Underlying Layer is what lies
//! under the layer, and the layer's own drop shadow is not under it.
//! The snapshot's alpha is ignored: the ramps are functions of colour, and
//! the accumulator keeps straight colour, so what a partially covered
//! backdrop pixel looks like IS its stored colour. A never-touched pixel is
//! the accumulator's cleared value, transparent black, and so evaluates as
//! 0 — the deterministic answer where there is no colour to read (a layer
//! floating over nothing is the case Blend If is least meant for).
//!
//! **Several channels at once**. A Blend If may hold one
//! range per channel (Gray plus Red / Green / Blue on RGB, Gray plus the
//! four plates on CMYK); each range's weight is the two-ramp weight above
//! on its own channel, and the layer's weight is their PRODUCT (`product`,
//! every `source_weight*`). Phase 1's take recorded PRODUCT as the closest
//! of PRODUCT and MIN (`scripts/photoshop-probe/styles_scope_558_take.py`,
//! M1 / M2); `scripts/photoshop-probe/blend_if_multichannel_take.py` judges
//! it on soft ranges from Photoshop's own single-range rows. A single range
//! is the shipped arithmetic statement for statement.
//!
//! `style_blend_if::source_weight_16` is the typed compositor's twin of `source_weight`: the ONE
//! master `ramp_weight_at` table and the ONE `channel_value` reader with the knees at `257·k` and
//! the scale at 65535, so the byte arithmetic is bit-identical and the typed weight is the same
//! rational for promoted codes.
//!
//! **At 32-bit float** ([`source_weight_float`]) the ramps read the STORED linear
//! value — measured in Photoshop 26.10.0 before it was built
//! (`scripts/photoshop-probe/float_styles.py`, receipt
//! `doctored-fixtures/photoshop/float-styles-473/take5`, every patch of 16 cases at 1.2e-7):
//! a This Layer edge at 100 splits linear 0.3 (76.5) from 0.42 (107.1), where the encoded values
//! (149, 173) would both be past it. The value is neither rounded nor clamped (−0.25 falls below
//! a black knee at 0; 2.0 rises past a white knee at 255), a FULL `[0, 0, 255, 255]` ramp weights
//! every value 1 (2.0 under an untouched Underlying range shows), and each ramp's ZERO end sits
//! one 15-bit code (1/32768) further out than the knee — the split ramp `[.., 60, 140]` spans
//! `80/255 + 1/32768`, which fits every split-ramp patch where `80/255` misses by up to 1.3e-4.
//!
//! The ramps and the weights are Blood's (`blood/style_blend_if.blood`).

use crate::blood;
use crate::style::{BlendIf, MAX_EXTRA_RANGES};

/// A [`crate::style::BlendIfRange`] as Blood takes it, its channel by its place.
#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(crate) struct RangeRecord {
    channel: u32,
    this_layer: [u8; 4],
    underlying: [u8; 4],
}

/// `blend_if`'s ranges, the primary first, and how many they are.
pub(crate) fn ranges(blend_if: &BlendIf) -> ([RangeRecord; 1 + MAX_EXTRA_RANGES], usize) {
    let mut out = [RangeRecord::default(); 1 + MAX_EXTRA_RANGES];
    let mut count = 0;
    for (slot, range) in out.iter_mut().zip(blend_if.ranges()) {
        *slot = RangeRecord {
            channel: range.channel as u32,
            this_layer: range.this_layer,
            underlying: range.underlying,
        };
        count += 1;
    }
    (out, count)
}

/// Weight in `[0, 1]` multiplied into the layer pixel's alpha: the
/// this-layer ramp evaluated on `source`'s channel × the underlying ramp on
/// `backdrop`'s (module doc). `source` is the layer pixel's straight RGB in
/// `0..1`; `backdrop` the accumulator pixel beneath the layer as stored
/// (straight RGB + alpha; the alpha is ignored — module doc).
pub(crate) fn source_weight(blend_if: &BlendIf, source: [f32; 3], backdrop: [f32; 4]) -> f32 {
    let (mut out, (ranges, count)) = (0.0, ranges(blend_if));
    blood::blend_if_weight(&ranges[..count], &source, &backdrop, 8, &mut out);
    out
}

/// The typed compositor's twin of [`source_weight`] (`precision_render`):
/// the SAME two ramps evaluated on 16-bit CODES. An 8-bit knee `k` maps to
/// the code `257 * k` — the `precision_conversion` promotion, exact in f32 —
/// and each side's channel value is the straight `0..1` colour scaled to
/// `0..=65535` and rounded, which recovers every stored code exactly for a
/// raster's own pixel and reads the composite beneath as the code the
/// projection would store (the byte module doc's rule, one depth up). Both
/// ramps and both channel values go through the one master table and the
/// one channel reader, so the arithmetic is the byte compositor's with the
/// knees and the scale substituted; for a document whose codes are all
/// promotions the red/green/blue weights are bit-identical to the byte ones
/// (same correctly rounded quotient of the same rational). Gray keeps the
/// sub-8-bit luminosity, so its rounding may land on the other side of a
/// knee where the byte value would not — which agrees with Photoshop's
/// 16-bit Gray (measured: within 0.05 code). `backdrop` is the
/// accumulator's straight RGB; a never-touched pixel reads 0 like the byte
/// path. The result multiplies the layer's effective alpha AFTER
/// `checked_alpha`.
pub(crate) fn source_weight_16(blend_if: &BlendIf, source: [f32; 3], backdrop: [f32; 3]) -> f32 {
    let (mut out, (ranges, count)) = (0.0, ranges(blend_if));
    blood::blend_if_weight(&ranges[..count], &source, &backdrop, 16, &mut out);
    out
}

/// The 32-bit float document's weight (module doc): each side's ramp on the
/// stored linear channel value `× 65535`, unrounded and unclamped, through
/// the master `ramp_weight_at` with the knees at `257·k` and the zero ends
/// (`lo0`, `hi1`) moved out by `FLOAT_KNEE_EXTENSION`; a full ramp weights
/// every value 1. `source` is the layer's stored straight RGB, `backdrop`
/// the accumulator's (linear light at float).
pub(crate) fn source_weight_float(blend_if: &BlendIf, source: [f32; 3], backdrop: [f32; 3]) -> f32 {
    let (mut out, (ranges, count)) = (0.0, ranges(blend_if));
    blood::blend_if_weight(&ranges[..count], &source, &backdrop, 32, &mut out);
    out
}

/// A CMYK document's weight (#1), FITTED to Photoshop 26.10.0 on take1 and
/// confirmed on take2 (`scripts/photoshop-probe/cmyk_styles_take.py`, THE
/// BLEND IF FIT; `cmyk-styles-547/take1`, `take2`). Both sides first round
/// each ink to the code the projection stores at the document's depth
/// (`round(code_max·ink)`: the layer's own pixel recovers its code, the
/// Underlying f32 composite becomes the pixel it is stored as, the RGB byte
/// path's rule). A plate reads `code_max − code` (P: Photoshop's slider runs
/// on the stored `L = 1 − ink`, 0 is 100 % ink); Gray reads `channel_value`
/// (`blend::lum`, the W3C luminosity) of the codes' naive RGB `(1 − C)(1 −
/// K), (1 − M)(1 − K), (1 − Y)(1 − K)` (G-LUM). Each ramp goes through the
/// master `ramp_weight_at` with its knees moved by `ink_knee_shift`: INC
/// `[lo0 − 1, lo1, hi0, hi1 + 1]` for Gray, Cyan, Magenta and Black, HALF
/// `[lo0 − ½, lo1 − ½, hi0 + ½, hi1 + ½]` for Yellow (the fit's declared
/// tie-break: on take1 INC and HALF both met the bound on every plate, worst
/// max 1 code; the knees as declared missed by 3 codes on the ramp's slope,
/// where the luma `ink_tone` and the ink domain missed by 103 and 255). At 8
/// bits (`code_max` 255) that is the fitted rule exactly. At 16 bits
/// (`code_max` 65535) it is EXTRAPOLATED, not measured: the value reads the
/// 16-bit code with no 8-bit rounding (Gray is `round(65535·lum)`, the
/// measured 16-bit Gray of [`source_weight_16`]) and the knees and their
/// shifts scale by 257. `source` is the layer's straight ink, `backdrop`
/// the accumulator's (alpha ignored, as at every depth). A Red, Green or
/// Blue ramp (refused on a CMYK document) reads the naive RGB's channel,
/// so the function is total.
pub(crate) fn source_weight_ink(
    blend_if: &BlendIf,
    source: [f32; 4],
    backdrop: [f32; 4],
    code_max: f32,
) -> f32 {
    let (mut out, (ranges, count)) = (0.0, ranges(blend_if));
    blood::blend_if_weight_ink(&ranges[..count], &source, &backdrop, code_max, &mut out);
    out
}
