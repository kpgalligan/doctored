//! The image operations, the filters' own planes, Liquify, the edge stage and Depth Blur, for
//! `core/tests/blood_{ops,refine,liquify}.rs`: each under plain types, with a float layer's visible range as an
//! `Option` and a job as its control.

use serde_json::{Map, Value};

use crate::blood;
use crate::depth_blur::{DepthBlur, Scene};
use crate::display_encoding::DisplayEncoding;
use crate::edge_refine::{self, EdgeRefine};
use crate::filter_kernels::{FilterKind, Neighborhood, SampleRange};
use crate::icc::IccProfile;
use crate::icc_transform::{MatrixTrc, PrecisionToneEncoder};
use crate::job_control::{DrJobControl, JobContext};
use crate::liquify::{Grid, LiquifyField, LiquifyStroke, LiquifyTool};
use crate::ops_spatial::{Frame, SpatialKernel, TiltShift};
use crate::pixels::RgbaImage;
use crate::reference_point::{self, ReferenceOp};
use crate::rng::SplitMix64;
use crate::sampling::ColorRange;
use crate::sampling_linear::LinearUnit;
use crate::{ops, ops_filters, ops_photographic, style_composite};

pub use super::probe_detail::Picture;
pub use super::probe_sampling::Visible;

type Planes = Result<Vec<[f32; 4]>, String>;

fn range(visible: Visible) -> SampleRange {
    match visible {
        None => SampleRange::Unit,
        Some((min, max)) => SampleRange::Extended {
            visible: ColorRange { min, max },
        },
    }
}

/// A flat-image operation or filter over bytes, with its arguments.
#[derive(Clone, Debug)]
pub enum Op {
    Adjust([f32; 3]),
    Grayscale,
    Invert,
    Sepia,
    Mask(Vec<u8>),
    Sharpen(f32),
    HueRotate(f32),
    /// The black points, the white points and the gammas.
    Levels([[f32; 3]; 3]),
    Threshold(f32),
    Posterize(u32),
    Pixelate(u32),
    Noise(f32, u64),
    EdgeDetect,
    Emboss,
}

/// `None` where the operation refuses its arguments.
pub fn bytes(op: &Op, img: &RgbaImage) -> Option<RgbaImage> {
    match op {
        Op::Adjust([b, c, s]) => Some(ops::adjust(img, *b, *c, *s)),
        Op::Grayscale => Some(ops::grayscale(img)),
        Op::Invert => Some(ops::invert(img)),
        Op::Sepia => Some(ops::sepia(img)),
        Op::Mask(mask) => ops::apply_mask(img, mask),
        Op::Sharpen(amount) => ops::sharpen(img, *amount),
        Op::HueRotate(degrees) => ops_filters::hue_rotate(img, *degrees),
        Op::Levels([black, white, gamma]) => {
            ops_filters::levels_channels(img, *black, *white, *gamma)
        }
        Op::Threshold(level) => ops_filters::threshold(img, *level),
        Op::Posterize(levels) => ops_filters::posterize(img, *levels),
        Op::Pixelate(block) => ops_filters::pixelate(img, *block),
        Op::Noise(amount, seed) => ops_filters::noise(img, *amount, *seed),
        Op::EdgeDetect => Some(ops_filters::edge_detect(img)),
        Op::Emboss => Some(ops_filters::emboss(img)),
    }
}

pub fn hue_rotate_matrix(degrees: f32) -> [[f32; 3]; 3] {
    ops_filters::hue_rotate_matrix(degrees)
}

/// The Sobel gradient of nine samples in row-major order.
pub fn sobel_gradient(around: [f32; 9]) -> [f32; 2] {
    let mut out = [0.0; 2];
    blood::sobel_gradient(&around, &mut out);
    out
}

/// Three pixels' draws from the stream of `seed`: additive deltas, then `rgb` made relative, then
/// deltas again.
pub fn noise(seed: u64, amount: f32, mut rgb: [f32; 3]) -> [[f32; 3]; 3] {
    let mut rng = SplitMix64::new(seed);
    let first = ops_filters::noise_deltas(&mut rng, amount);
    ops_filters::noise_relative(&mut rgb, &mut rng, amount);
    [first, rgb, ops_filters::noise_deltas(&mut rng, amount)]
}

pub fn pixelate_mean(sum_ca: [u64; 3], sum_a: u64, count: u64) -> [f64; 4] {
    ops_filters::pixelate_mean(sum_ca, sum_a, count)
}

pub fn relief_plane(
    (plane, size): Picture,
    emboss: bool,
    visible: Visible,
    control: &DrJobControl,
) -> Planes {
    let (range, job) = (range(visible), JobContext::new(control));
    ops_filters::relief_plane(|i| plane[i], size, emboss, &range, job)
}

pub fn pixelate_plane((plane, size): Picture, block: u32, control: &DrJobControl) -> Planes {
    ops_filters::pixelate_plane_f32(|i| plane[i], size, block, JobContext::new(control))
}

/// A destructive photographic filter over bytes: High Pass at this sigma, Dust & Scratches at this radius
/// and threshold, or Reduce Noise at this sigma, luminance, detail and colour.
#[derive(Clone, Copy, Debug)]
pub enum Photo {
    HighPass(f64),
    Dust(f64, f64),
    Denoise(f64, f64, f64, f64),
}

pub fn photographic(
    photo: Photo,
    img: &RgbaImage,
    control: &DrJobControl,
) -> Result<RgbaImage, String> {
    let (neighborhood, kind) = match photo {
        Photo::HighPass(sigma) => (Neighborhood::Gaussian { sigma }, FilterKind::HighPass),
        Photo::Dust(radius, threshold) => (
            Neighborhood::Rank { radius },
            FilterKind::DustAndScratches { threshold },
        ),
        Photo::Denoise(sigma, luminance, detail, color) => (
            Neighborhood::Denoise {
                sigma,
                luminance,
                luma: true,
                chroma: true,
            },
            FilterKind::ReduceNoise {
                luminance,
                detail,
                color,
            },
        ),
    };
    let done = ops_photographic::apply(img, neighborhood, kind, JobContext::new(control))?;
    Ok(done.expect("a filtered image"))
}

/// Unsharp Mask of `runs` at a sigma, an amount and a threshold, over 8- or 16-bit samples.
pub fn unsharp8(
    runs: &[&[[u8; 4]]],
    size: (u32, u32),
    [sigma, amount, threshold]: [f64; 3],
    control: &DrJobControl,
) -> Result<Option<Vec<[u8; 4]>>, String> {
    let count = runs.iter().map(|run| run.len()).sum();
    let (runs, job) = (runs.iter().copied(), JobContext::new(control));
    ops_photographic::unsharp_mask_runs(runs, count, size, sigma, amount, threshold, job)
}

/// [`unsharp8`] at 16 bits.
pub fn unsharp16(
    runs: &[&[[u16; 4]]],
    size: (u32, u32),
    [sigma, amount, threshold]: [f64; 3],
    control: &DrJobControl,
) -> Result<Option<Vec<[u16; 4]>>, String> {
    let count = runs.iter().map(|run| run.len()).sum();
    let (runs, job) = (runs.iter().copied(), JobContext::new(control));
    ops_photographic::unsharp_mask_runs(runs, count, size, sigma, amount, threshold, job)
}

fn corners(f: Frame) -> [u32; 4] {
    [f.x, f.y, f.width, f.height]
}

pub fn coverage_frame(size: (u32, u32), weights: &[u16]) -> Option<[u32; 4]> {
    crate::ops_spatial::coverage_frame(size, |i| weights[i]).map(corners)
}

pub fn frame_or_plane(frame: Option<[u32; 4]>, size: (u32, u32)) -> Result<[u32; 4], String> {
    let frame = frame.map(|[x, y, width, height]| Frame {
        x,
        y,
        width,
        height,
    });
    crate::ops_spatial::frame_or_plane(frame, size).map(corners)
}

/// A spatial filter with a plane or a combine step of its own.
#[derive(Clone, Copy, Debug)]
pub enum Spatial {
    BoxBlur(u32),
    /// Its combine step alone is here.
    Surface,
    /// The amount, the size, the roughness and the seed.
    Grain(f64, f64, f64, u64),
    /// The seed, the two colours, High contrast and Difference.
    Clouds(u64, [[u8; 3]; 2], bool, bool),
    /// The radius, the centre, the angle, the focus and the transition.
    Tilt(u32, [f64; 2], f64, f64, f64),
    /// A filter whose plane is its final sample.
    Final,
}

impl Spatial {
    fn kernel(self) -> SpatialKernel {
        match self {
            Spatial::BoxBlur(radius) => SpatialKernel::BoxBlur { radius },
            Spatial::Surface => SpatialKernel::SurfaceBlur {
                radius: 1,
                threshold: 2.0,
            },
            Spatial::Grain(amount, size, roughness, seed) => SpatialKernel::AddGrain {
                amount,
                size,
                roughness,
                seed,
            },
            Spatial::Clouds(seed, [foreground, background], high_contrast, difference) => {
                SpatialKernel::Clouds {
                    seed,
                    foreground,
                    background,
                    high_contrast,
                    difference,
                }
            }
            Spatial::Tilt(radius, center, angle, focus, transition) => SpatialKernel::TiltShift {
                radius,
                center: center.into(),
                angle,
                focus,
                transition,
            },
            Spatial::Final => SpatialKernel::Offset {
                horizontal: 1,
                vertical: 0,
                edge: crate::sampling_offset::OffsetEdge::Wrap,
                frame: None,
            },
        }
    }

    pub fn combine(self, source: [f32; 4], sample: [f32; 4], visible: Visible) -> [f32; 4] {
        self.kernel().combine_in(source, sample, &range(visible))
    }

    pub fn plane(self, (plane, size): Picture, visible: Visible, control: &DrJobControl) -> Planes {
        let (range, job) = (range(visible), JobContext::new(control));
        self.kernel()
            .plane_in(|i| plane[i], size, u64::MAX, &range, job)
    }

    pub fn bytes(self, img: &RgbaImage, control: &DrJobControl) -> Result<RgbaImage, String> {
        crate::ops_spatial::spatial_bytes(img, self.kernel(), JobContext::new(control))
    }
}

/// The normal draw at a pixel, Tilt-Shift's radius there on a plane of `size` (`tilt` is
/// [`Spatial::Tilt`]'s), Add Grain's delta of `grain` for an amount at a luma, and its plane's value for the
/// size and the roughness of `mix` where the field blurred to `mix[2]`.
pub fn spatial_numbers(
    seed: u64,
    at: (usize, usize),
    tilt: (u32, [f64; 2], f64, f64, f64),
    size: (u32, u32),
    grain: (f64, f32, f64),
    mix: [f64; 3],
) -> [f64; 4] {
    let (radius, center, angle, focus, transition) = tilt;
    let tilt = TiltShift {
        radius: f64::from(radius),
        center,
        angle,
        focus,
        transition,
    };
    let (amount, sample, luma) = grain;
    let mut out = [0.0; 4];
    blood::spatial_numbers(
        seed,
        &[at.0, at.1],
        &[tilt],
        &[size.0 as usize, size.1 as usize],
        sample,
        &[amount, luma],
        &mix,
        &mut out,
    );
    out
}

pub fn cloud_value(seed: u64, at: (u32, u32), high_contrast: bool) -> f64 {
    let mut out = 0.0;
    blood::cloud_value(seed, at.0, at.1, high_contrast, &mut out);
    out
}

pub fn rotate_canvas_map(matrix: [f64; 6], before: (u32, u32)) -> [f64; 6] {
    reference_point::rotate_canvas_map(matrix, before)
}

pub fn mapped(point: (i32, i32), matrix: [f64; 6]) -> Option<(i32, i32)> {
    reference_point::mapped(ReferenceOp::Transform, point, matrix)
}

/// `offsets` are the record's before the op and after it.
pub fn mapped_anchor(
    anchor: [i32; 2],
    matrix: [f64; 6],
    offsets: [(i32, i32); 2],
) -> Option<[i32; 2]> {
    let [before, after] = offsets;
    reference_point::mapped_anchor(ReferenceOp::Transform, anchor, matrix, before, after)
}

/// The exact turn a canvas map is: R90, R180, R270, FlipH and FlipV in this order.
pub fn turn(matrix: [f64; 6]) -> Option<u32> {
    let (mut out, mut found) = (0, false);
    blood::reference_turn(&matrix, &mut out, &mut found);
    found.then_some(out)
}

pub fn mix_planes<const N: usize>(a: [f32; N], b: [f32; N], t: f32, clamp: bool) -> [f32; N] {
    style_composite::mix_premultiplied_planes(a, b, t, clamp)
}

pub fn signed_distance(
    size: (usize, usize),
    inside: &[bool],
    control: &DrJobControl,
) -> Result<Vec<f32>, String> {
    let job = JobContext::new(control);
    crate::doc_select::signed_distance_from_membership(size.0, size.1, |i| inside[i], job)
}

pub fn area_includes(area: &[u8]) -> Result<bool, String> {
    edge_refine::area_includes(area)
}

/// The edge stage at a radius, with Smart Radius or without.
pub fn refine(
    guide: &[[f32; 3]],
    coverage: &[f32],
    area: Option<&[u8]>,
    size: (u32, u32),
    (radius, smart): (f32, bool),
    control: &DrJobControl,
) -> Result<Vec<f32>, String> {
    let (how, job) = (EdgeRefine { radius, smart }, JobContext::new(control));
    edge_refine::refine(|i| guide[i], coverage, area, size, how, job)
}

/// A stroke; `tool` is its place in the request's list of them.
#[derive(Clone, Debug)]
pub struct Stroke {
    pub tool: usize,
    pub size: f64,
    pub strength: f64,
    pub density: f64,
    pub continued: bool,
    pub points: Vec<[f64; 2]>,
}

impl Stroke {
    fn setting(&self) -> LiquifyStroke {
        LiquifyStroke {
            tool: [
                LiquifyTool::ForwardWarp,
                LiquifyTool::Pucker,
                LiquifyTool::Bloat,
                LiquifyTool::TwirlClockwise,
                LiquifyTool::TwirlCounterclockwise,
                LiquifyTool::Reconstruct,
                LiquifyTool::Freeze,
                LiquifyTool::Thaw,
            ][self.tool],
            size: self.size,
            strength: self.strength,
            density: self.density,
            continued: self.continued,
            points: self.points.clone(),
        }
    }
}

/// A transfer for a linear-light picture: a square, and its root.
struct Squared;

impl LinearUnit for Squared {
    fn linear(&self, encoded: [f32; 3]) -> [f32; 3] {
        encoded.map(|v| v * v)
    }
    fn encoded(&self, linear: [f32; 3]) -> [f32; 3] {
        linear.map(f32::sqrt)
    }
}

/// A plane's displacement and freeze field.
pub struct Field(LiquifyField);

impl Field {
    pub fn new(size: (u32, u32)) -> Result<Field, String> {
        LiquifyField::new(size).map(Field)
    }

    /// The strokes in order; a refusal or a cancel leaves what they had done.
    pub fn apply(&mut self, strokes: &[Stroke], control: &DrJobControl) -> Result<(), String> {
        let strokes: Vec<LiquifyStroke> = strokes.iter().map(Stroke::setting).collect();
        self.0.apply(&strokes, JobContext::new(control))
    }

    pub fn nodes(&self) -> (&[[f32; 2]], &[f32]) {
        (&self.0.displacement, &self.0.freeze)
    }

    pub fn is_identity(&self) -> bool {
        self.0.is_identity()
    }

    /// `rect` of a picture through the field; `linear` has its light in linear, by a square.
    pub fn render(
        &self,
        (picture, size): Picture,
        rect: (u32, u32, u32, u32),
        visible: Visible,
        linear: bool,
        control: &DrJobControl,
    ) -> Planes {
        let (range, job) = (range(visible), JobContext::new(control));
        let linear: Option<&dyn LinearUnit> = if linear { Some(&Squared) } else { None };
        self.0
            .render(|i| picture[i], size, rect, &range, linear, job)
    }

    pub fn render_bytes(
        &self,
        image: &RgbaImage,
        previous: Option<&RgbaImage>,
        rect: (u32, u32, u32, u32),
    ) -> Result<RgbaImage, String> {
        self.0.render_rgba8(image, previous, rect)
    }

    pub fn freeze(&self, size: (u32, u32)) -> Result<Vec<u8>, String> {
        self.0.freeze(size)
    }

    /// In binary64: the displacement and the freeze at `point`, and node `node`'s displacement after one
    /// dab of a moving tool (its centre, its motion and its weight), NaN where it stays.
    pub fn numbers(
        &self,
        stroke: &Stroke,
        dab: [f64; 5],
        node: (usize, usize),
        point: [f64; 2],
    ) -> [f64; 5] {
        let mut out = [0.0; 5];
        blood::liquify_numbers(
            &[self.0.grid],
            &stroke.setting().record(),
            &self.0.displacement,
            &self.0.freeze,
            &dab,
            &[node.0, node.1],
            &point,
            &mut out,
        );
        out
    }
}

/// The summed dab boxes of a stroke on a plane.
pub fn stroke_work(size: (u32, u32), stroke: &Stroke) -> u64 {
    Grid::of(size).work(&stroke.setting()).0
}

/// The display encoding of an sRGB document.
pub struct Display {
    model: MatrixTrc,
    encoder: PrecisionToneEncoder,
}

impl Display {
    pub fn srgb() -> Display {
        let model = IccProfile::srgb().model().expect("a matrix model").clone();
        let encoder = PrecisionToneEncoder::new(&model).expect("an encoder");
        Display { model, encoder }
    }

    fn encoding(&self) -> DisplayEncoding<'_> {
        DisplayEncoding::new(&self.model, &self.encoder).expect("a slope at white")
    }

    pub fn encode(&self, linear: [f32; 4]) -> [f32; 4] {
        self.encoding().encode(linear)
    }

    pub fn decode(&self, code: [f32; 4]) -> [f32; 4] {
        self.encoding().decode(code)
    }

    pub fn scaled(&self, rgb: [f32; 3], op: &dyn Fn([f32; 3]) -> [f32; 3]) -> [f32; 3] {
        self.encoding().scaled(rgb, op)
    }

    pub fn decode_changed(&self, linear: [f32; 4], code: [f32; 4], result: [f32; 4]) -> [f32; 4] {
        self.encoding().decode_changed(linear, code, result)
    }
}

/// A Depth Blur request over a picture; a float layer (`visible`) takes `display`.
pub fn depth_blur(
    request: &Map<String, Value>,
    (plane, size): Picture,
    visible: Visible,
    display: &Display,
    control: &DrJobControl,
) -> Planes {
    let request = DepthBlur::parse(request)?;
    let encoding = display.encoding();
    let encoding = visible.is_some().then_some(&encoding);
    let job = JobContext::new(control);
    request.plane_in(|i| plane[i], size, &range(visible), encoding, job)
}

/// A request's focus as a depth.
pub fn depth_focus(request: &Map<String, Value>) -> Result<f64, String> {
    DepthBlur::parse(request)?.focus()
}

pub fn depth_max_radius(size: (u32, u32)) -> u32 {
    DepthBlur::max_radius(size)
}

/// A frame's reduction to its field, and the field's size.
pub fn depth_field_size(frame: (usize, usize)) -> (usize, usize, usize) {
    DepthBlur::field_size(frame.0, frame.1)
}

/// A model's samples as the nearness.
pub fn depth_normalized(mut raw: Vec<f32>) -> Result<Vec<f32>, i32> {
    match blood::depth_normalize(&mut raw) {
        blood::DONE => Ok(raw),
        refused => Err(refused),
    }
}

/// The depth, the subject and the blur's radius at a plane pixel in binary64, `None` outside the frame:
/// `sizes` are the plane's and the field's, `radius` the focus, Focal Range, Blur Strength and the largest
/// radius, and `field` the nearness and the subject.
pub fn depth_numbers(
    sizes: [[usize; 2]; 2],
    frame: [usize; 4],
    radius: (f64, f64, f64, u32),
    field: (&[f32], &[f32]),
    at: (usize, usize),
) -> Option<[f64; 3]> {
    let (focus, focal_range, blur_strength, reach) = radius;
    let scene = Scene {
        plane: sizes[0],
        frame,
        field: sizes[1],
        focus,
        focal_range,
        blur_strength,
        reach,
    };
    let (mut out, mut found) = ([0.0; 3], false);
    blood::depth_numbers(&[scene], field.0, field.1, at.0, at.1, &mut out, &mut found);
    found.then_some(out)
}
