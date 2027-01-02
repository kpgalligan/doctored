//! What a byte composite takes of a style's planes, under plain types, for `core/tests/common/styled_compositor_oracle.rs`.

use std::cell::RefCell;
use std::sync::Arc;

use crate::adjust::Adjustment;
use crate::blend::BlendMode;
use crate::doc::{DrDocument, GrayRaster, Layer, LayerKind, LayerRaster};
use crate::doc_background::{BackgroundMark, BackgroundRole};
use crate::doc_group;
use crate::doc_mask::MaskProperties;
use crate::job_control::{DrJobControl, JobContext};
use crate::pixels::{GrayImage, RgbaImage};
use crate::style::EffectKind;
use crate::style_composite::Cut;
use crate::style_render::{
    Contribution, Placement, RenderContext, RenderedEffects, Shape, StyleColors,
};

use crate::{style_knockout, style_knockout_merge};

/// The effects a style of `doc` draws round `pixels`, and the checkpoints they took.
pub struct Rendered {
    planes: Option<Arc<RenderedEffects>>,
    pub checkpoints: u64,
}

/// The size of the planes, the layer pixel their first is, and the shape's.
pub type Lies<'a> = ((u32, u32), (i64, i64), &'a [u8]);

/// One of them.
pub struct Drawn<'a> {
    pub kind: EffectKind,
    pub below: bool,
    pub coverage: &'a [u8],
    pub blend: BlendMode,
    pub opacity: f32,
    pub shift: (i32, i32),
    pub knocked_out: bool,
    pub instance: u8,
    c: &'a Contribution,
}

impl Drawn<'_> {
    /// Its colour at a layer pixel, in an sRGB document's numbers.
    pub fn ink(&self, x: i64, y: i64) -> [f32; 3] {
        self.c.ink(StyleColors::Encoded(None)).color.at(x, y)
    }
}

/// Layer `like` of `doc` as it composites: with `pixels` of `size` at `offset` for its own and a mask of their size, in the raster the core would have them in.
pub fn rendered(
    doc: &DrDocument,
    like: usize,
    offset: (i32, i32),
    size: (u32, u32),
    pixels: &[u8],
    mask: Option<&[u8]>,
) -> Rendered {
    let image = RgbaImage::from_raw(size.0, size.1, pixels.to_vec()).expect("as many as its size");
    let own = &doc.layers[like];
    let raster = match own.kind {
        LayerKind::Group => LayerRaster::unseeded(image),
        LayerKind::Raster if own.renders_style().is_some() => own.pixels.clone(),
        LayerKind::Raster => LayerRaster::filled(size.0, size.1, [0, 0, 0, 255]),
    };
    let mask = mask.map(|m| {
        GrayRaster::new(
            GrayImage::from_raw(size.0, size.1, m.to_vec()).expect("as many as its size"),
        )
    });
    let layer = Layer {
        pixels: raster,
        offset,
        mask_enabled: mask.is_some(),
        mask,
        mask_properties: MaskProperties::at(offset),
        ..doc.layers[like].clone()
    };
    let ctx = RenderContext {
        light: doc.global_light,
        canvas: (doc.width, doc.height),
        layer_offset: offset,
        lab_tiles: false,
    };
    let control = DrJobControl::default();
    let style = layer.style.as_deref().expect("a styled layer");
    let planes = style
        .has_enabled_effects()
        .then(|| {
            style.rendered_with_job(&layer, &ctx, JobContext::new(&control).checkpoints_only())
        })
        .transpose()
        .expect("nothing stops it")
        .flatten();
    Rendered {
        planes,
        checkpoints: control.checkpoints(),
    }
}

impl Rendered {
    pub fn shape(&self) -> Option<Lies<'_>> {
        let shape = &self.planes.as_ref()?.shape;
        Some(((shape.w, shape.h), shape.origin, &shape.coverage))
    }

    /// The effects, those below first.
    pub fn effects(&self) -> Vec<Drawn<'_>> {
        let all = self.planes.iter();
        all.flat_map(|p| p.below.iter().chain(&p.interior))
            .map(|c| Drawn {
                kind: c.kind,
                below: c.placement == Placement::Below,
                coverage: &c.coverage,
                blend: c.blend,
                opacity: c.opacity,
                shift: c.shift,
                knocked_out: c.knocked_out_by_shape,
                instance: c.instance,
                c,
            })
            .collect()
    }
}

/// A plane round an entry's pixels, the box of those that are not transparent, and the checkpoints: `style_render::Shape::of_layer`'s.
pub struct Plane {
    pub coverage: Vec<u8>,
    pub bounds: Option<(i64, i64, i64, i64)>,
    pub checkpoints: u64,
    /// The layer's mask over its pixels.
    pub mask: Option<Vec<u8>>,
}

/// The shape of `doc`'s layer `index` on a plane padded by `pad`.
pub fn shape(doc: &DrDocument, index: usize, pad: u32) -> Plane {
    let control = DrJobControl::default();
    let layer = &doc.layers[index];
    let mask = layer.active_mask().map(|m| m.samples());
    let made = Shape::of_layer(layer, pad, JobContext::new(&control));
    let made = made.expect("nothing stops it").expect("a small plane");
    Plane {
        coverage: made.coverage,
        bounds: made.bounds,
        checkpoints: control.checkpoints(),
        mask,
    }
}

/// What the knockout rules answer of a document (`style_knockout`, `style_knockout_merge`).
pub struct Rules {
    pub background: Option<usize>,
    pub wants_background: bool,
    pub snapshot_pixels: u64,
    /// Of the level each entry is in.
    pub level_wants_shallow: Vec<bool>,
    /// What of the entries `reaches_background` was asked about, and what it answered for none of them written.
    pub reaching: Vec<usize>,
    pub reaches: bool,
    pub merge_wants: bool,
}

/// `cut` marks entries a plate leaves out; `vetoed`: the document's mark says entry 0 is an ordinary layer. `members` are a merge's.
pub fn rules(doc: &DrDocument, cut: &[bool], vetoed: bool, members: &[usize]) -> Rules {
    let layers = &doc.layers;
    let mark = vetoed.then(|| BackgroundMark {
        layer: layers[0].id,
        role: BackgroundRole::Ordinary,
    });
    let mut marked = DrDocument::clone(doc);
    marked.background = mark;
    let size = (doc.width, doc.height);
    let level = |i: usize| {
        let range = doc_group::level_range(layers, i);
        let units = doc_group::units(layers, range, layers[i].depth);
        style_knockout::level_wants_shallow(layers, &units)
    };
    let asked = RefCell::new(Vec::new());
    let reaches = style_knockout::document_reaches_background(layers, |layer| {
        let at = layers.iter().position(|l| std::ptr::eq(l, layer));
        asked.borrow_mut().extend(at);
        false
    });
    Rules {
        background: style_knockout::background_entry(layers, size, Cut::new(cut), mark),
        wants_background: style_knockout::document_wants_background(layers),
        snapshot_pixels: style_knockout::snapshot_pixels(&marked),
        level_wants_shallow: (0..layers.len()).map(level).collect(),
        reaching: asked.into_inner(),
        reaches,
        merge_wants: style_knockout_merge::merge_wants_backdrop(layers, members),
    }
}

/// Whether the layer's description is an adjustment's.
pub fn adjusts(doc: &DrDocument, index: usize) -> bool {
    let meta = doc.layers[index].meta.as_deref();
    meta.and_then(Adjustment::from_meta).is_some()
}

/// A captured backdrop of `size` whose first pixel is canvas pixel `at`, for a merge of `dims` at `origin`.
pub fn window(
    plane: &[[f32; 4]],
    at: (i32, i32),
    size: (u32, u32),
    origin: (i32, i32),
    dims: (u32, u32),
) -> Vec<[f32; 4]> {
    style_knockout_merge::window_plane(plane, at, size, origin, dims)
}
