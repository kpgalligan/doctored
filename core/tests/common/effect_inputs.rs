//! Shapes, scenes and effects for the tests that hold the layer effects' Blood kernels to the Rust they replaced
//! (`blood_style_effects.rs`, `blood_cmyk_rows.rs`).

use doctored_core::blood::probe::blend::BlendMode;
use doctored_core::blood::probe_effects::{typed_coverage_byte, Emitted, Over, Scene};
use doctored_core::style::{
    BevelDirection, BevelEmboss, BevelStyle, BevelTechnique, BevelTexture, ColorOverlay,
    DropShadow, Effect, GlobalLight, GlowFill, GlowSource, GradientOverlay, InnerGlow, InnerShadow,
    OuterGlow, Pattern, PatternFill, PatternOverlay, PatternTile, Satin, Stroke, StrokeFill,
    StrokePosition,
};

use crate::job_oracle::JobContext;
use crate::kernel_parity::size;
use crate::random_bits::{bit, Random, EDGES};
use crate::style_inputs::{contour, coverage, fill, px, share};
use crate::style_shape_oracle::{Contribution, Part, Placement, RenderContext, Shape};
use crate::{
    style_fx_bevel_emboss_oracle as bevel, style_fx_color_overlay_oracle as color_overlay,
    style_fx_drop_shadow_oracle as drop_shadow,
    style_fx_gradient_overlay_oracle as gradient_overlay, style_fx_inner_glow_oracle as inner_glow,
    style_fx_inner_shadow_oracle as inner_shadow, style_fx_outer_glow_oracle as outer_glow,
    style_fx_pattern_overlay_oracle as pattern_overlay, style_fx_satin_oracle as satin,
    style_fx_stroke_oracle as stroke,
};

pub fn modes() -> impl Iterator<Item = BlendMode> {
    (0..).map_while(BlendMode::from_c)
}

/// The depths a shape's coverage comes from.
pub const DEPTHS: [u32; 3] = [8, 16, 32];

/// A layer's coverage at `depth` with its mask: a byte's as it is, a 16-bit or a float alpha's reduced as the typed
/// styles reduce it.
fn layer_coverage(random: &mut Random, size: (u32, u32), depth: u32) -> Vec<u8> {
    let bytes = coverage(random, size);
    let masked = random.below(3) == 0;
    bytes
        .into_iter()
        .map(|byte| {
            let mask = if masked { random.unit() } else { 1.0 };
            match depth {
                8 => (f32::from(byte) * mask).round() as u8,
                16 => {
                    let near = random.below(257) as f32 - 128.0;
                    let code = (f32::from(byte) * 257.0 + near).clamp(0.0, 65535.0);
                    typed_coverage_byte(code, mask)
                }
                _ => typed_coverage_byte(f32::from(byte) / 255.0 * random.unit() * 65535.0, mask),
            }
        })
        .collect()
}

/// A shape of up to `most` pixels each way: the layer's plane with its pad, or a window of it.
pub fn over(random: &mut Random, most: usize, depth: u32) -> Over {
    let (lw, lh) = size(random, most);
    let pad = random.below(14) as u32;
    let layer = layer_coverage(random, (lw, lh), depth);
    let (w, h) = (lw + 2 * pad, lh + 2 * pad);
    let mut plane = vec![0; w as usize * h as usize];
    for y in 0..lh as usize {
        let to = (y + pad as usize) * w as usize + pad as usize;
        let from = y * lw as usize;
        plane[to..to + lw as usize].copy_from_slice(&layer[from..from + lw as usize]);
    }
    let covered = (0..layer.len()).filter(|&i| layer[i] != 0);
    let bounds = covered.fold(None, |found: Option<(i64, i64, i64, i64)>, i| {
        let (x, y) = ((i % lw as usize) as i64, (i / lw as usize) as i64);
        let (x0, y0, x1, y1) = found.unwrap_or((x, y, x + 1, y + 1));
        Some((x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1)))
    });
    let whole = Over {
        layer: (lw, lh),
        size: (w, h),
        origin: (-i64::from(pad), -i64::from(pad)),
        coverage: plane,
        bounds,
    };
    if random.below(4) != 0 {
        return whole;
    }
    let (x0, y0) = (random.below(w as usize), random.below(h as usize));
    let (sw, sh) = (
        1 + random.below(w as usize - x0),
        1 + random.below(h as usize - y0),
    );
    let rows = (y0..y0 + sh).flat_map(|y| {
        let row = y * w as usize + x0;
        whole.coverage[row..row + sw].to_vec()
    });
    Over {
        size: (sw as u32, sh as u32),
        origin: (whole.origin.0 + x0 as i64, whole.origin.1 + y0 as i64),
        coverage: rows.collect(),
        ..whole
    }
}

fn degrees(random: &mut Random) -> f32 {
    match random.below(5) {
        0 => EDGES[random.below(EDGES.len())],
        1 | 2 => random.below(25) as f32 * 15.0 - 180.0,
        _ => random.unit() * 360.0 - 180.0,
    }
}

fn altitude(random: &mut Random) -> f32 {
    match random.below(6) {
        0 => [0.0, 45.0, 90.0][random.below(3)],
        1 => EDGES[random.below(EDGES.len())],
        2 | 3 => random.below(91) as f32,
        _ => random.unit() * 90.0,
    }
}

pub fn scene(random: &mut Random) -> Scene {
    Scene {
        light: GlobalLight {
            angle: degrees(random),
            altitude: altitude(random),
        },
        canvas: (1 + random.below(80) as u32, 1 + random.below(80) as u32),
        offset: (random.below(60) as i32 - 30, random.below(60) as i32 - 30),
    }
}

/// An opacity an effect draws at, or now and then one it does not.
fn opacity(random: &mut Random) -> f32 {
    match random.below(14) {
        0 => EDGES[random.below(EDGES.len())],
        1 => 0.0,
        2..=5 => 1.0,
        _ => random.below(101) as f32 / 100.0,
    }
}

fn distance(random: &mut Random) -> f32 {
    match random.below(8) {
        0 => 0.0,
        1 => [EDGES[random.below(EDGES.len())], 30000.0][random.below(2)],
        2..=4 => random.below(20) as f32,
        _ => random.unit() * 25.0,
    }
}

/// A Noise or a Jitter: none half the time, all, or some.
fn grain(random: &mut Random) -> f32 {
    match random.below(8) {
        0..=3 => 0.0,
        4 => 1.0,
        _ => share(random),
    }
}

pub fn pattern(random: &mut Random) -> PatternFill {
    let (width, height) = size(random, 12);
    let clear = random.below(3) == 0;
    let rgba: Vec<u8> = (0..width * height)
        .flat_map(|_| {
            let mut px = [0; 4].map(|_: u8| random.next() as u8);
            if !clear {
                px[3] |= 0x80;
            }
            px
        })
        .collect();
    let tile = PatternTile {
        width,
        height,
        rgba: rgba.into(),
        samples: None,
    };
    PatternFill {
        pattern: Pattern {
            tile: tile.into(),
            ..Pattern::default()
        },
        angle: [0.0, 0.0, 90.0, random.unit() * 360.0][random.below(4)],
        scale: [1.0, 1.0, 0.5, 0.3, 1.0 + random.unit()][random.below(5)],
        link_with_layer: random.below(2) == 0,
        phase: [random.below(9) as f32 - 4.0, random.unit() * 6.0],
        anchor: None,
    }
}

/// How many kinds [`effect`] makes, in `EffectKind`'s order.
pub const KINDS: usize = 10;

/// An effect of the `kind`th kind, blended by `blend`, every setting at its limits now and then.
pub fn effect(random: &mut Random, kind: usize, blend: BlendMode) -> Effect {
    let enabled = true;
    let opacity = opacity(random);
    let (size, spread) = (px(random, 24.0), share(random));
    let (angle, use_global_light) = (degrees(random), random.below(2) == 0);
    let distance = distance(random);
    let contour_of = contour(random);
    let glow = [GlowFill::Color, GlowFill::Gradient][random.below(2)];
    match kind {
        0 => Effect::DropShadow(DropShadow {
            enabled,
            blend,
            opacity,
            angle,
            use_global_light,
            distance,
            spread,
            size,
            layer_knocks_out: random.below(2) == 0,
            contour: contour_of,
            noise: grain(random),
            ..Default::default()
        }),
        1 => Effect::OuterGlow(OuterGlow {
            enabled,
            blend,
            opacity,
            spread,
            size,
            contour: contour_of,
            range: share(random),
            noise: grain(random),
            fill_type: glow,
            gradient: fill(random, 5),
            jitter: grain(random),
            ..Default::default()
        }),
        2 => Effect::Stroke(Stroke {
            enabled,
            blend,
            opacity,
            size,
            position: [
                StrokePosition::Outside,
                StrokePosition::Inside,
                StrokePosition::Center,
            ][random.below(3)],
            fill_type: [StrokeFill::Color, StrokeFill::Gradient, StrokeFill::Pattern]
                [random.below(3)],
            gradient: fill(random, 5),
            pattern_fill: pattern(random),
            ..Default::default()
        }),
        3 => Effect::PatternOverlay(PatternOverlay {
            enabled,
            blend,
            opacity,
            fill: pattern(random),
        }),
        4 => Effect::GradientOverlay(GradientOverlay {
            enabled,
            blend,
            opacity,
            gradient: fill(random, 6),
        }),
        5 => Effect::ColorOverlay(ColorOverlay {
            enabled,
            blend,
            opacity,
            ..Default::default()
        }),
        6 => Effect::Satin(Satin {
            enabled,
            blend,
            opacity,
            angle,
            distance,
            size,
            invert: random.below(2) == 0,
            contour: contour_of,
            ..Default::default()
        }),
        7 => Effect::InnerGlow(InnerGlow {
            enabled,
            blend,
            opacity,
            choke: spread,
            size: [size, 24.0, 24.5][[0, 0, 0, 1, 2][random.below(5)]],
            source: [GlowSource::Edge, GlowSource::Center][random.below(2)],
            contour: contour_of,
            range: share(random),
            noise: grain(random),
            fill_type: glow,
            gradient: fill(random, 5),
            jitter: grain(random),
            ..Default::default()
        }),
        8 => Effect::InnerShadow(InnerShadow {
            enabled,
            blend,
            opacity,
            angle,
            use_global_light,
            distance,
            choke: spread,
            size,
            contour: contour_of,
            noise: grain(random),
            ..Default::default()
        }),
        _ => Effect::BevelEmboss(BevelEmboss {
            enabled,
            style: [
                BevelStyle::OuterBevel,
                BevelStyle::InnerBevel,
                BevelStyle::Emboss,
                BevelStyle::PillowEmboss,
            ][random.below(4)],
            technique: [
                BevelTechnique::Smooth,
                BevelTechnique::ChiselHard,
                BevelTechnique::ChiselSoft,
            ][random.below(3)],
            depth: match random.below(8) {
                0 => EDGES[random.below(EDGES.len())],
                _ => random.unit() * 4.0,
            },
            direction: [BevelDirection::Up, BevelDirection::Down][random.below(2)],
            size,
            soften: [0.0, px(random, 16.0)][random.below(2)],
            angle,
            use_global_light,
            altitude: altitude(random),
            highlight_blend: blend,
            highlight_opacity: opacity,
            shadow_blend: blend,
            shadow_opacity: self::opacity(random),
            gloss_contour: contour(random),
            contour_enabled: random.below(2) == 0,
            contour: contour_of,
            contour_range: share(random),
            texture_enabled: random.below(2) == 0,
            texture: BevelTexture {
                fill: pattern(random),
                depth: random.unit() * 20.0 - 10.0,
                invert: random.below(2) == 0,
            },
            ..Default::default()
        }),
    }
}

/// The oracle's form of a shape and its scene.
pub fn oracle_of(over: &Over, scene: &Scene) -> (Shape, RenderContext) {
    let shape = Shape {
        lw: over.layer.0,
        lh: over.layer.1,
        w: over.size.0,
        h: over.size.1,
        origin: over.origin,
        coverage: over.coverage.clone(),
        bounds: over.bounds,
    };
    let context = RenderContext {
        light: scene.light,
        canvas: scene.canvas,
        layer_offset: scene.offset,
    };
    (shape, context)
}

/// `effect` by the Rust the kernels replaced.
pub fn rendered(
    effect: &Effect,
    over: &Over,
    scene: &Scene,
    job: JobContext<'_>,
) -> Result<Vec<Contribution>, String> {
    let (shape, context) = oracle_of(over, scene);
    match effect {
        Effect::DropShadow(fx) => drop_shadow::render(fx, &shape, &context, job),
        Effect::InnerShadow(fx) => inner_shadow::render(fx, &shape, &context, job),
        Effect::OuterGlow(fx) => outer_glow::render(fx, &shape, &context, job),
        Effect::InnerGlow(fx) => inner_glow::render(fx, &shape, &context, job),
        Effect::Stroke(fx) => stroke::render(fx, &shape, &context, job),
        Effect::ColorOverlay(fx) => color_overlay::render(fx, &shape, &context, job),
        Effect::GradientOverlay(fx) => gradient_overlay::render(fx, &shape, &context, job),
        Effect::PatternOverlay(fx) => pattern_overlay::render(fx, &shape, &context, job),
        Effect::BevelEmboss(fx) => bevel::render(fx, &shape, &context, job),
        Effect::Satin(fx) => satin::render(fx, &shape, &context, job),
    }
}

/// A contribution as the live side reports it.
pub fn emitted(c: &Contribution, places: &[(i64, i64)]) -> Emitted {
    let solid = matches!(c.color, crate::style_shape_oracle::PlaneColor::Solid);
    let color = |&(x, y): &(i64, i64)| c.color.at(x, y).map(bit);
    Emitted {
        part: match c.part {
            Part::Main => 0,
            Part::Highlight => 1,
            Part::Shadow => 2,
        },
        below: c.placement == Placement::Below,
        coverage: c.coverage.clone(),
        shift: c.shift,
        knocked_out: c.knocked_out_by_shape,
        colors: if solid {
            Vec::new()
        } else {
            places.iter().map(color).collect()
        },
    }
}
