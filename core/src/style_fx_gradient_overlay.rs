//! Gradient overlay (Layer Style > Gradient Overlay): the shape
//! filled with a gradient ABOVE the pixels, composited with the effect's OWN
//! blend mode and opacity — never the layer's ("Blend Interior Effects as
//! Group" is off by default), so a Multiply text layer with a
//! Normal gradient overlay shows the gradient itself.
//!
//! # The gradient box
//!
//! The gradient is evaluated by `style_gradient::GradientSampler` (`t`,
//! `color_with`; the opacity `gradient_color`) — the ONE gradient
//! implementation, shared with the stroke's gradient fill —
//! over the box `style_gradient::gradient_box` gives in LAYER coordinates.
//! With `align_with_layer` (the default) the box is the bounding box of the
//! layer's non-transparent pixels (`Shape::bounds` — the mask left out, so
//! masking part of the shape away never makes the gradient jump), never the
//! pixel buffer's rect: a new, shape-tool or brush-painted layer is a
//! canvas-sized buffer whose content is a small region, and the gradient
//! spans the content, ignoring transparent pixels. A Move
//! drag keeps the gradient
//! attached to the layer, which is also why the rendered plane can be
//! cached per layer. Without it the box is the CANVAS rect,
//! `(-offset.x, -offset.y, canvas.w, canvas.h)` — the document's canvas,
//! not the projection window, so Merge Down bakes what the projection
//! showed. A canvas-aligned gradient therefore changes with the layer's
//! position and the canvas size, which is exactly what the render cache
//! keys on for such styles (`LayerStyle::needs_canvas_alignment`) — a Move
//! drag or a Canvas Size edit re-renders it, and nothing else does.
//!
//! # Sampling
//!
//! Every pixel is handed to the sampler at its CENTRE, `(x + 0.5, y + 0.5)`.
//! Diamond reads it there; Linear, Angle, Reflected and Radial read the
//! pixel's top-left corner, the sample point measured in Photoshop
//! (`style_gradient`'s module doc), so a 0° linear gradient across an
//! `n`-pixel box hits `t = i / n` at column `i`. The stop opacity multiplies
//! the shape coverage, `round(coverage × a)`, so a transparent stop lets the
//! pixels show through and an anti-aliased edge keeps its own alpha; the colour is
//! a [`PlaneColor::Gradient`] the compositor evaluates per pixel (storing
//! it per pixel would cost 12 bytes per plane pixel in every cache entry).
//! The Interior invariant `coverage <= shape.coverage` holds per pixel
//! because `a <= 1`.
//!
//! Only the layer rect of the plane (`Shape::layer_rect`) is visited: the
//! padding is 0 coverage by construction (`Shape::of_layer`), and with a
//! large drop shadow beside the overlay the padding can be most of the
//! plane. Nothing is rendered at opacity 0 (the parser clamps, but the check
//! is cheap and keeps the module total on every input), over a shape with
//! no coverage (an empty layer carrying a pasted style would otherwise pay
//! a per-pixel gradient evaluation every frame), or with no stops (the
//! parser requires at least two; a direct construction with none has
//! nothing to draw).
//!
//! The coverage is Blood's (`blood/style_fx_gradient_overlay.blood`).

use crate::blood;
use crate::job_control::JobContext;
use crate::style::{EffectKind, GradientOverlay};
use crate::style_gradient::{gradient_box, GradientSampler, Stop};
use crate::style_plane_ops::is_clear;
use crate::style_render::{Contribution, Part, Placement, PlaneColor, RenderContext, Shape};

/// An effect's plane as Blood takes it: its size, the layer pixel its first pixel is, and the part `(x0, y0, x1, y1)` of it
/// a loop visits, end exclusive.
#[repr(C)]
pub(crate) struct Visited {
    w: u32,
    h: u32,
    origin: [i64; 2],
    rect: [u32; 4],
}

impl Visited {
    pub(crate) fn new(shape: &Shape, rect: (u32, u32, u32, u32)) -> [Self; 1] {
        [Visited {
            w: shape.w,
            h: shape.h,
            origin: shape.origin.into(),
            rect: rect.into(),
        }]
    }
}

/// Renders `fx` over `shape`: one Interior contribution (kind
/// GradientOverlay, gradient colour, coverage = shape coverage × stop
/// opacity, the effect's blend and opacity, no shift, no knock-out). Empty
/// at opacity 0, over a shape with no coverage, or with no stops. Polls
/// `job` before the all-zero scan and the loop and once per ROW of the
/// per-pixel loop (13A-5b-i).
pub(crate) fn render(
    fx: &GradientOverlay,
    shape: &Shape,
    ctx: &RenderContext,
    job: JobContext<'_>,
) -> Result<Vec<Contribution>, String> {
    if fx.skipped_by_settings() {
        return Ok(Vec::new());
    }
    job.check()?;
    if is_clear(&shape.coverage) {
        return Ok(Vec::new());
    }
    let (bx, by, bw, bh) = gradient_box(&fx.gradient, shape, ctx);
    let sampler = GradientSampler::new(&fx.gradient, bx, by, bw, bh);
    let mut coverage = vec![0u8; shape.coverage.len()];
    blood::finished(blood::fx_gradient_overlay(
        &shape.coverage,
        &Visited::new(shape, shape.layer_rect()),
        &sampler.numbers(),
        sampler.field(),
        &Stop::authored(&fx.gradient),
        &mut coverage,
        blood::host(&job),
    ))?;
    Ok(vec![Contribution {
        kind: EffectKind::GradientOverlay,
        part: Part::Main,
        coverage,
        color: PlaneColor::Gradient(sampler),
        blend: fx.blend,
        opacity: fx.opacity,
        placement: Placement::Interior,
        shift: (0, 0),
        knocked_out_by_shape: false,
        instance: 0,
    }])
}
