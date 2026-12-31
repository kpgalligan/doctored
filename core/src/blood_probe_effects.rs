//! The layer effects and the CMYK rows, for `core/tests/blood_{style_effects,cmyk_rows,cmyk_ops}.rs`: each through its own
//! adapter under plain types, with a job as its control, and what an answer hides.

use serde_json::{Map, Value};

use crate::blend::BlendMode;
use crate::blood;
use crate::blood::probe_styles::Sampler;
use crate::cmyk_adjust::CmykAdjustment;
use crate::cmyk_artwork_render::{assemble_cmyk, cmyk_components, CmykComponent};
use crate::cmyk_composite::InkPixel;
use crate::cmyk_style_row::{composite_styled_row, InkColor, InkTone, StyledInk};
use crate::job_control::{DrJobControl, JobContext};
use crate::pattern_tile::{ink_sampler, InkSampler, PatternSampler};
use crate::style::{
    BevelEmboss, BlendIf, Effect, EffectKind, GlobalLight, GlowSource, GradientFill, Knockout,
    PatternFill,
};
use crate::style_composite::{band_ink_alpha, contribution_alpha};
use crate::style_fx_bevel_emboss::{self as bevel, BevelRecord};
use crate::style_fx_inner_glow::{full_choke_applies, full_choke_reach};
use crate::style_fx_satin::{satin_reach, satin_sigma};
use crate::style_render::{
    render_effect_with_job, Contribution, Part, Placement, PlaneColor, RenderContext,
    RenderedEffects, Shape,
};

/// A shape an effect renders over.
#[derive(Clone, Debug)]
pub struct Over {
    pub layer: (u32, u32),
    pub size: (u32, u32),
    pub origin: (i64, i64),
    pub coverage: Vec<u8>,
    pub bounds: Option<(i64, i64, i64, i64)>,
}

impl Over {
    fn shape(&self) -> Shape {
        Shape {
            lw: self.layer.0,
            lh: self.layer.1,
            w: self.size.0,
            h: self.size.1,
            origin: self.origin,
            coverage: self.coverage.clone(),
            bounds: self.bounds,
        }
    }
}

/// The document an effect renders in.
#[derive(Clone, Copy, Debug)]
pub struct Scene {
    pub light: GlobalLight,
    pub canvas: (u32, u32),
    pub offset: (i32, i32),
}

impl Scene {
    fn context(&self) -> RenderContext {
        RenderContext {
            light: self.light,
            canvas: self.canvas,
            layer_offset: self.offset,
            lab_tiles: false,
        }
    }
}

/// What an effect emits.
#[derive(Clone, Debug, PartialEq)]
pub struct Emitted {
    /// 0 for the whole effect, 1 for a bevel's highlight, 2 for its shadow.
    pub part: u8,
    pub below: bool,
    pub coverage: Vec<u8>,
    pub shift: (i32, i32),
    pub knocked_out: bool,
    /// A gradient's or a pattern's colour at the places asked for, by its bits; nothing for a solid colour.
    pub colors: Vec<[u32; 3]>,
}

/// A value's bits, every NaN as one.
fn bit(v: f32) -> u32 {
    if v.is_nan() { f32::NAN } else { v }.to_bits()
}

/// `effect` over `over`, each contribution's colour sampled at the layer pixels `places`.
pub fn render(
    effect: &Effect,
    over: &Over,
    scene: &Scene,
    places: &[(i64, i64)],
    control: &DrJobControl,
) -> Result<Vec<Emitted>, String> {
    let (shape, context) = (over.shape(), scene.context());
    let made = render_effect_with_job(effect, &shape, &context, JobContext::new(control))?;
    Ok(made
        .into_iter()
        .map(|c| Emitted {
            part: match c.part {
                Part::Main => 0,
                Part::Highlight => 1,
                Part::Shadow => 2,
            },
            below: c.placement == Placement::Below,
            colors: match &c.color {
                PlaneColor::Solid(_) | PlaneColor::Wide(_) => Vec::new(),
                color => places
                    .iter()
                    .map(|&(x, y)| color.at(x, y).map(bit))
                    .collect(),
            },
            coverage: c.coverage,
            shift: c.shift,
            knocked_out: c.knocked_out_by_shape,
        })
        .collect())
}

/// A fill's placed level at a layer offset, its native samples left out where `raster`.
pub fn tile_sampler(fill: &PatternFill, offset: (i32, i32), raster: bool) -> PatternSampler {
    if raster {
        fill.raster_sampler(offset)
    } else {
        fill.sampler(offset)
    }
}

/// A satin's reach and the bits of its Gaussian sigma.
pub fn satin_numbers(size: f32, distance: f32) -> (u32, u32) {
    (satin_reach(size, distance), bit(satin_sigma(size)))
}

/// Whether an inner glow's Choke 100 % member runs, and its reach.
pub fn full_choke(size: f32, choke: f32, source: GlowSource) -> (bool, u32) {
    (
        full_choke_applies(size, choke, source),
        full_choke_reach(size),
    )
}

pub fn bevel_reach(fx: &BevelEmboss) -> u32 {
    bevel::reach(fx)
}

/// The light a bevel shades under.
pub fn bevel_light(fx: &BevelEmboss, over: &Over, scene: &Scene) -> [f32; 3] {
    let mut out = [0.0; 3];
    blood::fx_bevel_light(
        &BevelRecord::of(fx, &over.shape(), &scene.context()),
        &mut out,
    );
    out
}

pub fn typed_coverage_byte(a16: f32, coverage: f32) -> u8 {
    crate::precision_style_render::typed_coverage_byte(a16, coverage)
}

pub fn checked_alpha(alpha: f32, opacity: f32, coverage: f32) -> Result<f32, String> {
    crate::precision_render::checked_alpha(alpha, opacity, coverage)
}

/// A contribution over a shape's plane, and the ink it draws with.
#[derive(Clone)]
pub struct Drawn {
    pub kind: EffectKind,
    pub below: bool,
    pub instance: u8,
    pub coverage: Vec<u8>,
    pub blend: BlendMode,
    pub opacity: f32,
    pub shift: (i32, i32),
    pub knocked_out: bool,
}

impl Drawn {
    fn contribution(&self) -> Contribution {
        Contribution {
            kind: self.kind,
            part: Part::Main,
            coverage: self.coverage.clone(),
            color: PlaneColor::Solid([0.0; 3]),
            blend: self.blend,
            opacity: self.opacity,
            placement: if self.below {
                Placement::Below
            } else {
                Placement::Interior
            },
            shift: self.shift,
            knocked_out_by_shape: self.knocked_out,
            instance: self.instance,
        }
    }
}

/// `contribution_alpha` of `c` at each of `places`, and `band_ink_alpha` with `c` the outer half and with none.
pub fn landings(
    over: &Over,
    c: &Drawn,
    places: &[(i64, i64)],
    scale: f32,
    occluding_fill: f32,
) -> Vec<[f32; 3]> {
    let (shape, c) = (over.shape(), c.contribution());
    let at = |&at: &(i64, i64)| {
        [
            contribution_alpha(&shape, &c, at, scale, occluding_fill),
            band_ink_alpha(&shape, Some(&c), at, scale, occluding_fill),
            band_ink_alpha(&shape, None, at, scale, occluding_fill),
        ]
    };
    places.iter().map(at).collect()
}

/// A contribution's colour in ink.
#[derive(Clone)]
pub enum Ink<'a> {
    Solid([f32; 4]),
    Gradient(&'a Sampler, Vec<[f32; 4]>),
    Pattern(InkSampler),
}

impl Ink<'_> {
    fn color(&self) -> InkColor {
        match self {
            Ink::Solid(ink) => InkColor::Solid(*ink),
            Ink::Gradient(sampler, stops) => InkColor::Gradient(sampler.0.clone(), stops.clone()),
            Ink::Pattern(sampler) => InkColor::Pattern(sampler.clone()),
        }
    }
}

/// A styled record.
pub struct Record<'a> {
    /// Its shape and its contributions, each list in its order.
    pub planes: Option<(&'a Over, Vec<(Drawn, Ink<'a>)>)>,
    pub fill: f32,
    pub occluding_fill: f32,
    pub opacity: f32,
    pub mode: BlendMode,
    pub blend_if: Option<BlendIf>,
    pub knockout: Knockout,
    pub grouped: bool,
    pub code_max: f32,
    /// An adjustment and the depth it reads.
    pub tone: Option<(&'a Op, u32)>,
}

/// A row of a canvas: its `y`, its first column and the step between columns.
pub type Row = (i64, i64, i64);

/// The layer's own pixel at a canvas position: its ink, alpha and mask coverage.
pub type PixelOf<'a> = dyn Fn(i64, i64) -> Option<([f32; 4], f32, f32)> + 'a;

/// How many clip members a record has, and what composites one onto its unit.
pub type Members<'a> = Option<(usize, &'a mut dyn FnMut(usize, &mut [InkPixel]))>;

/// `record` onto `acc`; `origin` is the canvas pixel of its layer pixel (0, 0).
pub fn styled_row(
    acc: &mut [InkPixel],
    b0: Option<&[InkPixel]>,
    (y, x0, step): Row,
    origin: (i32, i32),
    record: &Record<'_>,
    pixel: &PixelOf<'_>,
    members: Members<'_>,
) {
    let listed = |below: bool| {
        let all = record.planes.iter().flat_map(|(_, all)| all);
        all.filter(move |(c, _)| c.below == below)
    };
    let planes = record.planes.as_ref().map(|(over, _)| RenderedEffects {
        shape: over.shape(),
        below: listed(true).map(|(c, _)| c.contribution()).collect(),
        interior: listed(false).map(|(c, _)| c.contribution()).collect(),
    });
    let styled = StyledInk {
        planes,
        below: listed(true).map(|(_, ink)| ink.color()).collect(),
        interior: listed(false).map(|(_, ink)| ink.color()).collect(),
        fill: record.fill,
        occluding_fill: record.occluding_fill,
        opacity: record.opacity,
        mode: record.mode,
        blend_if: record.blend_if,
        knockout: record.knockout,
        grouped: record.grouped,
        code_max: record.code_max,
        tone: record.tone.map(|(op, depth_bits)| InkTone {
            kernel: op.0.clone(),
            depth_bits,
        }),
    };
    let mut scratch = Vec::new();
    composite_styled_row(
        acc,
        b0,
        y,
        x0,
        step,
        origin,
        &styled,
        pixel,
        members,
        &mut scratch,
    );
}

/// A parsed CMYK adjustment.
pub struct Op(CmykAdjustment);

impl Op {
    pub fn parse(op: &str, params: &Map<String, Value>) -> Result<Op, String> {
        crate::cmyk_adjust_rgb::parse_cmyk(op, params).map(Op)
    }

    pub fn apply(&self, ink: [f32; 4], depth_bits: u32) -> [f32; 4] {
        self.0.apply(ink, depth_bits)
    }

    pub fn apply_run(&self, inks: &mut [[f32; 4]], depth_bits: u32) {
        self.0.apply_run(inks, depth_bits);
    }

    pub fn is_identity(&self) -> bool {
        self.0.is_identity()
    }
}

pub fn ink_tone(ink: [f32; 4]) -> f32 {
    crate::cmyk_adjust_ink::ink_tone(ink)
}

/// Replace Color's weight of `ink`; the listed inks are in 8-bit code units.
pub fn replace_weight(listed: &[[f32; 4]], fuzziness: f32, ink: [f32; 4]) -> f32 {
    let mut out = 0.0;
    blood::ink_replace_weight(listed, fuzziness, &ink, &mut out);
    out
}

pub fn composed_map_table(master: &[u8; 256], channel: &[u8; 256]) -> Vec<u16> {
    crate::adjust_curves::composed_map_table(master, channel).to_vec()
}

pub fn read_map_table(table: &[u16; 4097], v: f32) -> f32 {
    crate::adjust_curves::read_map_table(table, v)
}

/// An artwork's gradient and pattern fills as its components parse, one for each component.
pub enum Fill {
    None,
    Gradient(Box<GradientFill>),
    Pattern(Box<PatternFill>),
}

pub fn artwork_fills(json: &str) -> Result<Vec<Fill>, String> {
    cmyk_components(json)?
        .iter()
        .map(|component| {
            Ok(match component {
                CmykComponent::Gradient { gradient, inks, .. } => {
                    let colors = vec![[0.0; 3]; inks.len()];
                    let fill = crate::artwork_render::gradient_fill(gradient, &colors)?;
                    Fill::Gradient(Box::new(fill))
                }
                CmykComponent::Pattern { fill, .. } => {
                    Fill::Pattern(Box::new(crate::artwork_render::pattern_fill(fill)?))
                }
                _ => Fill::None,
            })
        })
        .collect()
}

/// A pattern fill's ink level where an artwork places it.
pub fn artwork_ink_sampler(
    fill: &PatternFill,
    texel_ink: &mut dyn FnMut(Option<[f32; 4]>, [u8; 3]) -> [f32; 4],
) -> InkSampler {
    let (scale, angle) = (f64::from(fill.scale), f64::from(fill.angle));
    let origin = fill.origin((0, 0));
    ink_sampler(&fill.pattern.tile, scale, angle, origin, texel_ink)
}

/// The artwork `json` describes, over its planes' samples; a glyph's and a texel's sRGB become ink by the two closures.
#[allow(clippy::too_many_arguments)]
pub fn artwork(
    (width, height): (u32, u32),
    json: &str,
    samples: &[u16],
    intrinsic: &[u8],
    intrinsic_ink: &mut dyn FnMut([u8; 3]) -> [f32; 4],
    texel_ink: &mut dyn FnMut(Option<[f32; 4]>, [u8; 3]) -> [f32; 4],
    control: &DrJobControl,
) -> Result<Vec<[u16; 5]>, String> {
    assemble_cmyk(
        width,
        height,
        &cmyk_components(json)?,
        samples,
        intrinsic,
        intrinsic_ink,
        texel_ink,
        JobContext::new(control),
    )
}
