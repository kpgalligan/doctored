//! The Rust kernel `blood/cmyk_style_row.blood` replaced, kept as its oracle: the core's own code as it stood.

use std::sync::Arc;

use crate::clip_unit_oracle::{clip_alpha, unit_fill, ClipStep};
use crate::cmyk_composite_oracle::{over_mode, tone_mix_mode, InkPixel};
use crate::opacity_byte_oracle::joint as quantized_product;
use crate::pattern_tile_oracle::sample;
use crate::style_blend_if_oracle::source_weight_ink;
use crate::style_composite_landing_oracle::{band_ink_alpha, contribution_alpha, outer_half};
use crate::style_composite_oracle::mix_premultiplied_planes;
use crate::style_gradient_oracle::GradientSampler;
use crate::style_inside_layer_oracle::{
    inside_layer_applies, inside_layer_weights, land_inside, open_inside,
};
use crate::style_shape_oracle::{typed_coverage_byte, Contribution, Shape};
use doctored_core::blood::probe::blend::BlendMode;
use doctored_core::blood::probe::brush::InkLevel;
use doctored_core::style::{BlendIf, EffectKind, Knockout};

/// The adjustment, which the row asks for an ink's answer.
pub struct Kernel(pub Box<dyn Fn([f32; 4], u32) -> [f32; 4]>);

impl Kernel {
    pub fn apply(&self, ink: [f32; 4], depth_bits: u32) -> [f32; 4] {
        (self.0)(ink, depth_bits)
    }
}

/// A placed ink level.
#[derive(Clone)]
pub struct InkSampler {
    pub level: Arc<InkLevel>,
    pub origin: (f64, f64),
}

impl InkSampler {
    pub fn at(&self, lx: i64, ly: i64) -> [f32; 5] {
        sample(&self.level, self.origin, lx as f64, ly as f64, false)
    }
}

/// The rendered planes of one style over one shape.
pub struct RenderedEffects {
    pub shape: Shape,
    pub below: Vec<Contribution>,
    pub interior: Vec<Contribution>,
}

impl RenderedEffects {
    pub fn inside_bands(&self) -> Vec<usize> {
        self.interior
            .iter()
            .enumerate()
            .filter(|(_, c)| c.kind == EffectKind::Stroke)
            .map(|(i, _)| i)
            .collect()
    }
}

pub fn is_grouped_interior(kind: EffectKind) -> bool {
    matches!(
        kind,
        EffectKind::PatternOverlay
            | EffectKind::GradientOverlay
            | EffectKind::ColorOverlay
            | EffectKind::Satin
            | EffectKind::InnerGlow
    )
}

const TRANSPARENT: InkPixel = [0.0; 5];

#[derive(Clone)]
pub enum InkColor {
    Solid([f32; 4]),
    Gradient(GradientSampler, Vec<[f32; 4]>),
    Pattern(InkSampler),
}

impl InkColor {
    pub fn at(&self, lx: i64, ly: i64) -> [f32; 4] {
        match self {
            InkColor::Solid(ink) => *ink,
            InkColor::Gradient(sampler, stops) => {
                let t = sampler.t(lx as f32 + 0.5, ly as f32 + 0.5);
                sampler.color_with(t, |i| stops[i]).0
            }
            InkColor::Pattern(sampler) => {
                let p = sampler.at(lx, ly);
                [p[0], p[1], p[2], p[3]]
            }
        }
    }
}

pub struct InkTone {
    pub kernel: Kernel,
    pub depth_bits: u32,
}

pub struct StyledInk {
    pub planes: Option<RenderedEffects>,
    pub below: Vec<InkColor>,
    pub interior: Vec<InkColor>,
    pub fill: f32,
    pub occluding_fill: f32,
    pub opacity: f32,
    pub mode: BlendMode,
    pub blend_if: Option<BlendIf>,
    pub knockout: Knockout,
    pub grouped: bool,
    pub code_max: f32,
    pub tone: Option<InkTone>,
}

pub type PixelAt<'a> = dyn Fn(i64, i64) -> Option<([f32; 4], f32, f32)> + 'a;

pub type MembersRow<'a> = Option<(usize, &'a mut dyn FnMut(usize, &mut [InkPixel]))>;

struct RowAt {
    y: i64,
    x0: i64,
    step: i64,
    origin: (i32, i32),
}

impl RowAt {
    fn plane_xy(&self, shape: &Shape, x: i64, shift: (i32, i32)) -> Option<(i64, i64)> {
        let px = x - i64::from(self.origin.0) - shape.origin.0 - i64::from(shift.0);
        let py = self.y - i64::from(self.origin.1) - shape.origin.1 - i64::from(shift.1);
        (px >= 0 && py >= 0 && px < i64::from(shape.w) && py < i64::from(shape.h))
            .then_some((px, py))
    }
}

#[allow(clippy::too_many_arguments)]
pub fn composite_styled_row(
    acc: &mut [InkPixel],
    b0: Option<&[InkPixel]>,
    y: i64,
    x0: i64,
    step: i64,
    origin: (i32, i32),
    styled: &StyledInk,
    pixel: &PixelAt<'_>,
    members: MembersRow<'_>,
    scratch: &mut Vec<InkPixel>,
) {
    let n = acc.len();
    if n == 0 {
        return;
    }
    let step = step.max(1);
    let at = RowAt {
        y,
        x0,
        step,
        origin,
    };
    scratch.clear();
    // A styled adjustment's routed pass holds one more row (module doc).
    let rows = if styled.tone.is_some() { 7 } else { 6 };
    scratch.resize(n * rows, TRANSPARENT);
    let (package, rest) = scratch.split_at_mut(n);
    match styled.planes.as_ref() {
        Some(planes) if styled.opacity < 1.0 && styled.mode != BlendMode::Dissolve => {
            package.copy_from_slice(acc);
            direct(package, b0, &at, styled, 1.0, pixel, members, rest);
            // The window the record can touch (`style_composite::affected_window`).
            let shape = &planes.shape;
            let (mut lo_x, mut hi_x, mut lo_y, mut hi_y) = (0i64, 0i64, 0i64, 0i64);
            for c in &planes.below {
                lo_x = lo_x.min(i64::from(c.shift.0));
                hi_x = hi_x.max(i64::from(c.shift.0));
                lo_y = lo_y.min(i64::from(c.shift.1));
                hi_y = hi_y.max(i64::from(c.shift.1));
            }
            let base_x = i64::from(origin.0) + shape.origin.0;
            let base_y = i64::from(origin.1) + shape.origin.1;
            if y < base_y + lo_y || y >= base_y + i64::from(shape.h) + hi_y {
                return;
            }
            // Canvas columns to buffer indices, rounding up at both ends.
            let index = |x: i64| ((x - x0 + step - 1).div_euclid(step)).clamp(0, n as i64) as usize;
            let from = index(base_x + lo_x);
            let to = index(base_x + i64::from(shape.w) + hi_x);
            for k in from..to {
                acc[k] = mix_premultiplied_planes(acc[k], package[k], styled.opacity, true);
            }
        }
        _ => direct(acc, b0, &at, styled, styled.opacity, pixel, members, rest),
    }
}

#[allow(clippy::too_many_arguments)]
fn direct(
    t: &mut [InkPixel],
    b0: Option<&[InkPixel]>,
    at: &RowAt,
    styled: &StyledInk,
    opacity: f32,
    pixel: &PixelAt<'_>,
    members: MembersRow<'_>,
    scratch: &mut [InkPixel],
) {
    let n = t.len();
    let (under, rest) = scratch.split_at_mut(n);
    let (band_b0, rest) = rest.split_at_mut(n);
    let (ring_t0, rest) = rest.split_at_mut(n);
    let (unit, rest) = rest.split_at_mut(n);
    let (alphas, adjusted) = rest.split_at_mut(n);
    let backdrop = |row: &[InkPixel], k: usize| match styled.knockout {
        Knockout::None => row[k],
        _ => b0.and_then(|b| b.get(k).copied()).unwrap_or(TRANSPARENT),
    };
    // 1. The Blend If underlying.
    if styled.blend_if.is_some() {
        under.copy_from_slice(t);
    }
    let blend_if = styled
        .blend_if
        .as_ref()
        .map(|b| (b, &*under, styled.code_max));
    // 2. Below.
    if let Some(planes) = styled.planes.as_ref() {
        for (c, ink) in planes.below.iter().zip(&styled.below) {
            contribution_row(
                t,
                at,
                &planes.shape,
                c,
                ink,
                c.opacity * opacity,
                styled.occluding_fill,
            );
        }
    }
    // 3. B0 under the inside bands (one row, shared by every stacked band).
    let bands = styled
        .planes
        .as_ref()
        .map(|p| p.inside_bands())
        .unwrap_or_default();
    if !bands.is_empty() {
        for (k, b0) in band_b0.iter_mut().enumerate().take(n) {
            *b0 = backdrop(t, k);
        }
    }
    // ... and T0 under the Inner Shadow's ring, the row itself.
    let inside = inside_layer_applies(styled.mode, styled.tone.is_some())
        && styled
            .planes
            .as_ref()
            .is_some_and(|p| p.interior.iter().any(|c| c.kind == EffectKind::InnerShadow));
    if inside {
        ring_t0.copy_from_slice(t);
    }
    // 4. The interior unit.
    let routed = styled.knockout != Knockout::None || styled.grouped;
    if let Some(tone) = styled.tone.as_ref() {
        if routed {
            // The row after the Below group adjusted at `k = 1` under Normal,
            // at its own alpha (`Adjusted16::interior_frame`).
            for (dst, src) in adjusted.iter_mut().zip(t.iter()) {
                *dst = if src[4] > 0.0 {
                    let a = tone
                        .kernel
                        .apply([src[0], src[1], src[2], src[3]], tone.depth_bits);
                    [a[0], a[1], a[2], a[3], src[4]]
                } else {
                    TRANSPARENT
                };
            }
            let row: &[InkPixel] = adjusted;
            let routed_pixel = |x: i64, y: i64| -> Option<([f32; 4], f32, f32)> {
                let (_, _, coverage) = pixel(x, y)?;
                let p = row[row_index(at, x, y, n)?];
                Some(([p[0], p[1], p[2], p[3]], p[4], coverage))
            };
            unit_pass(
                t,
                at,
                styled,
                opacity,
                &routed_pixel,
                members,
                blend_if,
                unit,
                alphas,
                &backdrop,
            );
        } else {
            tone_interior(t, at, styled, tone, opacity, pixel, members, blend_if, unit);
        }
    } else if routed {
        unit_pass(
            t, at, styled, opacity, pixel, members, blend_if, unit, alphas, &backdrop,
        );
    } else if let Some((count, render)) = members {
        // CL3 (`clip_unit::unit_fill`): an opened unit takes the base at
        // Fill 1 and lands with the Fill.
        let (fill_in, fill_out) = unit_fill(styled.fill, count > 0);
        unit.fill(TRANSPARENT);
        pixels_row(unit, at, pixel, fill_in, blend_if, BlendMode::Normal, 1.0);
        // `clip_unit`'s Open / Settle / Close (#2).
        clip_footprint(unit, at, styled, pixel, ClipStep::Open);
        for i in 0..count {
            render(i, unit);
            clip_footprint(unit, at, styled, pixel, ClipStep::Settle);
        }
        clip_footprint(unit, at, styled, pixel, ClipStep::Close);
        let w = quantized_product(fill_out, opacity, false);
        for (k, (dst, src)) in t.iter_mut().zip(unit.iter()).enumerate() {
            let sa = src[4] * w;
            if sa > 0.0 {
                let xy = (at.x0 + k as i64 * at.step, at.y);
                over_mode(dst, [src[0], src[1], src[2], src[3]], sa, styled.mode, xy);
            }
        }
    } else {
        pixels_row(t, at, pixel, styled.fill, blend_if, styled.mode, opacity);
    }
    // 5. The remaining interior contributions.
    if let Some(planes) = styled.planes.as_ref() {
        for (j, (c, ink)) in planes.interior.iter().zip(&styled.interior).enumerate() {
            if styled.grouped && is_grouped_interior(c.kind) {
                continue;
            }
            let scale = c.opacity * opacity;
            if bands.contains(&j) {
                let outer = outer_half(planes, c, styled.knockout);
                let fill = styled.occluding_fill;
                replace_under_band_row(t, at, &planes.shape, c, outer, ink, scale, fill, band_b0);
            } else if inside && c.kind == EffectKind::InnerShadow {
                let fill = styled.occluding_fill;
                inside_layer_row(t, at, &planes.shape, c, ink, scale, fill, ring_t0);
            } else {
                contribution_row(t, at, &planes.shape, c, ink, scale, styled.occluding_fill);
            }
        }
    }
}

fn row_index(at: &RowAt, x: i64, y: i64, n: usize) -> Option<usize> {
    let d = x - at.x0;
    if y != at.y || d < 0 || d % at.step != 0 {
        return None;
    }
    usize::try_from(d / at.step).ok().filter(|&k| k < n)
}

#[allow(clippy::too_many_arguments)]
fn tone_interior(
    t: &mut [InkPixel],
    at: &RowAt,
    styled: &StyledInk,
    tone: &InkTone,
    opacity: f32,
    pixel: &PixelAt<'_>,
    members: MembersRow<'_>,
    blend_if: Option<(&BlendIf, &[InkPixel], f32)>,
    unit: &mut [InkPixel],
) {
    let has_members = members.is_some();
    if let Some((count, render)) = members {
        unit.fill(TRANSPARENT);
        // `clip_unit`'s Open / Settle / Close (#2): no base pixels in it.
        clip_footprint(unit, at, styled, pixel, ClipStep::Open);
        for i in 0..count {
            render(i, unit);
            clip_footprint(unit, at, styled, pixel, ClipStep::Settle);
        }
        clip_footprint(unit, at, styled, pixel, ClipStep::Close);
    }
    let scale = if has_members { 1.0 } else { opacity };
    let joint = quantized_product(styled.fill, scale, false);
    for (k, slot) in t.iter_mut().enumerate() {
        let x = at.x0 + k as i64 * at.step;
        let Some((_, _, coverage)) = pixel(x, at.y) else {
            continue;
        };
        let xy = (x, at.y);
        let before = *slot;
        let mut px = before;
        let k0 = coverage * joint;
        if k0 > 0.0 && px[4] > 0.0 {
            let adjusted = tone
                .kernel
                .apply([px[0], px[1], px[2], px[3]], tone.depth_bits);
            let weight = blend_if.map_or(1.0, |(b, under, code_max)| {
                let u = under[k];
                source_weight_ink(b, adjusted, [u[0], u[1], u[2], u[3]], code_max)
            });
            let amount = k0 * weight;
            if amount > 0.0 {
                tone_mix_mode(&mut px, adjusted, amount, styled.mode, xy);
            }
        }
        if has_members {
            let src = unit[k];
            if src[4] > 0.0 {
                over_mode(
                    &mut px,
                    [src[0], src[1], src[2], src[3]],
                    src[4],
                    styled.mode,
                    xy,
                );
            }
            if opacity < 1.0 {
                px = mix_premultiplied_planes(before, px, opacity, true);
            }
        }
        *slot = px;
    }
}

#[allow(clippy::too_many_arguments)]
fn unit_pass(
    t: &mut [InkPixel],
    at: &RowAt,
    styled: &StyledInk,
    opacity: f32,
    pixel: &PixelAt<'_>,
    members: MembersRow<'_>,
    blend_if: Option<(&BlendIf, &[InkPixel], f32)>,
    unit: &mut [InkPixel],
    alphas: &mut [InkPixel],
    backdrop: &dyn Fn(&[InkPixel], usize) -> InkPixel,
) {
    // D6 and CL3 (`clip_unit::unit_fill`): with the grouped interiors or a
    // visible member over the record's own pixels inside the unit the pixels
    // enter at Fill 1 and the Fill is paid once by the whole unit. An
    // adjustment's toned frame is outside CL3.
    let opened = styled.grouped
        || (styled.tone.is_none() && members.as_ref().is_some_and(|(count, _)| *count > 0));
    let (fill_in, fill_out) = unit_fill(styled.fill, opened);
    unit.fill(TRANSPARENT);
    pixels_row(unit, at, pixel, fill_in, blend_if, BlendMode::Normal, 1.0);
    if let Some((count, render)) = members {
        clip_footprint(unit, at, styled, pixel, ClipStep::Open);
        for i in 0..count {
            render(i, unit);
            clip_footprint(unit, at, styled, pixel, ClipStep::Settle);
        }
        clip_footprint(unit, at, styled, pixel, ClipStep::Close);
    }
    if styled.grouped {
        alphas.copy_from_slice(unit);
        if let Some(planes) = styled.planes.as_ref() {
            for (c, ink) in planes.interior.iter().zip(&styled.interior) {
                if !is_grouped_interior(c.kind) {
                    continue;
                }
                contribution_row(unit, at, &planes.shape, c, ink, c.opacity, 0.0);
                for (px, kept) in unit.iter_mut().zip(alphas.iter()) {
                    px[4] = kept[4];
                }
            }
        }
    }
    for k in 0..t.len() {
        let x = at.x0 + k as i64 * at.step;
        let Some((_, alpha, coverage)) = pixel(x, at.y) else {
            continue;
        };
        let s = alpha * coverage;
        if s <= 0.0 {
            continue;
        }
        let u = unit[k];
        let q = (fill_out * (u[4] / s).min(1.0)).clamp(0.0, 1.0);
        // A `q` of 0 is the HOLE: `K` stays `B0`.
        let mut kp = backdrop(t, k);
        if q > 0.0 {
            over_mode(&mut kp, [u[0], u[1], u[2], u[3]], q, styled.mode, (x, at.y));
        }
        t[k] = mix_premultiplied_planes(t[k], kp, s * opacity, true);
    }
}

fn pixels_row(
    t: &mut [InkPixel],
    at: &RowAt,
    pixel: &PixelAt<'_>,
    fill: f32,
    blend_if: Option<(&BlendIf, &[InkPixel], f32)>,
    mode: BlendMode,
    opacity: f32,
) {
    if fill <= 0.0 || opacity <= 0.0 {
        return;
    }
    // The Fill and the opacity in one product (`opacity_byte::joint`).
    let joint = quantized_product(fill, opacity, false);
    for (k, dst) in t.iter_mut().enumerate() {
        let x = at.x0 + k as i64 * at.step;
        let Some((ink, alpha, coverage)) = pixel(x, at.y) else {
            continue;
        };
        let weight = blend_if.map_or(1.0, |(b, under, code_max)| {
            let u = under[k];
            source_weight_ink(b, ink, [u[0], u[1], u[2], u[3]], code_max)
        });
        let sa = alpha * coverage * weight * joint;
        if sa <= 0.0 {
            continue;
        }
        if mode == BlendMode::Normal && dst[4] <= 0.0 {
            *dst = [ink[0], ink[1], ink[2], ink[3], sa];
            continue;
        }
        over_mode(dst, ink, sa, mode, (x, at.y));
    }
}

fn clip_footprint(
    buf: &mut [InkPixel],
    at: &RowAt,
    styled: &StyledInk,
    pixel: &PixelAt<'_>,
    step: ClipStep,
) {
    for (k, px) in buf.iter_mut().enumerate() {
        let x = at.x0 + k as i64 * at.step;
        let limit = match styled.planes.as_ref() {
            Some(planes) => at
                .plane_xy(&planes.shape, x, (0, 0))
                .map_or(0.0, |(px, py)| f32::from(planes.shape.at(px, py)) / 255.0),
            None => pixel(x, at.y).map_or(0.0, |(_, alpha, coverage)| {
                f32::from(typed_coverage_byte((alpha * 65535.0).round(), coverage)) / 255.0
            }),
        };
        px[4] = clip_alpha(px[4], limit, step);
    }
}

fn contribution_row(
    t: &mut [InkPixel],
    at: &RowAt,
    shape: &Shape,
    c: &Contribution,
    ink: &InkColor,
    scale: f32,
    occluding_fill: f32,
) {
    if scale.is_nan() || scale <= 0.0 || c.coverage.len() != shape.coverage.len() {
        return;
    }
    for (k, dst) in t.iter_mut().enumerate() {
        let x = at.x0 + k as i64 * at.step;
        let Some((px, py)) = at.plane_xy(shape, x, c.shift) else {
            continue;
        };
        let sa = contribution_alpha(shape, c, (px, py), scale, occluding_fill);
        if sa <= 0.0 {
            continue;
        }
        let cs = ink.at(px + shape.origin.0, py + shape.origin.1);
        over_mode(dst, cs, sa, c.blend, (x, at.y));
    }
}

#[allow(clippy::too_many_arguments)]
fn inside_layer_row(
    t: &mut [InkPixel],
    at: &RowAt,
    shape: &Shape,
    c: &Contribution,
    ink: &InkColor,
    scale: f32,
    occluding_fill: f32,
    t0: &[InkPixel],
) {
    if scale.is_nan() || scale <= 0.0 || c.coverage.len() != shape.coverage.len() {
        return;
    }
    for (k, dst) in t.iter_mut().enumerate() {
        let x = at.x0 + k as i64 * at.step;
        let Some((px, py)) = at.plane_xy(shape, x, c.shift) else {
            continue;
        };
        let Some((a, sa)) = inside_layer_weights(
            shape.coverage[shape.idx(px as u32, py as u32)],
            c.coverage[shape.idx(px as u32, py as u32)],
            scale,
        ) else {
            let sa = contribution_alpha(shape, c, (px, py), scale, occluding_fill);
            if sa > 0.0 {
                let cs = ink.at(px + shape.origin.0, py + shape.origin.1);
                over_mode(dst, cs, sa, c.blend, (x, at.y));
            }
            continue;
        };
        let open = open_inside(t0[k], *dst, a, true);
        let mut shadowed = open;
        let cs = ink.at(px + shape.origin.0, py + shape.origin.1);
        over_mode(&mut shadowed, cs, sa, c.blend, (x, at.y));
        *dst = land_inside(*dst, open, shadowed, a, true);
    }
}

#[allow(clippy::too_many_arguments)]
fn replace_under_band_row(
    t: &mut [InkPixel],
    at: &RowAt,
    shape: &Shape,
    c: &Contribution,
    outer: Option<&Contribution>,
    ink: &InkColor,
    scale: f32,
    occluding_fill: f32,
    band_b0: &[InkPixel],
) {
    // A band at opacity 0 still replaces (`Ocut`).
    if scale.is_nan() || scale < 0.0 || c.coverage.len() != shape.coverage.len() {
        return;
    }
    for (k, dst) in t.iter_mut().enumerate() {
        let x = at.x0 + k as i64 * at.step;
        let Some((px, py)) = at.plane_xy(shape, x, c.shift) else {
            continue;
        };
        let i = shape.idx(px as u32, py as u32);
        let band = c.coverage[i];
        let cov = shape.coverage[i];
        if band == 0 || cov == 0 {
            continue;
        }
        let s = (f32::from(band) / f32::from(cov)).min(1.0);
        let sa = band_ink_alpha(shape, outer, (px, py), scale, occluding_fill);
        let mut replaced = band_b0[k];
        if sa > 0.0 {
            let cs = ink.at(px + shape.origin.0, py + shape.origin.1);
            over_mode(&mut replaced, cs, sa, c.blend, (x, at.y));
        }
        *dst = mix_premultiplied_planes(*dst, replaced, s, true);
    }
}
