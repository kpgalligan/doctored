//! The Rust kernel `blood/style_fx_bevel_emboss.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::job_oracle::JobContext;
use crate::plane_blur_oracle::floats;
use crate::style_bevel_chisel_oracle::{
    chisel_law_applies, chisel_law_reach, facet_gain, facet_height_with_job,
};
use crate::style_bevel_smooth_oracle::{
    applies, cut_outside_with_job, law_width, outside_cut, pair_width, pillow_height,
    smooth_height_with_job, smooth_reach, smooth_shade_with_job, soften_shading_with_job,
    SMOOTH_GAIN,
};
use crate::style_contour_oracle::{
    bevel_contour_lut, effect_lut, map_gloss, map_plane_with_job, map_unit_plane_with_job,
    BEVEL_BEFORE_SOFTEN, SUPPORT_MIN,
};
use crate::style_plane_ops_oracle::{
    blur_plane_with_job, blur_reach, multiply_planes, sigma_for_size,
};
use crate::style_shape_oracle::{
    slot_color, Contribution, Part, Placement, PlaneColor, RenderContext, Shape,
};
use crate::style_texture_oracle::{
    mask_heights, texture_gain, texture_heights_with_job, texture_slope, TEXTURE_MASK_HEIGHT,
    TEXTURE_STENCIL,
};
use doctored_core::blood::probe::blend::BlendMode;
use doctored_core::style::{BevelDirection, BevelEmboss, BevelStyle, BevelTechnique, EffectKind};

const STENCIL_DIVISOR: f32 = 8.0;

pub fn stencil_half_width(size: f32) -> u32 {
    if size.is_finite() {
        (size / STENCIL_DIVISOR).round().clamp(1.0, 64.0) as u32
    } else {
        1
    }
}

pub const CHISEL_SOFT_RATIO: f32 = 0.1;

pub fn height_reach(fx: &BevelEmboss) -> u32 {
    let clamp = || {
        if fx.size.is_finite() {
            fx.size.max(0.0).ceil() as u32 + 1
        } else {
            0
        }
    };
    match fx.technique {
        // `applies` routes every Smooth bevel through the law, whose reach
        // is `smooth_reach`: no Smooth height is built here.
        BevelTechnique::Smooth => 0,
        BevelTechnique::ChiselHard => clamp(),
        BevelTechnique::ChiselSoft => {
            clamp() + blur_reach(sigma_for_size(fx.size * CHISEL_SOFT_RATIO))
        }
    }
}

pub fn reach(fx: &BevelEmboss) -> u32 {
    if applies(fx.style, fx.technique) {
        smooth_reach(fx.style, fx.size, fx.soften)
    } else if chisel_law_applies(fx.style, fx.technique) {
        chisel_law_reach(fx.style, fx.technique, fx.size, fx.soften)
    } else {
        height_reach(fx) + blur_reach(sigma_for_size(fx.soften)) + stencil_half_width(fx.size)
    }
}

pub fn render(
    fx: &BevelEmboss,
    shape: &Shape,
    ctx: &RenderContext,
    job: JobContext<'_>,
) -> Result<Vec<Contribution>, String> {
    let lit = |opacity: f32| opacity.is_finite() && opacity > 0.0;
    let (highlight_on, shadow_on) = (lit(fx.highlight_opacity), lit(fx.shadow_opacity));
    let (w, h) = (shape.w, shape.h);
    if !(highlight_on || shadow_on)
        || fx.size.is_nan()
        || fx.size <= 0.0
        || w == 0
        || h == 0
        || shape.coverage.len() != w as usize * h as usize
    {
        return Ok(Vec::new());
    }

    job.check()?;
    let inverted = shape.inverted();
    let shading = if applies(fx.style, fx.technique) || chisel_law_applies(fx.style, fx.technique) {
        law_shading(fx, shape, ctx, job)?
    } else {
        let height = height_field(fx, shape, job)?;
        let texture = if fx.texture_enabled {
            Some(texture_plane(fx, shape, &height, ctx, job)?)
        } else {
            None
        };
        shade(&height, texture.as_ref(), w, h, fx, ctx, job)?
    };
    // Both maps in one row loop: each vector gets the same bytes in the
    // same order as its own whole-plane map.
    // The gloss contour, when there is one, maps `d` first (module doc).
    let gloss = effect_lut(&fx.gloss_contour, fx.gloss_anti_aliased, None);
    let mut highlight: Vec<u8> = Vec::with_capacity(shading.len());
    let mut shadow: Vec<u8> = Vec::with_capacity(shading.len());
    for row in shading.chunks_exact(w as usize) {
        job.check()?;
        match &gloss {
            None => {
                highlight.extend(row.iter().map(|&d| coverage_byte(d)));
                shadow.extend(row.iter().map(|&d| coverage_byte(-d)));
            }
            Some(lut) => {
                for &d in row {
                    let supported = coverage_byte(d).max(coverage_byte(-d)) >= SUPPORT_MIN;
                    let d = if supported { map_gloss(d, lut) } else { 0.0 };
                    highlight.push(coverage_byte(d));
                    shadow.push(coverage_byte(-d));
                }
            }
        }
    }

    // Which halves the style has: the inner band is the shape, the outer
    // band its inverse.
    let (interior, below): (Option<&[u8]>, Option<&[u8]>) = match fx.style {
        BevelStyle::InnerBevel => (Some(&shape.coverage), None),
        BevelStyle::OuterBevel => (None, Some(&inverted)),
        BevelStyle::Emboss | BevelStyle::PillowEmboss => (Some(&shape.coverage), Some(&inverted)),
    };
    let mut out = Vec::with_capacity(4);
    for (band, placement) in [(below, Placement::Below), (interior, Placement::Interior)] {
        let Some(band) = band else {
            continue;
        };
        if highlight_on {
            push_banded(
                &mut out,
                &highlight,
                band,
                Part::Highlight,
                slot_color(fx.highlight_color, fx.highlight_linear),
                fx.highlight_blend,
                fx.highlight_opacity,
                placement,
                job,
            )?;
        }
        if shadow_on {
            push_banded(
                &mut out,
                &shadow,
                band,
                Part::Shadow,
                slot_color(fx.shadow_color, fx.shadow_linear),
                fx.shadow_blend,
                fx.shadow_opacity,
                placement,
                job,
            )?;
        }
    }
    Ok(out)
}

fn law_shading(
    fx: &BevelEmboss,
    shape: &Shape,
    ctx: &RenderContext,
    job: JobContext<'_>,
) -> Result<Vec<f32>, String> {
    let (w, h) = (shape.w, shape.h);
    let chisel = chisel_law_applies(fx.style, fx.technique);
    let raw = if chisel {
        chisel_law_height(fx, shape, job)?
    } else {
        smooth_height_with_job(&shape.coverage, w, h, fx.style, fx.size, job)?
    };
    let contour = if fx.contour_enabled {
        bevel_contour_lut(&fx.contour, fx.contour_anti_aliased, fx.contour_range)
    } else {
        None
    };
    let mapped = |mut plane: Vec<f32>| -> Result<Vec<f32>, String> {
        if let Some(lut) = &contour {
            job.check()?;
            map_unit_plane_with_job(&mut plane, w, lut, job)?;
        }
        Ok(plane)
    };
    // `c(H)`, the texture's mask for every style; a Pillow shades its own
    // height, which is 1 far outside the shape (module doc).
    let pillow = fx.style == BevelStyle::PillowEmboss;
    // The Chisel law softens the shading height before the contour, so a
    // textured, softened Chisel keeps its unsoftened `m_s` for the mask.
    let soften_height = chisel && pair_width(fx.soften) > 0;
    let (mask_source, shading_height) = if pillow {
        job.check()?;
        let shading_height = pillow_height(&raw, &shape.coverage);
        (fx.texture_enabled.then_some(raw), shading_height)
    } else if soften_height && fx.texture_enabled {
        (Some(raw.clone()), raw)
    } else {
        (None, raw)
    };
    let shading_height = if soften_height {
        soften_shading_with_job(shading_height, w, h, fx.soften, job)?
    } else {
        shading_height
    };
    job.check()?;
    let height = mapped(shading_height)?;
    let mask_height = match mask_source {
        Some(source) => Some(mapped(source)?),
        None => None,
    };
    let texture = if fx.texture_enabled {
        let source = mask_height.as_deref().unwrap_or(&height);
        let mut mask: Vec<u8> = Vec::with_capacity(source.len());
        for row in source.chunks_exact(w as usize) {
            job.check()?;
            mask.extend(row.iter().map(|&v| coverage_byte(v)));
        }
        drop(mask_height);
        Some(texture_plane(fx, shape, &mask, ctx, job)?)
    } else {
        None
    };
    let gain = if chisel {
        facet_gain(fx.style, fx.technique, fx.size, fx.depth)
    } else {
        SMOOTH_GAIN * fx.depth * law_width(fx.style, fx.size) as f32
    };
    let shading = smooth_shade_with_job(
        &height,
        texture.as_ref().map(|t| (t.t.as_slice(), t.gain)),
        w,
        h,
        gain,
        light_vector(fx, ctx),
        fx.direction == BevelDirection::Down,
        job,
    )?;
    drop(height);
    drop(texture);
    if chisel {
        return Ok(shading);
    }
    let shading = soften_shading_with_job(shading, w, h, fx.soften, job)?;
    let altitude = fx.resolved_altitude(ctx.light);
    match outside_cut(fx.style, fx.technique, fx.size, altitude) {
        Some(n_out) => cut_outside_with_job(shading, &shape.coverage, w, h, n_out, job),
        None => Ok(shading),
    }
}

fn chisel_law_height(
    fx: &BevelEmboss,
    shape: &Shape,
    job: JobContext<'_>,
) -> Result<Vec<f32>, String> {
    let (w, h) = (shape.w, shape.h);
    job.check()?;
    let signed = crate::doc_select_oracle::signed_distance_field_with_context(
        &shape.coverage,
        w as usize,
        h as usize,
        job,
    )?;
    let mut m = facet_height_with_job(&signed, w, fx.style, fx.size, job)?;
    drop(signed);
    if fx.technique == BevelTechnique::ChiselSoft {
        job.check()?;
        floats(
            &mut m,
            w,
            h,
            sigma_for_size(fx.size * CHISEL_SOFT_RATIO),
            job,
        )?;
    }
    Ok(m)
}

pub fn light_vector(fx: &BevelEmboss, ctx: &RenderContext) -> (f32, f32, f32) {
    let angle = fx.resolved_angle(ctx.light).to_radians();
    let altitude = fx.resolved_altitude(ctx.light).to_radians();
    (
        altitude.cos() * angle.cos(),
        -altitude.cos() * angle.sin(),
        altitude.sin(),
    )
}

fn height_field(fx: &BevelEmboss, shape: &Shape, job: JobContext<'_>) -> Result<Vec<u8>, String> {
    let (w, h) = (shape.w, shape.h);
    let mut height = match fx.technique {
        // `applies` routes every Smooth bevel through the law
        // (`law_shading`), so this arm never runs: a flat 0 plane.
        BevelTechnique::Smooth => vec![0; shape.coverage.len()],
        BevelTechnique::ChiselHard => chisel_height(fx, shape, job)?,
        BevelTechnique::ChiselSoft => {
            let mut height = chisel_height(fx, shape, job)?;
            job.check()?;
            blur_plane_with_job(
                &mut height,
                w,
                h,
                sigma_for_size(fx.size * CHISEL_SOFT_RATIO),
                job,
            )?;
            height
        }
    };
    let contour = if fx.contour_enabled {
        bevel_contour_lut(&fx.contour, fx.contour_anti_aliased, fx.contour_range)
    } else {
        None
    };
    if let (Some(lut), true) = (&contour, BEVEL_BEFORE_SOFTEN) {
        map_plane_with_job(&mut height, w, lut, None, job)?;
    }
    job.check()?;
    blur_plane_with_job(&mut height, w, h, sigma_for_size(fx.soften), job)?;
    if let (Some(lut), false) = (&contour, BEVEL_BEFORE_SOFTEN) {
        map_plane_with_job(&mut height, w, lut, None, job)?;
    }
    Ok(height)
}

fn chisel_height(fx: &BevelEmboss, shape: &Shape, job: JobContext<'_>) -> Result<Vec<u8>, String> {
    let row = shape.w as usize;
    job.check()?;
    let signed = crate::doc_select_oracle::signed_distance_field_with_context(
        &shape.coverage,
        row,
        shape.h as usize,
        job,
    )?;
    let size = fx.size;
    let mut height = Vec::with_capacity(signed.len());
    for distances in signed.chunks_exact(row) {
        job.check()?;
        for &s in distances {
            let inside = if s > 0.0 {
                ((s + 0.5) / size).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let outside = if s < 0.0 {
                ((0.5 - s) / size).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let unit = match fx.style {
                BevelStyle::InnerBevel => inside,
                BevelStyle::OuterBevel => 1.0 - outside,
                BevelStyle::Emboss => (1.0 + inside - outside) / 2.0,
                BevelStyle::PillowEmboss => (1.0 - inside - outside) / 2.0,
            };
            height.push((255.0 * unit).round() as u8);
        }
    }
    Ok(height)
}

struct TexturePlane {
    t: Vec<f32>,
    gain: f32,
}

fn texture_plane(
    fx: &BevelEmboss,
    shape: &Shape,
    height: &[u8],
    ctx: &RenderContext,
    job: JobContext<'_>,
) -> Result<TexturePlane, String> {
    // The raster alone, whatever samples the tile holds (module doc's Texture).
    let sampler = ctx.raster_sampler(&fx.texture.fill);
    let mut t = texture_heights_with_job(
        &sampler.level,
        sampler.origin,
        shape.w,
        shape.h,
        shape.origin,
        job,
    )?;
    job.check()?;
    mask_heights(
        &mut t,
        if TEXTURE_MASK_HEIGHT {
            height
        } else {
            &shape.coverage
        },
    );
    Ok(TexturePlane {
        t,
        gain: texture_gain(fx.texture.depth, fx.texture.invert, fx.depth, fx.size),
    })
}

fn shade(
    height: &[u8],
    texture: Option<&TexturePlane>,
    w: u32,
    h: u32,
    fx: &BevelEmboss,
    ctx: &RenderContext,
    job: JobContext<'_>,
) -> Result<Vec<f32>, String> {
    let (wi, hi) = (i64::from(w), i64::from(h));
    job.check()?;
    if height.iter().all(|&v| v == 0) {
        job.check()?;
        return Ok(vec![0.0; height.len()]);
    }
    let s = i64::from(stencil_half_width(fx.size));
    // depth·k·∂h/∂x with ∂h/∂x = (h[x+s] − h[x−s]) / (255 · 2s) — the u8
    // height's unit scale and the stencil width folded into one gain.
    let gain = fx.depth * fx.size / (255.0 * 2.0 * s as f32);
    let (lx, ly, lz) = light_vector(fx, ctx);
    let sign = match fx.direction {
        BevelDirection::Up => 1.0,
        BevelDirection::Down => -1.0,
    };
    let at = |x: i64, y: i64| -> f32 {
        let (x, y) = (x.clamp(0, wi - 1), y.clamp(0, hi - 1));
        f32::from(height[(y * wi + x) as usize])
    };
    let mut out = Vec::with_capacity(height.len());
    if let Some(texture) = texture {
        for y in 0..hi {
            job.check()?;
            for x in 0..wi {
                let (tx, ty) = texture_slope(&texture.t, w, h, x, y, TEXTURE_STENCIL, texture.gain);
                // Direction `down` inverts the whole relief (module doc).
                let hx = ((at(x + s, y) - at(x - s, y)) * gain + tx) * sign;
                let hy = ((at(x, y + s) - at(x, y - s)) * gain + ty) * sign;
                out.push(crate::style_texture_oracle::shade(hx, hy, (lx, ly, lz)));
            }
        }
        return Ok(out);
    }
    for y in 0..hi {
        job.check()?;
        for x in 0..wi {
            let hx = (at(x + s, y) - at(x - s, y)) * gain;
            let hy = (at(x, y + s) - at(x, y - s)) * gain;
            // n = (−hx, −hy, 1) / |(−hx, −hy, 1)|; d = n.x·L.x + n.y·L.y.
            let inv_len = 1.0 / (1.0 + hx * hx + hy * hy).sqrt();
            out.push(-(hx * lx + hy * ly) * inv_len * sign);
        }
    }
    Ok(out)
}

fn coverage_byte(d: f32) -> u8 {
    (255.0 * d.clamp(0.0, 1.0)).round() as u8
}

#[allow(clippy::too_many_arguments)]
fn push_banded(
    out: &mut Vec<Contribution>,
    plane: &[u8],
    band: &[u8],
    part: Part,
    color: PlaneColor,
    blend: BlendMode,
    opacity: f32,
    placement: Placement,
    job: JobContext<'_>,
) -> Result<(), String> {
    job.check()?;
    let mut coverage = plane.to_vec();
    job.check()?;
    multiply_planes(&mut coverage, band);
    job.check()?;
    if coverage.iter().all(|&v| v == 0) {
        return Ok(());
    }
    let mut c = Contribution::solid(
        EffectKind::BevelEmboss,
        coverage,
        color,
        blend,
        opacity,
        placement,
    );
    c.part = part;
    out.push(c);
    Ok(())
}
