//! The byte document's compositor as it was in Rust (`doc.rs`, `doc_group.rs` before batch 5-5a): the level walk, clip units,
//! isolated and pass-through groups, masks, pointwise adjustments and the encode, over `blend_oracle`'s kernels; a styled entry is `styled_compositor_oracle`'s. It reads a stack through [`Entry`], so a
//! test says what each layer is, and counts checkpoints with `job_oracle`.

use crate::blend_oracle::{
    blend_kind_byte, composite_buffer_into, composite_source_into, dissolve_threshold,
    gate_source_into, mix_adjusted_rgb, BlendKind,
};
use crate::clip_unit_oracle::{clip_pass, ClipStep};
use crate::job_oracle::JobContext;
use crate::opacity_byte_oracle::quantized;
use crate::styled_compositor_oracle::{self as styled, Shown, Style};
use doctored_core::doc::BlendMode;

pub type Pixel = [f32; 4];
pub type Color = [f32; 3];
pub const CANCELLED: &str = "operation cancelled";
const MAX_GROUP_DEPTH: u16 = 10;

/// A mask as a layer keeps it, unfeathered: the feather is `doc_mask`'s and did not move.
#[derive(Clone)]
pub struct Mask {
    pub offset: (i32, i32),
    pub size: (u32, u32),
    pub coverage: Vec<u8>,
    pub density: f32,
    pub outside: u8,
}

impl Mask {
    fn at(&self, x: i64, y: i64) -> u8 {
        let mx = x - i64::from(self.offset.0);
        let my = y - i64::from(self.offset.1);
        let (w, h) = (i64::from(self.size.0), i64::from(self.size.1));
        let inside = mx >= 0 && my >= 0 && mx < w && my < h;
        let coverage = if inside {
            self.coverage[(my * w + mx) as usize]
        } else {
            self.outside
        };
        let c = f32::from(coverage);
        let dense = if self.density == 1.0 {
            c.clamp(0.0, 255.0)
        } else {
            (255.0 - self.density * (255.0 - c)).clamp(0.0, 255.0)
        };
        dense.round() as u8
    }

    /// The plane over a rectangle; `job` is asked a row where the plane isn't the raw one.
    fn over(&self, at: (i32, i32), size: (u32, u32), job: JobContext) -> Result<Vec<u8>, String> {
        if self.density == 1.0 && self.offset == at && self.size == size {
            return Ok(self.coverage.clone());
        }
        let mut out = Vec::new();
        for y in 0..i64::from(size.1) {
            job.check()?;
            for x in 0..i64::from(size.0) {
                out.push(self.at(i64::from(at.0) + x, i64::from(at.1) + y));
            }
        }
        Ok(out)
    }

    pub fn reaches(&self, layer: &Entry) -> bool {
        let end = |at: i32, size: u32| i64::from(at) + i64::from(size);
        self.outside == 255
            || self.offset.0 < layer.offset.0
            || self.offset.1 < layer.offset.1
            || end(self.offset.0, self.size.0) > end(layer.offset.0, layer.size.0)
            || end(self.offset.1, self.size.1) > end(layer.offset.1, layer.size.1)
    }
}

/// An adjustment of one encoded colour at a canvas pixel.
pub type Op = std::rc::Rc<dyn Fn(Color, (i64, i64)) -> Color>;

#[derive(Clone)]
pub struct Entry {
    pub size: (u32, u32),
    pub pixels: Vec<u8>,
    pub offset: (i32, i32),
    pub opacity: f32,
    pub blend: BlendMode,
    pub visible: bool,
    pub clipped: bool,
    pub group: bool,
    pub depth: u16,
    /// An enabled mask.
    pub mask: Option<Mask>,
    pub op: Option<Op>,
    pub style: Option<std::rc::Rc<Style>>,
    /// A group whose description parses as an adjustment renders no style, until it is itself rendered as a layer.
    pub mute: bool,
    /// Whether a layer's aligned mask was derived before, which the live side keeps.
    pub aligned: std::cell::RefCell<Option<Vec<u8>>>,
}

impl Entry {
    pub fn shown_style(&self) -> Option<&Style> {
        self.style.as_deref().filter(|_| !self.mute)
    }
}

/// An accumulator: its size and the canvas pixel its first is.
#[derive(Clone, Copy)]
pub struct Window {
    pub w: u32,
    pub h: u32,
    pub origin: (i32, i32),
}

pub struct Budget {
    pub limit: u64,
    pub used: std::cell::Cell<u64>,
}

impl Budget {
    fn charge(&self, pixels: u64) -> Result<(), String> {
        let used = self.used.get() + pixels;
        if used > self.limit {
            return Err(format!("rendering exceeds the group buffer budget ({} pixels); hide or simplify nested groups, or save as Doctored (.doctored) to preserve the document", self.limit));
        }
        self.used.set(used);
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct Unit {
    start: usize,
    idx: usize,
}

fn units(stack: &[Entry], range: std::ops::Range<usize>, depth: u16) -> Vec<Unit> {
    let (mut out, mut start) = (Vec::new(), range.start);
    for i in range {
        if stack[i].depth == depth {
            out.push(Unit { start, idx: i });
            start = i + 1;
        }
    }
    out
}

pub fn aligned(layer: &Entry, job: JobContext) -> Result<Option<Vec<u8>>, String> {
    let Some(mask) = &layer.mask else {
        return Ok(None);
    };
    if let Some(plane) = &*layer.aligned.borrow() {
        return Ok(Some(plane.clone()));
    }
    let plane = mask.over(layer.offset, layer.size, job)?;
    layer.aligned.replace(Some(plane.clone()));
    Ok(Some(plane))
}

pub fn layer_into(
    acc: &mut [Pixel],
    on: Window,
    layer: &Entry,
    shown: Shown<'_>,
    job: JobContext,
) -> Result<(), String> {
    job.check()?;
    let opacity = quantized(layer.opacity);
    if opacity <= 0.0 {
        return Ok(());
    }
    if let Some(style) = &layer.style {
        return styled::layer_into(acc, on, layer, &[], style, opacity, shown, job);
    }
    let kind = blend_kind_byte(layer.blend, true);
    if let Some(op) = &layer.op {
        return adjustment_into(acc, on, layer, op, opacity, kind, job);
    }
    let mask = aligned(layer, job)?;
    let (lw, lh) = (i64::from(layer.size.0), i64::from(layer.size.1));
    let rel_x = i64::from(layer.offset.0) - i64::from(on.origin.0);
    let rel_y = i64::from(layer.offset.1) - i64::from(on.origin.1);
    let (x0, y0) = (rel_x.max(0), rel_y.max(0));
    let x1 = (rel_x + lw).min(i64::from(on.w));
    let y1 = (rel_y + lh).min(i64::from(on.h));
    for ay in y0..y1 {
        job.check()?;
        for ax in x0..x1 {
            let li = ((ay - rel_y) * lw + ax - rel_x) as usize;
            let coverage = mask.as_ref().map_or(1.0, |m| f32::from(m[li]) / 255.0);
            let raw = &layer.pixels[li * 4..li * 4 + 4];
            let sa = f32::from(raw[3]) / 255.0 * coverage * opacity;
            if sa <= 0.0 {
                continue;
            }
            let cs = [raw[0], raw[1], raw[2]].map(|v| f32::from(v) / 255.0);
            let ai = (ay * i64::from(on.w) + ax) as usize;
            let xy = (ax + i64::from(on.origin.0), ay + i64::from(on.origin.1));
            composite_source_into(acc, ai, cs, sa, kind, xy);
        }
    }
    Ok(())
}

fn adjustment_into(
    acc: &mut [Pixel],
    on: Window,
    layer: &Entry,
    op: &Op,
    opacity: f32,
    kind: BlendKind,
    job: JobContext,
) -> Result<(), String> {
    let mask = aligned(layer, job)?;
    let (lw, lh) = (i64::from(layer.size.0), i64::from(layer.size.1));
    let rel_x = i64::from(layer.offset.0) - i64::from(on.origin.0);
    let rel_y = i64::from(layer.offset.1) - i64::from(on.origin.1);
    let past =
        rel_x > 0 || rel_y > 0 || rel_x + lw < i64::from(on.w) || rel_y + lh < i64::from(on.h);
    let beyond = layer.mask.as_ref().filter(|m| m.reaches(layer) && past);
    for ay in 0..i64::from(on.h) {
        job.check()?;
        let ly = ay - rel_y;
        for ax in 0..i64::from(on.w) {
            let lx = ax - rel_x;
            let inside = lx >= 0 && ly >= 0 && lx < lw && ly < lh;
            let xy = (ax + i64::from(on.origin.0), ay + i64::from(on.origin.1));
            let coverage = match (&mask, beyond) {
                (Some(m), _) if inside => f32::from(m[(ly * lw + lx) as usize]) / 255.0,
                (Some(_), Some(mask)) => f32::from(mask.at(xy.0, xy.1)) / 255.0,
                (Some(_), None) => continue,
                (None, _) => 1.0,
            };
            let k = coverage * opacity;
            let px = &mut acc[(ay * i64::from(on.w) + ax) as usize];
            if k <= 0.0 || px[3] <= 0.0 {
                continue;
            }
            let cb = [px[0], px[1], px[2]];
            let adjusted = op(cb.map(|v| v.clamp(0.0, 1.0)), xy).map(|v| v.clamp(0.0, 1.0));
            let target = match kind {
                BlendKind::Dissolve => {
                    if dissolve_threshold(xy.0, xy.1) < k {
                        *px = [adjusted[0], adjusted[1], adjusted[2], px[3]];
                    }
                    continue;
                }
                BlendKind::Separable(f) => std::array::from_fn(|c| f(cb[c], adjusted[c])),
                BlendKind::NonSeparable(f) => f(cb, adjusted),
            };
            mix_adjusted_rgb(px, target, k);
        }
    }
    Ok(())
}

fn clip_group_into(
    acc: &mut [Pixel],
    on: Window,
    base: &Entry,
    group: &[Entry],
    shown: Shown<'_>,
    job: JobContext,
) -> Result<(), String> {
    if group.is_empty() {
        return layer_into(acc, on, base, shown, job);
    }
    let opacity = quantized(base.opacity);
    if opacity <= 0.0 {
        return Ok(());
    }
    if let Some(style) = &base.style {
        return styled::layer_into(acc, on, base, group, style, opacity, shown, job);
    }
    job.check()?;
    let mut buf = vec![[0.0f32; 4]; acc.len()];
    let full = Entry {
        opacity: 1.0,
        blend: BlendMode::Normal,
        ..base.clone()
    };
    layer_into(&mut buf, on, &full, Shown::NONE, job)?;
    base.aligned.replace(full.aligned.take());
    let base_alpha: Vec<f32> = buf.iter().map(|px| px[3]).collect();
    clip_pass(&mut buf, &base_alpha, ClipStep::Open);
    let alone = buf.clone();
    for layer in group.iter().filter(|l| l.visible) {
        job.check()?;
        layer_into(&mut buf, on, layer, Shown::both(&alone), job)?;
        clip_pass(&mut buf, &base_alpha, ClipStep::Settle);
    }
    clip_pass(&mut buf, &base_alpha, ClipStep::Close);
    job.check()?;
    let kind = blend_kind_byte(base.blend, true);
    composite_buffer_into(acc, &buf, on.w, on.h, on.origin, kind, opacity, || {
        job.check()
    })
}

/// The canvas rectangle a group's visible leaves reach.
fn extent(stack: &[Entry], u: Unit) -> Option<[i64; 4]> {
    let mut out: Option<[i64; 4]> = None;
    for unit in units(stack, u.start..u.idx, stack[u.idx].depth + 1) {
        let entry = &stack[unit.idx];
        if !entry.visible {
            continue;
        }
        let grown = |rect: [i64; 4]| entry.shown_style().map_or(rect, |style| style.grown(rect));
        let rect = if entry.group {
            extent(stack, unit).map(grown)
        } else if entry.op.is_none() {
            let (x, y) = (i64::from(entry.offset.0), i64::from(entry.offset.1));
            let (w, h) = (i64::from(entry.size.0), i64::from(entry.size.1));
            Some(grown([x, y, x + w, y + h]))
        } else {
            let (x, y) = (i64::from(entry.offset.0), i64::from(entry.offset.1));
            Some([
                x,
                y,
                x + i64::from(entry.size.0),
                y + i64::from(entry.size.1),
            ])
        };
        let Some(r) = rect else { continue };
        out = Some(out.map_or(r, |o| {
            [
                o[0].min(r[0]),
                o[1].min(r[1]),
                o[2].max(r[2]),
                o[3].max(r[3]),
            ]
        }));
    }
    out
}

fn rendered_group(
    stack: &[Entry],
    u: Unit,
    clip: Window,
    depth: u16,
    budget: &Budget,
    job: JobContext,
) -> Result<Option<Entry>, String> {
    let entry = &stack[u.idx];
    if depth >= MAX_GROUP_DEPTH {
        return Err("rendering exceeds the group nesting limit".into());
    }
    let Some(e) = extent(stack, u) else {
        return Ok(None);
    };
    job.check()?;
    let (cx, cy) = (i64::from(clip.origin.0), i64::from(clip.origin.1));
    let (x0, y0) = (e[0].max(cx), e[1].max(cy));
    let (x1, y1) = (
        e[2].min(cx + i64::from(clip.w)),
        e[3].min(cy + i64::from(clip.h)),
    );
    if x1 <= x0 || y1 <= y0 {
        return Ok(None);
    }
    let (w, h) = ((x1 - x0) as u32, (y1 - y0) as u32);
    let pixels = u64::from(w) * u64::from(h);
    budget.charge(pixels)?;
    let mut buf = vec![[0.0f32; 4]; pixels as usize];
    job.check()?;
    let on = Window {
        w,
        h,
        origin: (x0 as i32, y0 as i32),
    };
    let children = units(stack, u.start..u.idx, entry.depth + 1);
    let none = Shown::NONE;
    level_into(&mut buf, on, stack, &children, none, depth + 1, budget, job)?;
    job.check()?;
    let quantized = encode(&buf, w, job)?;
    budget.used.set(budget.used.get() - pixels);
    let plane = entry.mask.as_ref();
    let plane = plane.map(|m| m.over(on.origin, (w, h), job)).transpose()?;
    Ok(Some(Entry {
        size: (w, h),
        pixels: quantized,
        offset: on.origin,
        blend: if entry.blend == BlendMode::PassThrough {
            BlendMode::Normal
        } else {
            entry.blend
        },
        group: false,
        mute: false,
        mask: plane.map(|coverage| Mask {
            offset: on.origin,
            size: (w, h),
            coverage,
            density: 1.0,
            outside: 0,
        }),
        op: None,
        aligned: Default::default(),
        ..entry.clone()
    }))
}

#[allow(clippy::too_many_arguments)]
fn level_into(
    acc: &mut [Pixel],
    on: Window,
    stack: &[Entry],
    level: &[Unit],
    shown: Shown<'_>,
    depth: u16,
    budget: &Budget,
    job: JobContext,
) -> Result<(), String> {
    // `adjust_calibrated::validate_context_with_job`, of a profile every adjustment evaluates in.
    job.check()?;
    if depth > MAX_GROUP_DEPTH {
        return Err("rendering exceeds the group nesting limit".into());
    }
    let mut i = 0;
    while i < level.len() {
        job.check()?;
        let entry = &stack[level[i].idx];
        let mut end = i + 1;
        if !entry.clipped {
            while end < level.len() && stack[level[end].idx].clipped {
                end += 1;
            }
        }
        if entry.visible {
            let members = &level[i + 1..end];
            unit_into(
                acc,
                on,
                stack,
                level[i],
                members,
                entry.clipped,
                shown,
                depth,
                budget,
                job,
            )?;
        }
        i = end;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn unit_into(
    acc: &mut [Pixel],
    on: Window,
    stack: &[Entry],
    unit: Unit,
    members: &[Unit],
    baseless: bool,
    shown: Shown<'_>,
    depth: u16,
    budget: &Budget,
    job: JobContext,
) -> Result<(), String> {
    let entry = &stack[unit.idx];
    let isolated = entry.blend != BlendMode::PassThrough
        || entry.shown_style().is_some()
        || (entry.clipped && !baseless)
        || members.iter().any(|m| stack[m.idx].visible);
    if entry.group && !isolated {
        let children = units(stack, unit.start..unit.idx, entry.depth + 1);
        let opacity = quantized(entry.opacity);
        let mask = entry.mask.as_ref();
        let mask = mask
            .map(|m| m.over(on.origin, (on.w, on.h), job))
            .transpose()?;
        let of_level = children.iter().map(|u| &stack[u.idx]);
        let wants_shallow = styled::wants_shallow(of_level);
        if opacity >= 1.0 && mask.is_none() {
            if !wants_shallow {
                return level_into(acc, on, stack, &children, shown, depth + 1, budget, job);
            }
            let pixels = acc.len() as u64;
            budget.charge(pixels)?;
            let snapshot = acc.to_vec();
            let inner = Shown {
                shallow: Some(&snapshot),
                deep: shown.deep,
            };
            level_into(acc, on, stack, &children, inner, depth + 1, budget, job)?;
            budget.used.set(budget.used.get() - pixels);
            return Ok(());
        }
        if opacity <= 0.0 {
            return Ok(());
        }
        budget.charge(acc.len() as u64)?;
        job.check()?;
        let mut buf = acc.to_vec();
        let inner = Shown {
            shallow: if wants_shallow {
                Some(&*acc)
            } else {
                shown.shallow
            },
            deep: shown.deep,
        };
        level_into(
            &mut buf,
            on,
            stack,
            &children,
            inner,
            depth + 1,
            budget,
            job,
        )?;
        for (i, out) in acc.iter_mut().enumerate() {
            if i % on.w as usize == 0 {
                job.check()?;
            }
            let coverage = mask.as_ref().map_or(1.0, |m| f32::from(m[i]) / 255.0);
            gate_source_into(out, buf[i], coverage * opacity);
        }
        budget.used.set(budget.used.get() - acc.len() as u64);
        return Ok(());
    }
    job.check()?;
    let base = if entry.group {
        match rendered_group(stack, unit, on, depth, budget, job)? {
            Some(made) => made,
            None => return Ok(()),
        }
    } else {
        entry.clone()
    };
    let mut resolved = Vec::new();
    for &m in members {
        job.check()?;
        let member = &stack[m.idx];
        let made = if member.group && member.visible {
            rendered_group(stack, m, on, depth, budget, job)?
        } else {
            (!member.group).then(|| member.clone())
        };
        resolved.push(made.unwrap_or_else(|| Entry {
            visible: false,
            ..member.clone()
        }));
    }
    job.check()?;
    clip_group_into(acc, on, &base, &resolved, shown, job)?;
    // The live side keeps an aligned mask with the layer.
    let kept = |made: &Entry, of: &Entry| {
        if !of.group {
            of.aligned.replace(made.aligned.take());
        }
    };
    kept(&base, entry);
    for (made, m) in resolved.iter().zip(members) {
        kept(made, &stack[m.idx]);
    }
    Ok(())
}

fn encode(acc: &[Pixel], w: u32, job: JobContext) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(acc.len() * 4);
    for row in acc.chunks(w as usize) {
        job.check()?;
        for px in row {
            out.extend(px.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8));
        }
    }
    Ok(out)
}

/// `DrDocument::flattened_cut_with_job`: the accumulator, and the bytes it is stored as.
pub fn flattened(
    (w, h): (u32, u32),
    stack: &[Entry],
    budget: &Budget,
    job: JobContext,
) -> Result<(Vec<Pixel>, Vec<u8>), String> {
    // `DrJobControl::begin`'s, then `validate_context_with_job`'s.
    job.check()?;
    job.check()?;
    let mut acc = vec![[0.0f32; 4]; (w * h) as usize];
    let on = Window {
        w,
        h,
        origin: (0, 0),
    };
    let level = units(stack, 0..stack.len(), 0);
    if styled::wants_background(stack) && styled::is_background(stack, (w, h)) {
        level_into(
            &mut acc,
            on,
            stack,
            &level[..1],
            Shown::NONE,
            0,
            budget,
            job,
        )?;
        budget.charge(acc.len() as u64)?;
        let ground = acc.to_vec();
        let shown = Shown::both(&ground);
        level_into(&mut acc, on, stack, &level[1..], shown, 0, budget, job)?;
    } else {
        level_into(&mut acc, on, stack, &level, Shown::NONE, 0, budget, job)?;
    }
    let bytes = encode(&acc, w, job)?;
    Ok((acc, bytes))
}
