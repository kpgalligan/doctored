//! Bevel & Emboss (Layer Style > Bevel & Emboss): the shape is
//! treated as a relief whose height field the Technique builds (a box pair
//! of the coverage for Smooth, a clamped distance ramp for the two
//! Chisels), lit from (`angle`, `altitude`), and the lit and unlit slopes
//! become a highlight and a shadow contribution.
//!
//! # Smooth bevels (#2)
//!
//! Every Smooth bevel renders through the measured law `B`
//! (`style_bevel_smooth`, whose module doc holds the law per style and
//! why): the coverage through a box pair of width `W = law_width(style,
//! size)` (`pair_width(size)` for an Inner and an Outer Bevel,
//! `pair_width(size / 2)` for Emboss and Pillow Emboss), the slope
//! `SMOOTH_GAIN · depth · W · (h[x+1] − h[x−1]) / 2`, the NORMALIZED shading
//! (`style_texture::shade`) with or without a texture, and Soften as a box
//! pair on the shading (`law_shading`), after which a Smooth Outer Bevel
//! lit from 45 degrees or higher is cut to `W − 1` px outside the shape
//! (`outside_cut`, `cut_outside_with_job`). Pillow Emboss shades
//! `pillow_height(H)`, `H·a + (1 − H)(1 − a)`. The Contour sub-panel maps
//! the unit height before the shading (`map_unit_plane_with_job`), and a
//! texture is masked by `round(255 · c(H))`, the contour of the unreflected
//! height, for every style. Everything after the shading (the gloss, the
//! highlight and shadow bytes, the bands) is the shared tail below, and
//! [`reach`] is the law's `smooth_reach`. The distance height, the LATERAL
//! shading, the height soften and the stencil below cover the Chisels outside
//! the Chisel law only, byte for byte as before #2 shipped the law.
//!
//! # The Chisel law (#2 bevel phase 2)
//!
//! A Chisel arm `style_bevel_chisel::chisel_law_applies` names (Pillow
//! Emboss, Hard and Soft) renders through `law_shading` too, in the order
//! that module's doc gives: THE distance transform, the facet height `m`
//! (`facet_height`), Chisel Soft's blur (`plane_blur::floats` at
//! `sigma_for_size(size · CHISEL_SOFT_RATIO)`), the texture's mask `round(255
//! · c(m_s))`, the Pillow reflection (`pillow_height`), Soften as the box
//! pair on that height (`soften_shading_with_job`), the Contour, and the
//! NORMALIZED shading at `facet_gain`, with no Soften on the shading;
//! [`reach`] is its `chisel_law_reach`.
//!
//! # Technique (#2)
//!
//! `technique` picks the height field; everything after it (the Contour
//! sub-panel, `soften`, the shading, the texture and the banding) is one
//! shared tail. Smooth is the law above. The two Chisels
//! measure distance instead of blurring, through THE Euclidean distance
//! transform (`doc_select::signed_distance_field_with_context`: `s` positive
//! inside, membership at coverage ≥ 128, `s + 0.5` the distance to the
//! nearest outside pixel and `0.5 − s` to the nearest inside one):
//!
//! - `di = clamp((s + 0.5) / size, 0, 1)` inside (0 outside) and
//!   `do = clamp((0.5 − s) / size, 0, 1)` outside (0 inside): a straight
//!   ramp that reaches full height `size` px from the contour, which is
//!   Chisel Hard — a planar facet, so its shading is constant
//!   across the band instead of Smooth's rounded fall-off.
//! - Per style: inner `h = di`, outer `h = 1 − do` (the shape a plateau at
//!   full height, so the first outside pixel is no ridge), emboss `h = (1 +
//!   di − do) / 2`, pillow emboss `h = (1 − di − do) / 2`; stored as
//!   `round(255·h)`.
//! - Chisel Soft is Chisel Hard's height through THE blur at
//!   `sigma_for_size(size · CHISEL_SOFT_RATIO)`, which rounds the facet's
//!   crease and foot while keeping its planar middle.
//!
//! `height_reach` is the height field's locality for `Effect::reach`: a
//! Chisel's `ceil(size) + 1` (a distance beyond
//! `size` clamps, so an input change moves heights no further), plus Chisel
//! Soft's blur reach. The EDT's two f32 planes fall under `style_scratch`'s
//! float plan.
//!
//! # Shading
//!
//! The surface normal comes from central differences of `h`:
//! `n = normalize(−depth·k·∂h/∂x, −depth·k·∂h/∂y, 1)` with `k = size`. The
//! height is unit-scaled (0..1 regardless of `size`), so its slope shrinks
//! as the bevel widens; multiplying by `size` restores the slope of a bevel
//! whose height grows with its width, which is what makes a 20 px bevel
//! shade like a 5 px one instead of fading out. `depth` (1 = 100 %) scales
//! the slope, i.e. the contrast.
//!
//! The light vector is `L = (cos alt · cos ang, −cos alt · sin ang, sin alt)`
//! from `resolved_angle` / `resolved_altitude` (y-down: 0° lights from the
//! right, 90° from the top). Shading is `d = n.x·L.x + n.y·L.y` — the
//! LATERAL part of `n·L` only. Dropping `n.z·L.z` makes three things shade
//! to exactly 0: flat ground (`n = (0, 0, 1)`), slopes perpendicular to the
//! light's azimuth, and altitude 90 (`L = (0, 0, 1)`), whereas the full
//! `n·L − L.z` would darken every slope. Direction `down` negates `d`.
//! Highlight coverage is `round(255·clamp(d, 0, 1))`, shadow
//! `round(255·clamp(−d, 0, 1))`, each restricted to the bevel band by a
//! multiply with the shape (inner half → `coverage`, outer half →
//! `inverted`); the inner halves are Interior contributions, the outer
//! halves Below, all of kind `BevelEmboss` with the highlight's and the
//! shadow's own blend, colour and opacity.
//!
//! # Contours (`style_contour`)
//!
//! - The Contour sub-panel (`contour_enabled`) maps the height plane in
//!   place, every pixel, through the contour with its Range, after `soften`
//!   (`BEVEL_BEFORE_SOFTEN` false: the take scored both sides the same, and
//!   only after keeps a lifted ground flat at the plane border).
//! - The Gloss Contour maps the signed shading `d` (`map_gloss`) before it
//!   splits into the highlight and the shadow, inside the row loop that
//!   builds both planes, so it needs no buffer of its own. Its support is
//!   decided ONCE per pixel as the union of the two pre-gloss bytes,
//!   `max(coverage_byte(d), coverage_byte(-d)) >= SUPPORT_MIN`, and that one
//!   test restricts both halves (a gloss may flip a pixel between them);
//!   outside it `d' = 0`, so flat ground never fills the pad. Linear skips
//!   either pass.
//!
//! # Texture (`style_texture`)
//!
//! With `texture_enabled`, the texture's height plane is built ONCE per
//! render, after `height_field` returns (so it never exists during the
//! blurs) and before `shade`: `t` from `texture.fill.raster_sampler(ctx.
//! layer_offset)` at each plane pixel's layer coordinate — the tile's RGBA8
//! raster in every document, never its native samples
//! (`designs/pattern-tiles.md`, decision 2) — masked by the
//! shape's coverage (or the bevel's height, per `TEXTURE_MASK_HEIGHT`). In
//! `shade` its slopes (`texture_slope`, the kernel's stencil and gain) are
//! ADDED to the height's own, and the signed shading is the kernel's law
//! (`style_texture::shade`) instead of the lateral one. Direction `down`
//! inverts the whole relief, the texture's slopes with the bevel's (for the
//! lateral law that is the same as negating `d`). Texture off takes the
//! lateral path below byte for byte. The texture's stencil is never wider
//! than `stencil_half_width`, so `Effect::reach` is unchanged.
//!
//! # Numeric choices
//!
//! - `size == 0` renders nothing: `k = 0` flattens every normal, and a bevel
//!   of no width has nothing to light.
//! - The height field is a u8 plane (the one-blur rule), so a central
//!   difference over ±`s` px resolves `k·∂h/∂x` in steps of
//!   `size / (255 · 2s)`. With `s = 1` a 4 px bevel has ~100 steps across
//!   its ramp's ~0.8 peak, but a 60 px one only ~17 and a 250 px one four —
//!   and the staircase shows as mottling wherever the ramp is nearly flat.
//!   The stencil therefore grows with the size, `s = round(size / 8)`
//!   (at least 1, so sizes below 12 keep the plain central difference the
//!   tests restate): the step stays about 1/50 of the peak slope at every
//!   size. The lip this makes at an inner bevel's cliff (`s` px of steeper
//!   slope where the stencil straddles the edge) reads as a rounded edge.
//! - Exactness at the plane border comes from the pad alone:
//!   `Effect::reach` for a bevel is the two blurs' reach plus the stencil
//!   half-width `s` (`stencil_half_width`, the same function `shade`
//!   uses), so the height field is zero for at least `s + 1` px inside
//!   every border — every read lands on the plane (reads are clamped
//!   anyway, but a clamped read of a non-zero border would be wrong) and
//!   no pixel outside the plane would have had a non-zero derivative. The
//!   stencil is therefore a function of `size` alone, never of where the
//!   shape sits on the plane, which is what lets the cache re-render a
//!   sub-plane of a brush stroke and get the full plane's bytes.
//! - Non-finite inputs (impossible from the parser, which clamps; only a
//!   directly constructed effect can carry them) shade to nothing: NaN
//!   falls through `clamp` and `as u8` to coverage 0, never a panic.
//! - A contribution whose plane is all zero (altitude 90, a slope facing
//!   nowhere) is dropped rather than composited for nothing.
//!
//! Every loop over a plane is Blood's (`blood/style_fx_bevel_emboss.blood`), and so are the numbers; the order of the laws'
//! stages is here, since a box pair's memory, which may fail to be allocated, is lent between two of them.

use crate::blend::BlendMode;
use crate::blood;
use crate::job_control::JobContext;
use crate::pattern_tile::{PatternSampler, Placed};
use crate::style::{BevelDirection, BevelEmboss, BevelStyle, EffectKind};
use crate::style_bevel_chisel::chisel_law_applies;
use crate::style_bevel_smooth::{
    applies, cut_outside_with_job, outside_cut, pair_width, pillow_height, smooth_height_with_job,
    soften_shading_with_job,
};
use crate::style_contour::ContourRecord;
use crate::style_render::{
    slot_color, Contribution, Part, Placement, PlaneColor, RenderContext, Shape,
};

/// This bevel's reach in px for `Effect::reach` (module doc): the law's
/// `smooth_reach` for a Smooth bevel (its style picks the width), the Chisel
/// law's `chisel_law_reach` for its arms; otherwise the height field's own
/// reach (a Chisel's distance clamp,
/// plus Chisel Soft's blur), plus the soften blur and the central
/// difference's stencil half-width, which reads that many neighbours
/// further out.
pub(crate) fn reach(fx: &BevelEmboss) -> u32 {
    let mut out = 0;
    blood::fx_bevel_reach(
        fx.style as u32,
        fx.technique as u32,
        fx.size,
        fx.soften,
        &mut out,
    );
    out
}

/// A bevel's plane, whose first pixel is layer pixel `origin`, and its settings, as Blood takes them
/// (`blood/style_fx_bevel_emboss.blood`'s `Bevel`).
#[repr(C)]
pub(crate) struct BevelRecord {
    w: u32,
    h: u32,
    origin: [i64; 2],
    style: u32,
    technique: u32,
    depth: f32,
    size: f32,
    soften: f32,
    /// The resolved light's, in degrees.
    angle: f32,
    altitude: f32,
    down: u32,
    contoured: u32,
    contour_range: f32,
    texture_depth: f32,
    texture_invert: u32,
}

impl BevelRecord {
    pub(crate) fn of(fx: &BevelEmboss, shape: &Shape, ctx: &RenderContext) -> [Self; 1] {
        [BevelRecord {
            w: shape.w,
            h: shape.h,
            origin: shape.origin.into(),
            style: fx.style as u32,
            technique: fx.technique as u32,
            depth: fx.depth,
            size: fx.size,
            soften: fx.soften,
            angle: fx.resolved_angle(ctx.light),
            altitude: fx.resolved_altitude(ctx.light),
            down: (fx.direction == BevelDirection::Down).into(),
            contoured: fx.contour_enabled.into(),
            contour_range: fx.contour_range,
            texture_depth: fx.texture.depth,
            texture_invert: fx.texture.invert.into(),
        }]
    }
}

/// Renders `fx` over `shape`: up to four contributions — the inner
/// highlight and shadow (Interior) and the outer highlight and shadow
/// (Below), whichever the style has. Nothing at size 0, with both
/// opacities 0, or on an empty plane. Polls `job` before every primitive,
/// inside both blurs and once per ROW of every per-pixel loop (13A-5b-i).
pub(crate) fn render(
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
        let texture = Texture::of(fx, ctx);
        let mut shading = vec![0.0; shape.coverage.len()];
        blood::finished(blood::fx_bevel_height_shade(
            &BevelRecord::of(fx, shape, ctx),
            &[(&fx.contour).into()],
            &shape.coverage,
            texture.level(),
            texture.texels(),
            &mut shading,
            blood::host(&job),
        ))?;
        shading
    };
    let mut highlight = vec![0; shading.len()];
    let mut shadow = vec![0; shading.len()];
    blood::finished(blood::fx_bevel_light_planes(
        &shading,
        w,
        &[(&fx.gloss_contour).into()],
        &mut highlight,
        &mut shadow,
        blood::host(&job),
    ))?;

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

/// The law's signed shading (module doc's Smooth bevels), in order: the
/// height `H`, the contour `c`, the texture (masked by `round(255 · c(H))`),
/// the shading height (`c(H)`, or a Pillow's `c(pillow_height(H))`), the
/// shading at `SMOOTH_GAIN · depth · W` with `W = law_width(style, size)`,
/// the height and texture dropped, then the soften, then the outside cut
/// where `outside_cut` names one. The Chisel law's arm
/// (module doc's Chisel law) takes `H = m_s` from `chisel_law_height`,
/// softens the shading height before the contour instead of the shading, and
/// shades at `facet_gain`. Polls `job` before every primitive and once per
/// ROW.
fn law_shading(
    fx: &BevelEmboss,
    shape: &Shape,
    ctx: &RenderContext,
    job: JobContext<'_>,
) -> Result<Vec<f32>, String> {
    let (w, h) = (shape.w, shape.h);
    let (record, host) = (BevelRecord::of(fx, shape, ctx), blood::host(&job));
    let chisel = chisel_law_applies(fx.style, fx.technique);
    let raw = if chisel {
        let mut m = vec![0.0; shape.coverage.len()];
        blood::finished(blood::fx_bevel_chisel_height(
            &record,
            &shape.coverage,
            &mut m,
            host,
        ))?;
        m
    } else {
        smooth_height_with_job(&shape.coverage, w, h, fx.style, fx.size, job)?
    };
    let contour: [ContourRecord; 1] = [(&fx.contour).into()];
    let mapped = |mut plane: Vec<f32>| -> Result<Vec<f32>, String> {
        blood::finished(blood::fx_bevel_map_height(
            &record, &contour, &mut plane, host,
        ))?;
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
    let mut mask = Vec::new();
    if fx.texture_enabled {
        let source = mask_height.as_deref().unwrap_or(&height);
        mask = vec![0; source.len()];
        blood::finished(blood::fx_bevel_mask(&record, source, &mut mask, host))?;
        drop(mask_height);
    }
    let texture = Texture::of(fx, ctx);
    let mut shading = vec![0.0; height.len()];
    blood::finished(blood::fx_bevel_law_shade(
        &record,
        &height,
        &mask,
        texture.level(),
        texture.texels(),
        &mut shading,
        host,
    ))?;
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

/// A bevel's texture as Blood takes it: its placed level and that level's texels, both nothing where it is off.
struct Texture(Option<(PatternSampler, [Placed; 1])>);

impl Texture {
    fn of(fx: &BevelEmboss, ctx: &RenderContext) -> Self {
        Texture(fx.texture_enabled.then(|| {
            // The raster alone, whatever samples the tile holds (module doc's Texture).
            let sampler = fx.texture.fill.raster_sampler(ctx.layer_offset);
            let placed = sampler.placed();
            (sampler, [placed])
        }))
    }

    fn level(&self) -> &[Placed] {
        self.0.as_ref().map_or(&[], |(_, placed)| placed)
    }

    fn texels(&self) -> &[f32] {
        self.0.as_ref().map_or(&[], |(sampler, _)| {
            sampler.level.premultiplied.as_flattened()
        })
    }
}

/// `plane × band / 255` as one solid contribution tagged `part` (the
/// highlight or the shadow, so a re-stamp can tell them apart), unless it
/// is all zero. Polls `job` before the copy, the multiply and the scan.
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
    let (mut coverage, mut found) = (vec![0; plane.len()], false);
    let host = blood::host(&job);
    blood::finished(blood::fx_bevel_banded(
        plane,
        band,
        &mut coverage,
        &mut found,
        host,
    ))?;
    if !found {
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
