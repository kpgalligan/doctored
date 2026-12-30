//! KERNEL: the CMYK document's compositing (#1 phases 1 and 2) — Normal
//! source-over of straight CMYKA at an effective alpha (a layer's opacity ×
//! its mask, or a brush's ink alpha × opacity × coverage), the same over with
//! the backdrop's alpha frozen, an adjustment record's mix, and the flatten
//! of a composite onto paper. Free functions over plain arrays; the
//! document adapters are `cmyk_stack` (the stack), `cmyk_paint` (the tools)
//! and `cmyk_render` (the projections).
//!
//! The master formula is `blend.rs`'s `composite_source_into` with the
//! Normal kind, where `B(Cb, Cs) = Cs` reduces it to
//! `Co = (αs·Cs + (1 − αs)·αb·Cb) / αo`, `αo = αs + αb·(1 − αs)`, applied
//! here to the four INK components in place of three colour ones. Ink is
//! additive coverage of the same paper, so it composites exactly as a
//! colour component does (Photoshop's CMYK Normal is this same W3C
//! source-over on the ink numbers).
//!
//! Paper is ZERO INK. Flattening a straight composite onto it multiplies
//! each ink by the composite's alpha — `C·α + 0·(1 − α)` — and makes alpha
//! 1; a fully transparent pixel flattens to bare paper.
//!
//! # Blend modes on ink (phase 4a)
//!
//! A mode other than Normal is evaluated on the STORED domain `L = 1 − ink`
//! (`ink_blended`), where `blend.rs`'s functions are defined, so Multiply
//! darkens a print as it darkens a screen: a SEPARABLE mode runs `B` per
//! plate on all four plates, `ink = 1 − B(1 − cb, 1 − cs)`; Hue, Saturation,
//! Color and Luminosity run `blend.rs`'s non-separable function on the CMY
//! `L` triple, with K the backdrop's (Hue, Saturation, Color) or the
//! source's (Luminosity); Darker and Lighter Color pick one WHOLE sample,
//! all four plates, by `lum(L_CMY) · L_K` (the backdrop on a tie). The W3C
//! step is linear in each plane, so `blend::composite_blended` runs on the
//! inks with that blended ink (`over_mode`). Dissolve shows the source
//! opaque where `blend::dissolve_threshold` falls below its alpha. The
//! Photoshop take that fixes these choices is
//! `scripts/photoshop-probe/cmyk_blend_take.py`.
//!
//! The kernel is Blood's (`blood/cmyk_composite.blood`, under the same names); this module is its Rust
//! face.

use crate::blend::BlendMode;
use crate::blood;

/// One straight CMYKA sample in [0, 1]: C, M, Y, K, A.
pub type InkPixel = [f32; 5];

/// A u16 component in [0, 1].
pub fn unit(value: u16) -> f32 {
    let mut out = 0.0;
    blood::cmyk_unit(value, &mut out);
    out
}

/// A [0, 1] component as u16, `round(v · 65535)` after the clamp.
pub fn code(value: f32) -> u16 {
    let mut out = 0;
    blood::cmyk_code(value, &mut out);
    out
}

/// `run` (straight CMYKA16) over `acc[at..]` at `opacity`, Normal
/// (module doc). A source sample with no effective alpha leaves the
/// accumulator untouched.
pub fn over_row(acc: &mut [InkPixel], at: usize, run: &[[u16; 5]], opacity: f32) {
    blood::cmyk_over_row(acc, at, run, opacity);
}

/// Straight ink `src` over the straight sample `dst` at effective alpha
/// `sa`, Normal: the module doc's reduction of `blend::composite_source_into`
/// (its master) on the four inks. `sa <= 0` leaves `dst` untouched.
pub fn over(dst: &mut InkPixel, src: [f32; 4], sa: f32) {
    blood::cmyk_over(std::slice::from_mut(dst), &src, sa);
}

/// A straight composite sample flattened onto paper (module doc): ink × α,
/// alpha 1.
pub fn on_paper(pixel: InkPixel) -> [f32; 4] {
    let mut out = [0.0; 4];
    blood::cmyk_on_paper(&[pixel], &mut out);
    out
}

/// The straight composite sample as stored codes.
pub fn codes(pixel: InkPixel) -> [u16; 5] {
    let mut out = [[0; 5]];
    blood::cmyk_codes(&[pixel], &mut out);
    out[0]
}

/// The selection an ink plate loads (Select ▸ Load Selection, Ctrl-click on
/// the plate): its STORED domain `1 − ink`, `65535 − sample[plate]`, plate
/// C 0 … K 3 — exact against Photoshop 26.10.0 on every pixel of every
/// plate (`scripts/photoshop-probe/cmyk_channels_take.py`, take1).
pub fn plate_coverage(sample: [u16; 5], plate: usize) -> u16 {
    let mut out = 0;
    blood::cmyk_plate_coverage(&[sample], plate, &mut out);
    out
}

/// Straight ink `src` over `dst` at effective alpha `sa` through `mode`
/// (module doc): Normal is [`over`] verbatim, Dissolve shows `src` opaque
/// where `dissolve_threshold(xy) < sa`, every other mode is
/// `blend::composite_blended` with `ink_blended`. `sa <= 0` leaves `dst`
/// untouched.
pub fn over_mode(dst: &mut InkPixel, src: [f32; 4], sa: f32, mode: BlendMode, xy: (i64, i64)) {
    let dst = std::slice::from_mut(dst);
    blood::cmyk_over_mode(dst, &src, sa, mode.to_c(), xy.0, xy.1, false);
}

/// [`over_mode`] with `dst`'s alpha FROZEN — Preserve Transparency and a
/// transparency lock — `blend::composite_source_frozen`'s rule (its master)
/// on the inks: a pixel at alpha 0 is
/// untouched, an opaque one takes the plain moded over, and a
/// semi-transparent one takes the moded over run against the same ink seen
/// at alpha 1, keeping its own alpha.
pub fn over_mode_frozen(
    dst: &mut InkPixel,
    src: [f32; 4],
    sa: f32,
    mode: BlendMode,
    xy: (i64, i64),
) {
    let dst = std::slice::from_mut(dst);
    blood::cmyk_over_mode(dst, &src, sa, mode.to_c(), xy.0, xy.1, true);
}

/// A transparency lock's frozen sample: `after`'s inks at `before`'s alpha,
/// or `before` whole where either alpha is 0 — `PrecisionDocument::
/// restoring_alpha`'s per-pixel rule (precision_lock.rs, the master copy) on
/// CMYKA16. A pixel `before` holds at zero alpha is not part of the picture,
/// and one the edit drove to zero lost its ink as it went, so both get their
/// ink back with their alpha.
pub fn frozen_sample(before: [u16; 5], after: [u16; 5]) -> [u16; 5] {
    let mut out = [[0; 5]];
    blood::cmyk_frozen_sample(&[before], &[after], &mut out);
    out[0]
}

/// A Pass Through group's gate on one sample: `dst` moves to `evaluated`
/// (the children's result over a copy of it) by `t` = opacity × mask —
/// `blend::gate_planes` (the master `gate_source_into`'s arithmetic) on the
/// four inks.
pub fn gate(dst: &mut InkPixel, evaluated: InkPixel, t: f32) {
    blood::cmyk_gate(std::slice::from_mut(dst), &[evaluated], t);
}

/// A MODED adjustment record's step (`precision_render`'s
/// `adjust_backdrop_sample16` rule on ink): the adjusted ink is pushed
/// through `mode` as the source against the backdrop, then mixed back by
/// `k` through `tone_mix`; alpha never changes. Normal is `tone_mix`
/// verbatim; Dissolve copies `adjusted` where `dissolve_threshold(xy) < k`.
pub fn tone_mix_mode(
    acc: &mut InkPixel,
    adjusted: [f32; 4],
    k: f32,
    mode: BlendMode,
    xy: (i64, i64),
) {
    let acc = std::slice::from_mut(acc);
    blood::cmyk_tone_mix_mode(acc, &adjusted, k, mode.to_c(), xy.0, xy.1);
}

/// Edit ▸ Fade on one CMYK sample — `fade::fade_pixel` (the master) on the
/// four inks: `before` is the state before the faded step, `after` its
/// result. Where both are transparent, or nothing moved and `weight` is 0,
/// `after` verbatim. Else `E` = `after` (Normal) or `after` composited over
/// `before` through `mode` by [`over_mode`] (a transparent `after` gives
/// `before`); `E′` = `after` gated toward `E` by `weight` ([`gate`]); the
/// result `before` gated toward `E′` by `opacity`, alpha `after`'s when
/// frozen.
pub fn fade_ink(
    before: InkPixel,
    after: InkPixel,
    mode: BlendMode,
    weight: f32,
    opacity: f32,
    frozen_alpha: bool,
    xy: (i64, i64),
) -> InkPixel {
    let mut out = [[0.0; 5]];
    blood::cmyk_fade_ink(
        &[before],
        &[after],
        mode.to_c(),
        weight,
        opacity,
        frozen_alpha,
        xy.0,
        xy.1,
        &mut out,
    );
    out[0]
}
