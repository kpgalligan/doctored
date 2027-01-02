//! The host's half of the byte document's regional compositor, whose walk is `blood/composite_region.blood`: what it tells of a resolved tree
//! (`doc_regional_tree`), and what it answers while Blood walks it ([`Region`]).
//!
//! Blood has every sample: the order of a level's units, a clipped run's buffer, a group's, a style's steps and the cursors of a staged render. What stays here is what
//! has an owner in Rust: the resolved tree with its masks' planes, its styles' planes and inks and its adjustments, and the planes a staged render holds
//! (`regional_guide::Holds`, `Source::Staged`). The answers are of whole runs, at most 256 samples of one row, and never of a sample. The drivers
//! (`doc_regional`, `doc_regional_plate`, `doc_regional_guide`) cut the runs, and poll and report between them.

use std::cell::RefCell;

use crate::blood;
use crate::blood_host::{hosted, lent, lent_mut, Hosted};
use crate::composite_style::{self, BAND, INSIDE, OVER};
use crate::doc_evaluation::ByteTransfer;
use crate::doc_regional_style::Styled;
use crate::doc_regional_tree::{ResolvedLevel, ResolvedNode, ResolvedStep, Source};
use crate::regional_guide::{index_in, Holds};
use crate::style::Knockout;
use crate::style_blend_if::{self, RangeRecord};
use crate::style_composite::outer_half;
use crate::style_effects::EffectKind;
use crate::style_knockout::is_grouped_interior;
use crate::style_render::{Contribution, InkDecode, RenderedEffects};

/// One contributing entry. `pixels` is its raster's block, which the layer keeps.
#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct Node {
    pixels: u64,
    rect: [i64; 4],
    opacity: f32,
    blend: i32,
    source: u32,
    flags: u32,
    units: [u32; 2],
    mask: u32,
    style: u32,
}

const PIXELS: u32 = 0;
const ADJUSTMENT: u32 = 1;
const ISOLATED: u32 = 2;
const PASS: u32 = 3;
const STAGED: u32 = 4;

const SHAPED: u32 = 1;
const REACHES: u32 = 2;
const SHALLOW: u32 = 4;

const NONE: u32 = u32::MAX;

/// One unit of a level.
#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct Unit {
    base: u32,
    steps: [u32; 2],
    clip: u32,
}

/// An enabled mask's derived plane, which the tree keeps, and what each of its codes shows.
#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct Mask {
    plane: u64,
    at: [i64; 2],
    codes: [u8; 256],
    past: u32,
}

/// An admitted style.
#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct Style {
    fill: f32,
    knockout: u32,
    flags: u32,
    ranges: [u32; 2],
    effects: [u32; 3],
    window: [i64; 4],
}

const EFFECTS: u32 = 1;
const ROUTED: u32 = 2;
const GROUPED: u32 = 4;
const PACKAGE: u32 = 8;

/// One effect whose plane is the shape's size; `id` is its place among the style's, those below first.
#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct Effect {
    rect: [i64; 4],
    opacity: f32,
    way: u32,
    grouped: u32,
    id: u32,
}

/// `count` consecutive output samples of one row, at canvas pixels from `origin` on along it, `step` apart (`RegionRequest::sample`'s lattice, `step` the
/// preview divisor).
#[derive(Clone, Copy)]
pub(crate) struct Samples {
    pub origin: (i64, i64),
    pub step: i64,
}

impl Samples {
    /// The canvas pixel of sample `i`.
    fn at(self, i: usize) -> (i64, i64) {
        (self.origin.0 + i as i64 * self.step, self.origin.1)
    }
}

/// A resolved tree as Blood is told it, and the answers to what it asks.
pub(crate) struct Region<'a> {
    units: Vec<Unit>,
    steps: Vec<u32>,
    nodes: Vec<Node>,
    masks: Vec<Mask>,
    styles: Vec<Style>,
    ranges: Vec<RangeRecord>,
    effects: Vec<Effect>,
    /// The root level's units.
    root: [u32; 2],
    /// What each of `nodes` was told of.
    told: Vec<&'a ResolvedNode<'a>>,
    transfer: Option<&'a ByteTransfer>,
}

fn flag(on: bool, bit: u32) -> u32 {
    if on {
        bit
    } else {
        0
    }
}

impl<'a> Region<'a> {
    pub(crate) fn of(level: &'a ResolvedLevel<'a>, transfer: Option<&'a ByteTransfer>) -> Self {
        let mut region = Region {
            units: Vec::new(),
            steps: Vec::new(),
            nodes: Vec::new(),
            masks: Vec::new(),
            styles: Vec::new(),
            ranges: Vec::new(),
            effects: Vec::new(),
            root: [0; 2],
            told: Vec::new(),
            transfer,
        };
        region.root = region.level(level);
        region
    }

    /// Tells a level, its groups' own first, so that its units stand together.
    fn level(&mut self, level: &'a ResolvedLevel<'a>) -> [u32; 2] {
        let mut units = Vec::with_capacity(level.units.len());
        for unit in &level.units {
            let base = self.node(&unit.base);
            let steps: Vec<u32> = unit
                .steps
                .iter()
                .map(|step| match step {
                    ResolvedStep::Member(node) => self.node(node),
                    ResolvedStep::ClampOnly => NONE,
                })
                .collect();
            let first = self.steps.len() as u32;
            self.steps.extend(steps);
            units.push(Unit {
                base,
                steps: [first, self.steps.len() as u32],
                clip: unit.clip_run.into(),
            });
        }
        let first = self.units.len() as u32;
        self.units.extend(units);
        [first, self.units.len() as u32]
    }

    fn node(&mut self, node: &'a ResolvedNode<'a>) -> u32 {
        let layer = node.layer();
        let (source, units, rect) = match &node.source {
            Source::Raster | Source::Materialized(_) => (PIXELS, [0; 2], None),
            Source::Adjustment(_) => (ADJUSTMENT, [0; 2], None),
            Source::Isolated(rect, level) => (ISOLATED, self.level(level), Some(*rect)),
            Source::PassThrough(level) => (PASS, self.level(level), None),
            Source::Staged(rect, _) => (STAGED, [0; 2], Some(*rect)),
        };
        let rect = rect.unwrap_or_else(|| {
            let (w, h) = layer.pixels.dimensions();
            let (x, y) = (i64::from(layer.offset.0), i64::from(layer.offset.1));
            (x, y, x + i64::from(w), y + i64::from(h))
        });
        // Only a style at the base of one of the group's own units reads the run as its children began.
        let shallow = matches!(&node.source, Source::PassThrough(level) if level.units.iter().any(
            |unit| unit.base.style.as_ref().is_some_and(|s| s.knockout == Knockout::Shallow)));
        let mask = node.mask.as_ref().map_or(NONE, |(plane, pad)| {
            let p = &layer.mask_properties;
            let codes = std::array::from_fn(|code| p.shown(code as u8));
            self.masks.push(Mask {
                plane: plane.number(),
                at: [
                    i64::from(p.offset.0) - i64::from(*pad),
                    i64::from(p.offset.1) - i64::from(*pad),
                ],
                codes,
                past: p.shown(p.outside_coverage).into(),
            });
            self.masks.len() as u32 - 1
        });
        let style = match &node.style {
            Some(style) => self.style(style, layer.offset),
            None => NONE,
        };
        self.nodes.push(Node {
            pixels: layer.pixels.number(),
            rect: rect.into(),
            opacity: crate::opacity_byte::quantized(layer.opacity),
            blend: node.blend.to_c(),
            source,
            flags: flag(node.shaped, SHAPED)
                | flag(layer.mask_reaches_outside(), REACHES)
                | flag(shallow, SHALLOW),
            units,
            mask,
            style,
        });
        self.told.push(node);
        self.nodes.len() as u32 - 1
    }

    fn style(&mut self, style: &'a Styled, offset: (i32, i32)) -> u32 {
        let from = self.ranges.len() as u32;
        if let Some(blend_if) = &style.blend_if {
            let (ranges, count) = style_blend_if::ranges(blend_if);
            self.ranges.extend_from_slice(&ranges[..count]);
        }
        let first = self.effects.len() as u32;
        let mut inside = first;
        if let Some(planes) = style.planes.as_deref() {
            let shape = &planes.shape;
            for (id, c) in effects(planes).enumerate() {
                if c.coverage.len() != shape.coverage.len() {
                    continue;
                }
                let below = id < planes.below.len();
                inside += u32::from(below);
                let x = i64::from(offset.0) + shape.origin.0 + i64::from(c.shift.0);
                let y = i64::from(offset.1) + shape.origin.1 + i64::from(c.shift.1);
                self.effects.push(Effect {
                    rect: [x, y, x + i64::from(shape.w), y + i64::from(shape.h)],
                    opacity: c.opacity,
                    way: match c.kind {
                        EffectKind::Stroke if !below => BAND,
                        EffectKind::InnerShadow if !below && style.inside_shadow => INSIDE,
                        _ => OVER,
                    },
                    grouped: is_grouped_interior(c.kind).into(),
                    id: id as u32,
                });
            }
        }
        self.styles.push(Style {
            fill: style.fill,
            knockout: match style.knockout {
                Knockout::None => 0,
                Knockout::Shallow => 1,
                Knockout::Deep => 2,
            },
            flags: flag(style.planes.is_some(), EFFECTS)
                | flag(style.routed, ROUTED)
                | flag(style.grouped, GROUPED)
                | flag(style.package, PACKAGE),
            ranges: [from, self.ranges.len() as u32],
            effects: [first, inside, self.effects.len() as u32],
            window: style.window.unwrap_or_default().into(),
        });
        self.styles.len() as u32 - 1
    }

    /// The root level from cursor `from` to cursor `to` (`doc_regional_sample`; each empty for its end) onto the samples `acc`, at `on`. `snapshot` is what
    /// both knockouts show, `None` for nothing; `holds` what a staged render holds.
    pub(crate) fn run(
        &self,
        acc: &mut [[f32; 4]],
        on: Samples,
        (from, to): (&[usize], &[usize]),
        snapshot: Option<&[[f32; 4]]>,
        holds: Option<(&mut Holds, &[u32])>,
    ) -> Result<(), String> {
        let (decode, thresh) = self.transfer.map_or((&[][..], &[][..]), ByteTransfer::lent);
        let cursor = |path: &[usize]| path.iter().map(|&u| u as u32).collect::<Vec<u32>>();
        let (from, to) = (cursor(from), cursor(to));
        let walk = Walk {
            region: self,
            holds: RefCell::new(holds),
        };
        let host = Hosted::new(&walk);
        let answer = blood::region_run(
            acc,
            &self.units,
            &self.steps,
            &self.nodes,
            &self.masks,
            &self.styles,
            &self.ranges,
            &self.effects,
            decode,
            thresh,
            host.context(),
            self.root[0],
            self.root[1],
            &from,
            &to,
            snapshot.unwrap_or_default(),
            on.origin.0,
            on.origin.1,
            on.step,
        );
        host.settle(answer).map(drop)
    }

    /// The whole root level onto the samples `acc`. With D5's Background (`ResolvedLevel::background`) the first unit has no backdrop, and every later one the run
    /// right after it as both.
    pub(crate) fn whole(
        &self,
        acc: &mut [[f32; 4]],
        on: Samples,
        background: bool,
    ) -> Result<(), String> {
        if !background {
            return self.run(acc, on, (&[], &[]), None, None);
        }
        self.run(acc, on, (&[], &[1]), None, None)?;
        let snapshot = acc.to_vec();
        self.run(acc, on, (&[1], &[]), Some(&snapshot), None)
    }

    /// The node told for each of `holds`, in its order.
    pub(crate) fn held(&self, level: &ResolvedLevel<'_>, holds: &Holds) -> Vec<u32> {
        let index = |path: &[usize]| {
            let node = level.node_at(path)?;
            self.told.iter().position(|told| std::ptr::eq(*told, node))
        };
        let of = |held: &crate::regional_guide::Held| index(&held.path).map_or(NONE, |i| i as u32);
        holds.0.iter().map(of).collect()
    }

    fn adjust(&self, node: u32, rgb: &mut [[f32; 3]], at: &[u32], x: i64, y: i64) {
        let node = self.told[node as usize];
        let Source::Adjustment(adjustment) = &node.source else {
            unreachable!("only an adjustment is asked for its colours");
        };
        match &node.guide {
            Some(guide) => guide.adjust(adjustment, rgb, at, (x, y)),
            // A guide is read only where its level is staged; an operator that would read one gets 0 elsewhere, over a buffer with nothing to adjust.
            None if adjustment.guide_radius().is_some() => {
                for (rgb, at) in rgb.iter_mut().zip(at) {
                    *rgb = adjustment.apply_at(*rgb, 0.0, (x + i64::from(*at), y));
                }
            }
            None => adjustment.apply_row(rgb, None, at, 0, (x, y)),
        }
    }

    /// The style, its planes and contribution `id` of a styled node.
    fn effect(&self, node: u32, id: u32) -> (&'a Styled, &'a RenderedEffects, &'a Contribution) {
        let (style, planes) = self.planes(node);
        let c = effects(planes).nth(id as usize);
        (style, planes, c.expect("an effect that was told"))
    }

    fn planes(&self, node: u32) -> (&'a Styled, &'a RenderedEffects) {
        let style = self.told[node as usize].style.as_ref();
        let planes = style.and_then(|s| Some((s, s.planes.as_deref()?)));
        planes.expect("a node told with effects")
    }

    fn shape(&self, node: u32, on: Samples, out: &mut [u8]) {
        let (_, planes) = self.planes(node);
        let offset = self.told[node as usize].layer().offset;
        let shape = &planes.shape;
        for (i, out) in out.iter_mut().enumerate() {
            let (x, y) = on.at(i);
            *out = shape.at(
                x - i64::from(offset.0) - shape.origin.0,
                y - i64::from(offset.1) - shape.origin.1,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn land(
        &self,
        node: u32,
        id: u32,
        way: u32,
        scale: f32,
        on: Samples,
        was: &[[f32; 4]],
        acc: &mut [[f32; 4]],
    ) -> Result<(), String> {
        let (style, planes, c) = self.effect(node, id);
        let offset = self.told[node as usize].layer().offset;
        let outer = (way == BAND).then(|| outer_half(planes, c, style.knockout));
        let place = [
            on.origin.0 - i64::from(offset.0) - planes.shape.origin.0 - i64::from(c.shift.0),
            on.origin.1 - i64::from(offset.1) - planes.shape.origin.1 - i64::from(c.shift.1),
        ];
        composite_style::laid_run(
            acc,
            on,
            place,
            &planes.shape,
            c,
            (&style.inks[id as usize], InkDecode::byte(self.transfer)),
            (way, outer.flatten(), was),
            scale,
            style.occluding_fill,
        )
    }
}

/// A style's contributions in the order of its inks (`Styled::inks`).
fn effects(planes: &RenderedEffects) -> impl Iterator<Item = &Contribution> {
    planes.below.iter().chain(&planes.interior)
}

/// One call's side of the host.
struct Walk<'a, 'r> {
    region: &'a Region<'r>,
    /// A staged render's holds, and the node each is of.
    holds: RefCell<Option<(&'a mut Holds, &'a [u32])>>,
}

// ---- What the walk calls: the services of `composite_region.blood`, each 1, or 0 when it panicked. SAFETY, for all: the context is a `Hosted<Walk>` that
// `Region::run` holds for the call, and Blood lends each slice for the call alone, the mutable one disjoint from the rest.

unsafe fn walk<'a>(context: u64) -> &'a Hosted<'a, Walk<'a, 'a>> {
    unsafe { hosted(context) }
}

fn samples(x: i64, y: i64, step: i64) -> Samples {
    let origin = (x, y);
    Samples { origin, step }
}

#[no_mangle]
extern "C" fn drb_host_region_adjust(
    context: u64,
    node: u32,
    rgb: *mut [f32; 3],
    len: usize,
    at: *const u32,
    count: usize,
    x: i64,
    y: i64,
) -> i32 {
    let (host, rgb, at) = unsafe { (walk(context), lent_mut(rgb, len), lent(at, count)) };
    host.call(|walk| {
        walk.region.adjust(node, rgb, at, x, y);
        Ok(())
    })
}

#[no_mangle]
extern "C" fn drb_host_region_staged(
    context: u64,
    node: u32,
    x: i64,
    y: i64,
    step: i64,
    out: *mut [f32; 4],
    len: usize,
) -> i32 {
    let (host, out) = unsafe { (walk(context), lent_mut(out, len)) };
    host.call(|walk| {
        let Source::Staged(_, staged) = &walk.region.told[node as usize].source else {
            return Err("internal error: not a staged group".into());
        };
        for (i, out) in out.iter_mut().enumerate() {
            *out = staged.at(samples(x, y, step).at(i));
        }
        Ok(())
    })
}

#[no_mangle]
extern "C" fn drb_host_region_held(
    context: u64,
    node: u32,
    x: i64,
    y: i64,
    step: i64,
    out: *mut [f32; 4],
    len: usize,
    found: &mut bool,
) -> i32 {
    let (host, out) = unsafe { (walk(context), lent_mut(out, len)) };
    host.call(|walk| {
        let holds = walk.holds.borrow();
        let hold = holds.as_ref().and_then(|(holds, of)| {
            let i = of.iter().position(|of| *of == node)?;
            Some(&holds.0[i])
        });
        *found = hold.is_some();
        for (i, out) in out.iter_mut().enumerate() {
            if let Some(held) = hold {
                *out = held.plane[index_in(held.region, samples(x, y, step).at(i))];
            }
        }
        Ok(())
    })
}

#[no_mangle]
extern "C" fn drb_host_region_hold(
    context: u64,
    node: u32,
    x: i64,
    y: i64,
    step: i64,
    acc: *const [f32; 4],
    len: usize,
) -> i32 {
    let (host, acc) = unsafe { (walk(context), lent(acc, len)) };
    host.call(|walk| {
        let mut holds = walk.holds.borrow_mut();
        let Some((holds, of)) = holds.as_mut() else {
            return Ok(());
        };
        if let Some(i) = of.iter().position(|of| *of == node) {
            let held = &mut holds.0[i];
            for (i, px) in acc.iter().enumerate() {
                held.plane[index_in(held.region, samples(x, y, step).at(i))] = *px;
            }
        }
        Ok(())
    })
}

#[no_mangle]
extern "C" fn drb_host_region_shape(
    context: u64,
    node: u32,
    x: i64,
    y: i64,
    step: i64,
    out: *mut u8,
    len: usize,
) -> i32 {
    let (host, out) = unsafe { (walk(context), lent_mut(out, len)) };
    host.call(|walk| {
        walk.region.shape(node, samples(x, y, step), out);
        Ok(())
    })
}

#[no_mangle]
extern "C" fn drb_host_region_land(
    context: u64,
    node: u32,
    id: u32,
    way: u32,
    scale: f32,
    x: i64,
    y: i64,
    step: i64,
    was: *const [f32; 4],
    was_len: usize,
    acc: *mut [f32; 4],
    len: usize,
) -> i32 {
    let (host, acc) = unsafe { (walk(context), lent_mut(acc, len)) };
    let was = unsafe { lent(was, was_len) };
    host.call(|walk| {
        let on = samples(x, y, step);
        walk.region.land(node, id, way, scale, on, was, acc)
    })
}
