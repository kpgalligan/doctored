//! A region's resolved tree as its parity test reads it (`core/tests/blood_region.rs`): what each node is, and the samples the replaced Rust asked of it, beside
//! a run of it by Blood. Nothing else calls this.

use crate::blend::BlendMode;
use crate::composite_region::{Region, Samples};
use crate::doc::DrDocument;
use crate::doc_evaluation::ByteTransfer;
use crate::doc_group::RenderBudget;
use crate::doc_regional_progress::Run;
use crate::doc_regional_style::Styled;
use crate::doc_regional_tree::{ResolvedLevel, ResolvedNode, ResolvedStep, Source};
use crate::job_control::JobContext;
use crate::regional::RegionRequest;
use crate::style::{BlendIf, EffectKind, Knockout};
use crate::style_composite::{outer_half, Cut};
use crate::style_render::{Contribution, InkDecode, Placement};

/// A document's tree over its whole canvas.
pub struct Tree<'a> {
    region: Region<'a>,
    root: &'a ResolvedLevel<'a>,
    transfer: Option<&'a ByteTransfer>,
}

/// `read` of the tree a region of `doc` resolves, or why it has none; a stack with a staged guide is one of those.
pub fn tree<T>(doc: &DrDocument, read: impl FnOnce(&Tree<'_>) -> T) -> Result<T, String> {
    let request = RegionRequest {
        x: 0,
        y: 0,
        width: doc.width,
        height: doc.height,
        preview_divisor: 1,
    };
    let job = JobContext::NONE;
    let admission = doc.regional_admission(request, u64::MAX, u64::MAX, Cut::NONE, 0, job)?;
    if !admission.plan.levels.is_empty() {
        return Err("a staged guide".into());
    }
    let colors = doc.style_colors();
    let env = doc.composite_env(colors.as_ref(), admission.transfer);
    let clip = (0, 0, i64::from(doc.width), i64::from(doc.height));
    let mut run = Run {
        sample: 0,
        done: &mut 0.0,
        total: 1.0,
    };
    let budget = RenderBudget::new(u64::MAX);
    let root = admission
        .level
        .resolve(&doc.layers, env, clip, &budget, job, &mut run)?;
    Ok(read(&Tree {
        region: Region::of(&root, admission.transfer),
        root: &root,
        transfer: admission.transfer,
    }))
}

impl Tree<'_> {
    /// `acc` with the whole tree over it in Blood, at canvas pixels from `origin` on along their row, `step` apart.
    pub fn run(&self, acc: &mut [[f32; 4]], origin: (i64, i64), step: i64) {
        let on = Samples { origin, step };
        let done = self.region.whole(acc, on, self.root.background);
        done.expect("a run of a resolved tree");
    }

    pub fn root(&self) -> Level<'_> {
        Level(self.root)
    }

    pub fn background(&self) -> bool {
        self.root.background
    }

    pub fn encoded(&self) -> bool {
        self.transfer.is_none()
    }

    pub fn decode(&self, rgb: [f32; 3]) -> [f32; 3] {
        self.transfer.map_or(rgb, |t| t.decode(rgb))
    }

    /// A composited colour as the encoded number a kernel reads.
    pub fn encode(&self, rgb: [f32; 3]) -> [f32; 3] {
        self.transfer.map_or(rgb, |t| t.encode_f32(rgb))
    }

    /// A linear colour as it is stored; an encoded document's caller rounds its own.
    pub fn stored(&self, rgb: [f32; 3]) -> Option<[u8; 3]> {
        self.transfer.map(|t| t.encode(rgb))
    }

    /// The ink of contribution `c` at layer pixel `(x, y)`, in the accumulator's numbers.
    pub fn ink(&self, style: &Style<'_>, c: &Effect<'_>, x: i64, y: i64) -> [f32; 3] {
        InkDecode::byte(self.transfer).apply(style.0.inks[c.id].color.at(x, y))
    }
}

#[derive(Clone, Copy)]
pub struct Level<'a>(&'a ResolvedLevel<'a>);

pub struct Unit<'a> {
    pub base: Node<'a>,
    /// `None` for a visible member that draws nothing.
    pub steps: Vec<Option<Node<'a>>>,
    pub clip_run: bool,
}

impl<'a> Level<'a> {
    pub fn units(self) -> impl Iterator<Item = Unit<'a>> {
        self.0.units.iter().map(|unit| Unit {
            base: Node(&unit.base),
            steps: unit
                .steps
                .iter()
                .map(|step| match step {
                    ResolvedStep::Member(node) => Some(Node(node)),
                    ResolvedStep::ClampOnly => None,
                })
                .collect(),
            clip_run: unit.clip_run,
        })
    }
}

#[derive(Clone, Copy)]
pub struct Node<'a>(&'a ResolvedNode<'a>);

pub enum Kind<'a> {
    Raster,
    Adjustment,
    Isolated((i64, i64, i64, i64), Level<'a>),
    PassThrough(Level<'a>),
}

impl<'a> Node<'a> {
    pub fn kind(self) -> Kind<'a> {
        match &self.0.source {
            Source::Raster | Source::Materialized(_) => Kind::Raster,
            Source::Adjustment(_) => Kind::Adjustment,
            Source::Isolated(rect, level) => Kind::Isolated(*rect, Level(level)),
            Source::PassThrough(level) => Kind::PassThrough(Level(level)),
            Source::Staged(..) => unreachable!("no stage is staged here"),
        }
    }

    pub fn opacity(self) -> f32 {
        self.0.layer().opacity
    }

    pub fn blend(self) -> BlendMode {
        self.0.blend
    }

    /// Whether it confines its members to its shape.
    pub fn shaped(self) -> bool {
        self.0.shaped
    }

    /// Whether its mask can show past its layer.
    pub fn reaches(self) -> bool {
        self.0.layer().mask_reaches_outside()
    }

    /// The layer's own pixel at a canvas pixel, `None` outside it.
    pub fn stored(self, (x, y): (i64, i64)) -> Option<[u8; 4]> {
        let layer = self.0.layer();
        let at = |v: i64, offset: i32| u32::try_from(v - i64::from(offset)).ok();
        let (x, y) = (at(x, layer.offset.0)?, at(y, layer.offset.1)?);
        layer.pixels.sample_at(x, y)
    }

    /// What its enabled mask shows at a canvas pixel.
    pub fn mask(self, (x, y): (i64, i64)) -> Option<u8> {
        let layer = self.0.layer();
        let plane = self.0.mask.as_ref();
        plane.map(|(plane, pad)| layer.effective_coverage_at(plane, *pad, x, y))
    }

    /// An encoded colour at a canvas pixel through its adjustment.
    pub fn adjusted(self, rgb: [f32; 3], xy: (i64, i64)) -> [f32; 3] {
        match &self.0.source {
            Source::Adjustment(adjustment) => adjustment.apply_at(rgb, 0.0, xy),
            _ => unreachable!("only an adjustment adjusts"),
        }
    }

    pub fn style(self) -> Option<Style<'a>> {
        let style = self.0.style.as_ref()?;
        Some(Style(style, self.0.layer().offset))
    }
}

/// A resolved style, and its layer's offset.
pub struct Style<'a>(&'a Styled, (i32, i32));

/// What the replaced samplers read of a style beside its effects.
pub struct StyleFacts<'a> {
    pub fill: f32,
    pub blend_if: Option<&'a BlendIf>,
    pub occluding_fill: f32,
    pub window: Option<(i64, i64, i64, i64)>,
    pub package: bool,
    pub knockout: Knockout,
    pub routed: bool,
    pub grouped: bool,
    pub inside_shadow: bool,
}

/// A style's planes: the shape's, whose first pixel is canvas pixel `at`, and each contribution's.
pub struct Planes<'a> {
    pub size: (u32, u32),
    pub at: (i64, i64),
    /// The layer pixel of its first.
    pub origin: (i64, i64),
    pub shape: &'a [u8],
    pub below: Vec<Effect<'a>>,
    pub interior: Vec<Effect<'a>>,
}

pub struct Effect<'a> {
    id: usize,
    pub kind: EffectKind,
    pub coverage: &'a [u8],
    pub mode: BlendMode,
    pub opacity: f32,
    pub below: bool,
    pub shift: (i32, i32),
    pub knocked_out: bool,
    /// Of an inside band, the place of its outer half in `below`.
    pub outer: Option<usize>,
}

impl<'a> Style<'a> {
    pub fn facts(&self) -> StyleFacts<'a> {
        let s = self.0;
        StyleFacts {
            fill: s.fill,
            blend_if: s.blend_if.as_ref(),
            occluding_fill: s.occluding_fill,
            window: s.window,
            package: s.package,
            knockout: s.knockout,
            routed: s.routed,
            grouped: s.grouped,
            inside_shadow: s.inside_shadow,
        }
    }

    pub fn planes(&self) -> Option<Planes<'a>> {
        let planes = self.0.planes.as_deref()?;
        let shape = &planes.shape;
        let effect = |id: usize, c: &'a Contribution| Effect {
            id,
            kind: c.kind,
            coverage: &c.coverage,
            mode: c.blend,
            opacity: c.opacity,
            below: c.placement == Placement::Below,
            shift: c.shift,
            knocked_out: c.knocked_out_by_shape,
            outer: outer_half(planes, c, self.0.knockout)
                .and_then(|half| planes.below.iter().position(|b| std::ptr::eq(b, half))),
        };
        let first = planes.below.len();
        let below = planes.below.iter().enumerate();
        let interior = planes.interior.iter().enumerate();
        Some(Planes {
            size: (shape.w, shape.h),
            at: (
                i64::from(self.1 .0) + shape.origin.0,
                i64::from(self.1 .1) + shape.origin.1,
            ),
            origin: shape.origin,
            shape: &shape.coverage,
            below: below.map(|(i, c)| effect(i, c)).collect(),
            interior: interior.map(|(i, c)| effect(first + i, c)).collect(),
        })
    }
}
