//! The byte document's regional sampler as it was in Rust before batch 5-5b (`doc_regional_sample.rs`, `doc_regional_tree.rs`, `doc_regional_style.rs`,
//! `regional_knockout.rs`, and the sample bodies of `doc.rs` and `style_composite.rs`), one sample of a resolved tree at a time, over the oracles of the
//! kernels it called. It reads the tree through `probe_region`; what a staged render's cursors do is held by the whole canvas instead.

use doctored_core::blood::probe_region::{Effect, Kind, Level, Node, Planes, Style, Tree, Unit};
use doctored_core::doc::BlendMode;
use doctored_core::style::{EffectKind, Knockout};

use crate::blend_fill_oracle::{fill_blend_byte, FillBlend};
use crate::blend_oracle::{
    blend_kind, blend_kind_byte, composite_source_into, dissolve_threshold, gate_source_into,
    mix_adjusted_rgb, BlendKind,
};
use crate::clip_unit_oracle::{clip_alpha, unit_fill, ClipStep};
use crate::opacity_byte_oracle::{joint, quantized};
use crate::style_blend_if_oracle::source_weight;
use crate::style_composite_oracle::mix_premultiplied_planes;
use crate::style_inside_layer_oracle::{inside_layer_weights, shadow_inside};
use crate::style_stroke_distance_oracle::{band_under_layer, inner_half_alpha};

type Pixel = [f32; 4];
type At = (i64, i64);

/// The backdrops a knockout shows at this sample.
#[derive(Clone, Copy, Default)]
struct Backdrop {
    shallow: Option<Pixel>,
    deep: Option<Pixel>,
}

impl Backdrop {
    fn both(px: Pixel) -> Self {
        Backdrop {
            shallow: Some(px),
            deep: Some(px),
        }
    }

    fn at(self, knockout: Knockout, here: Pixel) -> Pixel {
        match knockout {
            Knockout::None => here,
            Knockout::Shallow => self.shallow.unwrap_or_default(),
            Knockout::Deep => self.deep.unwrap_or_default(),
        }
    }
}

/// The whole tree at canvas pixel `xy`, over nothing.
pub fn sample(tree: &Tree<'_>, xy: At) -> Pixel {
    let mut acc = [0.0; 4];
    let mut units = tree.root().units();
    let mut backdrop = Backdrop::default();
    if tree.background() {
        if let Some(first) = units.next() {
            sample_unit(tree, &first, &mut acc, xy, backdrop);
            backdrop = Backdrop::both(acc);
        }
    }
    for unit in units {
        sample_unit(tree, &unit, &mut acc, xy, backdrop);
    }
    acc
}

fn sample_level(tree: &Tree<'_>, level: Level<'_>, acc: &mut Pixel, xy: At, knockout: Backdrop) {
    for unit in level.units() {
        sample_unit(tree, &unit, acc, xy, knockout);
    }
}

/// The coverage of a mask, 1 without one.
fn coverage(node: Node<'_>, xy: At) -> f32 {
    node.mask(xy).map_or(1.0, |m| f32::from(m) / 255.0)
}

fn over(acc: &mut Pixel, cs: [f32; 3], sa: f32, kind: BlendKind, xy: At) {
    let mut one = [*acc];
    composite_source_into(&mut one, 0, cs, sa, kind, xy);
    *acc = one[0];
}

fn mixed(a: Pixel, b: Pixel, t: f32, clamp: bool) -> Pixel {
    mix_premultiplied_planes(a, b, t, clamp)
}

fn sample_unit(tree: &Tree<'_>, unit: &Unit<'_>, acc: &mut Pixel, xy: At, knockout: Backdrop) {
    let base = unit.base;
    let opacity = quantized(base.opacity());
    if let Kind::PassThrough(level) = base.kind() {
        let children = Backdrop {
            shallow: Some(*acc),
            deep: knockout.deep,
        };
        if opacity >= 1.0 && base.mask(xy).is_none() {
            sample_level(tree, level, acc, xy, children);
        } else if opacity > 0.0 {
            let mut buf = *acc;
            sample_level(tree, level, &mut buf, xy, children);
            gate_source_into(acc, buf, coverage(base, xy) * opacity);
        }
        return;
    }
    let under = *acc;
    if unit.clip_run {
        if opacity > 0.0 {
            sample_clip(tree, unit, acc, under, knockout, xy);
        }
        return;
    }
    composite(tree, base, acc, under, opacity, base.blend(), knockout, xy);
}

/// The stored pixel a node composites: its own, or an isolated group's as a render of it is encoded.
fn pixel(tree: &Tree<'_>, node: Node<'_>, xy: At) -> Option<[u8; 4]> {
    match node.kind() {
        Kind::Raster => node.stored(xy),
        Kind::Isolated(rect, level) => {
            if xy.0 < rect.0 || xy.1 < rect.1 || xy.0 >= rect.2 || xy.1 >= rect.3 {
                return None;
            }
            let mut g = [0.0; 4];
            sample_level(tree, level, &mut g, xy, Backdrop::default());
            let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            let [r, gr, b] =
                tree.stored([g[0], g[1], g[2]])
                    .unwrap_or([byte(g[0]), byte(g[1]), byte(g[2])]);
            Some([r, gr, b, byte(g[3])])
        }
        Kind::Adjustment | Kind::PassThrough(_) => None,
    }
}

fn unit_color(px: [u8; 4]) -> [f32; 3] {
    [px[0], px[1], px[2]].map(|v| f32::from(v) / 255.0)
}

/// Whether a style is more than how its pixels weigh.
fn apart(style: &Style<'_>) -> bool {
    style.planes().is_some() || style.facts().routed
}

#[allow(clippy::too_many_arguments)]
fn composite(
    tree: &Tree<'_>,
    node: Node<'_>,
    target: &mut Pixel,
    under: Pixel,
    opacity: f32,
    mode: BlendMode,
    knockout: Backdrop,
    xy: At,
) {
    let kind = blend_kind_byte(mode, tree.encoded());
    if let Kind::Adjustment = node.kind() {
        if node.mask(xy).is_some() && node.stored(xy).is_none() && !node.reaches() {
            return;
        }
        let k = coverage(node, xy) * opacity;
        let bg = *target;
        if k <= 0.0 || bg[3] <= 0.0 {
            return;
        }
        let cb = [bg[0], bg[1], bg[2]];
        let adjusted = tree.decode(node.adjusted(tree.encode(cb), xy));
        let effective = match kind {
            BlendKind::Dissolve => adjusted,
            BlendKind::Separable(f) => std::array::from_fn(|c| f(cb[c], adjusted[c])),
            BlendKind::NonSeparable(f) => f(cb, adjusted),
        };
        if let BlendKind::Dissolve = kind {
            if dissolve_threshold(xy.0, xy.1) < k {
                target[..3].copy_from_slice(&effective);
            }
        } else {
            mix_adjusted_rgb(target, effective, k);
        }
        return;
    }
    let px = pixel(tree, node, xy);
    if let Some(style) = node.style() {
        if apart(&style) {
            styled(
                tree, node, &style, target, under, opacity, None, knockout, xy,
            );
        } else {
            let fill = style.facts().fill;
            pixel_pass(
                tree, node, &style, target, under, opacity, mode, fill, px, xy,
            );
        }
        return;
    }
    let Some(px) = px else { return };
    let sa = f32::from(px[3]) / 255.0 * coverage(node, xy) * opacity;
    if sa > 0.0 {
        over(target, tree.decode(unit_color(px)), sa, kind, xy);
    }
}

/// The layer's own pixel under its Fill and Blend If.
#[allow(clippy::too_many_arguments)]
fn pixel_pass(
    tree: &Tree<'_>,
    node: Node<'_>,
    style: &Style<'_>,
    target: &mut Pixel,
    under: Pixel,
    opacity: f32,
    mode: BlendMode,
    fill: f32,
    px: Option<[u8; 4]>,
    xy: At,
) {
    let Some(px) = px.filter(|_| fill > 0.0 && opacity > 0.0) else {
        return;
    };
    let special: Option<FillBlend> = fill_blend_byte(mode, fill, tree.encoded());
    let stored = unit_color(px);
    let weight = style.facts().blend_if.map_or(1.0, |blend_if| {
        let seen = tree.encode([under[0], under[1], under[2]]);
        source_weight(blend_if, stored, [seen[0], seen[1], seen[2], under[3]])
    });
    let cs = tree.decode(stored);
    let alpha = f32::from(px[3]) / 255.0 * coverage(node, xy) * weight;
    if let Some(special) = special {
        let sa = alpha * opacity;
        if sa > 0.0 {
            special.composite(&mut target[..], &cs, sa);
        }
        return;
    }
    let sa = alpha * joint(fill, opacity, false);
    if sa <= 0.0 {
        return;
    }
    if mode == BlendMode::Normal && target[3] <= 0.0 {
        *target = [cs[0], cs[1], cs[2], sa];
        return;
    }
    over(target, cs, sa, blend_kind_byte(mode, tree.encoded()), xy);
}

/// What a base confines its members to: its planes' shape, else its own; `None` for the alpha it left.
fn footprint(
    node: Node<'_>,
    style: Option<&Style<'_>>,
    px: Option<[u8; 4]>,
    xy: At,
) -> Option<f32> {
    if let Some(planes) = style.and_then(Style::planes) {
        let at = (xy.0 - planes.at.0, xy.1 - planes.at.1);
        return Some(f32::from(shape_at(&planes, at)) / 255.0);
    }
    node.shaped().then(|| {
        let byte = px.map_or(0, |px| match node.mask(xy) {
            None => px[3],
            Some(m) => (f32::from(px[3]) * f32::from(m) / 255.0).round() as u8,
        });
        f32::from(byte) / 255.0
    })
}

/// The members of a clipped run onto `buf`, which holds the base, opened and closed.
fn members(
    tree: &Tree<'_>,
    steps: &[Option<Node<'_>>],
    buf: &mut Pixel,
    limit: Option<f32>,
    xy: At,
) {
    if steps.is_empty() {
        return;
    }
    let footprint = limit.unwrap_or(buf[3]);
    buf[3] = clip_alpha(buf[3], footprint, ClipStep::Open);
    let wants = steps.iter().flatten().any(|member| {
        let style = member.style();
        style.is_some_and(|s| s.facts().knockout != Knockout::None)
    });
    let base_only = if wants {
        Backdrop::both(*buf)
    } else {
        Backdrop::default()
    };
    for step in steps {
        if let Some(member) = step {
            let (under, opacity) = (*buf, quantized(member.opacity()));
            composite(
                tree,
                *member,
                buf,
                under,
                opacity,
                member.blend(),
                base_only,
                xy,
            );
        }
        buf[3] = clip_alpha(buf[3], footprint, ClipStep::Settle);
    }
    buf[3] = clip_alpha(buf[3], footprint, ClipStep::Close);
}

/// A unit's finished buffer onto the accumulator.
fn land(tree: &Tree<'_>, base: Node<'_>, acc: &mut Pixel, buf: Pixel, weight: f32, xy: At) {
    let sa = buf[3] * weight;
    if sa > 0.0 {
        let kind = blend_kind_byte(base.blend(), tree.encoded());
        over(acc, [buf[0], buf[1], buf[2]], sa, kind, xy);
    }
}

fn sample_clip(
    tree: &Tree<'_>,
    unit: &Unit<'_>,
    acc: &mut Pixel,
    under: Pixel,
    knockout: Backdrop,
    xy: At,
) {
    let base = unit.base;
    let opacity = quantized(base.opacity());
    let style = base.style();
    if let Some(style) = style.as_ref().filter(|style| apart(style)) {
        let steps = Some(&unit.steps[..]);
        styled(tree, base, style, acc, under, opacity, steps, knockout, xy);
        return;
    }
    let fill = style.as_ref().map(|s| s.facts().fill);
    let (fill_in, fill_out) = unit_fill(fill.unwrap_or(1.0), !unit.steps.is_empty());
    let mut buf = [0.0; 4];
    let (px, normal) = (pixel(tree, base, xy), BlendMode::Normal);
    match &style {
        Some(style) => pixel_pass(
            tree, base, style, &mut buf, under, 1.0, normal, fill_in, px, xy,
        ),
        None => composite(tree, base, &mut buf, under, 1.0, normal, knockout, xy),
    }
    let limit = footprint(base, style.as_ref(), px, xy);
    members(tree, &unit.steps, &mut buf, limit, xy);
    land(tree, base, acc, buf, joint(fill_out, opacity, false), xy);
}

/// A node with effects or a routed style.
#[allow(clippy::too_many_arguments)]
fn styled(
    tree: &Tree<'_>,
    node: Node<'_>,
    style: &Style<'_>,
    target: &mut Pixel,
    under: Pixel,
    opacity: f32,
    steps: Option<&[Option<Node<'_>>]>,
    knockout: Backdrop,
    xy: At,
) {
    let facts = style.facts();
    if !facts.package {
        direct(
            tree, node, style, target, under, opacity, steps, knockout, xy,
        );
        return;
    }
    let Some((x0, y0, x1, y1)) = facts.window else {
        return;
    };
    if xy.0 < x0 || xy.1 < y0 || xy.0 >= x1 || xy.1 >= y1 {
        return;
    }
    let mut copy = *target;
    direct(
        tree, node, style, &mut copy, under, 1.0, steps, knockout, xy,
    );
    *target = mixed(*target, copy, opacity, true);
}

#[allow(clippy::too_many_arguments)]
fn direct(
    tree: &Tree<'_>,
    node: Node<'_>,
    style: &Style<'_>,
    target: &mut Pixel,
    under: Pixel,
    opacity: f32,
    steps: Option<&[Option<Node<'_>>]>,
    knockout: Backdrop,
    xy: At,
) {
    let (facts, planes) = (style.facts(), style.planes());
    if let Some(planes) = &planes {
        for c in &planes.below {
            effect(tree, style, planes, c, target, Lay::Over, opacity, xy);
        }
    }
    let t0 = *target;
    let b0 = knockout.at(facts.knockout, t0);
    if facts.routed {
        routed(
            tree, node, style, target, under, opacity, steps, knockout, xy,
        );
    } else {
        let px = pixel(tree, node, xy);
        match steps {
            None => pixel_pass(
                tree,
                node,
                style,
                target,
                under,
                opacity,
                node.blend(),
                facts.fill,
                px,
                xy,
            ),
            Some(steps) => {
                let (fill_in, fill_out) = unit_fill(facts.fill, !steps.is_empty());
                let (mut buf, normal) = ([0.0; 4], BlendMode::Normal);
                pixel_pass(
                    tree, node, style, &mut buf, under, 1.0, normal, fill_in, px, xy,
                );
                let limit = footprint(node, Some(style), px, xy);
                members(tree, steps, &mut buf, limit, xy);
                land(tree, node, target, buf, joint(fill_out, opacity, false), xy);
            }
        }
    }
    let Some(planes) = &planes else { return };
    for c in &planes.interior {
        if facts.grouped && is_grouped(c.kind) {
            continue;
        }
        let way = match c.kind {
            EffectKind::Stroke => Lay::Band(b0),
            EffectKind::InnerShadow if facts.inside_shadow => Lay::Inside(t0),
            _ => Lay::Over,
        };
        effect(tree, style, planes, c, target, way, opacity, xy);
    }
}

fn is_grouped(kind: EffectKind) -> bool {
    matches!(
        kind,
        EffectKind::PatternOverlay
            | EffectKind::GradientOverlay
            | EffectKind::ColorOverlay
            | EffectKind::Satin
            | EffectKind::InnerGlow
    )
}

/// A routed style's unit in place of what lies under the layer's shape.
#[allow(clippy::too_many_arguments)]
fn routed(
    tree: &Tree<'_>,
    node: Node<'_>,
    style: &Style<'_>,
    target: &mut Pixel,
    under: Pixel,
    opacity: f32,
    steps: Option<&[Option<Node<'_>>]>,
    knockout: Backdrop,
    xy: At,
) {
    let facts = style.facts();
    let px = pixel(tree, node, xy);
    let s = px.map_or(0.0, |px| f32::from(px[3]) / 255.0 * coverage(node, xy));
    if s <= 0.0 {
        return;
    }
    let steps = steps.unwrap_or_default();
    let (fill_in, fill_out) = unit_fill(facts.fill, facts.grouped || !steps.is_empty());
    let (mut unit, normal) = ([0.0; 4], BlendMode::Normal);
    pixel_pass(
        tree, node, style, &mut unit, under, 1.0, normal, fill_in, px, xy,
    );
    members(
        tree,
        steps,
        &mut unit,
        footprint(node, Some(style), px, xy),
        xy,
    );
    if let Some(planes) = style.planes().filter(|_| facts.grouped) {
        let a = unit[3];
        for c in planes.interior.iter().filter(|c| is_grouped(c.kind)) {
            effect(tree, style, &planes, c, &mut unit, Lay::Over, 1.0, xy);
            unit[3] = a;
        }
    }
    let q = (fill_out * (unit[3] / s).min(1.0)).clamp(0.0, 1.0);
    let mut k = knockout.at(facts.knockout, *target);
    if q > 0.0 {
        let kind = blend_kind_byte(node.blend(), tree.encoded());
        over(&mut k, [unit[0], unit[1], unit[2]], q, kind, xy);
    }
    *target = mixed(*target, k, s * opacity, true);
}

// ---- An effect at one sample ----------------------------------------------

/// How a contribution lands, and what it reads of what was there.
#[derive(Clone, Copy, PartialEq)]
enum Lay {
    Over,
    Inside(Pixel),
    Band(Pixel),
}

fn shape_at(planes: &Planes<'_>, (x, y): At) -> u8 {
    let (w, h) = (i64::from(planes.size.0), i64::from(planes.size.1));
    if x < 0 || y < 0 || x >= w || y >= h {
        return 0;
    }
    planes.shape[(y * w + x) as usize]
}

#[allow(clippy::too_many_arguments)]
fn effect(
    tree: &Tree<'_>,
    style: &Style<'_>,
    planes: &Planes<'_>,
    c: &Effect<'_>,
    target: &mut Pixel,
    way: Lay,
    opacity: f32,
    xy: At,
) {
    let scale = c.opacity * opacity;
    let band = matches!(way, Lay::Band(_));
    let nothing = if band { scale < 0.0 } else { scale <= 0.0 };
    if scale.is_nan() || nothing || c.coverage.len() != planes.shape.len() {
        return;
    }
    let (px, py) = (
        xy.0 - planes.at.0 - i64::from(c.shift.0),
        xy.1 - planes.at.1 - i64::from(c.shift.1),
    );
    let (w, h) = (i64::from(planes.size.0), i64::from(planes.size.1));
    if px < 0 || py < 0 || px >= w || py >= h {
        return;
    }
    let i = (py * w + px) as usize;
    let fill = style.facts().occluding_fill;
    let ink = || tree.ink(style, c, px + planes.origin.0, py + planes.origin.1);
    let kind = blend_kind(c.mode);
    if let Lay::Band(b0) = way {
        let (held, shape) = (c.coverage[i], planes.shape[i]);
        if held == 0 || shape == 0 {
            return;
        }
        let sa = band_ink_alpha(planes, c, (px, py), scale, fill);
        let mut y = b0;
        if sa > 0.0 {
            over(&mut y, ink(), sa, kind, xy);
        }
        let share = (f32::from(held) / f32::from(shape)).min(1.0);
        *target = mixed(*target, y, share, false);
        return;
    }
    if let Lay::Inside(t0) = way {
        if let Some(ring) = inside_layer_weights(planes.shape[i], c.coverage[i], scale) {
            let mut one = [*target];
            shadow_inside(&mut one, 0, t0, ring, ink(), kind, true, xy);
            *target = one[0];
            return;
        }
    }
    let sa = contribution_alpha(planes, c, (px, py), scale, fill);
    if sa > 0.0 {
        over(target, ink(), sa, kind, xy);
    }
}

fn band_ink_alpha(planes: &Planes<'_>, c: &Effect<'_>, at: At, scale: f32, fill: f32) -> f32 {
    let i = (at.1 * i64::from(planes.size.0) + at.0) as usize;
    let sa = f32::from(planes.shape[i]) / 255.0 * scale;
    let outer = c.outer.map(|outer| &planes.below[outer]);
    let Some(outer) = outer.filter(|o| o.coverage[i] != 0) else {
        return sa;
    };
    let outer_alpha = f32::from(outer.coverage[i]) / 255.0 * scale;
    let landed = contribution_alpha(planes, outer, at, scale, fill);
    inner_half_alpha(sa, outer_alpha, landed)
}

fn contribution_alpha(planes: &Planes<'_>, c: &Effect<'_>, at: At, scale: f32, fill: f32) -> f32 {
    let i = (at.1 * i64::from(planes.size.0) + at.0) as usize;
    let mut cov = u32::from(c.coverage[i]);
    let mut landing = None;
    if c.knocked_out {
        let shift = (i64::from(c.shift.0), i64::from(c.shift.1));
        let under = shape_at(planes, (at.0 + shift.0, at.1 + shift.1));
        cov = (cov * (255 - u32::from(under)) + 127) / 255;
        landing = Some(under);
    }
    if cov == 0 {
        return 0.0;
    }
    let sa = cov as f32 / 255.0 * scale;
    if let Some(under) = landing.filter(|_| c.kind == EffectKind::DropShadow) {
        return band_under_layer(sa, f32::from(under) / 255.0 * fill);
    }
    if matches!(c.kind, EffectKind::Stroke | EffectKind::OuterGlow) && c.below {
        return band_under_layer(sa, f32::from(shape_at(planes, at)) / 255.0 * fill);
    }
    sa
}
