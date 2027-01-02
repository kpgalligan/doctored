//! The regional compositor's KNOCKOUT UNIT PASS at typed depth (Phase 13A-3c): D3's
//! interior unit, `precision_style_knockout::composite_interior_unit_into`, run ONE
//! SAMPLE at a time, so a knockout (Shallow / Deep) and "Blend Interior
//! Effects as Group" render sample for sample as the full projection renders
//! them. The 8-bit pass is `composite_region_style.blood`'s `unit_pass`, a run at a time.
//! The rules (D3's order, D4's backdrops, D5's Background, D6's
//! grouped interiors) are `style_knockout`'s; the per-sample backdrop is the
//! reference's own `style_knockout::KnockoutBackdrop` over ONE-element
//! slices, read by `style_knockout::backdrop_at` at index 0. Where each
//! backdrop is born (the scene's `KnockoutSeed`, a pass-through level's Shallow
//! plane, an isolated buffer's hard stop, a clip unit's base-only sample) is
//! the tree's index arithmetic (`precision_regional_tree`, `precision_regional`).
//!
//! Like the trees, this file holds NO admission logic (the walks decide every
//! refusal, and since 13A-3c neither refuses a knockout or a grouped
//! interior) and NO pixel math of its own: every statement is index
//! arithmetic around the reference's per-sample bodies:
//! `precision_style_render::composite_pixels_sample16` for the pixel pass
//! into the unit (at the unit's fill, Normal, opacity 1, `direct`),
//! `style_composite::composite_contribution_sample` (through
//! `doc_regional_style::contributions_sample`) for a grouped contribution,
//! the member composites the tree already runs (`precision_regional_tree::sample_layers`),
//! `style_knockout::backdrop_at` for `B0`, `blend::composite_source_into` for
//! `K = over(B0, U, q, M)` and `style_composite::mix_premultiplied_in` for
//! `mix(acc, K, s·opacity)`. The predicates are the reference's verbatim:
//! `style_knockout::routes_unit`, `grouped_interior` and `is_grouped_interior`
//! (decided once per node, in `Styled::of` / `prepare_style`), and
//! `precision_render::members_want_base_snapshot16`.

use crate::blend::{blend_kind, composite_source_into, BlendMode};
use crate::blend_fill::fill_blend;
use crate::clip_unit::{clip_alpha, unit_fill, ClipStep};
use crate::doc::MAX_PIXELS;
use crate::doc_regional_style::contributions_sample;
use crate::doc_regional_tree::{ResolvedNode, Source};
use crate::precision_regional_tree::{sample_layers, Node, PreparedStyle};
use crate::precision_render::{members_want_base_snapshot16, Kind};
use crate::precision_style_render::{composite_pixels_sample16, PixelPass16, StyleEnv};
use crate::style_composite::mix_premultiplied_in;
use crate::style_knockout::{backdrop_at, is_grouped_interior, KnockoutBackdrop};
use crate::style_render::{Contribution as PlaneContribution, Ink, InkDecode, Shape};

/// D6's grouped contributions at one sample of the unit: each of the four
/// grouped interior contributions (`is_grouped_interior`) whose plane pixel
/// lands on `canvas_xy`, through `contributions_sample` at scale 1 — the
/// reference's `composite_contribution(.., 1.0, ..)` — with the unit's alpha
/// restored after each (they recolour, never add coverage). `inks` are the
/// Interior contributions' [`Ink`]s, index for index; `decode` the scene's.
#[allow(clippy::too_many_arguments)]
pub(crate) fn grouped_interior_sample(
    unit: &mut [[f32; 4]],
    ti: usize,
    shape: &Shape,
    interior: &[PlaneContribution],
    inks: &[Ink],
    decode: InkDecode<'_>,
    offset: (i32, i32),
    canvas_xy: (i64, i64),
) {
    let a = unit[ti][3];
    for (c, ink) in interior
        .iter()
        .zip(inks)
        .filter(|(c, _)| is_grouped_interior(c.kind))
    {
        // A grouped interior: `occluding_fill` is read for a Below stroke
        // alone.
        contributions_sample(
            unit,
            ti,
            shape,
            std::slice::from_ref(c),
            std::slice::from_ref(ink),
            decode,
            offset,
            1.0,
            0.0,
            canvas_xy,
        );
        unit[ti][3] = a;
    }
}

/// One sample of the typed `composite_interior_unit_into` onto `target[ti]`:
/// the byte unit pass's statements over the typed pixel twin — `pixel` the
/// layer's (or its group buffer's) sample and 16-bit alpha code, `None`
/// outside a raster's rect; `coverage` its prepared mask's value; `s =
/// alpha·coverage` in f32; the pixel pass at the unit's fill through
/// `composite_pixels_sample16` with the layer's Blend If reading `under`;
/// each prepared member through `sample_layers` with the base-only sample as
/// BOTH its backdrops when `members_want_base_snapshot16` asks, clamped to
/// `limit` (the footprint: the planes' shape or the pad-0 `typed_shape`'s
/// byte, `None` past `MAX_PIXELS`, where the alpha is reset), then D6's
/// grouped contributions; then `B0 =
/// backdrop_at(env.knockout, …)`, `K` and the mix. With `stop`
/// (13A-4b-ii-b-2) the byte pass's rule: the unit at every sample through
/// members `[..m]`, left in `target[ti]`, returning before the grouped
/// contributions and `K`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn unit_pass_sample16(
    target: &mut [[f32; 4]],
    ti: usize,
    node: &Node<'_>,
    style: &PreparedStyle,
    opacity: f32,
    pixel: Option<([f32; 4], f32)>,
    coverage: f32,
    under: [f32; 4],
    limit: Option<f32>,
    env: &StyleEnv<'_>,
    xy: (i64, i64),
    stop: Option<usize>,
) -> Result<(), String> {
    let layer = node.layer;
    let s = pixel.map_or(0.0, |(px, _)| px[3] * coverage);
    if stop.is_none() && (pixel.is_none() || s <= 0.0) {
        // Outside the layer rect the mix loop never reaches the sample;
        // where the shape is 0 it mixes nothing.
        return Ok(());
    }
    // D6 and CL3 (`clip_unit::unit_fill`), as the byte sample.
    let (fill_in, fill_out) = unit_fill(style.fill, style.grouped || !node.members.is_empty());
    let mut unit = [[0.0f32; 4]];
    if let Some((px, _)) = pixel.filter(|_| s > 0.0 && fill_in > 0.0) {
        let pass = PixelPass16 {
            joint: crate::opacity_byte::joint(fill_in, 1.0, env.float),
            blend_if: layer.blend_if.as_ref(),
            kind: blend_kind(BlendMode::Normal),
            direct: true,
            opacity: 1.0,
            float: env.float,
            fill_blend: fill_blend(BlendMode::Normal, fill_in, env.float),
            transfer: env.transfer,
            // A raster's pixel is its stored sample; a group's is composited.
            stored: matches!(layer.kind, Kind::Raster { .. }),
        };
        composite_pixels_sample16(&mut unit, 0, px, coverage, under, &pass, xy)?;
    }
    let a = unit[0][3];
    if !node.members.is_empty() {
        // `clip_unit`'s Open against the footprint (#2), then D4: the
        // members punch to the unit as it stands after the base's pixel
        // pass, opened, before any member.
        let footprint = limit.unwrap_or(a);
        unit[0][3] = clip_alpha(unit[0][3], footprint, ClipStep::Open);
        let base_only = [unit[0]];
        let member_env = StyleEnv {
            knockout: base_only_backdrop(
                members_want_base_snapshot16(&layer.clipped_members),
                &base_only,
            ),
            ..*env
        };
        let end = stop.map_or(node.members.len(), |m| m.min(node.members.len()));
        for member in &node.members[..end] {
            sample_layers(std::slice::from_ref(member), &mut unit, 0, &member_env, xy)?;
            unit[0][3] = clip_alpha(unit[0][3], footprint, ClipStep::Settle);
        }
        // A stop is a member cursor (still open), before the grouped
        // contributions (P7-39).
        if stop.is_some() {
            target[ti] = unit[0];
            return Ok(());
        }
        unit[0][3] = clip_alpha(unit[0][3], footprint, ClipStep::Close);
    }
    if stop.is_some() {
        target[ti] = unit[0];
        return Ok(());
    }
    if style.grouped {
        if let Some(planes) = &style.planes {
            let offset = match &layer.kind {
                Kind::Raster { offset, .. } => *offset,
                _ => (0, 0),
            };
            let (_, interior_inks) = style.inks.split_at(planes.below.len());
            grouped_interior_sample(
                &mut unit,
                0,
                &planes.shape,
                &planes.interior,
                interior_inks,
                env.style_colors().decode(),
                offset,
                xy,
            );
        }
    }
    let u = unit[0];
    let q = (fill_out * (u[3] / s).min(1.0)).clamp(0.0, 1.0);
    let mut k = [backdrop_at(env.knockout, style.knockout, target[ti], 0)];
    if q > 0.0 {
        composite_source_into(
            &mut k,
            0,
            [u[0], u[1], u[2]],
            q,
            env.kind(layer.blend_mode),
            xy,
        );
    }
    target[ti] = mix_premultiplied_in(target[ti], k[0], s * opacity, !env.float);
    Ok(())
}

/// D4's clipped-member backdrop, the ONE construction all six member loops
/// share (`composite_walk.blood`'s `members_into`'s rule): the base-only sample as BOTH
/// planes when some member asks for it (`wants`), else `NONE`.
pub(crate) fn base_only_backdrop(wants: bool, base_only: &[[f32; 4]; 1]) -> KnockoutBackdrop<'_> {
    if wants {
        KnockoutBackdrop {
            shallow: Some(base_only),
            deep: Some(base_only),
        }
    } else {
        KnockoutBackdrop::NONE
    }
}

/// `env` inside an ISOLATED group's buffer: D4's hard stop, both backdrops
/// transparent.
pub(crate) fn isolated_env<'e>(env: &StyleEnv<'e>) -> StyleEnv<'e> {
    StyleEnv {
        knockout: KnockoutBackdrop::NONE,
        ..*env
    }
}

impl ResolvedNode<'_> {
    /// Whether this node, as a unit base, clamps its members to a SHAPE
    /// (`shaped`'s rule): planes, or a style on a (synthetic) layer within
    /// `MAX_PIXELS`.
    pub(crate) fn is_shaped(&self) -> bool {
        self.planes().is_some()
            || self.style.is_some()
                && match &self.source {
                    Source::Raster | Source::Materialized(_) => {
                        let (lw, lh) = self.layer().pixels.dimensions();
                        u64::from(lw) * u64::from(lh) <= MAX_PIXELS
                    }
                    Source::Isolated(rect, _) | Source::Staged(rect, _) => {
                        ((rect.2 - rect.0) as u64).saturating_mul((rect.3 - rect.1) as u64)
                            <= MAX_PIXELS
                    }
                    _ => false,
                }
    }
}
