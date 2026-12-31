//! KERNEL: the law `B` of the Smooth bevels (#2), measured against
//! Photoshop, in all four styles: a box-pair height, a slope of Depth · W,
//! the NORMALIZED shading and Soften on the shading. The adapter is
//! `style_fx_bevel_emboss`, which renders a Chisel through the Chisel law
//! (`style_bevel_chisel`, its shipped arms) or today's kernel;
//! every depth (8, 16, 32 bits and CMYK ink) renders through that one u8
//! kernel, so the law has no depth-specific code.
//!
//! # The law
//!
//! With `W = law_width(style, size)` and the coverage `a = coverage / 255`:
//!
//! - WIDTH ([`law_width`]): `pair_width(size)` for an Inner and an Outer
//!   Bevel; `pair_width(size / 2)` for Emboss and Pillow Emboss, whose
//!   height is `B`'s at half the Size, centred on the edge.
//! - HEIGHT ([`smooth_height_with_job`]): `H = box_pair(a, W)`, two passes
//!   of a `W`-wide box (`sampling_box::box_pair`, the inner glow's, one
//!   implementation), unmasked, for every style: an Inner and an Outer
//!   Bevel share it and the band (the shape, or its inverse) picks the half
//!   that draws; Emboss draws both halves. Pillow Emboss shades
//!   [`pillow_height`] instead, `H·a + (1 − H)(1 − a)`: the inside falls
//!   toward the edge and the outside rises away from it.
//! - SLOPE and SHADING ([`smooth_shade_with_job`]): `hx = c · depth · W ·
//!   (h[x+1] − h[x−1]) / 2` and the same in y, reads clamped to the plane,
//!   with `c` = [`SMOOTH_GAIN`]; a Texture adds its slopes
//!   (`style_texture::texture_slope`); direction `down` negates both; then
//!   `style_texture::shade`, the NORMALIZED law, with or without a texture.
//! - SOFTEN ([`soften_shading_with_job`]): the signed shading through a box
//!   pair of `pair_width(soften)`, nothing at width 0.
//! - OUTSIDE CUT ([`outside_cut`], [`cut_outside_with_job`]): a Smooth Outer
//!   Bevel lit from an altitude of at least `CUT_ALTITUDE` keeps its
//!   shading outside the shape only within `n_out = W − 1` px of it. After
//!   the Soften, `d` is zeroed at every pixel of coverage < 128 whose `(2 ·
//!   n_out + 1)²` box holds no pixel of coverage ≥ 128: a chessboard
//!   distance to the shape greater than `n_out`, the box pair's own square
//!   support, counted by `sampling_box.box_sum` (one implementation).
//!   Below that altitude, and for every other style and technique, nothing
//!   is cut.
//!
//! On a straight edge the slope is the closed form `depth · (W − 0.5 − k) /
//! W` for the pixel index `k < W` from the edge, and 0 beyond.
//!
//! A textured bevel's texture is masked by `round(255 · c(H))`, `c` the
//! Contour (identity when off), for every style: a Pillow's shading height
//! is 1 far outside the shape, so masking by it would texture the whole
//! padded plane past [`smooth_reach`] and make the render depend on the pad.
//!
//! # Why (the measurement)
//!
//! `scripts/photoshop-probe/bevel_578_law_fit.py` describes the identify
//! take (`~/devel/doctored-fixtures/photoshop/identify-578/take1`, Inner
//! Bevel, Up, 8 and 16 bits): the angle-0 highlight inverts to that closed
//! form within 0.0046 at every Size and is linear in Depth, Soften blurs the
//! shading rather than the height, and the law is separable, so the disc
//! needs no distance. Its FIT chose c = 1.00 (mean of row means 0.013 on 40
//! fit rows). `--judge` kept today for every technique because Emboss and
//! Pillow Emboss rose under `B`, a height Photoshop builds differently; the
//! controller's style split (`--judge-style-split`, the runner's STYLE
//! SPLIT JUDGE and RECORDED) shipped `B` for Smooth Inner and Outer: no
//! existing Inner or Outer row rises, all 46 fall (inner mean of row means
//! 18.63 → 0.63 codes, outer 8.94 → 4.01), and 142 of the 144 identify rows
//! meet 2 / 0.5 (the two Size 32 disc overhead shadows read 1.0 / 0.64,
//! `tests/style_bevel_identify_parity.rs` pins them).
//!
//! The second identify take (`identify-578/take2`, the runner's TAKE2
//! DESCRIPTION) measured Emboss as `B`'s height at half the Size (its slope
//! a box pair of `pair_width(size / 2)` at gain depth · W', Size 1 and 4 one
//! profile) and Pillow Emboss as that height with its outside reversed. The
//! runner's TAKE2 MEMBERS (`--judge-take2`, declared before scoring, no free
//! number) shipped both by rule (ii): no existing row rises and all 16 of
//! each style fall (style-parity-v1x take2 and bevel-chisel-578 take1:
//! Emboss mean of row means 7.48 → 1.10 codes, Pillow 19.45 → 4.93), and on
//! take2's 112 rows per style the mean of row means falls from 3.80 to 0.085
//! (Emboss, 76 meet 2 / 0.5) and from 4.77 to 0.32 (Pillow, 56 meet);
//! `tests/style_bevel_emboss_take2_parity.rs` pins the rest.
//!
//! The outside cut is `scripts/photoshop-probe/effect_kernels_578_p2_take.py`'s
//! SO1 (#2 part 2 phase 2). The third identify take measured Smooth Outer's
//! outside count as `W − 1` at 45 and 60 degrees and `W` at 30; a Euclidean
//! cut at that count (the bevel runner's E1) was right on the half plane but
//! dark on the disc's shadow, where Photoshop keeps the pixels a square
//! support reaches. Declared before scoring, with no free number, SO1 shipped
//! offline by rule (ii): all 16 existing Outer rows fall (mean of row means
//! 4.01 → 3.82 codes) and none rises, and on take3's 160 Outer rows the mean
//! falls 0.265 → 0.203 with none rising. The confirm take
//! (`effect-kernels-578-p2/take1`, an ellipse and a rect at altitude 40, 50
//! and 70, Size 6 and 12, Soften 0 and 3) CONFIRMED it by rule (ii): no row
//! rises and every row today misses falls (1.38 → 1.06), while the Euclidean
//! twin raised ten of the ellipse's shadow rows. Photoshop's darker outside
//! half at high altitudes is not modelled; `tests/style_bevel_kernels_578_take.rs`
//! pins the rows it leaves.
//!
//! # Locality
//!
//! [`smooth_reach`] is the pad `Effect::reach` reports: the box pair reads
//! `W − 1` px each way and the central difference one more, plus one for
//! the coverage's anti-aliased edge, plus the soften box pair's `Wf − 1`.
//! The outside cut reads `n_out < W` px each way, inside that pad.
//! Every per-pixel loop that takes a `job` polls it once per row (13A-5b-i);
//! the adapter polls before and after [`pillow_height`]'s one pass.
//!
//! The numbers and the planes are Blood's (`blood/style_bevel_smooth.blood`); the box pairs' memory, whose allocation may
//! fail, is lent from here.

use crate::blood;
use crate::job_control::JobContext;
use crate::sampling_box::{self, BoxRows, PairMemory};
use crate::style_model::{BevelStyle, BevelTechnique};

/// The slope's gain `c` (module doc): the runner's FIT, 1.00 on the grid
/// 0.90..=1.10. `blood/style_bevel_smooth.blood` has the same number.
pub(crate) const SMOOTH_GAIN: f32 = 1.0;

/// The outside count `n_out` of the module doc's OUTSIDE CUT: `law_width(
/// style, size) − 1` for a Smooth Outer Bevel lit from at least
/// `CUT_ALTITUDE` degrees (`altitude` the resolved one); `None` for every
/// other bevel, a non-finite altitude, or a width of 0 (a size of 0, which
/// renders nothing).
pub(crate) fn outside_cut(
    style: BevelStyle,
    technique: BevelTechnique,
    size: f32,
    altitude: f32,
) -> Option<u32> {
    let (mut n_out, mut cut) = (0, false);
    blood::bevel_outside_cut(
        style as u32,
        technique as u32,
        size,
        altitude,
        &mut n_out,
        &mut cut,
    );
    cut.then_some(n_out)
}

/// The module doc's OUTSIDE CUT on the softened shading `d` (consumed and
/// returned): every pixel of coverage < 128 with no pixel of
/// coverage ≥ 128 in its `(2 · n_out + 1)²` box (`sampling_box.box_sum`,
/// reads clamped to the plane) becomes 0. Polls `job` inside the box sum
/// and once per row.
pub(crate) fn cut_outside_with_job(
    mut d: Vec<f32>,
    coverage: &[u8],
    w: u32,
    h: u32,
    n_out: u32,
    job: JobContext<'_>,
) -> Result<Vec<f32>, String> {
    let (wu, hu) = (w as usize, h as usize);
    let mut ring = sampling_box::zeros(BoxRows::ring_len(wu, hu, n_out as usize))?;
    let mut column = sampling_box::zeros(wu)?;
    let mut members = sampling_box::zeros(wu * hu)?;
    sampling_box::checked(blood::bevel_cut_outside(
        &mut d,
        coverage,
        w,
        h,
        n_out,
        &mut ring,
        &mut column,
        &mut members,
        blood::host(&job),
    ))?;
    Ok(d)
}

/// Whether the law renders this bevel (module doc): Smooth, in every style
/// the runner shipped, one arm each (Inner and Outer Bevel by the style
/// split, Emboss and Pillow Emboss by TAKE2 MEMBERS).
pub(crate) fn applies(style: BevelStyle, technique: BevelTechnique) -> bool {
    let mut out = false;
    blood::bevel_smooth_applies(style as u32, technique as u32, &mut out);
    out
}

/// The law's box-pair width for a bevel of `style` and `size` (module doc):
/// `pair_width(size)` for an Inner or Outer Bevel, `pair_width(size / 2)`
/// for Emboss and Pillow Emboss (the height at half the Size, centred on
/// the edge). It sets both the height's width and the slope's gain.
pub(crate) fn law_width(style: BevelStyle, size: f32) -> u32 {
    let mut out = 0;
    blood::bevel_law_width(style as u32, size, &mut out);
    out
}

/// The box pair's width for a size or soften of `v` px: 0 when `v` is not
/// finite or ≤ 0; else `S = max(1, floor(v + 0.5))`, and 2 where `S = 1`.
/// The inner glow's `law_split` rule (a one-pixel box pair would be no blur
/// at all; the take shows Size 1 and Size 2 as one profile).
pub(crate) fn pair_width(v: f32) -> u32 {
    let mut out = 0;
    blood::bevel_pair_width(v, &mut out);
    out
}

/// How far the law reads or writes from any pixel (module doc's Locality):
/// `W + 1 + Wf − 1`, with `W = law_width(style, size)` and `Wf =
/// pair_width(soften)` (0 adds nothing).
pub(crate) fn smooth_reach(style: BevelStyle, size: f32, soften: f32) -> u32 {
    let mut out = 0;
    blood::bevel_smooth_reach(style as u32, size, soften, &mut out);
    out
}

/// The height `H = box_pair(coverage / 255, W)` as f32, unmasked, with `W =
/// law_width(style, size)` (module doc): the style picks only the width.
/// `W` is at least 2 for a size > 0; a size of 0 is a flat 0 plane.
pub(crate) fn smooth_height_with_job(
    coverage: &[u8],
    w: u32,
    h: u32,
    style: BevelStyle,
    size: f32,
    job: JobContext<'_>,
) -> Result<Vec<f32>, String> {
    let width = law_width(style, size);
    let mut memory = PairMemory::new(w as usize, h as usize, width)?;
    let mut out = vec![0.0; coverage.len()];
    sampling_box::checked(blood::bevel_smooth_height(
        coverage,
        w,
        h,
        width,
        &mut memory.ring,
        &mut memory.column,
        &mut memory.pass,
        &mut memory.out,
        &mut out,
        blood::host(&job),
    ))?;
    Ok(out)
}

/// Pillow Emboss's shading height from `H` (module doc): `H·a + (1 − H)(1 −
/// a)` per pixel with `a = coverage / 255`, in f64, then narrowed. The inside
/// falls toward the edge and the outside rises away from it; far outside
/// the shape it is 1, flat.
pub(crate) fn pillow_height(height: &[f32], coverage: &[u8]) -> Vec<f32> {
    let mut out = vec![0.0; height.len().min(coverage.len())];
    blood::bevel_pillow_height(height, coverage, &mut out);
    out
}

/// The signed shading `d` per pixel (module doc): the central differences
/// of `height` times `gain / 2` (reads clamped), plus the texture's slopes
/// (`(t, gain)`) when there is one, negated for `down`, through the
/// NORMALIZED law under `light` `(lx, ly, lz)`. Polls `job` once per row.
#[allow(clippy::too_many_arguments)]
pub(crate) fn smooth_shade_with_job(
    height: &[f32],
    texture: Option<(&[f32], f32)>,
    w: u32,
    h: u32,
    gain: f32,
    light: (f32, f32, f32),
    down: bool,
    job: JobContext<'_>,
) -> Result<Vec<f32>, String> {
    let (t, tgain) = texture.unwrap_or((&[], 0.0));
    let mut out = vec![0.0; height.len()];
    blood::finished(blood::bevel_smooth_shade(
        height,
        t,
        tgain,
        w,
        h,
        gain,
        &<[f32; 3]>::from(light),
        down,
        &mut out,
        blood::host(&job),
    ))?;
    Ok(out)
}

/// Soften on the shading (module doc): `d` through a box pair of
/// `pair_width(soften)`; `d` unchanged at width 0.
pub(crate) fn soften_shading_with_job(
    mut d: Vec<f32>,
    w: u32,
    h: u32,
    soften: f32,
    job: JobContext<'_>,
) -> Result<Vec<f32>, String> {
    let width = pair_width(soften);
    let mut memory = PairMemory::new(w as usize, h as usize, width)?;
    sampling_box::checked(blood::bevel_soften_shading(
        &mut d,
        w,
        h,
        width,
        &mut memory.ring,
        &mut memory.column,
        &mut memory.pass,
        &mut memory.out,
        blood::host(&job),
    ))?;
    Ok(d)
}
