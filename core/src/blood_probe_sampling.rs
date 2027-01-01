//! The sampling kernels, for `core/tests/blood_{sampling,gaussian,spatial}.rs`: each under plain types, with a
//! float layer's visible range as an `Option` and a job as its control.

use crate::blend::BlendMode;
use crate::blood;
use crate::doc_transform::{Sampler, SourceMap};
use crate::filter_kernels::{evaluated_in, FilterKind, SampleRange};
use crate::job_control::{DrJobControl, JobContext};
use crate::ops_spatial::Frame;
use crate::plane_scale_offset::PlaneBlend;
use crate::sampling::{self, Accumulate, ColorRange, Extended, Kernel, Stored, Unorm};
use crate::sampling_disc::DiscWeight;
use crate::sampling_linear::{Linear, LinearCodes};
use crate::sampling_offset::OffsetEdge;
use crate::sampling_radial::{RadialMethod, RadialQuality};

pub use crate::plane_swatch::color_plane_hole as hole;
pub use crate::plane_swatch::{plane_fill_value, plane_ink_u16, plane_ink_u8};

/// A float layer's visible range, its least and its greatest; `None` is 8 and 16 bits.
pub type Visible = Option<([f32; 3], [f32; 3])>;
type Planes = Result<Vec<[f32; 4]>, String>;

fn range(visible: Visible) -> SampleRange {
    match visible {
        None => SampleRange::Unit,
        Some((min, max)) => SampleRange::Extended {
            visible: ColorRange { min, max },
        },
    }
}

fn kernel(code: i32) -> Kernel {
    [
        Kernel::Bilinear,
        Kernel::Bicubic,
        Kernel::Lanczos3,
        Kernel::Gaussian,
    ][code as usize]
}

fn at(plane: &[[f32; 4]]) -> impl Fn(usize) -> [f32; 4] + '_ {
    |i| plane[i]
}

pub fn alpha_floor(visible: Visible) -> f64 {
    range(visible).alpha_floor()
}

/// `color`, `resampled` and `display_bounded` of one component.
pub fn finishes(visible: Visible, channel: usize, v: f64) -> [f64; 3] {
    let range = range(visible);
    [
        range.color(v),
        range.resampled(channel, v),
        range.display_bounded(channel, v),
    ]
}

pub fn range_straight(visible: Visible, p: [f32; 4]) -> [f32; 4] {
    range(visible).straight(p)
}

/// `kind` is Blood's code, with its numbers.
pub fn evaluated(
    kind: (i32, f64, f64),
    source: [f32; 4],
    neighborhood: [f32; 4],
    visible: Visible,
) -> [f32; 4] {
    let (code, a, b) = kind;
    let kind = match code {
        0 => FilterKind::GaussianBlur,
        1 => FilterKind::UnsharpMask {
            amount: a,
            threshold: b,
        },
        2 => FilterKind::HighPass,
        3 => FilterKind::ReduceNoise {
            luminance: 0.0,
            detail: a,
            color: b,
        },
        _ => FilterKind::DustAndScratches { threshold: a },
    };
    evaluated_in(kind, source, neighborhood, &range(visible))
}

pub fn quantize(v: f32) -> (u8, u16) {
    (u8::quantize(v), u16::quantize(v))
}

/// A premultiplied sum of stored pixels, and the pixel it finishes as.
pub fn stored8<const C: usize>(samples: &[[u8; C]], weights: &[f32]) -> ([f32; C], [u8; C]) {
    stored(samples, weights)
}

pub fn stored16<const C: usize>(samples: &[[u16; C]], weights: &[f32]) -> ([f32; C], [u16; C]) {
    stored(samples, weights)
}

fn stored<T: Unorm, const C: usize>(samples: &[[T; C]], weights: &[f32]) -> ([f32; C], [T; C]) {
    let mut acc = [0.0; C];
    Stored.taps(samples, &[samples.len()], weights, &mut acc);
    (acc, sampling::straight_planes(acc))
}

pub fn extended(
    samples: &[[f32; 4]],
    weights: &[f32],
    visible: ([f32; 3], [f32; 3]),
) -> ([f32; 4], [f32; 4]) {
    let mut acc = [0.0; 4];
    Extended.taps(samples, &[samples.len()], weights, &mut acc);
    let (min, max) = visible;
    (
        acc,
        sampling::straight_extended(acc, &ColorRange { min, max }),
    )
}

/// The three tap fillers at `s`: each one's first tap and weights.
#[allow(clippy::type_complexity)]
pub fn weights(code: i32, s: f64) -> ((i64, [f32; 6]), (i64, [f32; 6]), (i64, [f64; 6])) {
    let (mut single, mut precise, mut double) = ([0.0; 6], [0.0; 6], [0.0; 6]);
    let first = kernel(code).weights(s, &mut single);
    let mut second = 0;
    blood::kernel_weights(code, true, s, &mut precise, &mut second);
    let third = kernel(code).weights_f64(s, &mut double);
    ((first, single), (second, precise), (third, double))
}

pub fn resize_fields<const C: usize>(
    source: &[[f32; C]],
    from: (u32, u32),
    to: (u32, u32),
    control: &DrJobControl,
) -> Result<Vec<[f32; C]>, String> {
    sampling::resize_fields(source, from, to, JobContext::new(control))
}

/// How a walk goes: the source's and the destination's sizes, the kernel (below 0 point sampling),
/// binary64 weights, and a report each row.
#[derive(Clone, Copy, Debug)]
pub struct Walk {
    pub source: (u32, u32),
    pub destination: (u32, u32),
    pub kernel: i32,
    pub precise: bool,
    pub reports: bool,
}

/// A walk's transform, its inverse homography with the source's offset, and the rows to walk; or a resize.
#[derive(Clone, Debug)]
pub enum Through {
    Map([f64; 9], (i32, i32), std::ops::Range<u32>),
    Resize,
}

fn walk<P: Copy, const C: usize>(
    how: &Walk,
    through: &Through,
    samples: &[P],
    blank: P,
    accumulate: impl Accumulate<P, C>,
    finish: impl Fn([f32; C]) -> P,
    control: &DrJobControl,
) -> Result<Vec<P>, String> {
    let job = JobContext::new(control);
    let mut out = vec![blank; how.destination.0 as usize * how.destination.1 as usize];
    let read = |i: usize| samples[i];
    let write = |i: usize, p: P| out[i] = p;
    match through {
        Through::Map(inverse, offset, rows) => sampling::resample_rows_into(
            how.source,
            how.destination,
            rows.clone(),
            &SourceMap::projective(inverse, *offset, (0, 0)),
            match how.kernel {
                code if code < 0 => Sampler::Nearest,
                code => Sampler::Kernel(kernel(code)),
            },
            read,
            accumulate,
            finish,
            write,
            how.reports,
            how.precise,
            job,
        )?,
        Through::Resize => sampling::resize_into(
            how.source,
            how.destination,
            kernel(how.kernel),
            read,
            accumulate,
            finish,
            write,
            how.reports,
            job,
        )?,
    }
    Ok(out)
}

pub fn walk8(
    how: &Walk,
    through: &Through,
    samples: &[[u8; 4]],
    control: &DrJobControl,
) -> Result<Vec<[u8; 4]>, String> {
    let finish = sampling::straight_unorm;
    walk(how, through, samples, [7; 4], Stored, finish, control)
}

pub fn walk_ink(
    how: &Walk,
    through: &Through,
    samples: &[[u16; 5]],
    control: &DrJobControl,
) -> Result<Vec<[u16; 5]>, String> {
    let finish = sampling::straight_planes;
    walk(how, through, samples, [7; 5], Stored, finish, control)
}

pub fn walk_float(
    how: &Walk,
    through: &Through,
    samples: &[[f32; 4]],
    visible: ([f32; 3], [f32; 3]),
    control: &DrJobControl,
) -> Planes {
    let (min, max) = visible;
    let range = ColorRange { min, max };
    let finish = |acc| sampling::straight_extended(acc, &range);
    walk(how, through, samples, [7.0; 4], Extended, finish, control)
}

/// A mask, through a caller's own closures.
pub fn walk_mask(
    how: &Walk,
    through: &Through,
    samples: &[u16],
    control: &DrJobControl,
) -> Result<Vec<u16>, String> {
    let add = |acc: &mut [f32; 1], p: u16, weight: f32| acc[0] += weight * (f32::from(p) - 9.0);
    let finish = |acc: [f32; 1]| u16::quantize(acc[0] + 9.0);
    walk(how, through, samples, 7, add, finish, control)
}

/// Stored codes that decode to their square.
struct Squares;

impl LinearCodes<u16> for Squares {
    fn linear(&self, codes: [u16; 3]) -> [f32; 3] {
        codes.map(|c| (f32::from(c) / 65535.0) * (f32::from(c) / 65535.0))
    }
    fn codes(&self, linear: [f32; 3]) -> [u16; 3] {
        linear.map(|v| (v.sqrt() * 65535.0).round() as u16)
    }
}

/// 16-bit codes in linear light, the transfer a square.
pub fn walk_linear(
    how: &Walk,
    through: &Through,
    samples: &[[u16; 4]],
    control: &DrJobControl,
) -> Result<Vec<[u16; 4]>, String> {
    let finish = |acc| crate::sampling_linear::straight_linear(acc, &Squares);
    let add = Linear(&Squares);
    walk(how, through, samples, [7; 4], add, finish, control)
}

/// Where a destination pixel's centre reads; the last argument polls the job.
pub type Place<'a> =
    dyn Fn(f64, f64, &dyn Fn() -> Result<(), String>) -> Result<[f64; 2], String> + 'a;

/// `map_into` over four binary64 sums.
pub fn map(
    how: &Walk,
    samples: &[[f32; 4]],
    map: &Place,
    control: &DrJobControl,
) -> Result<Vec<[f64; 4]>, String> {
    let mut out = vec![[7.0; 4]; how.destination.0 as usize * how.destination.1 as usize];
    sampling::map_into::<_, _, 4>(
        how.source,
        how.destination,
        kernel(how.kernel),
        |x, y, job| map(x, y, &|| job.check()),
        |i| samples[i],
        |acc, p: [f32; 4], w| (0..4).for_each(|c| acc[c] += w * f64::from(p[c])),
        |acc| acc,
        |i, acc| out[i] = acc,
        JobContext::new(control),
    )?;
    Ok(out)
}

/// Filters ▸ Blur ▸ Gaussian Blur's byte kernel, or with `fitted` off the legacy family's.
pub fn blur8(
    image: &crate::pixels::RgbaImage,
    sigma: f32,
    fitted: bool,
    control: &DrJobControl,
) -> Result<crate::pixels::RgbaImage, String> {
    let job = JobContext::new(control);
    if fitted {
        sampling::fitted_blur(image, sigma, job)
    } else {
        sampling::blur(image, sigma, job)
    }
}

/// A plane's size and the rows of a band of it.
pub type Band = ((u32, u32), std::ops::Range<u32>);

pub fn gaussian_band(
    plane: &[[f32; 4]],
    band: Band,
    sigma: f64,
    visible: Visible,
    control: &DrJobControl,
) -> Planes {
    let ((w, h), rows) = band;
    let range = range(visible);
    let job = JobContext::new(control);
    crate::sampling_gaussian::blur_band(w, h, sigma, u64::MAX, rows, &range, at(plane), job)
}

pub fn fast_band(plane: &[[f32; 4]], band: Band, sigma: f64, control: &DrJobControl) -> Planes {
    let job = JobContext::new(control);
    crate::sampling_gaussian_fast::band(band.0, sigma, band.1, at(plane), job)
}

pub fn fitted_band(
    plane: &[[f32; 4]],
    band: Band,
    radius: f64,
    visible: Visible,
    control: &DrJobControl,
) -> Planes {
    let (job, range) = (JobContext::new(control), range(visible));
    crate::gaussian_blur_filter::band(band.0, radius, band.1, &range, at(plane), job)
}

/// The recursion of a σ: `n`, `m`, `d` and the two gains.
pub fn deriche(sigma: f64) -> [f64; 14] {
    let mut out = [0.0; 14];
    blood::deriche(sigma, &mut out);
    out
}

/// The fitted line kernel: `l`, `alpha` and its pad.
pub fn fitted_line(radius: f64) -> (usize, f64, usize) {
    let (mut l, mut alpha, mut pad) = (0, 0.0, 0);
    blood::fitted_line(radius, &mut l, &mut alpha, &mut pad);
    (l, alpha, pad)
}

pub fn median_band(plane: &[[f32; 4]], band: Band, radius: f64, control: &DrJobControl) -> Planes {
    let ((w, h), rows) = band;
    let job = JobContext::new(control);
    crate::sampling_rank::median_band(w, h, radius, u64::MAX, rows, at(plane), job)
}

/// A box over `values`, a plane of `size`, reading `before` and `after`.
pub fn box_sum(
    values: &[f64],
    size: (usize, usize),
    window: (usize, usize),
    control: &DrJobControl,
) -> Result<Vec<f64>, String> {
    let job = JobContext::new(control);
    let (read, (w, h)) = (|i: usize| values[i], size);
    crate::sampling_box::box_sum_window(read, w, h, window.0, window.1, job)
}

pub fn box_pair(
    values: &[f64],
    size: (usize, usize),
    width: u32,
    control: &DrJobControl,
) -> Result<Vec<f64>, String> {
    let job = JobContext::new(control);
    crate::sampling_box::box_pair(|i| values[i], size.0, size.1, width, job)
}

/// A stream driven as `script` says, `true` a push and `false` an emission: each step's answer, with
/// whether a row was ready before it.
#[allow(clippy::type_complexity)]
pub fn box_stream(
    values: &[f64],
    size: (usize, usize),
    window: (usize, usize),
    script: &[bool],
    control: &DrJobControl,
) -> Vec<(bool, Result<Vec<f64>, String>)> {
    let job = JobContext::new(control);
    let rows = crate::sampling_box::BoxRows::window(size.0, size.1, window.0, window.1);
    let mut rows = rows.expect("memory");
    let step = |&push: &bool| {
        let ready = rows.ready();
        let answer = if push {
            rows.push(|i| values[i], job).map(|()| Vec::new())
        } else {
            rows.emit(job).map(<[f64]>::to_vec)
        };
        (ready, answer)
    };
    script.iter().map(step).collect()
}

pub use crate::gaussian_plane::nearest_odd;
pub use crate::style_plane_ops::{downsample_factor, feather_radius, reduced_sigma};

/// `gaussian_plane`'s feather at `radius`, or with `schedule` `plane_blur` at that sigma.
pub fn feather8(
    plane: &mut [u8],
    size: (u32, u32),
    radius: f32,
    schedule: bool,
    control: &DrJobControl,
) -> Result<(), String> {
    let job = JobContext::new(control);
    if schedule {
        crate::plane_blur::bytes_with_job(plane, size.0, size.1, radius, job)
    } else {
        crate::gaussian_plane::feather(plane, size.0, size.1, radius, job)
    }
}

/// [`feather8`] over floats.
pub fn feather32(
    plane: &mut [f32],
    size: (u32, u32),
    radius: f32,
    schedule: bool,
    control: &DrJobControl,
) -> Result<(), String> {
    let job = JobContext::new(control);
    if schedule {
        crate::plane_blur::floats(plane, size.0, size.1, radius, job)
    } else {
        crate::gaussian_plane::feather(plane, size.0, size.1, radius, job)
    }
}

/// How a disc weighs its pixels.
#[derive(Clone, Copy, Debug)]
pub enum Weight<'a> {
    Even,
    Highlight(f64, f64),
    Held(&'a [f64]),
}

pub fn disc_plane(
    plane: &[[f32; 4]],
    size: (u32, u32),
    radii: &[f64],
    most: u32,
    weight: Weight,
    alpha_floor: f64,
    control: &DrJobControl,
) -> Planes {
    let held = |i: usize| match weight {
        Weight::Held(values) => values[i],
        _ => unreachable!("only a held disc asks"),
    };
    let weight = match weight {
        Weight::Even => DiscWeight::Even,
        Weight::Highlight(brightness, threshold) => DiscWeight::Highlight {
            brightness,
            threshold,
        },
        Weight::Held(_) => DiscWeight::Held(&held),
    };
    let radius_at = |x: usize, y: usize| radii[y * size.0 as usize + x];
    let job = JobContext::new(control);
    crate::sampling_disc::disc_plane(at(plane), size, radius_at, most, weight, alpha_floor, job)
}

/// A Radial Blur: the amount, Zoom, the quality (0 Draft, 1 Good, 2 Best) and the frame.
#[derive(Clone, Copy, Debug)]
pub struct Radial {
    pub amount: u32,
    pub zoom: bool,
    pub quality: u8,
    pub frame: Option<[u32; 4]>,
}

fn frame(f: Option<[u32; 4]>) -> Option<Frame> {
    f.map(|[x, y, width, height]| Frame {
        x,
        y,
        width,
        height,
    })
}

impl Radial {
    fn terms(self) -> (RadialMethod, RadialQuality) {
        let method = if self.zoom {
            RadialMethod::Zoom
        } else {
            RadialMethod::Spin
        };
        let quality = match self.quality {
            0 => RadialQuality::Draft,
            1 => RadialQuality::Good,
            _ => RadialQuality::Best,
        };
        (method, quality)
    }
}

/// The plan's work, or its refusal.
pub fn radial_work(size: (u32, u32), ask: Radial, cap: u64) -> Result<u64, String> {
    let (method, quality) = ask.terms();
    crate::sampling_radial::radial_plan(size, ask.amount, method, quality, frame(ask.frame), cap)
        .map(|(_, work)| work)
}

pub fn radial_plane(
    plane: &[[f32; 4]],
    size: (u32, u32),
    ask: Radial,
    center: (f64, f64),
    visible: Visible,
    control: &DrJobControl,
) -> Planes {
    let (method, quality) = ask.terms();
    crate::sampling_radial::radial_plane(
        at(plane),
        size,
        ask.amount,
        method,
        quality,
        center,
        frame(ask.frame),
        &range(visible),
        JobContext::new(control),
    )
}

pub fn sample_exact(
    plane: &[[f32; 4]],
    size: (usize, usize),
    q: (f64, f64),
    interpolate: bool,
) -> [f64; 4] {
    crate::sampling_radial::sample_exact(&at(plane), size, q, interpolate)
}

pub fn motion_plane(
    plane: &[[f32; 4]],
    size: (u32, u32),
    angle: f64,
    distance: u32,
    visible: Visible,
    control: &DrJobControl,
) -> Planes {
    let (range, job) = (range(visible), JobContext::new(control));
    crate::sampling_motion::motion_plane(at(plane), size, angle, distance, &range, job)
}

/// `edge`: 0 Transparent, 1 Fill, 2 Repeat, 3 Wrap.
pub fn offset_plane(
    plane: &[[f32; 4]],
    size: (u32, u32),
    by: (i64, i64),
    edge: (u8, f32),
    within: Option<[u32; 4]>,
    control: &DrJobControl,
) -> Planes {
    let edge = match edge {
        (0, _) => OffsetEdge::Transparent,
        (1, fill) => OffsetEdge::Fill(fill),
        (2, _) => OffsetEdge::Repeat,
        _ => OffsetEdge::Wrap,
    };
    let (within, job) = (frame(within), JobContext::new(control));
    crate::sampling_offset::offset_plane(at(plane), size, by.0, by.1, edge, within, job)
}

/// Apply Image's blend of one pixel, or the refusal of its scale and offset.
#[allow(clippy::too_many_arguments)]
pub fn plane_blend(
    mode: BlendMode,
    scale: f32,
    offset: f32,
    b: [f32; 3],
    s: [f32; 3],
    opacity: f32,
    xy: (i64, i64),
) -> Result<[f32; 3], &'static str> {
    Ok(PlaneBlend::new(mode, scale, offset)?.triple(b, s, opacity, xy))
}

/// `doc_plane`'s table blend of one pixel.
pub fn blend_triple(
    mode: BlendMode,
    b: [f32; 3],
    s: [f32; 3],
    opacity: f32,
    xy: (i64, i64),
) -> [f32; 3] {
    let kind = crate::blend::blend_kind(mode);
    crate::doc_plane::blend_triple(b, s, opacity, kind, xy)
}

pub fn difference(t: [f32; 4], s: [f32; 4]) -> [f32; 4] {
    let subtract = crate::layer_detail::float_subtract().expect("a separable Subtract");
    crate::layer_detail::difference(subtract, t, s)
}

/// The decoded detail, the transfer a square.
pub fn decoded(t: [u16; 4], s: [u16; 4]) -> [u16; 4] {
    let blend = crate::layer_detail::decoded_blend().expect("in range");
    crate::layer_detail::decoded(blend, &Squares, t, s)
}

pub use crate::thumbnail_reduce::area_split;

/// A plane reduced, each row in runs of at most `run` samples.
#[allow(clippy::type_complexity)]
pub fn box_reduced(
    plane: &[u16],
    size: (u32, u32),
    k: u32,
    run: usize,
    control: &DrJobControl,
) -> Result<Option<(Vec<u8>, u32, u32)>, String> {
    let job = JobContext::new(control);
    let value = |v: u16| (v >> 8) as u8;
    let (w, h) = size;
    if run == 0 {
        return crate::thumbnail_reduce::box_reduced(plane, w, h, k, value, job);
    }
    let row = |y: u32| {
        let row = &plane[(y * w) as usize..((y + 1) * w) as usize];
        row.chunks(run)
            .enumerate()
            .map(move |(i, samples)| ((i * run) as u32, samples))
    };
    crate::thumbnail_reduce::box_reduced_rows(w, h, k, row, value, job)
}

/// One row's sums into its band and the next: row `y` of `h` in `sh` bands, cut at `ends`, into boxes
/// `sw` across.
pub fn box_row(
    values: &[u8],
    ends: &[u32],
    (y, h, sh): (u32, u32, u32),
    sw: usize,
) -> (Vec<f64>, Vec<f64>) {
    let (mut current, mut next) = (vec![0.0; sw], vec![0.0; sw]);
    blood::box_row(values, ends, y, h, sh, &mut current, &mut next);
    (current, next)
}

/// Whether the reader's own refusal and panic come back through the kernel that stopped on them.
pub fn stopped_by_its_reader(plane: &[[f32; 4]], size: (u32, u32), panics: bool) -> String {
    let refuse = |x: f64, _: f64, _: JobContext<'_>| {
        assert!(!panics || x < 3.0, "the reader's own words");
        if x < 3.0 {
            Ok([x, x])
        } else {
            Err("a refusal of its own".into())
        }
    };
    sampling::map_into::<_, _, 1>(
        size,
        size,
        Kernel::Bilinear,
        refuse,
        |i| plane[i],
        |acc, p: [f32; 4], w| acc[0] += w * f64::from(p[0]),
        |acc| acc,
        |_, _| {},
        JobContext::NONE,
    )
    .expect_err("the reader stops it")
}

/// A Blood trap under a reader a Blood kernel called: the accumulator is one value short.
pub fn trapped_inside_a_reader() {
    let read = |_: usize| {
        let mut out = [0.0; 3];
        blood::filter_straight(&SampleRange::Unit.record(), &[1.0; 4], &mut out);
        [0.0; 4]
    };
    let job = JobContext::NONE;
    let _ = crate::sampling_gaussian_fast::band((8, 8), 5.0, 0..8, read, job);
}
