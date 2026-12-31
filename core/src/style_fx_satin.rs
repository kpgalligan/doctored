//! Satin (Layer Style > Satin): the sheen of folded fabric. Two
//! copies of the shape's soft matte (the box-pair law, `satin_law_applies`)
//! are pushed apart along `angle` by `distance` — one copy each way — mapped
//! through the contour each, and combined by their difference `|C(a) −
//! C(b)|`, which is what one covers and the other does not; `invert` takes
//! the complement. The result is clipped to the shape and composited above
//! the pixels with the effect's own blend mode (Multiply by default) and
//! opacity (0.5), as one Interior contribution.
//!
//! # The algorithm
//!
//! `p` = THE LAW's matte at spread 0 wherever `size > 0`
//! (`style_matte::law_matte_with_job(coverage, size, 0, AntiAliased)`, its
//! band at `n = 0` the coverage itself, then the box pair at `w =
//! law_split(size, 0).1`, rounded once by `law_byte`); at size 0 today's
//! `MATTE.blur_with_job` at sigma 0, the coverage itself;
//! `(dx, dy) = light_offset(angle, distance)`;
//! `a = shift_plane(p, dx, dy, 0)`, `b = shift_plane(p, -dx, -dy, 0)`;
//! the contour maps `a` and `b` each (`CONTOUR_PER_COPY`; Linear skips
//! it); per pixel `s = |a - b|` (`SATIN_COMBINE_ABS`; the soft XOR `a + b -
//! 2ab` with `a`, `b` in 0..1 is the member it replaced); `invert` → `1 -
//! s`; then `s * coverage`. Every plane primitive is shared — the ONE law,
//! the ONE shift, the ONE contour map — so this module holds no pixel math
//! of its own beyond the combine.
//!
//! # Why these numbers
//!
//! - **The law and the per-copy contour (#2 part 3).** Declared in
//!   `scripts/photoshop-probe/effect_kernels_578_p3_take.py` before its
//!   takes: SA1 (the law's matte, argued from the shadows' D1 and I1, which
//!   replaced the same Gaussian G1/2.5 with it and were confirmed) and SA2
//!   (the contour on each shifted copy before the combine, contour-557's
//!   finding), judged jointly as SA2l. On the 8-bit identify take
//!   (`effect-kernels-578-p3/identify1`, 80 satin rows on a binary rect, a
//!   binary disc and an anti-aliased ellipse) and every existing satin row,
//!   SA2l SHIPPED by rule (ii): mean of row means 8.00 → 0.10 codes held-out
//!   (66 of 80 rows within 2 / 0.5, none before) and 12.03 → 0.14 existing,
//!   none rising (contour-557's Cone 250 / 30.1 → 2.1 / 0.43). The fresh
//!   take at 8 and 16 bits (`effect-kernels-578-p3/take1`, an ellipse and a
//!   rounded rect) CONFIRMED it by rule (ii): 80 rows 2.38 → 0.054, none
//!   rising, five contoured 8-bit rows over the gate's max by at most 0.03
//!   codes. Those are the runner's model's numbers: this kernel rounds the
//!   law's matte to a byte (`law_byte`) before the contour, so its 24
//!   contoured rows (10 identify, 14 confirm) read 2.2-5 codes max, means
//!   up to 0.29, each pinned at its measured number in
//!   `tests/style_effect_kernels_578_p3_take.rs`. SA1 alone CONFIRMED by rule (i) on its 64 Linear rows (0.544 →
//!   0.048). The runner's RECORDED section holds every row.
//! - **`|a - b|` (#2).** Photoshop combines the two offset copies with
//!   an exclusive-or-like difference: where both copies cover, or neither
//!   does, there is no sheen. Both `|a - b|` and the soft XOR `a + b - 2ab`
//!   equal XOR at every corner of the unit square and are symmetric in `a`
//!   and `b`; the soft XOR adds `2 min(a, b) (1 - max(a, b))` where the two
//!   blurred copies overlap, a sheen Photoshop does not draw. `G1/2.5 ·
//!   Rnone · γ 1 · Bbefore · Xabs` (sigma `size / 2.5`, the blur before the
//!   combine) was fitted offline by `soft_effects_578_fit.py` on
//!   effects-578 take1 against declared families (Gaussian ratios 1/2,
//!   1/2.5, 1/3, two box blurs, three range maps, five gammas, the blur
//!   before or after a hard XOR, the soft or absolute combine): by the
//!   model A3's default satin (size 14, distance 11, 19°, invert) went from
//!   30.83 / 0.995 to 3.17 / 0.122 codes at 8 bits (31.01 / 1.009 to 3.10 /
//!   0.132 at 16), the hard row unchanged, and soft-effects-578 take1's
//!   held-out rows confirm it (size 6 at 60° 30.41 / 0.449 -> 2.93 / 0.084;
//!   size 20 at 135° without invert 31.05 / 1.470 -> 3.23 / 0.163; size 10
//!   at 90° 30.83 / 1.301 -> 2.80 / 0.118). The module's SHIP rows are
//!   recorded in the runner's RECORDED section. The Gaussian matte that
//!   fit used is the law's since part 3 (above); `MATTE` keeps size 0.
//! - **Integer form.** With `a`, `b` in 0..=255, `|a - b|` is exact on the
//!   bytes. The soft XOR is `((a + b) * 255 - 2ab + 127) / 255`, one
//!   rounding: the numerator is never negative
//!   (`a (255 - b) + b (255 - a) >= 0`) and never exceeds `255 * 255`
//!   (`255² - 255 (a + b) + 2ab = (255 - a)(255 - b) + ab >= 0`), so the
//!   quotient is a byte.
//! - **Symmetric shift.** The copies sit at `+(dx, dy)` and `-(dx, dy)`, so
//!   the pattern stays centred on the shape and an angle flipped by 180°
//!   renders identically — which copy gets which sign is immaterial since
//!   the combine is symmetric. The shifted-in region is
//!   filled with 0 (outside the layer is transparent); `LayerStyle::pad`
//!   reserves [`satin_reach`] (the matte's reach plus `ceil(distance)`)
//!   around the shape, so a shift by at most `distance` only ever reads
//!   real zeros and the plane renders exactly as it would on an infinite
//!   canvas.
//! - **Distance 0.** `a == b`, so `s = 0`: no sheen at all (the soft XOR
//!   left `2a (1 - a)`, a faint ridge along a blurred edge); with `invert`
//!   the whole shape is painted.
//! - **No global light.** The Satin pane has no "Use Global Light"
//!   checkbox; `angle` is always the effect's own, so the render context
//!   is not read.
//!
//! - **Contour** (`style_contour`; the site since #2 part 3): each
//!   shifted copy is mapped in place, every pixel, before the combine
//!   (`CONTOUR_PER_COPY`); the combined plane before `invert` is the site
//!   it replaced (contour-557's best fit, which missed). Linear skips the
//!   pass, so a Linear satin's only change is the law's matte.
//! - **Locality.** The law reads `law_reach(size, 0)` px (`w`: the band
//!   adds nothing at `n = 0`); the box pair reports its rows on the job's
//!   range at stage 6, as the Gaussian did, and the combine still polls
//!   once per row (13A-5b-i). The law's f64 planes fit inside the scratch
//!   plan every styled render charges ([`satin_sigma`] reports 0 under the
//!   law, the shadows' precedent in `style_matte`).
//!
//! The plane and its numbers are Blood's (`blood/style_fx_satin.blood`).

use crate::blood;
use crate::job_control::JobContext;
use crate::style::{EffectKind, Satin};
use crate::style_matte::{LawBand, Soft};
use crate::style_render::{slot_color, Contribution, Placement, RenderContext, Shape};

/// Whether the box-pair law renders the satin's matte (module doc), how far the satin reads or writes from any pixel, and
/// the Gaussian sigma it runs.
fn numbers(size: f32, distance: f32) -> (bool, u32, f32) {
    let (mut law, mut reach, mut sigma) = (false, 0, 0.0);
    blood::satin_numbers(size, distance, &mut law, &mut reach, &mut sigma);
    (law, reach, sigma)
}

/// How far the satin reads or writes from any pixel (`Effect::reach`):
/// `law_reach(size, 0) + ceil(distance)` under the law, else the Gaussian's
/// `blur_reach(sigma) + ceil(distance)`. Every addition saturates.
pub(crate) fn satin_reach(size: f32, distance: f32) -> u32 {
    numbers(size, distance).1
}

/// The Gaussian sigma the satin runs (the typed scratch plan's
/// `blur_sigma`): 0 under the law, `MATTE.split(size, 0).1` otherwise.
pub(crate) fn satin_sigma(size: f32) -> f32 {
    numbers(size, 0.0).2
}

/// Renders `fx` over `shape`: one Interior contribution whose coverage is
/// the (optionally inverted) combine of the two offset copies of the
/// blurred shape, bounded by `shape.coverage` (the Interior rule). Nothing
/// at opacity 0. The context is unused — Satin has no global-light option.
/// Polls `job` before every primitive, inside the blur and once per ROW of
/// the combine (13A-5b-i).
pub(crate) fn render(
    fx: &Satin,
    shape: &Shape,
    _ctx: &RenderContext,
    job: JobContext<'_>,
) -> Result<Vec<Contribution>, String> {
    if fx.skipped_by_settings() {
        return Ok(Vec::new());
    }
    job.check()?;
    let soft = Soft {
        angle: fx.angle,
        distance: fx.distance,
        ..Soft::of(EffectKind::Satin, shape, fx.size, 0.0)
    };
    let m = soft.law_matte(&shape.coverage, LawBand::AntiAliased, job)?;
    let mut plane = vec![0; shape.coverage.len()];
    blood::finished(blood::fx_satin(
        &[soft],
        &[(&fx.contour).into()],
        fx.invert,
        &shape.coverage,
        &m,
        &mut plane,
        blood::host(&job),
    ))?;
    Ok(vec![Contribution::solid(
        EffectKind::Satin,
        plane,
        slot_color(fx.color, fx.linear),
        fx.blend,
        fx.opacity,
        Placement::Interior,
    )])
}
