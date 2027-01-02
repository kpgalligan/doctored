//! The 8-bit regional compositor's STYLES (Phase 13A-3b-i, split out of
//! `doc_regional_tree` in 13A-3b-ii): an admitted style resolved
//! once per node ([`Styled`], `Styled::of` — the planes `LayerStyle::rendered_with_job`
//! builds, the reference's own cached preparation). What it puts on a run of
//! samples is `blood/composite_region_style.blood`. Since 13A-3b-ii it also holds the
//! MATERIALIZED group: `resolve_materialized` (the synthetic raster
//! `doc_group::rendered_group` itself builds, charged against the render's
//! `RenderBudget`); the plan's dry run of the reference's budget and nesting
//! decisions, `materialization_charges`, lives in `doc_regional_budget`
//! (13A-4b-ii-b-2).
//!
//! The effect samples here ([`contributions_sample`], [`band_sample`], [`inside_sample`])
//! are the TYPED tree's (`precision_regional_style`), whose contributions are the same u8
//! planes: index arithmetic around `style_composite::composite_contribution_sample`,
//! `style_composite::replace_under_band_sample` (the inside band, over the
//! sample's own B0) and `style_inside_layer::composite_inside_layer_sample` (the
//! Inner Shadow inside the layer, from the sample's own T0). The contract is
//! `regional`'s module doc.

use std::sync::Arc;

use crate::blend::BlendMode;
use crate::composite_walk::{Entry, Stack};
use crate::doc::Layer;
use crate::doc_group::{self, RenderBudget};
use crate::doc_regional_progress::Run;
use crate::doc_regional_tree::{Node, Rect, ResolvedNode, Source};
use crate::job_control::JobContext;
use crate::style::{BlendIf, Knockout, LayerStyle};
use crate::style_composite::{
    affected_window, composite_contribution_sample, occluding_fill, replace_under_band_sample,
    CompositeEnv,
};
use crate::style_inside_layer::{composite_inside_layer_sample, inside_layer_applies};
use crate::style_knockout::{grouped_interior, routes_unit};
use crate::style_render::{Contribution as PlaneContribution, Ink, InkDecode, RenderContext};
use crate::style_render::{RenderedEffects, Shape};

/// Every contribution of `list` (with its [`Ink`]) whose plane pixel
/// lands on `canvas_xy`, through `composite_contribution_sample` at
/// `c.opacity · opacity` after the reference loop's early return:
/// `composite_contribution`'s placement — plane pixel `(px, py)` of a layer
/// at `offset` lands at `offset + shape.origin + (px, py) + shift` — inverted
/// at one sample. Index arithmetic only; shared with the typed tree
/// (`precision_regional_tree`), whose contributions are the same u8 planes.
/// `decode` is the scene's (`StyleColors::decode`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn contributions_sample(
    target: &mut [[f32; 4]],
    ti: usize,
    shape: &Shape,
    list: &[PlaneContribution],
    inks: &[Ink],
    decode: InkDecode<'_>,
    offset: (i32, i32),
    opacity: f32,
    occluding_fill: f32,
    canvas_xy: (i64, i64),
) {
    for (c, ink) in list.iter().zip(inks) {
        let scale = c.opacity * opacity;
        if scale.is_nan() || scale <= 0.0 || c.coverage.len() != shape.coverage.len() {
            continue;
        }
        let px = canvas_xy.0 - i64::from(offset.0) - shape.origin.0 - i64::from(c.shift.0);
        let py = canvas_xy.1 - i64::from(offset.1) - shape.origin.1 - i64::from(c.shift.1);
        if px < 0 || py < 0 || px >= i64::from(shape.w) || py >= i64::from(shape.h) {
            continue;
        }
        composite_contribution_sample(
            target,
            ti,
            shape,
            c,
            ink,
            decode,
            (px, py),
            scale,
            occluding_fill,
            canvas_xy,
        );
    }
}

/// The inside band `c` (with its [`Ink`]) at one sample: `replace_under_band`'s
/// placement inverted at `canvas_xy` exactly as [`contributions_sample`]
/// inverts `composite_contribution`'s, then `replace_under_band_sample` over
/// `b0`, the sample's own B0 (taken after the Below contributions, before the
/// pixel pass), with the band's `style_composite::outer_half` and the layer's
/// `occluding_fill`. Index arithmetic only; shared with the typed tree.
#[allow(clippy::too_many_arguments)]
pub(crate) fn band_sample(
    target: &mut [[f32; 4]],
    ti: usize,
    b0: [f32; 4],
    shape: &Shape,
    c: &PlaneContribution,
    outer: Option<&PlaneContribution>,
    ink: &Ink,
    decode: InkDecode<'_>,
    offset: (i32, i32),
    opacity: f32,
    occluding_fill: f32,
    canvas_xy: (i64, i64),
) {
    // `replace_under_band`'s early return: a band at opacity 0 still replaces.
    let scale = c.opacity * opacity;
    if scale.is_nan() || scale < 0.0 || c.coverage.len() != shape.coverage.len() {
        return;
    }
    let px = canvas_xy.0 - i64::from(offset.0) - shape.origin.0 - i64::from(c.shift.0);
    let py = canvas_xy.1 - i64::from(offset.1) - shape.origin.1 - i64::from(c.shift.1);
    if px < 0 || py < 0 || px >= i64::from(shape.w) || py >= i64::from(shape.h) {
        return;
    }
    replace_under_band_sample(
        target,
        ti,
        b0,
        shape,
        c,
        outer,
        ink,
        decode,
        (px, py),
        scale,
        occluding_fill,
        canvas_xy,
    );
}

/// The Interior contribution `c` (with its [`Ink`]) at one sample through
/// `style_inside_layer::composite_inside_layer_sample`: `composite_contribution`'s
/// placement inverted at `canvas_xy` as [`contributions_sample`] inverts it,
/// after the same early return; `t0` is the sample after the Below
/// contributions and before the pixel pass, `None` where the rule does not
/// apply (`Styled::inside_shadow`), and `clamp` is false only on a float
/// scene. Index arithmetic only; shared with the typed tree.
#[allow(clippy::too_many_arguments)]
pub(crate) fn inside_sample(
    target: &mut [[f32; 4]],
    ti: usize,
    t0: Option<[f32; 4]>,
    shape: &Shape,
    c: &PlaneContribution,
    ink: &Ink,
    decode: InkDecode<'_>,
    offset: (i32, i32),
    opacity: f32,
    occluding_fill: f32,
    clamp: bool,
    canvas_xy: (i64, i64),
) {
    let scale = c.opacity * opacity;
    if scale.is_nan() || scale <= 0.0 || c.coverage.len() != shape.coverage.len() {
        return;
    }
    let px = canvas_xy.0 - i64::from(offset.0) - shape.origin.0 - i64::from(c.shift.0);
    let py = canvas_xy.1 - i64::from(offset.1) - shape.origin.1 - i64::from(c.shift.1);
    if px < 0 || py < 0 || px >= i64::from(shape.w) || py >= i64::from(shape.h) {
        return;
    }
    composite_inside_layer_sample(
        target,
        ti,
        t0,
        shape,
        c,
        ink,
        decode,
        (px, py),
        scale,
        occluding_fill,
        clamp,
        canvas_xy,
    );
}

/// An admitted style resolved once per node: `composite_pixels_into`'s
/// sanitized fill and its non-identity Blend If, and — a raster, or a
/// materialized group's synthetic raster, whose style renders effects —
/// `composite_styled_into`'s planes (`LayerStyle::rendered_with_job`,
/// the reference's own cached preparation), each contribution's [`Ink`]
/// resolved once (Below then Interior, `composite_contribution`'s
/// `Contribution::ink`), the package window (`affected_window` within the enclosing
/// accumulator, canvas coordinates), whether the package model applies and
/// — 13A-3c — the style's knockout, whether it takes the unit pass
/// (`routes_unit`) and whether its grouped interiors move into the unit
/// (`grouped_interior`), both over the planes.
pub(crate) struct Styled {
    pub(crate) fill: f32,
    pub(crate) blend_if: Option<BlendIf>,
    /// `style_composite::occluding_fill` of the style and the layer's mode:
    /// what a Below stroke band divides by (#2).
    pub(crate) occluding_fill: f32,
    pub(crate) planes: Option<Arc<RenderedEffects>>,
    pub(crate) inks: Vec<Ink>,
    pub(crate) window: Option<Rect>,
    pub(crate) package: bool,
    pub(crate) knockout: Knockout,
    pub(crate) routed: bool,
    pub(crate) grouped: bool,
    /// Whether the Inner Shadow composites inside the layer
    /// (`style_inside_layer::inside_layer_applies` of the layer's mode).
    pub(crate) inside_shadow: bool,
}

impl Styled {
    /// `composite_styled_into`'s inputs for `layer` (a raster, or a group's
    /// synthetic raster) under `style`: the pixel pass at the sanitized fill
    /// with the non-identity Blend If, and the planes only with an enabled
    /// effect — `None` (a plane past `MAX_PIXELS`) renders exactly as an
    /// effect-less style. `clip` is the enclosing accumulator's canvas rect.
    /// The planes report
    /// inside `run.range(job, work)` (13A-5b-iii-b-2: `work` the plan's
    /// `style_scratch(..).1` for them, 0 without), then `run` advances by
    /// `work`; a cancelled render caches nothing (`rendered_with_job`).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn of(
        layer: &Layer,
        style: &LayerStyle,
        env: CompositeEnv<'_>,
        clip: Rect,
        job: JobContext<'_>,
        run: &mut Run<'_>,
        work: u64,
    ) -> Result<Styled, String> {
        let mut out = Styled {
            fill: crate::opacity_byte::quantized(style.fill_opacity),
            blend_if: style.blend_if.filter(|b| !b.is_identity()),
            occluding_fill: occluding_fill(
                style,
                style.blend_if.as_ref(),
                layer.blend,
                false,
                None,
                // A styled adjustment is refused before the tree is built
                // (`regional::STYLED_ADJUSTMENT`).
                false,
            ),
            planes: None,
            inks: Vec::new(),
            window: None,
            package: false,
            knockout: style.knockout,
            routed: false,
            grouped: false,
            // A styled adjustment is refused before the tree is built.
            inside_shadow: inside_layer_applies(layer.blend, false),
        };
        let planes = if style.has_enabled_effects() {
            style.rendered_with_job(
                layer,
                &RenderContext {
                    light: env.light,
                    canvas: env.canvas,
                    layer_offset: layer.offset,
                    lab_tiles: false,
                },
                run.range(job, work),
            )?
        } else {
            None
        };
        run.advance(job, work)?;
        out.routed = routes_unit(style, planes.as_deref());
        out.grouped = grouped_interior(style, planes.as_deref());
        if let Some(planes) = planes {
            out.inks = planes
                .below
                .iter()
                .chain(&planes.interior)
                .map(|c| c.ink(env.style_colors()))
                .collect();
            // `rel` against origin (0, 0) is canvas coordinates; the
            // reference clips the window to its accumulator.
            let (x0, y0, x1, y1) = affected_window(layer.offset, &planes.shape, &planes.below);
            out.window = Some((
                x0.max(clip.0),
                y0.max(clip.1),
                x1.min(clip.2),
                y1.min(clip.3),
            ));
            out.package = crate::opacity_byte::quantized(layer.opacity) < 1.0
                && layer.blend != BlendMode::Dissolve;
            out.planes = Some(planes);
        }
        Ok(out)
    }
}

/// A MATERIALIZED group's node (13A-3b-ii): `doc_group::rendered_group` — the
/// reference's own materialization, charged against `budget` exactly as the
/// full render charges it — over the group's extent within `clip`, and the
/// resulting synthetic raster resolved as a STYLED RASTER: its own (cropped,
/// `MaskProperties::at(origin)`) mask derived, its style (`renders_style` —
/// the synthetic has no meta) through `Styled::of` within `clip`, its blend
/// (`rendered_group`'s Normal for a group-only mode). `None` — nothing
/// visible inside, or an empty extent — drops the unit or the step exactly as
/// an empty isolated group's. `rendered_group` itself (13A-5b-ii-a: the
/// env's job, the ONE live-job entry into the byte reference chain) polls
/// `job` under `run.range(job, prep.materialization)` (13A-5b-iii-b-2: every
/// inner call site keeps its own `checkpoints_only`, so the chain reports
/// nothing and every inner blur's reports — the children's and the group's
/// own mask — land at the range's start), then `run` advances by it; the
/// synthetic's mask (feather 0: no blur) polls `job` (checkpoints only) and
/// its style's planes report inside their own range (`Styled::of`).
pub(crate) fn resolve_materialized<'a>(
    node: &Node<'a>,
    layers: &'a [Layer],
    env: CompositeEnv<'_>,
    clip: Rect,
    budget: &RenderBudget,
    job: JobContext<'_>,
    run: &mut Run<'_>,
) -> Result<Option<ResolvedNode<'a>>, String> {
    let window = (
        clip.0 as i32,
        clip.1 as i32,
        (clip.2 - clip.0) as u32,
        (clip.3 - clip.1) as u32,
    );
    let chain = CompositeEnv {
        job: run.range(job, node.prep.materialization),
        ..env
    };
    let stack = Stack {
        layers,
        entries: &Entry::all(layers, chain.cut),
    };
    let rendered =
        doc_group::rendered_group(stack, node.at, chain, window, node.layer.depth, budget)?;
    run.advance(job, node.prep.materialization)?;
    let Some(synthetic) = rendered else {
        return Ok(None);
    };
    let mask = synthetic
        .mask
        .as_ref()
        .filter(|_| synthetic.mask_enabled)
        .map(|raw| {
            synthetic
                .mask_properties
                .derived_with_job(raw, job.checkpoints_only())
        })
        .transpose()?;
    let style = synthetic
        .renders_style()
        .map(|style| Styled::of(&synthetic, style, env, clip, job, run, node.prep.style))
        .transpose()?;
    let blend = synthetic.blend;
    let mut resolved = ResolvedNode {
        layer: node.layer,
        index: node.at.idx,
        source: Source::Materialized(Box::new(synthetic)),
        mask,
        style,
        blend,
        shaped: false,
        guide: None,
        snapshot: false,
    };
    resolved.shaped = resolved.is_shaped();
    Ok(Some(resolved))
}
