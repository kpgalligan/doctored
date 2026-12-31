//! The Rust kernel `blood/style_composite.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::cmyk_style_row_oracle::RenderedEffects;
use crate::style_shape_oracle::{Contribution, Placement, Shape};
use crate::style_stroke_distance_oracle::{band_under_layer, inner_half_alpha};
use doctored_core::style::{EffectKind, Knockout};

pub fn outer_half<'a>(
    planes: &'a RenderedEffects,
    band: &Contribution,
    knockout: Knockout,
) -> Option<&'a Contribution> {
    if knockout != Knockout::None
        || band.kind != EffectKind::Stroke
        || band.placement != Placement::Interior
    {
        return None;
    }
    planes.below.iter().find(|c| {
        c.kind == EffectKind::Stroke
            && c.instance == band.instance
            && c.coverage.len() == band.coverage.len()
    })
}

pub fn band_ink_alpha(
    shape: &Shape,
    outer: Option<&Contribution>,
    plane_xy: (i64, i64),
    scale: f32,
    occluding_fill: f32,
) -> f32 {
    let (px, py) = plane_xy;
    let i = shape.idx(px as u32, py as u32);
    let sa = f32::from(shape.coverage[i]) / 255.0 * scale;
    let Some(outer) = outer.filter(|o| o.coverage[i] != 0) else {
        return sa;
    };
    let outer_alpha = f32::from(outer.coverage[i]) / 255.0 * scale;
    let landed = contribution_alpha(shape, outer, plane_xy, scale, occluding_fill);
    inner_half_alpha(sa, outer_alpha, landed)
}

const SHADOW_UNDER_LAYER: bool = true;

pub fn contribution_alpha(
    shape: &Shape,
    c: &Contribution,
    plane_xy: (i64, i64),
    scale: f32,
    occluding_fill: f32,
) -> f32 {
    let (px, py) = plane_xy;
    let (sx, sy) = (i64::from(c.shift.0), i64::from(c.shift.1));
    let i = shape.idx(px as u32, py as u32);
    let mut cov = u32::from(c.coverage[i]);
    if cov == 0 {
        return 0.0;
    }
    let mut landing = None;
    if c.knocked_out_by_shape {
        let under = shape.at(px + sx, py + sy);
        cov = (cov * (255 - u32::from(under)) + 127) / 255;
        if cov == 0 {
            return 0.0;
        }
        landing = Some(under);
    }
    let sa = cov as f32 / 255.0 * scale;
    if let Some(under) = landing.filter(|_| SHADOW_UNDER_LAYER && c.kind == EffectKind::DropShadow)
    {
        // The knocked-out drop shadow lands under the layer (module doc,
        // step 2), so the layer's `over` leaves the measured `m (1 − a)`.
        return band_under_layer(sa, f32::from(under) / 255.0 * occluding_fill);
    }
    if matches!(c.kind, EffectKind::Stroke | EffectKind::OuterGlow)
        && c.placement == Placement::Below
    {
        return band_under_layer(sa, f32::from(shape.at(px, py)) / 255.0 * occluding_fill);
    }
    sa
}
