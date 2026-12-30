//! The photographic kernels the destructive filters share (Gaussian Blur,
//! Unsharp Mask, High Pass, Reduce Noise, Dust & Scratches: `ops_photographic`,
//! `ops_spatial`, `selected_filter`, `doc_export`). An operator is a
//! NEIGHBORHOOD plus a COMBINE step, and the two are dispatched here from one
//! `Neighborhood` value so a plane and its forecast can never disagree.
//!
//! Three operators read the same normalized Gaussian neighborhood
//! (`sampling_gaussian`): binary64 sigma in source pixels, `ceil(3*sigma)`
//! support below σ4 and the radius-independent recursive Gaussian
//! (untruncated) from σ4 up, clamped edges, premultiplied encoded-profile
//! sampling. Only their combine step differs. (A 32-bit float layer's
//! Gaussian is the FIR at every σ; `sampling_gaussian::runs_fast` says why.)
//!
//! Gaussian blur replaces the sample outright, so it filters alpha as well.
//! The other four write COLOR only: alpha is passed through exactly, and a
//! sample whose input alpha is zero is left exactly alone, so a hidden colour
//! can never be sharpened into view. Unsharp Mask and High Pass clamp their
//! straight output to [0,1] — sharpening and the High Pass pivot both
//! overshoot.
//!
//! That is the 8- and 16-bit rule, [`SampleRange::Unit`]. A 32-bit float
//! layer runs the same kernels at [`SampleRange::Extended`]: colour is
//! never clamped to 0…1, alpha is at most 1, and an output alpha below 2^-24
//! is transparent black. `evaluated` in `blood/filter_kernels.blood` states the
//! Gaussian family's float rules where it computes them.
//!
//! The neighbourhoods, their choice, the combine steps and the range's clamps are Blood's
//! (`blood/filter_kernels.blood`). The plans are here, and what a pass works in is allocated here.
use crate::blood;
use crate::blood_host::{Hosted, Pixels, Read};
use crate::job_control::JobContext;
use crate::precision_image::reserved_vec;
use crate::sampling::ColorRange;

/// What the evaluator does with its operator's neighborhood sample.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum FilterKind {
    GaussianBlur,
    UnsharpMask {
        amount: f64,
        threshold: f64,
    },
    HighPass,
    /// `luminance` is a neighborhood parameter and is carried only so the
    /// bypass rule can read it; the combine step never uses it.
    ReduceNoise {
        luminance: f64,
        detail: f64,
        color: f64,
    },
    DustAndScratches {
        threshold: f64,
    },
}

impl FilterKind {
    /// Blood's code for the kind, with its two numbers.
    fn code(self) -> (i32, f64, f64) {
        match self {
            FilterKind::GaussianBlur => (0, 0.0, 0.0),
            FilterKind::UnsharpMask { amount, threshold } => (1, amount, threshold),
            FilterKind::HighPass => (2, 0.0, 0.0),
            FilterKind::ReduceNoise { detail, color, .. } => (3, detail, color),
            FilterKind::DustAndScratches { threshold } => (4, threshold, 0.0),
        }
    }
}

/// The spatial pass one operator needs before its pointwise combine. Every
/// other parameter an operator reads is a COMBINE parameter and stays out of
/// this value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Neighborhood {
    /// Premultiplied separable Gaussian. `gaussian_blur`, `unsharp_mask` and
    /// `high_pass` all resolve to this one, identically.
    Gaussian { sigma: f64 },
    /// Straight per-channel lower median over the lattice disc `D(radius)`,
    /// with alpha deciding membership.
    Rank { radius: f64 },
    /// Alpha-weighted guided denoise. `detail` and `color` are combine
    /// parameters and are deliberately absent.
    Denoise {
        sigma: f64,
        luminance: f64,
        luma: bool,
        chroma: bool,
    },
}

/// A [`Neighborhood`] as Blood reads it.
#[repr(C)]
pub(crate) struct NeighborhoodRecord {
    kind: u32,
    halves: u32,
    reach: f64,
    luminance: f64,
}

impl Neighborhood {
    fn record(self) -> NeighborhoodRecord {
        let (kind, halves, reach, luminance) = match self {
            Self::Gaussian { sigma } => (0, 0, sigma, 0.0),
            Self::Rank { radius } => (1, 0, radius, 0.0),
            Self::Denoise {
                sigma,
                luminance,
                luma,
                chroma,
            } => (2, u32::from(luma) + 2 * u32::from(chroma), sigma, luminance),
        };
        NeighborhoodRecord {
            kind,
            halves,
            reach,
            luminance,
        }
    }
}

/// Straight colour from a premultiplied neighborhood average. Alpha zero has
/// no colour to recover.
pub(crate) fn straight(value: [f32; 4]) -> [f32; 4] {
    SampleRange::Unit.straight(value)
}

/// The sample domain a kernel finishes in: the two depths' clamps and alpha
/// floors, written once so every kernel asks the same value.
///
/// `Unit` is 8 and 16 bits. Its arms are the expressions the kernels held
/// before the float route existed, so their output is bit-identical.
/// `Extended` is a 32-bit float layer (linear light, any finite colour):
/// `visible` is the layer's own visible RGB range
/// (`precision_sampling::visible_range`), the D3 clamp of `float_document`'s
/// module doc. The kernels with a negative lobe need it (Lens Correction's
/// and Liquify's Catmull-Rom); the Gaussian's finish and the five means'
/// (`ops_spatial::SpatialKernel::combine_in`) share it, where it can only
/// absorb rounding.
#[derive(Clone, Copy, Debug)]
pub(crate) enum SampleRange {
    Unit,
    Extended { visible: ColorRange },
}

/// A [`SampleRange`] as Blood reads it.
#[repr(C)]
pub(crate) struct RangeRecord {
    extended: u32,
    visible: ColorRange,
}

impl SampleRange {
    pub(crate) fn record(&self) -> [RangeRecord; 1] {
        let (extended, visible) = match self {
            Self::Unit => (0, ColorRange::UNIT),
            Self::Extended { visible } => (1, *visible),
        };
        [RangeRecord { extended, visible }]
    }

    /// The output alpha below which a pixel is transparent black. `Unit`:
    /// half a 16-bit code, which quantizes to 0 at either depth
    /// (`ops_spatial::box_plane` says why a colour is not divided out below
    /// it). `Extended`: `sampling::EXTENDED_ALPHA_FLOOR` (2^-24), the floor
    /// float geometry already uses, for the reasons on that constant.
    pub(crate) fn alpha_floor(&self) -> f64 {
        let mut out = 0.0;
        blood::filter_alpha_floor(&self.record(), &mut out);
        out
    }

    fn finish(&self, rule: i32, channel: usize, v: f64) -> f64 {
        let mut out = 0.0;
        blood::filter_finish(&self.record(), rule, channel, v, &mut out);
        out
    }

    /// A colour component a combine step produced (Unsharp Mask's sharpened
    /// value, High Pass's detail): clamped to 0…1 at `Unit`, kept as computed
    /// at `Extended`.
    pub(crate) fn color(&self, v: f64) -> f64 {
        self.finish(0, 0, v)
    }

    /// Colour component `channel` (0 red, 1 green, 2 blue) of a resample
    /// whose kernel has a negative lobe (Catmull-Rom): clamped to 0…1 at
    /// `Unit`, and at `Extended` to the layer's visible range. The five means
    /// finish their un-premultiplied colour with it too.
    pub(crate) fn resampled(&self, channel: usize, v: f64) -> f64 {
        self.finish(1, channel, v)
    }

    /// Colour component `channel` of a relief finish (Emboss, Edge Detect:
    /// `ops_filters::relief_plane`): clamped to 0…1 at `Unit`, and at
    /// `Extended` to `[min(0, visible.min[c]), max(1, visible.max[c])]`.
    pub(crate) fn display_bounded(&self, channel: usize, v: f64) -> f64 {
        self.finish(2, channel, v)
    }

    /// Straight colour from a premultiplied Gaussian-family sample. `Unit`
    /// is [`straight`], `Extended` `sampling::straight_extended`.
    pub(crate) fn straight(&self, premultiplied: [f32; 4]) -> [f32; 4] {
        let mut out = [0.0; 4];
        blood::filter_straight(&self.record(), &premultiplied, &mut out);
        out
    }
}

/// Bytes and work for one operator's spatial pass. Paired with
/// [`neighborhood_plane`] — the SAME match — so an operator can never be
/// admitted by a forecast it does not spend, or refused by one it does not pay.
/// `cap` is the caller's ceiling: `MAX_DESTRUCTIVE_WORK` for a one-shot
/// filter.
pub(crate) fn neighborhood_plan(
    neighborhood: Neighborhood,
    dimensions: (u32, u32),
    cap: u64,
) -> Result<(u64, u64), String> {
    neighborhood_plan_in(neighborhood, dimensions, &SampleRange::Unit, cap)
}

/// [`neighborhood_plan`] in `range`, paired with [`neighborhood_plane_in`].
/// Only the Gaussian reads the range: a float layer's is the FIR at every σ
/// (`sampling_gaussian::plan_bounded`).
pub(crate) fn neighborhood_plan_in(
    neighborhood: Neighborhood,
    dimensions: (u32, u32),
    range: &SampleRange,
    cap: u64,
) -> Result<(u64, u64), String> {
    match neighborhood {
        Neighborhood::Gaussian { sigma } => {
            crate::sampling_gaussian::plan_bounded(dimensions.0, dimensions.1, sigma, range, cap)
        }
        Neighborhood::Rank { radius } => {
            crate::sampling_rank::plan_bounded(dimensions.0, dimensions.1, radius, cap)
        }
        Neighborhood::Denoise {
            sigma,
            luma,
            chroma,
            ..
        } => crate::sampling_denoise::plan_bounded(
            dimensions.0,
            dimensions.1,
            sigma,
            luma,
            chroma,
            cap,
        ),
    }
}

/// The ONE place an operator's spatial pass runs. `read` yields the STRAIGHT
/// sample and each arm applies its own domain convention — the Gaussian
/// premultiplies here rather than in each of its three call sites.
pub(crate) fn neighborhood_plane(
    neighborhood: Neighborhood,
    dimensions: (u32, u32),
    cap: u64,
    read: impl Fn(usize) -> [f32; 4],
    job: JobContext<'_>,
) -> Result<Vec<[f32; 4]>, String> {
    neighborhood_plane_in(neighborhood, dimensions, cap, &SampleRange::Unit, read, job)
}

/// [`neighborhood_plane`] in `range` (see [`neighborhood_plan_in`]). The
/// Denoise arm reads it too: its luminance model is not clamped to 0…1 at
/// `Extended` (`sampling_denoise.guided`).
pub(crate) fn neighborhood_plane_in(
    neighborhood: Neighborhood,
    dimensions: (u32, u32),
    cap: u64,
    range: &SampleRange,
    read: impl Fn(usize) -> [f32; 4],
    job: JobContext<'_>,
) -> Result<Vec<[f32; 4]>, String> {
    neighborhood_plan_in(neighborhood, dimensions, range, cap)?;
    let (w, h) = (dimensions.0 as usize, dimensions.1 as usize);
    let (asked, range) = ([neighborhood.record()], range.record());
    let (mut rows, mut numbers) = (0, 0);
    blood::neighborhood_working(&asked, w, h, &range, &mut rows, &mut numbers);
    let mut out = zeros(w * h, [0.0; 4])?;
    let mut rows = zeros(rows * w, [0.0; 4])?;
    let mut numbers = zeros(numbers, 0.0)?;
    let read = Read(read);
    let host = Hosted::<dyn Pixels>::new(&read);
    let answer = blood::neighborhood_plane(
        &asked,
        w,
        h,
        &range,
        &mut rows,
        &mut numbers,
        &mut out,
        host.context(),
        blood::host(&job),
    );
    host.settle(answer)?;
    Ok(out)
}

/// `len` values for a kernel to write, its plane or what it works in.
pub(crate) fn zeros<T: Copy>(len: usize, zero: T) -> Result<Vec<T>, String> {
    let mut out = reserved_vec(len)?;
    out.resize(len, zero);
    Ok(out)
}

/// The Gaussian's domain: `read`'s straight sample premultiplied.
pub(crate) fn premultiplied(read: impl Fn(usize) -> [f32; 4]) -> impl Fn(usize) -> [f32; 4] {
    move |index| {
        let p = read(index);
        [p[0] * p[3], p[1] * p[3], p[2] * p[3], p[3]]
    }
}

/// The operator's own output for one pixel. `source` is the straight input
/// sample; `neighborhood` is that operator's own spatial pass over the same
/// plane — the premultiplied Gaussian average for the three Gaussian-family
/// operators. The 8- and 16-bit form: [`evaluated_in`] at
/// [`SampleRange::Unit`].
pub(crate) fn evaluated(kind: FilterKind, source: [f32; 4], neighborhood: [f32; 4]) -> [f32; 4] {
    evaluated_in(kind, source, neighborhood, &SampleRange::Unit)
}

/// [`evaluated`] in `range`. At `Unit`, Unsharp Mask and High Pass clamp an
/// overshoot to [0, 1]; at `Extended` nothing is clamped to 0…1.
pub(crate) fn evaluated_in(
    kind: FilterKind,
    source: [f32; 4],
    neighborhood: [f32; 4],
    range: &SampleRange,
) -> [f32; 4] {
    let (code, a, b) = kind.code();
    let mut out = [0.0; 4];
    blood::filter_evaluated(
        code,
        a,
        b,
        &source,
        &neighborhood,
        &range.record(),
        &mut out,
    );
    out
}

/// [`evaluated_in`] over a whole plane `width` across, in place: each pixel of `plane`, its
/// neighbourhood sample, becomes the operator's output for the source pixel `read` gives there.
pub(crate) fn combined_in(
    kind: FilterKind,
    width: u32,
    plane: &mut [[f32; 4]],
    range: &SampleRange,
    read: impl Fn(usize) -> [f32; 4],
    job: JobContext<'_>,
) -> Result<(), String> {
    let (code, a, b) = kind.code();
    let read = Read(read);
    let host = Hosted::<dyn Pixels>::new(&read);
    let answer = blood::filter_combined(
        code,
        a,
        b,
        width as usize,
        &range.record(),
        plane,
        host.context(),
        blood::host(&job),
    );
    host.settle(answer)?;
    Ok(())
}
