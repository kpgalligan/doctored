//! A styled entry of a byte document's stack as it was composited in Rust (`style_composite.rs`, `style_knockout.rs` and `style_adjustment.rs` before batch
//! 5-B4), for `byte_compositor_oracle`'s walk: the package by strips, the effects below, the pixels or the unit, and the effects inside. The effects' planes
//! and inks are the core's own (`blood_probe_styled`), whose checkpoints are counted where they were rendered.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use doctored_core::blood::probe_styled::{Drawn, Rendered};
use doctored_core::doc::{BlendMode, DrDocument};
use doctored_core::style::{BlendIf, EffectKind, Knockout, LayerStyle};

use crate::blend_fill_oracle::fill_blend_byte;
use crate::blend_oracle::{
    blend_kind, blend_kind_byte, composite_buffer_into, composite_source_into, dissolve_threshold,
    mix_adjusted_rgb, BlendKind,
};
use crate::byte_compositor_oracle::{aligned, layer_into as entry_into, Entry, Op, Pixel, Window};
use crate::clip_unit_oracle::{clip_alpha, clip_pass, unit_fill, ClipStep};
use crate::job_oracle::JobContext;
use crate::opacity_byte_oracle::{composite, joint, quantized};
use crate::style_blend_if_oracle::source_weight;
use crate::style_composite_oracle::mix_premultiplied_planes;
use crate::style_inside_layer_oracle::{inside_layer_applies, inside_layer_weights, shadow_inside};
use crate::style_stroke_distance_oracle::{band_under_layer, inner_half_alpha};

type Rect = (i64, i64, i64, i64);

/// `Drawn`'s planes round an entry's pixels of a size at an offset, under a mask.
type Render = dyn Fn((i32, i32), (u32, u32), &[u8], Option<&[u8]>) -> Rendered;

/// What an entry has of a style.
pub struct Style {
    style: LayerStyle,
    pad: i64,
    shifts: Vec<(i32, i32)>,
    canvas: (u32, u32),
    render: Box<Render>,
    made: RefCell<Option<Rc<Rendered>>>,
    /// Whether a walk took their checkpoints already.
    pub paid: Cell<bool>,
}

impl Style {
    /// Entry `index`'s of `doc`, which outlives it.
    pub fn of(
        doc: &Rc<impl std::ops::Deref<Target = DrDocument> + 'static>,
        index: usize,
    ) -> Option<Rc<Self>> {
        let style = doc.layers[index].style.as_deref()?.clone();
        let (light, canvas) = (doc.global_light, (doc.width, doc.height));
        let doc = Rc::clone(doc);
        Some(Rc::new(Style {
            pad: style.pad().into(),
            shifts: style.shadow_shifts(light),
            canvas,
            render: Box::new(move |offset, size, pixels, mask| {
                doctored_core::blood::probe_styled::rendered(
                    &doc, index, offset, size, pixels, mask,
                )
            }),
            made: RefCell::new(None),
            paid: Cell::new(false),
            style,
        }))
    }

    /// `style_grown`.
    pub fn grown(&self, r: [i64; 4]) -> [i64; 4] {
        let (x0, y0) = (r[0] - self.pad, r[1] - self.pad);
        let (x1, y1) = (r[2] + self.pad, r[3] + self.pad);
        let mut out = [x0, y0, x1, y1];
        for &(dx, dy) in &self.shifts {
            let (dx, dy) = (i64::from(dx), i64::from(dy));
            let (sx0, sy0) = ((x0 + dx).max(0), (y0 + dy).max(0));
            let sx1 = (x1 + dx).min(i64::from(self.canvas.0));
            let sy1 = (y1 + dy).min(i64::from(self.canvas.1));
            if sx1 <= sx0 || sy1 <= sy0 {
                continue;
            }
            out = [
                out[0].min(sx0),
                out[1].min(sy0),
                out[2].max(sx1),
                out[3].max(sy1),
            ];
        }
        out
    }
}

/// `KnockoutBackdrop`.
#[derive(Clone, Copy)]
pub struct Shown<'a> {
    pub shallow: Option<&'a [Pixel]>,
    pub deep: Option<&'a [Pixel]>,
}

impl<'a> Shown<'a> {
    pub const NONE: Self = Shown {
        shallow: None,
        deep: None,
    };

    pub fn both(plane: &'a [Pixel]) -> Self {
        Shown {
            shallow: Some(plane),
            deep: Some(plane),
        }
    }

    /// `backdrop_at`.
    fn at(self, knockout: Knockout, here: Pixel, i: usize) -> Pixel {
        match knockout {
            Knockout::None => return here,
            Knockout::Shallow => self.shallow,
            Knockout::Deep => self.deep,
        }
        .map_or([0.0; 4], |plane| plane[i])
    }
}

fn knockout(entry: &Entry) -> Knockout {
    let style = entry.shown_style();
    style.map_or(Knockout::None, |s| s.style.knockout)
}

pub fn wants_background(stack: &[Entry]) -> bool {
    stack
        .iter()
        .any(|e| e.visible && knockout(e) != Knockout::None)
}

/// `level_wants_shallow`.
pub fn wants_shallow<'a>(mut level: impl Iterator<Item = &'a Entry>) -> bool {
    level.any(|e| e.visible && knockout(e) == Knockout::Shallow)
}

/// `background_entry`, of a document without a mark.
pub fn is_background(stack: &[Entry], canvas: (u32, u32)) -> bool {
    let e = &stack[0];
    e.depth == 0
        && !e.group
        && e.op.is_none()
        && e.visible
        && e.blend == BlendMode::Normal
        && quantized(e.opacity) >= 1.0
        && e.mask.is_none()
        && e.style.is_none()
        && e.offset == (0, 0)
        && e.size == canvas
        && !stack.get(1).is_some_and(|e| e.clipped)
}

/// What a composite of one entry reads.
struct Dressed<'a> {
    entry: &'a Entry,
    group: &'a [Entry],
    mask: Option<Vec<u8>>,
    style: &'a LayerStyle,
    blend_if: Option<BlendIf>,
    rendered: Option<Rc<Rendered>>,
    op: Option<&'a Op>,
}

/// `style_adjustment::shape_layer`.
fn shape_layer(entry: &Entry, canvas: (u32, u32)) -> Entry {
    let (x, y) = (i64::from(entry.offset.0), i64::from(entry.offset.1));
    let (w, h) = (i64::from(entry.size.0), i64::from(entry.size.1));
    let holds_canvas =
        x <= 0 && y <= 0 && x + w >= i64::from(canvas.0) && y + h >= i64::from(canvas.1);
    let own = entry
        .mask
        .as_ref()
        .is_some_and(|mask| holds_canvas || !mask.reaches(entry));
    let (offset, size) = if own {
        (entry.offset, entry.size)
    } else {
        ((0, 0), canvas)
    };
    Entry {
        pixels: [0, 0, 0, 255].repeat((size.0 * size.1) as usize),
        offset,
        size,
        op: None,
        ..entry.clone()
    }
}

/// `composite_styled_into`, and `composite_styled_adjustment_into` of an adjustment whose op reads no guide.
#[allow(clippy::too_many_arguments)]
pub fn layer_into(
    acc: &mut [Pixel],
    on: Window,
    entry: &Entry,
    group: &[Entry],
    style: &Style,
    opacity: f32,
    shown: Shown<'_>,
    job: JobContext,
) -> Result<(), String> {
    let shape = entry.op.as_ref().map(|_| shape_layer(entry, style.canvas));
    let layer = shape.as_ref().unwrap_or(entry);
    let mask = aligned(layer, job)?;
    let rendered = Rc::clone(style.made.borrow_mut().get_or_insert_with(|| {
        Rc::new((style.render)(
            layer.offset,
            layer.size,
            &layer.pixels,
            mask.as_deref(),
        ))
    }));
    // Once a walk: the style keeps its planes.
    let first = !style.paid.replace(true);
    for _ in 0..if first { rendered.checkpoints } else { 0 } {
        job.check()?;
    }
    let dressed = Dressed {
        entry: layer,
        group,
        mask,
        style: &style.style,
        blend_if: style.style.blend_if.filter(|b| !b.is_identity()),
        rendered: rendered.shape().is_some().then_some(rendered),
        op: entry.op.as_ref(),
    };
    if dressed.rendered.is_some() && opacity < 1.0 && layer.blend != BlendMode::Dissolve {
        dressed.package_into(acc, on, opacity, shown, job)
    } else {
        dressed.direct_into(acc, on, opacity, shown, job)
    }
}

/// An effect, and where its plane lies.
struct Plane<'a> {
    size: (i64, i64),
    origin: (i64, i64),
    shape: &'a [u8],
}

impl Plane<'_> {
    fn at(&self, x: i64, y: i64) -> u8 {
        if x < 0 || y < 0 || x >= self.size.0 || y >= self.size.1 {
            return 0;
        }
        self.shape[(y * self.size.0 + x) as usize]
    }

    /// `contribution_alpha`.
    fn alpha(&self, c: &Drawn<'_>, (px, py): (i64, i64), scale: f32, occluding: f32) -> f32 {
        let mut cov = u32::from(c.coverage[(py * self.size.0 + px) as usize]);
        if cov == 0 {
            return 0.0;
        }
        let under = self.at(px + i64::from(c.shift.0), py + i64::from(c.shift.1));
        if c.knocked_out {
            cov = (cov * (255 - u32::from(under)) + 127) / 255;
            if cov == 0 {
                return 0.0;
            }
        }
        let sa = cov as f32 / 255.0 * scale;
        if c.knocked_out && c.kind == EffectKind::DropShadow {
            return band_under_layer(sa, f32::from(under) / 255.0 * occluding);
        }
        if matches!(c.kind, EffectKind::Stroke | EffectKind::OuterGlow) && c.below {
            return band_under_layer(sa, f32::from(self.at(px, py)) / 255.0 * occluding);
        }
        sa
    }
}

/// How a contribution lands.
#[derive(Clone, Copy)]
enum Way<'a> {
    Over,
    /// An inside shadow over what its ring lay on.
    Inside(&'a [Option<Pixel>]),
    /// An inside band in place of what lies under it, beside its stroke's outer half.
    Band(&'a [Option<Pixel>], Option<&'a Drawn<'a>>),
}

/// A unit's footprint.
enum Footprint {
    Shape(Vec<f32>),
    Alphas(Vec<f32>),
}

fn clip(
    buf: &mut [Pixel],
    on: Window,
    by: &Footprint,
    step: ClipStep,
    job: JobContext,
) -> Result<(), String> {
    match by {
        Footprint::Shape(limits) => {
            for (i, px) in buf.iter_mut().enumerate() {
                if i % on.w as usize == 0 {
                    job.check()?;
                }
                px[3] = clip_alpha(px[3], limits[i], step);
            }
        }
        Footprint::Alphas(alphas) => clip_pass(buf, alphas, step),
    }
    Ok(())
}

fn is_grouped(kind: EffectKind) -> bool {
    use EffectKind::*;
    matches!(
        kind,
        PatternOverlay | GradientOverlay | ColorOverlay | Satin | InnerGlow
    )
}

impl Dressed<'_> {
    fn rel(&self, on: Window) -> (i64, i64) {
        let at = self.entry.offset;
        (
            i64::from(at.0) - i64::from(on.origin.0),
            i64::from(at.1) - i64::from(on.origin.1),
        )
    }

    fn plane(&self) -> Option<Plane<'_>> {
        let (size, origin, shape) = self.rendered.as_ref()?.shape()?;
        let size = (i64::from(size.0), i64::from(size.1));
        Some(Plane {
            size,
            origin,
            shape,
        })
    }

    fn effects(&self, below: bool) -> Vec<Drawn<'_>> {
        let all = self.rendered.iter().flat_map(|r| r.effects());
        all.filter(|c| c.below == below).collect()
    }

    /// `affected_window` and `composite_package_into`.
    fn package_into(
        &self,
        acc: &mut [Pixel],
        on: Window,
        opacity: f32,
        shown: Shown<'_>,
        job: JobContext,
    ) -> Result<(), String> {
        let (plane, rel) = (self.plane().unwrap(), self.rel(on));
        let (x, y) = (rel.0 + plane.origin.0, rel.1 + plane.origin.1);
        let below = self.effects(true);
        let reach = |of: &dyn Fn(&Drawn<'_>) -> i32| {
            let at = || below.iter().map(|c| i64::from(of(c)));
            (
                at().min().unwrap_or(0).min(0),
                at().max().unwrap_or(0).max(0),
            )
        };
        let (across, down) = (reach(&|c| c.shift.0), reach(&|c| c.shift.1));
        let (x0, y0) = ((x + across.0).max(0), (y + down.0).max(0));
        let x1 = (x + plane.size.0 + across.1).min(i64::from(on.w));
        let y1 = (y + plane.size.1 + down.1).min(i64::from(on.h));
        if x1 <= x0 || y1 <= y0 {
            return Ok(());
        }
        let width = (x1 - x0) as usize;
        let mut top = y0;
        while top < y1 {
            let rows = (y1 - top).min(256);
            let cut = |plane: &[Pixel]| -> Vec<Pixel> {
                let row = |y: i64| (y * i64::from(on.w) + x0) as usize;
                let rows = (top..top + rows).map(|y| &plane[row(y)..row(y) + width]);
                rows.collect::<Vec<_>>().concat()
            };
            job.check()?;
            for _ in 0..rows {
                job.check()?;
            }
            let mut strip = cut(acc);
            let (shallow, deep) = (shown.shallow.map(cut), shown.deep.map(cut));
            let there = Window {
                w: width as u32,
                h: rows as u32,
                origin: (on.origin.0 + x0 as i32, on.origin.1 + top as i32),
            };
            let windowed = Shown {
                shallow: shallow.as_deref(),
                deep: deep.as_deref(),
            };
            self.direct_into(&mut strip, there, 1.0, windowed, job)?;
            job.check()?;
            for (i, row) in strip.chunks(width).enumerate() {
                job.check()?;
                let at = ((top + i as i64) * i64::from(on.w) + x0) as usize;
                for (out, &px) in acc[at..at + width].iter_mut().zip(row) {
                    *out = mix_premultiplied_planes(*out, px, opacity, true);
                }
            }
            top += rows;
        }
        Ok(())
    }

    /// `occluding_fill`.
    fn occluding(&self) -> f32 {
        let fill = composite(self.style.fill_opacity, false);
        let mode = self.entry.blend;
        if self.op.is_some()
            || self.blend_if.is_some()
            || mode == BlendMode::Dissolve
            || fill <= 0.0
        {
            0.0
        } else if fill_blend_byte(mode, fill, true).is_some() {
            1.0
        } else {
            fill
        }
    }

    /// `BackdropSnapshot::of`: `acc` in the layer and `rect`, `None` elsewhere.
    fn snapshot(
        &self,
        acc: &[Pixel],
        on: Window,
        rect: Rect,
        job: JobContext,
    ) -> Result<Vec<Option<Pixel>>, String> {
        let rel = self.rel(on);
        let (lw, lh) = (i64::from(self.entry.size.0), i64::from(self.entry.size.1));
        let (x0, y0) = (rel.0.max(0).max(rect.0), rel.1.max(0).max(rect.1));
        let x1 = (rel.0 + lw).min(i64::from(on.w)).min(rect.2);
        let y1 = (rel.1 + lh).min(i64::from(on.h)).min(rect.3);
        let mut out = vec![None; acc.len()];
        for y in y0..if x1 > x0 { y1 } else { y0 } {
            job.check()?;
            for x in x0..x1 {
                let i = (y * i64::from(on.w) + x) as usize;
                out[i] = Some(acc[i]);
            }
        }
        Ok(out)
    }

    /// `BandBackdrop::collect`: `value` at the pixels of the accumulator where `keep` holds of the plane's.
    fn collect(
        &self,
        on: Window,
        keep: impl Fn(usize) -> bool,
        value: impl Fn(usize) -> Pixel,
        job: JobContext,
    ) -> Result<Vec<Option<Pixel>>, String> {
        let (plane, rel) = (self.plane().unwrap(), self.rel(on));
        let (x, y) = (rel.0 + plane.origin.0, rel.1 + plane.origin.1);
        let (px0, py0) = ((-x).max(0), (-y).max(0));
        let px1 = (i64::from(on.w) - x).min(plane.size.0);
        let py1 = (i64::from(on.h) - y).min(plane.size.1);
        let mut out = vec![None; (on.w * on.h) as usize];
        for counted in [true, false] {
            for py in py0..py1 {
                job.check()?;
                for px in px0..px1 {
                    if !counted && keep((py * plane.size.0 + px) as usize) {
                        let ai = ((y + py) * i64::from(on.w) + x + px) as usize;
                        out[ai] = Some(value(ai));
                    }
                }
            }
        }
        Ok(out)
    }

    /// `composite_contribution`, `replace_under_band` and `composite_inside_layer`.
    #[allow(clippy::too_many_arguments)]
    fn land(
        &self,
        acc: &mut [Pixel],
        on: Window,
        c: &Drawn<'_>,
        way: Way<'_>,
        opacity: f32,
        occluding: f32,
        job: JobContext,
    ) -> Result<(), String> {
        let scale = c.opacity * opacity;
        let banded = matches!(way, Way::Band(..));
        if scale.is_nan() || scale < 0.0 || scale == 0.0 && !banded {
            return Ok(());
        }
        let (plane, rel) = (self.plane().unwrap(), self.rel(on));
        let x = rel.0 + plane.origin.0 + i64::from(c.shift.0);
        let y = rel.1 + plane.origin.1 + i64::from(c.shift.1);
        let (px0, py0) = ((-x).max(0), (-y).max(0));
        let px1 = (i64::from(on.w) - x).min(plane.size.0);
        let py1 = (i64::from(on.h) - y).min(plane.size.1);
        if px0 >= px1 {
            return Ok(());
        }
        let kind = blend_kind(c.blend);
        for py in py0..py1 {
            job.check()?;
            for px in px0..px1 {
                let (i, ai) = (
                    (py * plane.size.0 + px) as usize,
                    ((y + py) * i64::from(on.w) + x + px) as usize,
                );
                let xy = (
                    x + px + i64::from(on.origin.0),
                    y + py + i64::from(on.origin.1),
                );
                let ink = || c.ink(px + plane.origin.0, py + plane.origin.1);
                match way {
                    Way::Inside(t0) => {
                        let ring = inside_layer_weights(plane.shape[i], c.coverage[i], scale);
                        if let (Some(t0), Some(weights)) = (t0[ai], ring) {
                            shadow_inside(acc, ai, t0, weights, ink(), kind, true, xy);
                            continue;
                        }
                    }
                    Way::Band(b0, outer) => {
                        let (band, cov) = (c.coverage[i], plane.shape[i]);
                        let Some(b0) = b0[ai].filter(|_| band != 0 && cov != 0) else {
                            continue;
                        };
                        let s = (f32::from(band) / f32::from(cov)).min(1.0);
                        // `band_ink_alpha`.
                        let mut sa = f32::from(cov) / 255.0 * scale;
                        if let Some(outer) = outer.filter(|o| o.coverage[i] != 0) {
                            let share = f32::from(outer.coverage[i]) / 255.0 * scale;
                            let landed = plane.alpha(outer, (px, py), scale, occluding);
                            sa = inner_half_alpha(sa, share, landed);
                        }
                        let mut over = [b0];
                        if sa > 0.0 {
                            composite_source_into(&mut over, 0, ink(), sa, kind, xy);
                        }
                        acc[ai] = mix_premultiplied_planes(acc[ai], over[0], s, false);
                        continue;
                    }
                    Way::Over => {}
                }
                let sa = plane.alpha(c, (px, py), scale, occluding);
                if sa > 0.0 {
                    composite_source_into(acc, ai, ink(), sa, kind, xy);
                }
            }
        }
        Ok(())
    }

    /// Each pixel of the layer's own that the window shows: its place in `pixels`, in the accumulator and on the canvas.
    fn each(
        &self,
        on: Window,
        job: JobContext,
        mut with: impl FnMut(usize, usize, (i64, i64)),
    ) -> Result<(), String> {
        let rel = self.rel(on);
        let (lw, lh) = (i64::from(self.entry.size.0), i64::from(self.entry.size.1));
        let (x0, x1) = (rel.0.max(0), (rel.0 + lw).min(i64::from(on.w)));
        for ay in rel.1.max(0)..(rel.1 + lh).min(i64::from(on.h)) {
            job.check()?;
            for ax in x0..x1 {
                with(
                    ((ay - rel.1) * lw + ax - rel.0) as usize,
                    (ay * i64::from(on.w) + ax) as usize,
                    (ax + i64::from(on.origin.0), ay + i64::from(on.origin.1)),
                );
            }
        }
        Ok(())
    }

    fn coverage(&self, li: usize) -> f32 {
        let mask = self.mask.as_ref();
        mask.map_or(1.0, |m| f32::from(m[li]) / 255.0)
    }

    /// `composite_pixels_into`.
    #[allow(clippy::too_many_arguments)]
    fn pixels_into(
        &self,
        acc: &mut [Pixel],
        on: Window,
        pixels: &[u8],
        (fill, mode, opacity): (f32, BlendMode, f32),
        under: &[Option<Pixel>],
        job: JobContext,
    ) -> Result<(), String> {
        let fill = composite(fill, false);
        if fill <= 0.0 || opacity <= 0.0 {
            return Ok(());
        }
        let (kind, special) = (
            blend_kind_byte(mode, true),
            fill_blend_byte(mode, fill, true),
        );
        self.each(on, job, |li, ai, xy| {
            let raw = &pixels[li * 4..li * 4 + 4];
            let cs = [raw[0], raw[1], raw[2]].map(|v| f32::from(v) / 255.0);
            let weight = self.blend_if.as_ref().map_or(1.0, |b| {
                source_weight(b, cs, under.get(ai).copied().flatten().unwrap_or(acc[ai]))
            });
            let alpha = f32::from(raw[3]) / 255.0 * self.coverage(li) * weight;
            if let Some(special) = &special {
                let sa = alpha * opacity;
                if sa > 0.0 {
                    special.composite(&mut acc[ai], &cs, sa);
                }
                return;
            }
            let sa = alpha * joint(fill, opacity, false);
            if sa <= 0.0 {
                return;
            }
            if mode == BlendMode::Normal && acc[ai][3] <= 0.0 {
                acc[ai] = [cs[0], cs[1], cs[2], sa];
                return;
            }
            composite_source_into(acc, ai, cs, sa, kind, xy);
        })
    }

    /// `Adjusted::interior_into`.
    fn interior_into(
        &self,
        acc: &mut [Pixel],
        on: Window,
        opacity: f32,
        under: &[Option<Pixel>],
        members: Option<&[Pixel]>,
        job: JobContext,
    ) -> Result<(), String> {
        let op = self.op.unwrap();
        let fill = quantized(self.style.fill_opacity);
        let scale = if members.is_some() { 1.0 } else { opacity };
        let weight = joint(fill, scale, false);
        let kind = blend_kind_byte(self.entry.blend, true);
        self.each(on, job, |li, ai, xy| {
            let was = acc[ai];
            let mut px = was;
            let mut k = self.coverage(li) * weight;
            if k > 0.0 && px[3] > 0.0 {
                let cb = [px[0], px[1], px[2]];
                let adjusted = op(cb.map(|v| v.clamp(0.0, 1.0)), xy).map(|v| v.clamp(0.0, 1.0));
                if let Some(blend_if) = &self.blend_if {
                    let stored = adjusted.map(|v| (v * 255.0).round() / 255.0);
                    let beneath = under.get(ai).copied().flatten().unwrap_or(was);
                    k *= source_weight(blend_if, stored, beneath);
                }
                if k > 0.0 {
                    match kind {
                        BlendKind::Dissolve => {
                            if dissolve_threshold(xy.0, xy.1) < k {
                                px = [adjusted[0], adjusted[1], adjusted[2], px[3]];
                            }
                        }
                        BlendKind::Separable(f) => {
                            let target = std::array::from_fn(|c| f(cb[c], adjusted[c]));
                            mix_adjusted_rgb(&mut px, target, k);
                        }
                        BlendKind::NonSeparable(f) => {
                            mix_adjusted_rgb(&mut px, f(cb, adjusted), k);
                        }
                    }
                }
            }
            if let Some(members) = members {
                let src = members[ai];
                if src[3] > 0.0 {
                    let mut one = [px];
                    let cs = [src[0], src[1], src[2]];
                    composite_source_into(&mut one, 0, cs, src[3], kind, xy);
                    px = one[0];
                }
                if opacity < 1.0 {
                    px = mix_premultiplied_planes(was, px, opacity, true);
                }
            }
            acc[ai] = px;
        })
    }

    /// `Adjusted::interior_layer`: the shape with `acc` adjusted and stored for its pixels.
    fn framed(&self, acc: &[Pixel], on: Window, job: JobContext) -> Result<Vec<u8>, String> {
        let op = self.op.unwrap();
        let mut out = vec![0; self.entry.pixels.len()];
        self.each(on, job, |li, ai, xy| {
            let px = acc[ai];
            if px[3] <= 0.0 {
                return;
            }
            let cb = [px[0], px[1], px[2]].map(|v| v.clamp(0.0, 1.0));
            let adjusted = op(cb, xy);
            let all = [adjusted[0], adjusted[1], adjusted[2], px[3]];
            let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            out[li * 4..li * 4 + 4].copy_from_slice(&all.map(byte));
        })?;
        // `LayerRaster::with_rect_with_job`: once a tile the rectangle touches.
        let rel = self.rel(on);
        let tiles = |rel: i64, size: u32, window: u32| {
            let (from, to) = ((-rel).max(0), (i64::from(window) - rel).min(size.into()));
            if to > from {
                (to - 1) / 256 - from / 256 + 1
            } else {
                0
            }
        };
        let (w, h) = self.entry.size;
        for _ in 0..tiles(rel.0, w, on.w) * tiles(rel.1, h, on.h) {
            job.check()?;
        }
        Ok(out)
    }

    /// The members' footprint: the effects' shape, or the layer's own, `Shape::of_layer`'s.
    fn footprint(&self, on: Window, pixels: &[u8], job: JobContext) -> Result<Footprint, String> {
        let rel = self.rel(on);
        let each = |at: &dyn Fn(i64, i64) -> u8| {
            let pixel = |i: i64| (i % i64::from(on.w), i / i64::from(on.w));
            let all = (0..i64::from(on.w) * i64::from(on.h)).map(pixel);
            Footprint::Shape(all.map(|(x, y)| f32::from(at(x, y)) / 255.0).collect())
        };
        if let Some(plane) = self.plane() {
            return Ok(each(&|x, y| {
                plane.at(x - rel.0 - plane.origin.0, y - rel.1 - plane.origin.1)
            }));
        }
        let (w, h) = self.entry.size;
        for _ in 0..h {
            job.check()?;
        }
        let shape: Vec<u8> = (0..(w * h) as usize)
            .map(|li| {
                let alpha = pixels[li * 4 + 3];
                let mask = self.mask.as_ref().map(|m| f32::from(m[li]));
                mask.map_or(alpha, |m| (f32::from(alpha) * m / 255.0).round() as u8)
            })
            .collect();
        let plane = Plane {
            size: (w.into(), h.into()),
            origin: (0, 0),
            shape: &shape,
        };
        Ok(each(&|x, y| plane.at(x - rel.0, y - rel.1)))
    }

    /// The member loop a styled base and a routed one share.
    fn members_into(
        &self,
        buf: &mut [Pixel],
        on: Window,
        by: &Footprint,
        job: JobContext,
    ) -> Result<(), String> {
        if !self.group.iter().any(|l| l.visible) {
            return Ok(());
        }
        clip(buf, on, by, ClipStep::Open, job)?;
        let alone = buf.to_vec();
        for member in self.group.iter().filter(|l| l.visible) {
            job.check()?;
            entry_into(buf, on, member, Shown::both(&alone), job)?;
            clip(buf, on, by, ClipStep::Settle, job)?;
        }
        clip(buf, on, by, ClipStep::Close, job)
    }

    /// `composite_direct_into`.
    fn direct_into(
        &self,
        acc: &mut [Pixel],
        on: Window,
        opacity: f32,
        shown: Shown<'_>,
        job: JobContext,
    ) -> Result<(), String> {
        let (below, inside) = (self.effects(true), self.effects(false));
        let knockout = self.style.knockout;
        let grouped =
            self.style.blend_interior_as_group && inside.iter().any(|c| is_grouped(c.kind));
        let routed = knockout != Knockout::None || grouped;
        let all = (i64::MIN, i64::MIN, i64::MAX, i64::MAX);
        let rect = if !self.group.is_empty() || routed {
            Some(all)
        } else {
            self.plane().and_then(|plane| {
                let rel = self.rel(on);
                let lands = below.iter().map(|c| {
                    let x = rel.0 + plane.origin.0 + i64::from(c.shift.0);
                    let y = rel.1 + plane.origin.1 + i64::from(c.shift.1);
                    (x, y, x + plane.size.0, y + plane.size.1)
                });
                lands.reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
            })
        };
        let under = match rect.filter(|_| self.blend_if.is_some()) {
            Some(rect) => self.snapshot(acc, on, rect, job)?,
            None => Vec::new(),
        };
        let occluding = self.occluding();
        for c in &below {
            job.check()?;
            self.land(acc, on, c, Way::Over, opacity, occluding, job)?;
        }
        let of = |kind: EffectKind| inside.iter().filter(move |c| c.kind == kind);
        let bands: Vec<&Drawn<'_>> = of(EffectKind::Stroke).collect();
        let b0 = if bands.is_empty() {
            Vec::new()
        } else {
            let keep = |i: usize| bands.iter().any(|b| b.coverage[i] != 0);
            self.collect(on, keep, |ai| shown.at(knockout, acc[ai], ai), job)?
        };
        let shadows: Vec<&Drawn<'_>> = of(EffectKind::InnerShadow).collect();
        let ringed =
            !shadows.is_empty() && inside_layer_applies(self.entry.blend, self.op.is_some());
        let t0 = if ringed {
            let shape = self.plane().unwrap().shape;
            let keep = |i: usize| {
                let partial = shape[i] != 0 && shape[i] != 255;
                partial && shadows.iter().any(|c| c.coverage[i] != 0)
            };
            self.collect(on, keep, |ai| acc[ai], job)?
        } else {
            Vec::new()
        };
        job.check()?;
        if routed {
            self.unit_into(acc, on, opacity, shown, &under, &inside, grouped, job)?;
        } else if self.group.is_empty() {
            match self.op {
                Some(_) => self.interior_into(acc, on, opacity, &under, None, job)?,
                None => {
                    let how = (self.style.fill_opacity, self.entry.blend, opacity);
                    self.pixels_into(acc, on, &self.entry.pixels, how, &under, job)?;
                }
            }
        } else {
            let mut buf = vec![[0.0; 4]; acc.len()];
            let opened = self.group.iter().any(|l| l.visible);
            let (fill_in, fill_out) = unit_fill(composite(self.style.fill_opacity, false), opened);
            let pixels = &self.entry.pixels;
            if self.op.is_none() {
                let how = (fill_in, BlendMode::Normal, 1.0);
                self.pixels_into(&mut buf, on, pixels, how, &under, job)?;
            }
            let by = self.footprint(on, pixels, job)?;
            self.members_into(&mut buf, on, &by, job)?;
            job.check()?;
            if self.op.is_some() {
                self.interior_into(acc, on, opacity, &under, Some(&buf), job)?;
            } else {
                let kind = blend_kind_byte(self.entry.blend, true);
                let by = joint(fill_out, opacity, false);
                composite_buffer_into(acc, &buf, on.w, on.h, on.origin, kind, by, || job.check())?;
            }
        }
        for c in inside.iter().filter(|c| !(grouped && is_grouped(c.kind))) {
            job.check()?;
            let way = match c.kind {
                EffectKind::Stroke => {
                    let same =
                        |o: &&Drawn<'_>| o.kind == EffectKind::Stroke && o.instance == c.instance;
                    let outer = below.iter().find(same);
                    Way::Band(&b0, outer.filter(|_| knockout == Knockout::None))
                }
                EffectKind::InnerShadow if ringed => Way::Inside(&t0),
                _ => Way::Over,
            };
            self.land(acc, on, c, way, opacity, occluding, job)?;
        }
        Ok(())
    }

    /// `composite_interior_unit_into`.
    #[allow(clippy::too_many_arguments)]
    fn unit_into(
        &self,
        acc: &mut [Pixel],
        on: Window,
        opacity: f32,
        shown: Shown<'_>,
        under: &[Option<Pixel>],
        inside: &[Drawn<'_>],
        grouped: bool,
        job: JobContext,
    ) -> Result<(), String> {
        let framed = self.op.map(|_| self.framed(acc, on, job)).transpose()?;
        let pixels = framed.as_deref().unwrap_or(&self.entry.pixels);
        let opened = self.group.iter().any(|l| l.visible);
        let (fill_in, fill_out) = unit_fill(
            quantized(self.style.fill_opacity),
            grouped || self.op.is_none() && opened,
        );
        job.check()?;
        job.check()?;
        let mut unit = vec![[0.0; 4]; acc.len()];
        let how = (fill_in, BlendMode::Normal, 1.0);
        self.pixels_into(&mut unit, on, pixels, how, under, job)?;
        if opened {
            let by = self.footprint(on, pixels, job)?;
            self.members_into(&mut unit, on, &by, job)?;
        }
        if grouped {
            let alphas: Vec<f32> = unit.iter().map(|px| px[3]).collect();
            for c in inside.iter().filter(|c| is_grouped(c.kind)) {
                job.check()?;
                self.land(&mut unit, on, c, Way::Over, 1.0, 0.0, job)?;
                for (px, &a) in unit.iter_mut().zip(&alphas) {
                    px[3] = a;
                }
            }
        }
        let (knockout, kind) = (self.style.knockout, blend_kind_byte(self.entry.blend, true));
        self.each(on, job, |li, ai, xy| {
            let s = f32::from(pixels[li * 4 + 3]) / 255.0 * self.coverage(li);
            if s <= 0.0 {
                return;
            }
            let u = unit[ai];
            let q = (fill_out * (u[3] / s).min(1.0)).clamp(0.0, 1.0);
            let mut k = [shown.at(knockout, acc[ai], ai)];
            if q > 0.0 {
                composite_source_into(&mut k, 0, [u[0], u[1], u[2]], q, kind, xy);
            }
            acc[ai] = mix_premultiplied_planes(acc[ai], k[0], s * opacity, true);
        })
    }
}
