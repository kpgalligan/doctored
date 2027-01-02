//! The host's half of the byte document's compositor, whose walk is `blood/composite_walk.blood`: what it tells of a stack ([`Entry`]), and what it
//! answers while Blood walks it ([`Walk`]).
//!
//! Blood has the order of a stack: its levels, clip runs and groups, and every pixel of a plain layer, an adjustment's coverage, a mask, a gate and the
//! encode; where each accumulator lies and what its knockouts show; and a styled layer's whole composite (`blood/style_walk.blood`). What stays here is what
//! has an owner in Rust: the accumulators an isolated group, a gated one, a clip unit and a style take and the budget
//! they are charged to (`doc_group::RenderBudget`), the derived mask planes and their cache (`doc_mask`), the adjustment a layer's meta
//! parses as, and a style's planes and inks (`style_composite`, `style_adjustment`).
//!
//! A buffer made midway is filled by a walk of its own, or lent to one, started from the callback that made it, so it is charged, allocated and dropped where
//! the Rust walk did all three. The answers are of whole rows or whole entries, never of a pixel, and no checkpoint is added or moved by them.

use std::borrow::Cow;
use std::cell::RefCell;
use std::ops::Range;

use crate::adjust::Adjustment;
use crate::adjust_guide::GuidePlane;
use crate::blood;
use crate::blood_host::Hosted;
use crate::doc::{GrayRaster, Layer, LayerKind};
use crate::doc_evaluation::{encoded_view, ByteTransfer};
use crate::doc_group::{self, GroupCharge, RenderBudget, Unit, MAX_GROUP_DEPTH};
use crate::style::Knockout;
use crate::style_composite::{composite_styled_into, CompositeEnv, Cut, Run};
use crate::style_knockout::KnockoutBackdrop;

/// One layer as the walk reads it. `pixels` is its raster's block, which the layer keeps.
#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct Entry {
    pub pixels: u64,
    pub facts: Facts,
}

/// What of a layer decides how it composites.
#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct Facts {
    pub offset: [i32; 2],
    pub opacity: f32,
    pub blend: i32,
    pub depth: u32,
    pub flags: u32,
}

pub(crate) const VISIBLE: u32 = 1;
const SHOWN: u32 = 2;
pub(crate) const CLIPPED: u32 = 4;
pub(crate) const GROUP: u32 = 8;
const MASKED: u32 = 16;
const META: u32 = 32;
const STYLED: u32 = 64;
// Past what a layer's block has of its own (`doc_block`), which keeps these two as they are.
const SHALLOW_KNOCKOUT: u32 = 2048;
const DEEP_KNOCKOUT: u32 = 4096;

const AS_PIXELS: u32 = 0;
const AS_ADJUSTMENT: u32 = 1;
const AS_STYLED: u32 = 2;

impl Entry {
    /// `cut`: a retouch plate leaves the layer out (`Cut`), whatever its own flag says.
    pub(crate) fn of(layer: &Layer, cut: bool) -> Self {
        let group = layer.kind == LayerKind::Group;
        let styled = if group {
            layer.renders_style().is_some()
        } else {
            layer.style.is_some()
        };
        let flag = |on: bool, bit: u32| if on { bit } else { 0 };
        Entry {
            pixels: layer.pixels.number(),
            facts: Facts {
                offset: layer.offset.into(),
                opacity: layer.opacity,
                blend: layer.blend.to_c(),
                depth: layer.depth.into(),
                flags: flag(layer.visible, VISIBLE)
                    | flag(layer.visible && !cut, SHOWN)
                    | flag(layer.clipped, CLIPPED)
                    | flag(group, GROUP)
                    | flag(layer.mask_enabled && layer.mask.is_some(), MASKED)
                    // A GROUP's meta is the host's alone: the core never interprets it, so a group whose blob happened
                    // to parse as an adjustment cannot silently become an adjustment layer.
                    | flag(!group && layer.meta.is_some(), META)
                    | flag(styled, STYLED)
                    | knockout(layer),
            },
        }
    }

    /// One record a layer, in the stack's order.
    pub(crate) fn all(layers: &[Layer], cut: Cut<'_>) -> Vec<Entry> {
        let of = |(i, layer)| Entry::of(layer, cut.excludes(i));
        layers.iter().enumerate().map(of).collect()
    }
}

/// The layer's own knockout, none when it renders no style (a styled ADJUSTMENT's included: `Layer::renders_any_style`).
pub(crate) fn knockout(layer: &Layer) -> u32 {
    let asked = match layer.style.as_deref().map(|style| style.knockout) {
        None | Some(Knockout::None) => return 0,
        Some(Knockout::Shallow) => SHALLOW_KNOCKOUT,
        Some(Knockout::Deep) => DEEP_KNOCKOUT,
    };
    if layer.renders_any_style().is_some() {
        asked
    } else {
        0
    }
}

/// An accumulator's size and the canvas pixel its first pixel is.
#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(crate) struct Window {
    pub w: u32,
    pub h: u32,
    pub origin: [i32; 2],
}

impl Window {
    pub(crate) fn new(w: u32, h: u32, origin: (i32, i32)) -> Self {
        let origin = origin.into();
        Window { w, h, origin }
    }

    /// Its canvas rectangle, as `doc_group` clips a group by it.
    fn rect(self) -> (i32, i32, u32, u32) {
        (self.origin[0], self.origin[1], self.w, self.h)
    }
}

/// A stack beside what Blood is told of it.
#[derive(Clone, Copy)]
pub(crate) struct Stack<'a> {
    pub layers: &'a [Layer],
    pub entries: &'a [Entry],
}

/// The layers rendered of a unit's groups, each under its group's index.
pub(crate) type Rendered = RefCell<Vec<(usize, Layer)>>;

/// One walk's side of the host.
pub(crate) struct Walk<'a> {
    stack: Stack<'a>,
    pub(crate) env: CompositeEnv<'a>,
    budget: &'a RenderBudget,
    rendered: &'a Rendered,
    /// The adjustment the walk is at, and its guide over the accumulator if it reads one.
    op: RefCell<Option<(Cow<'a, Adjustment>, Option<GuidePlane>)>>,
    /// The mask plane last asked for, which the walk reads in place.
    mask: RefCell<Option<GrayRaster>>,
    /// The derived plane a mask's pixels past its layer's rectangle come from, its pad and the layer's index.
    beyond: RefCell<Option<(GrayRaster, u32, usize)>>,
    /// A styled adjustment's shape with the pixels its unit composites.
    framed: RefCell<Option<Layer>>,
    /// What the walk itself was charged, until it ends.
    charges: RefCell<Vec<GroupCharge<'a>>>,
}

fn tables(transfer: Option<&ByteTransfer>) -> (&[f32], &[f32]) {
    transfer.map_or((&[], &[]), ByteTransfer::lent)
}

impl<'a> Walk<'a> {
    fn new(
        stack: Stack<'a>,
        env: CompositeEnv<'a>,
        budget: &'a RenderBudget,
        rendered: &'a Rendered,
    ) -> Self {
        Walk {
            stack,
            env,
            budget,
            rendered,
            op: RefCell::new(None),
            mask: RefCell::new(None),
            beyond: RefCell::new(None),
            framed: RefCell::new(None),
            charges: RefCell::new(Vec::new()),
        }
    }

    /// A walk over the one layer `shape` that holds `adjustment` and its guide over `acc`, for a styled one (`style_adjustment`).
    pub(crate) fn holding(
        adjustment: &'a Adjustment,
        shape: &'a Layer,
        acc: &[[f32; 4]],
        on: Window,
        env: CompositeEnv<'a>,
        budget: &'a RenderBudget,
        rendered: &'a Rendered,
    ) -> Result<Self, String> {
        let stack = Stack {
            layers: std::slice::from_ref(shape),
            entries: &[],
        };
        let walk = Walk::new(stack, env, budget, rendered);
        walk.op.replace(Some((Cow::Borrowed(adjustment), None)));
        walk.guide(acc, on)?;
        Ok(walk)
    }

    pub(crate) fn entries(&self) -> &'a [Entry] {
        self.stack.entries
    }

    /// Runs `kernel(context, decode, thresholds, job)` with this walk as its host.
    pub(crate) fn run(
        &self,
        kernel: impl FnOnce(u64, &[f32], &[f32], u64) -> i32,
    ) -> Result<(), String> {
        let (decode, thresh) = tables(self.env.transfer);
        let host = Hosted::new(self);
        let answer = kernel(host.context(), decode, thresh, blood::host(&self.env.job));
        host.settle(answer).map(drop)
    }

    /// `read` of entry `index` as it composites: a group as the layer rendered of it.
    pub(crate) fn layer<T>(&self, index: usize, read: impl FnOnce(&Layer) -> T) -> T {
        let rendered = self.rendered.borrow();
        let made = rendered.iter().find(|(i, _)| *i == index);
        read(made.map_or(&self.stack.layers[index], |(_, layer)| layer))
    }

    pub(crate) fn begin(&self, nest: u16) -> Result<(), String> {
        let (layers, env) = (self.stack.layers, self.env);
        crate::adjust_calibrated::validate_context_with_job(layers, env.profile, env.job)?;
        if nest > MAX_GROUP_DEPTH {
            return Err("rendering exceeds the group nesting limit".into());
        }
        Ok(())
    }

    /// A merge's `B0` CAPTURE (`style_knockout_merge`): the level of the unit it is for begins in `on`.
    pub(crate) fn offer(&self, on: Window, shown: KnockoutBackdrop<'_>) -> Result<(), String> {
        match self.env.capture {
            Some(capture) => capture.offer(shown, on, self.budget),
            None => Ok(()),
        }
    }

    pub(crate) fn charge(&self, pixels: u64) -> Result<(), String> {
        let charge = self.budget.charge(pixels)?;
        self.charges.borrow_mut().push(charge);
        Ok(())
    }

    /// Whether the walk composites the children itself; the rest is `doc_group::composite_pass`.
    pub(crate) fn pass(
        &self,
        acc: &mut [[f32; 4]],
        on: Window,
        unit: Unit,
        nest: u16,
        knockout: KnockoutBackdrop<'_>,
    ) -> Result<bool, String> {
        let env = CompositeEnv {
            knockout,
            ..self.env
        };
        doc_group::composite_pass(acc, on, self.stack, unit, env, nest, self.budget)
    }

    pub(crate) fn render(&self, on: Window, unit: Unit, nest: u16) -> Result<bool, String> {
        let layer =
            doc_group::rendered_group(self.stack, unit, self.env, on.rect(), nest, self.budget)?;
        let found = layer.is_some();
        let kept = layer.map(|layer| (unit.idx, layer));
        self.rendered.borrow_mut().extend(kept);
        Ok(found)
    }

    pub(crate) fn done(&self) {
        self.rendered.borrow_mut().clear();
        self.forget();
    }

    /// Drops what the last entry asked for.
    fn forget(&self) {
        self.op.take();
        self.mask.take();
        self.beyond.take();
    }

    pub(crate) fn dress(&self, index: usize, styled: bool) -> u32 {
        self.forget();
        self.layer(index, |layer| {
            let op = Some(layer)
                .filter(|layer| layer.kind != LayerKind::Group)
                .and_then(|layer| layer.meta.as_deref())
                .and_then(Adjustment::from_meta)
                .and_then(|op| op.in_profile(self.env.profile).ok());
            if let Some(op) = op {
                self.op.replace(Some((Cow::Owned(op), None)));
                // A STYLED adjustment (its style or Blend If) goes through the styled path, its mask over the canvas the shape.
                return if styled { AS_STYLED } else { AS_ADJUSTMENT };
            }
            if styled && layer.renders_style().is_some() {
                AS_STYLED
            } else {
                AS_PIXELS
            }
        })
    }

    /// Entry `base`, styled, and the run clipped to it: what it takes of Rust is dressed here (`style_composite`), and Blood composites it.
    pub(crate) fn styled(
        &self,
        acc: &mut [[f32; 4]],
        on: Window,
        run: Run,
        opacity: f32,
        shown: KnockoutBackdrop<'_>,
    ) -> Result<(), String> {
        let op = self.op.take();
        self.forget();
        self.layer(run.base, |layer| {
            let Some(style) = layer.style.as_deref() else {
                return Err("internal error: a styled entry without its style".into());
            };
            match &op {
                Some((op, _)) => crate::style_adjustment::composite_styled_adjustment_into(
                    acc, on, self, run, layer, op, style, opacity, shown,
                ),
                None => {
                    composite_styled_into(acc, on, self, run, layer, style, opacity, shown, None)
                }
            }
        })
    }

    /// The buffers of a clip group over an unstyled base (`blood/composite_walk.blood`'s `clip_unit`). `knocks`: a member that shows has a knockout, and only then
    /// is the base alone kept.
    pub(crate) fn unit(
        &self,
        acc: &mut [[f32; 4]],
        on: Window,
        run: Run,
        opacity: f32,
    ) -> Result<(), String> {
        let mut buf = vec![[0.0f32; 4]; acc.len()];
        let mut alone = vec![[0.0f32; 4]; if run.knocks() { acc.len() } else { 0 }];
        let mut footprint = vec![0.0f32; acc.len()];
        self.run(|context, decode, thresh, job| {
            blood::composite_clip_unit(
                acc,
                &mut buf,
                &mut alone,
                &mut footprint,
                self.stack.entries,
                &[on],
                decode,
                thresh,
                context,
                job,
                run.base,
                run.end,
                opacity,
            )
        })
    }

    /// The aligned plane of an enabled mask, which stays this walk's until the next is asked for; 0 for none.
    pub(crate) fn mask(&self, index: usize) -> Result<u64, String> {
        self.mask.take();
        let job = self.env.job.checkpoints_only();
        let plane = self.layer(index, |layer| layer.active_mask_with_job(job))?;
        let number = plane.as_ref().map_or(0, GrayRaster::number);
        self.mask.replace(plane);
        Ok(number)
    }

    /// Whether an adjustment's mask is read past its layer's rectangle: where it can show there and the window reaches there. The
    /// derived plane those pixels read is made then.
    pub(crate) fn reaches(&self, on: Window, index: usize) -> Result<bool, String> {
        let beyond = self.layer(index, |layer| {
            let Some(raw) = layer.mask.as_ref().filter(|_| layer.mask_reaches_outside()) else {
                return Ok(None);
            };
            let (at, (w, h)) = (layer.offset, layer.pixels.dimensions());
            let past = |at: i32, size: u32, from: i32, window: u32| {
                let rel = i64::from(at) - i64::from(from);
                rel > 0 || rel + i64::from(size) < i64::from(window)
            };
            if !past(at.0, w, on.origin[0], on.w) && !past(at.1, h, on.origin[1], on.h) {
                return Ok(None);
            }
            let job = self.env.job.checkpoints_only();
            layer.mask_properties.derived_with_job(raw, job).map(Some)
        })?;
        let found = beyond.is_some();
        self.beyond
            .replace(beyond.map(|(plane, pad)| (plane, pad, index)));
        Ok(found)
    }

    pub(crate) fn outside(&self, x: i64, y: i64, out: &mut [u8]) -> Result<(), String> {
        let beyond = self.beyond.borrow();
        let Some((plane, pad, index)) = beyond.as_ref() else {
            return Err("internal error: no plane past the mask's rectangle".into());
        };
        self.layer(*index, |layer| {
            for (x, out) in (x..).zip(out) {
                *out = layer.effective_coverage_at(plane, *pad, x, y);
            }
        });
        Ok(())
    }

    /// A SPATIAL adjustment (Shadows/Highlights) weights its lift by a large-radius ALPHA-WEIGHTED blur of the backdrop's luma. The plane is
    /// built ONCE here, from the accumulator, and read a row at a time by [`Self::adjust`]; every other op has none and pays nothing. Under
    /// `linear_light` the guide reads the backdrop re-encoded, as the kernel does (`doc_evaluation::encoded_view`).
    pub(crate) fn guide(&self, acc: &[[f32; 4]], on: Window) -> Result<(), String> {
        let mut op = self.op.borrow_mut();
        let Some((op, guide)) = op.as_mut() else {
            return Err("internal error: no adjustment to guide".into());
        };
        let transfer = self.env.transfer;
        *guide = op.guide_with_job(
            on.w,
            on.h,
            &|i| encoded_view(acc[i], transfer),
            self.env.job.checkpoints_only(),
        )?;
        Ok(())
    }

    /// `at` and `y` are in the window the guide was made over, `on`.
    pub(crate) fn adjust(
        &self,
        on: Window,
        rgb: &mut [[f32; 3]],
        at: &[u32],
        y: u32,
    ) -> Result<(), String> {
        let op = self.op.borrow();
        let Some((op, guide)) = op.as_ref() else {
            return Err("internal error: no adjustment to apply".into());
        };
        let origin = on.origin.map(i64::from);
        op.apply_row(
            rgb,
            guide.as_ref(),
            at,
            y,
            (origin[0], origin[1] + i64::from(y)),
        );
        Ok(())
    }

    /// The raster of a styled adjustment's frame (`style_adjustment::framed`), which stays this walk's.
    pub(crate) fn framed(&self, on: Window, over: Window, acc: &[[f32; 4]]) -> Result<u64, String> {
        let shape = &self.stack.layers[0];
        let made = crate::style_adjustment::framed(self, acc, (on, over), shape)?;
        let number = made.pixels.number();
        self.framed.replace(Some(made));
        Ok(number)
    }
}

// ------------------------------------------------------------ what the core calls --

/// The entries `range` of `stack`, the level at `depth`, onto `acc`, `nest` levels down.
#[allow(clippy::too_many_arguments)]
pub(crate) fn level_into(
    acc: &mut [[f32; 4]],
    on: Window,
    stack: Stack<'_>,
    range: Range<usize>,
    depth: u16,
    env: CompositeEnv<'_>,
    nest: u16,
    budget: &RenderBudget,
) -> Result<(), String> {
    let rendered = Rendered::default();
    let (from, to) = (range.start, range.end);
    let (capture, (shallow, deep)) = (env.captured(), env.knockout.lent());
    let walk = Walk::new(stack, env, budget, &rendered);
    walk.run(|context, decode, thresh, job| {
        blood::composite_level(
            acc,
            stack.entries,
            &[on],
            decode,
            thresh,
            context,
            job,
            capture,
            shallow,
            deep,
            from,
            to,
            depth.into(),
            nest.into(),
        )
    })
}

/// The document's own top-level composite (`blood/composite_walk.blood`'s `projection`) of the stack `layers`; `background`: entry 0 is the Background and a
/// knockout asks for it.
pub(crate) fn projection_into(
    acc: &mut [[f32; 4]],
    on: Window,
    layers: &[Layer],
    background: bool,
    env: CompositeEnv<'_>,
    budget: &RenderBudget,
) -> Result<(), String> {
    let (rendered, entries) = (Rendered::default(), Entry::all(layers, env.cut));
    let stack = Stack {
        layers,
        entries: &entries,
    };
    // The walk charges it once it is filled.
    let mut ground = vec![[0.0f32; 4]; if background { acc.len() } else { 0 }];
    let (capture, (shallow, deep)) = (env.captured(), env.knockout.lent());
    let walk = Walk::new(stack, env, budget, &rendered);
    walk.run(|context, decode, thresh, job| {
        blood::composite_projection(
            acc,
            &mut ground,
            stack.entries,
            &[on],
            decode,
            thresh,
            context,
            job,
            capture,
            shallow,
            deep,
        )
    })
}

/// One layer, pixels of its own, onto `acc`.
pub(crate) fn layer_into(
    acc: &mut [[f32; 4]],
    on: Window,
    layer: &Layer,
    env: CompositeEnv<'_>,
) -> Result<(), String> {
    let (rendered, budget) = (Rendered::default(), RenderBudget::new(0));
    let (shallow, deep) = env.knockout.lent();
    let entries = [Entry::of(layer, false)];
    let stack = Stack {
        layers: std::slice::from_ref(layer),
        entries: &entries,
    };
    let walk = Walk::new(stack, env, &budget, &rendered);
    walk.run(|context, decode, thresh, job| {
        blood::composite_entry(
            acc,
            stack.entries,
            &[on],
            decode,
            thresh,
            context,
            job,
            shallow,
            deep,
        )
    })
}

/// `member`, a layer clipped to `base`, and `base` as one unit onto `acc`. The caller has already seen that the base shows.
pub(crate) fn clipped_into(
    acc: &mut [[f32; 4]],
    on: Window,
    base: &Layer,
    member: &Layer,
    env: CompositeEnv<'_>,
) -> Result<(), String> {
    let level = [base, member].map(|layer| Layer {
        depth: 0,
        ..layer.clone()
    });
    let (rendered, budget) = (Rendered::default(), RenderBudget::new(0));
    let (shallow, deep) = env.knockout.lent();
    let stack = Stack {
        layers: &level,
        entries: &Entry::all(&level, Cut::NONE),
    };
    let walk = Walk::new(stack, env, &budget, &rendered);
    walk.run(|context, decode, thresh, job| {
        blood::composite_unit(
            acc,
            stack.entries,
            &[on],
            decode,
            thresh,
            context,
            job,
            shallow,
            deep,
        )
    })
}

/// The scrub cache's first pass: each covered pixel's target over the backdrop `acc`, which stays, into `targets`.
pub(crate) fn targets(
    acc: &mut [[f32; 4]],
    targets: &mut [[f32; 3]],
    on: Window,
    layer: &Layer,
    adjustment: &Adjustment,
    env: CompositeEnv<'_>,
) -> Result<(), String> {
    let (rendered, budget) = (Rendered::default(), RenderBudget::new(0));
    let stack = Stack {
        layers: std::slice::from_ref(layer),
        entries: &[Entry::of(layer, false)],
    };
    let walk = Walk::new(stack, env, &budget, &rendered);
    walk.op.replace(Some((Cow::Borrowed(adjustment), None)));
    walk.run(|context, decode, thresh, job| {
        blood::composite_targets(
            acc,
            targets,
            stack.entries,
            &[on],
            decode,
            thresh,
            context,
            job,
        )
    })
}

/// Its second: those targets onto `acc` at `opacity`.
pub(crate) fn by_targets(
    acc: &mut [[f32; 4]],
    targets: &[[f32; 3]],
    on: Window,
    layer: &Layer,
    opacity: f32,
    env: CompositeEnv<'_>,
) -> Result<(), String> {
    let (rendered, budget) = (Rendered::default(), RenderBudget::new(0));
    let stack = Stack {
        layers: std::slice::from_ref(layer),
        entries: &[Entry::of(layer, false)],
    };
    let walk = Walk::new(stack, env, &budget, &rendered);
    walk.run(|context, decode, thresh, job| {
        blood::composite_by_targets(
            acc,
            targets,
            stack.entries,
            &[on],
            decode,
            thresh,
            context,
            job,
            opacity,
        )
    })
}
