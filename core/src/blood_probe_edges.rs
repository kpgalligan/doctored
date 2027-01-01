//! The Magnetic Lasso's, the Art History Brush's and the neural planes' kernels for `core/tests/blood_edges.rs`,
//! `core/tests/blood_art_history.rs` and `core/tests/blood_neural.rs`: each under plain types, with a job as its
//! control, and what an answer hides.

use std::cell::RefCell;

use crate::adjust_calibrated::{precision_model, Encoder};
use crate::art_history_stroke::{self, ArtHistoryRequest, ArtStroke, Gate, Pair, Part};
use crate::blend::{BlendKind, BlendMode};
use crate::blood;
use crate::blood_host::{Hosted, Transfer};
use crate::brush_coverage::BrushRequest;
use crate::edge_map::DrEdgeMap;
use crate::edge_trace::{self, TraceEnd, TraceParams};
use crate::icc::IccProfile;
use crate::icc_transform::{MatrixTrc, PrecisionToneEncoder, ToneEncoder};
use crate::job_control::{DrJobControl, JobContext};
use crate::pixels::RgbaImage;
use crate::{neural_colorize, neural_tiling};

pub use crate::art_history_stroke::Luma;
pub use crate::neural_colorize::Adjust;
pub use crate::neural_tiling::TileGrid;

// ------------------------------------------------- the Magnetic Lasso --

/// A trace's request; no `end` snaps.
#[derive(Clone, Debug)]
pub struct Request {
    pub from: [f64; 2],
    pub trail: Vec<[f64; 2]>,
    pub end: Option<[f64; 2]>,
    pub width: f64,
    pub contrast: f64,
    pub frequency: f64,
}

/// An edge map with its memory in sight.
pub struct Map(DrEdgeMap);

impl Map {
    pub fn new(image: &RgbaImage, cap: usize) -> Map {
        Map(DrEdgeMap::with_cap(image, cap))
    }

    pub fn cached(&self) -> usize {
        self.0.cached()
    }

    /// The tiles' slots and the samples the map has room for.
    pub fn held(&self, image: &RgbaImage) -> Result<(Vec<u32>, Vec<[f32; 2]>), String> {
        let mut samples = self.0.samples(image)?;
        Ok(samples.lend(|map| (map.slots.to_vec(), map.samples.to_vec())))
    }

    /// A trace that panics once it holds the map, as a trap would.
    pub fn interrupted(&self, image: &RgbaImage) {
        let work = || {
            self.0
                .samples(image)
                .map(|mut s| s.lend(|_| panic!("a trap")))
        };
        let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work));
        assert!(ended.is_err());
    }
}

/// The vertices, the one to fasten at and the corridor's pixels.
pub type Traced = (Vec<[f32; 2]>, Option<usize>, u64);

pub fn trace(image: &RgbaImage, map: Option<&Map>, r: &Request) -> Result<Traced, String> {
    let params = TraceParams {
        from: r.from,
        trail: r.trail.clone(),
        end: r.end.map_or(TraceEnd::Snap, TraceEnd::Point),
        width: r.width,
        contrast: r.contrast,
        frequency: r.frequency,
    };
    let t = edge_trace::trace(image, map.map(|m| &m.0), &params)?;
    Ok((t.vertices, t.fasten, t.corridor_px))
}

/// What a leg's path hides: its corridor, its neighbours, the trail distances, the unit costs, the ends, the
/// final costs and predecessors, each queue entry in the order it was taken, and the path.
pub struct Leg {
    pub pixels: Vec<[i64; 2]>,
    pub neighbours: Vec<[u32; 8]>,
    pub distance: Vec<f32>,
    pub unit: Vec<[f64; 4]>,
    pub ends: [u64; 2],
    pub dist: Vec<f64>,
    pub prev: Vec<u64>,
    pub visits: Vec<[u64; 2]>,
    pub path: Vec<u64>,
}

/// The leg of `r` as one, whatever its trail does; its corridor holds at most `room` pixels.
pub fn leg(image: &RgbaImage, map: &Map, r: &Request, room: usize) -> Result<Leg, String> {
    let mut leg = Leg {
        pixels: vec![[0; 2]; room],
        neighbours: vec![[0; 8]; room],
        distance: vec![0.0; room],
        unit: vec![[0.0; 4]; room],
        ends: [0; 2],
        dist: vec![f64::INFINITY; room],
        prev: vec![u64::MAX; room],
        visits: vec![[0; 2]; 8 * room + 1],
        path: vec![0; room],
    };
    let mut counts = [0; 5];
    let mut samples = map.0.samples(image)?;
    let answer = samples.lend(|map| {
        blood::edge_leg(
            map.raw,
            &map.size,
            map.slots,
            map.samples,
            map.used,
            &r.from,
            &r.trail,
            r.end.as_slice(),
            &[r.width, r.contrast, r.frequency],
            edge_trace::REFUSAL_CAP,
            &mut leg.pixels,
            &mut leg.neighbours,
            &mut leg.distance,
            &mut leg.unit,
            &mut leg.dist,
            &mut leg.prev,
            &mut leg.visits,
            &mut leg.path,
            &mut counts,
        )
    });
    edge_trace::refusal(answer, counts[0])?;
    let n = counts[0] as usize;
    leg.pixels.truncate(n);
    leg.neighbours.truncate(n);
    leg.distance.truncate(n);
    leg.unit.truncate(n);
    leg.dist.truncate(n);
    leg.prev.truncate(n);
    leg.ends = [counts[1], counts[2]];
    leg.visits.truncate(counts[3] as usize);
    leg.path.truncate(counts[4] as usize);
    Ok(leg)
}

/// Where the line `y = cy` meets the capsule of radius `r` about a segment.
pub fn capsule_row(ends: [[f64; 2]; 2], r: f64, cy: f64) -> Option<[f64; 2]> {
    let (mut out, mut found) = ([0.0; 2], false);
    blood::edge_capsule_row(&ends, r, cy, &mut out, &mut found);
    found.then_some(out)
}

pub fn fasten_distance(frequency: f64) -> Option<f64> {
    let (mut out, mut found) = (0.0, false);
    blood::edge_fasten_distance(frequency, &mut out, &mut found);
    found.then_some(out)
}

pub fn segment_distance(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f64 {
    let mut out = 0.0;
    blood::edge_segment_distance(&[p, a, b], &mut out);
    out
}

// ------------------------------------------------- the Art History Brush --

/// A request as its JSON has it, its blend mode Normal.
pub fn art_request(
    style: &str,
    area: f64,
    tolerance: f64,
    opacity: f64,
    seed: u32,
) -> Result<ArtRequest, String> {
    let text = serde_json::json!({
        "version": 1, "style": style, "area": area, "tolerance": tolerance,
        "opacity": opacity, "blend_mode": 0, "seed": seed,
    });
    ArtHistoryRequest::parse(&text.to_string()).map(ArtRequest)
}

pub struct ArtRequest(ArtHistoryRequest);

/// A canvas rect: left, top, width, height.
pub type Rect = (i64, i64, u32, u32);

/// A stroke: its colour, its alpha and its dabs.
pub type Stroke<const C: usize> = ([f32; C], f32, Vec<[f64; 4]>);

impl ArtRequest {
    pub fn max_length() -> f64 {
        art_history_stroke::max_length()
    }

    pub fn reach(&self, dabs: &[f64]) -> f64 {
        art_history_stroke::reach(&self.0, dabs)
    }

    pub fn dab_bound(&self, dabs: &[f64]) -> u64 {
        art_history_stroke::dab_bound(&self.0, dabs)
    }

    pub fn generate<const C: usize>(
        &self,
        dabs: &[f64],
        source: (Rect, &[[f32; C]]),
        current: (Rect, &[[f32; C]]),
        luma: Luma,
    ) -> Result<Vec<Stroke<C>>, String> {
        let part = |(rect, samples): (Rect, &[[f32; C]])| Part {
            rect,
            samples: samples.to_vec(),
        };
        let samples = Pair {
            source: part(source),
            current: part(current),
            luma,
        };
        let strokes = art_history_stroke::generate(&self.0, dabs, &samples)?;
        let three = |s: ArtStroke<C>| (s.color, s.alpha, s.dabs);
        Ok(strokes.into_iter().map(three).collect())
    }
}

/// The heading at `at` for a brush `d` wide.
pub fn art_direction<const C: usize>(
    (x, y, w, h): Rect,
    source: &[[f32; C]],
    luma: Luma,
    at: [f64; 2],
    d: f64,
) -> Option<f64> {
    let rect = [x, y, i64::from(w), i64::from(h)];
    let (mut out, mut found) = (0.0, false);
    let source = source.as_flattened();
    blood::art_direction(C, &rect, source, luma as i32, &at, d, &mut out, &mut found);
    found.then_some(out)
}

/// How a stroke lands: the selection as bytes or words over a canvas so wide, and whether alpha is kept.
#[derive(Clone, Copy)]
pub struct Landing<'a> {
    pub bytes: &'a [u8],
    pub words: &'a [u16],
    pub width: usize,
    pub frozen: bool,
}

fn strokes_of<const C: usize>(strokes: &[Stroke<C>]) -> Vec<ArtStroke<C>> {
    let stroke = |(color, alpha, dabs): &Stroke<C>| ArtStroke {
        color: *color,
        alpha: *alpha,
        dabs: dabs.clone(),
    };
    strokes.iter().map(stroke).collect()
}

/// `paint` into straight RGBA (`art_paint`) and into straight ink (`art_paint_ink`).
macro_rules! painters {
    ($($name:ident: $planes:literal, $blend:ty;)*) => {
        $(pub fn $name(
            strokes: &[Stroke<$planes>],
            brush: &BrushRequest,
            rect: Rect,
            pixels: &mut [[f32; $planes]],
            landing: Landing<'_>,
            blend: $blend,
            control: &DrJobControl,
        ) -> Result<bool, String> {
            let gate = Gate {
                bytes: landing.bytes,
                words: landing.words,
                width: landing.width,
            };
            let job = JobContext::new(control);
            let strokes = strokes_of(strokes);
            art_history_stroke::paint(
                &strokes, brush, rect, pixels, gate, blend, landing.frozen, job,
            )
        })*
    };
}

painters! {
    art_paint: 4, BlendKind;
    art_paint_ink: 5, BlendMode;
}

// ------------------------------------------------- the neural planes --

pub fn tile_grid(
    size: (u32, u32),
    tile: u32,
    pad: u32,
    scale: u32,
    model_scale: u32,
) -> Result<TileGrid, String> {
    TileGrid::new(size.0, size.1, tile, pad, scale, model_scale)
}

pub fn tile_count(grid: &TileGrid) -> u64 {
    grid.count()
}

pub fn tile_at(grid: &TileGrid, index: u64) -> Option<([i64; 2], [u32; 4])> {
    grid.tile(index).map(|t| (t.read, t.core))
}

/// The two sample types of a layer.
#[allow(private_bounds)]
pub trait Cell: neural_tiling::TileSample + neural_colorize::Colorized {}
impl Cell for u8 {}
impl Cell for u16 {}

/// Tile `index`'s model input.
pub fn tile_input<T: Cell>(src: &[[T; 4]], grid: &TileGrid, index: u64) -> Vec<f32> {
    let mut out = vec![0.0; grid.input_len()];
    if let Some(tile) = grid.tile(index) {
        neural_tiling::tile_input(src, grid, &tile, &mut out);
    }
    out
}

/// Tile `index`'s core in the whole output.
pub fn write_tile<T: Cell>(
    src: &[[T; 4]],
    grid: &TileGrid,
    index: u64,
    plane: Option<&[f32]>,
    out: &mut [[T; 4]],
) {
    if let Some(tile) = grid.tile(index) {
        neural_tiling::write_tile(src, grid, &tile, plane, out);
    }
}

/// The classical sums and the model's means at an output pixel of tile `index`.
pub fn tile_sums(
    src: &[[u16; 4]],
    grid: &TileGrid,
    index: u64,
    plane: &[f32],
    (x, y): (u32, u32),
) -> [f32; 7] {
    let mut out = [0.0; 7];
    if let Some(tile) = grid.tile(index) {
        let src = src.as_flattened();
        blood::tile_sums_u16(src, &[*grid], &[tile], plane, x, y, &mut out);
    }
    out
}

/// A document's profile as Colorize binds it at 8 or at 16 bits.
pub struct Profile {
    pub model: MatrixTrc,
    encoder: Encoder,
}

impl Profile {
    pub fn new(profile: &IccProfile, wide: bool) -> Result<Profile, String> {
        let refused = "no matrix/TRC model";
        let (model, encoder) = if wide {
            let model = precision_model(profile).map_err(|_| refused)?;
            let encoder = PrecisionToneEncoder::new(model).map_err(|_| refused)?;
            (model, Encoder::Precision(encoder))
        } else {
            let model = profile.model().ok_or(refused)?;
            (model, Encoder::Byte(ToneEncoder::new(model)))
        };
        Ok(Profile {
            model: model.clone(),
            encoder,
        })
    }

    /// The PCS→linear matrix.
    pub fn rows(&self) -> [[f64; 3]; 3] {
        *self.model.pcs_rows()
    }

    pub fn encoded(&self, linear: [f64; 3]) -> [f32; 3] {
        self.encoder.rgb(linear)
    }

    pub fn input<T: Cell>(
        &self,
        src: &[[T; 4]],
        size: (u32, u32),
        side: u32,
        control: &DrJobControl,
    ) -> Result<Vec<f32>, String> {
        let mut out = vec![0.0; 3 * side as usize * side as usize];
        let job = JobContext::new(control);
        neural_colorize::input(src, size, &self.model, side, &mut out, job)?;
        Ok(out)
    }

    pub fn reconstruct<T: Cell>(
        &self,
        src: &[[T; 4]],
        size: (u32, u32),
        plane: &[[f64; 2]],
        side: u32,
        control: &DrJobControl,
    ) -> Result<Vec<[T; 4]>, String> {
        let mut out = vec![[T::default(); 4]; src.len()];
        let (model, encoder) = (&self.model, &self.encoder);
        let job = JobContext::new(control);
        neural_colorize::reconstruct(src, size, model, encoder, plane, side, &mut out, job)?;
        Ok(out)
    }
}

/// [`Profile`]'s two ways, each row's linear components kept as they pass.
struct Watched<'a> {
    profile: &'a Profile,
    src: &'a [[u16; 4]],
    seen: RefCell<Vec<[f64; 3]>>,
}

impl Transfer for Watched<'_> {
    fn pcs(&self, at: &[usize], out: &mut [[f64; 3]]) {
        for (xyz, &i) in out.iter_mut().zip(at) {
            let rgb = [0, 1, 2].map(|c| f64::from(self.src[i][c]) / 65535.0);
            *xyz = self.profile.model.to_pcs_xyz64(rgb);
        }
    }
    fn encoded(&self, linear: &[[f64; 3]], _: &mut [[f32; 3]]) {
        self.seen.borrow_mut().extend_from_slice(linear);
    }
}

/// The linear components of a 16-bit reconstruction, which its codes hide.
pub fn colorized_linear(
    profile: &Profile,
    src: &[[u16; 4]],
    size: (u32, u32),
    plane: &[[f64; 2]],
    side: u32,
) -> Result<Vec<[f64; 3]>, String> {
    let watched = Watched {
        profile,
        src,
        seen: RefCell::default(),
    };
    let host = Hosted::<dyn Transfer>::new(&watched);
    let mut out = vec![0; 4 * src.len()];
    let answer = blood::colorize_u16(
        src.as_flattened(),
        &[size.0, size.1],
        profile.model.pcs_rows(),
        plane,
        side,
        &mut out,
        host.context(),
        0,
    );
    host.settle(answer)?;
    Ok(watched.seen.into_inner())
}

pub fn adjusted_plane(chroma: &[f32], side: u32, adjust: &Adjust) -> Result<Vec<[f64; 2]>, String> {
    neural_colorize::adjusted_plane(chroma, side, adjust)
}

/// [`Profile::rows`] over one XYZ triple.
pub fn pcs_to_linear(rows: &[[f64; 3]; 3], xyz: [f64; 3]) -> [f64; 3] {
    let mut out = [0.0; 3];
    blood::pcs_to_linear(rows, &xyz, &mut out);
    out
}

pub fn lab_to_srgb(lab: [f32; 3]) -> Option<([f32; 3], bool)> {
    crate::lab::lab_to_srgb(lab)
}

pub fn srgb_to_lab(rgb: [f32; 3]) -> Option<[f32; 3]> {
    crate::lab::srgb_to_lab(rgb)
}

/// The built-in sRGB model's rows.
pub fn srgb_rows() -> Option<[[f64; 3]; 3]> {
    crate::lab::srgb_rows()
}
