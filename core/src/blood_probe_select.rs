//! The selection kernels, the Background Eraser and the Lab document's rules, for
//! `core/tests/blood_{selections,lab}.rs`: each under plain types, with a job as its control, and
//! what an answer hides.

use crate::background_eraser::{self, BackgroundEraserRequest, LikeRule, ReferenceCodes};
use crate::blood;
use crate::blood_host::{codes, Codes, Hosted};
use crate::brush_coverage::BrushRequest;
use crate::job_control::{DrJobControl, JobContext};
use crate::lab_encode::{self, LabFileEncoding};
use crate::lab_tone::{self, LabForm};
use crate::selection_quick::QuickParameters;
use crate::{lab_select, lab_stack, selection_quick, selection_region, selection_similar};

pub use crate::lab_blend::LabGrid;

/// A sample these run on: u8 or u16.
#[allow(private_bounds)]
pub trait Sample: crate::selection_tools::SelectionSample {}
impl Sample for u8 {}
impl Sample for u16 {}

pub fn nearest(value: u16) -> u8 {
    crate::precision_quantize::nearest(value)
}

/// `ops_stats`' box mean at any reach.
pub fn block_mean(
    pixels: &[[u8; 4]],
    size: (u32, u32),
    at: (i64, i64),
    reach: u32,
) -> Option<[u8; 4]> {
    let mut out = [0; 4];
    let answer = blood::block_mean_u8(pixels, &[size.0, size.1], at.0, at.1, reach, &mut out);
    (answer == blood::DONE).then_some(out)
}

/// The keys each pixel is compared on.
pub fn keys_u8(p: &[[u8; 4]]) -> Vec<[i32; 7]> {
    let mut out = vec![[0; 7]; p.len()];
    blood::similar_keys_u8(p, &mut out);
    out
}

pub fn keys_u16(p: &[[u16; 4]]) -> Vec<[i32; 7]> {
    let mut out = vec![[0; 7]; p.len()];
    blood::similar_keys_u16(p, &mut out);
    out
}

pub fn wand_keys(p: &[[u16; 4]], grid: LabGrid) -> Vec<[i32; 7]> {
    let mut out = vec![[0; 7]; p.len()];
    blood::lab_wand_keys(p, grid as i32, &mut out);
    out
}

/// The range of the reference pixels of `coverage`, each key's least and then its greatest: Lab's on a
/// grid, else RGB's.
pub fn range(pixels: &[[u16; 4]], coverage: &[u16], lab: Option<LabGrid>) -> Option<[i32; 14]> {
    let mut out = [0; 14];
    let read = codes(|i| pixels[i]);
    let host = Hosted::<Codes<[u16; 4]>>::new(&read);
    let answer = match lab {
        Some(grid) => blood::lab_range(coverage, grid as i32, &mut out, host.context()),
        None => {
            let mut counts = vec![0; 6 * 256 + 65536];
            blood::similar_range(coverage, &mut counts, &mut out, host.context())
        }
    };
    (answer == blood::DONE).then_some(out)
}

pub fn wand<T: Sample>(
    pixels: &[[T; 4]],
    size: (u32, u32),
    seed: (u32, u32),
    tolerance: T,
    contiguous: bool,
    sample_size: u32,
    control: &DrJobControl,
) -> Result<Vec<T>, String> {
    let job = JobContext::new(control);
    let read = |i: usize| pixels[i];
    selection_region::grow(size, read, seed, tolerance, contiguous, sample_size, job)
}

pub fn ink_as_rgb(p: [u16; 5], depth_bits: u32) -> [u16; 4] {
    selection_region::ink_as_rgb(p, depth_bits)
}

pub fn similar<T: Sample>(
    pixels: &[[T; 4]],
    size: (u32, u32),
    coverage: &[T],
    tolerance: T,
    contiguous: bool,
    control: &DrJobControl,
) -> Result<Vec<T>, String> {
    let job = JobContext::new(control);
    selection_similar::similar(size, |i| pixels[i], coverage, tolerance, contiguous, job)
}

#[allow(clippy::too_many_arguments)]
pub fn lab_wand(
    pixels: &[[u16; 4]],
    size: (u32, u32),
    seed: (u32, u32),
    tolerance: u16,
    contiguous: bool,
    sample_size: u32,
    grid: LabGrid,
    control: &DrJobControl,
) -> Result<Vec<u16>, String> {
    let job = JobContext::new(control);
    let read = |i: usize| pixels[i];
    lab_select::grow(
        size,
        read,
        seed,
        tolerance,
        contiguous,
        sample_size,
        grid,
        job,
    )
}

pub fn lab_similar(
    pixels: &[[u16; 4]],
    size: (u32, u32),
    coverage: &[u16],
    tolerance: u16,
    contiguous: bool,
    grid: LabGrid,
    control: &DrJobControl,
) -> Result<Vec<u16>, String> {
    let job = JobContext::new(control);
    let read = |i: usize| pixels[i];
    lab_select::similar(size, read, coverage, tolerance, contiguous, grid, job)
}

pub fn units(p: [u16; 4]) -> [f32; 3] {
    lab_select::units(p)
}

pub fn lab_codes(lab: [f32; 3]) -> [u16; 3] {
    let mut out = [0; 3];
    blood::lab_codes(&lab, &mut out);
    out
}

pub fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    lab_select::distance(lab_select::RANGE_RULE, a, b)
}

/// Quick Selection's numbers: squared tolerance and edge, radius, smoothing reach.
#[derive(Clone, Debug)]
pub struct Quick {
    pub tolerance: f32,
    pub edge: f32,
    pub radius: f32,
    pub smooth: u32,
    pub seeds: Vec<usize>,
}

impl Quick {
    fn parameters(&self) -> QuickParameters {
        QuickParameters {
            tolerance: self.tolerance,
            edge: self.edge,
            radius: self.radius,
            smooth: self.smooth,
            seeds: self.seeds.clone(),
        }
    }
}

pub fn disc_visits(size: (u32, u32), seeds: &[usize], radius: f32) -> Result<u64, String> {
    selection_quick::disc_visits(size, seeds, radius)
}

pub fn quick_smooth<T: Sample>(
    colors: &mut [[f32; 3]],
    size: (u32, u32),
    alpha: &[T],
    reach: usize,
    edge: f32,
    control: &DrJobControl,
) -> Result<(), String> {
    let job = JobContext::new(control);
    selection_quick::smooth(colors, size, &|i| alpha[i], reach, edge, job)
}

/// The coverage before its holes are filled, and each selected pixel with its anchor in the order
/// they were claimed.
#[allow(clippy::type_complexity)]
pub fn quick_claimed<T: Sample>(
    colors: &[[f32; 3]],
    size: (u32, u32),
    alpha: &[T],
    quick: &Quick,
    control: &DrJobControl,
) -> Result<(Vec<T>, Vec<[u32; 2]>), String> {
    let job = JobContext::new(control);
    selection_quick::claimed(colors, size, &|i| alpha[i], &quick.parameters(), job)
}

pub fn quick<T: Sample>(
    colors: Vec<[f32; 3]>,
    size: (u32, u32),
    alpha: &[T],
    quick: &Quick,
    control: &DrJobControl,
) -> Result<Vec<T>, String> {
    let job = JobContext::new(control);
    selection_quick::grow(colors, size, |i| alpha[i], &quick.parameters(), job)
}

pub fn hole_cap(radius: f32) -> usize {
    let mut out = 0;
    blood::quick_hole_cap(radius, &mut out);
    out
}

/// A Background Eraser stroke: the request's JSON, the swatch and protect codes, and Lab's grid.
pub struct Eraser<'a> {
    pub request: &'a str,
    pub swatch: Option<[u16; 4]>,
    pub protect: Option<[u16; 4]>,
    pub lab: Option<LabGrid>,
}

fn rule(lab: Option<LabGrid>) -> LikeRule {
    lab.map_or(LikeRule::Rgb, LikeRule::Lab)
}

/// The work, the footprint and the scratch of a stroke.
#[allow(clippy::type_complexity)]
pub fn eraser_plan(
    brush: &BrushRequest,
    size: (u32, u32),
    dabs: &[f64],
) -> Result<(u64, Option<[usize; 4]>, u64), String> {
    let plan = background_eraser::plan(brush, size, dabs)?;
    Ok((plan.work_units, plan.footprint, plan.scratch_bytes))
}

pub fn eraser_field(
    eraser: &Eraser,
    brush: &BrushRequest,
    size: (u32, u32),
    dabs: &[f64],
    footprint: [usize; 4],
    samples: &[[u16; 4]],
    control: &DrJobControl,
) -> Result<Vec<f64>, String> {
    let request = BackgroundEraserRequest::parse(eraser.request)?;
    let references = ReferenceCodes {
        swatch: eraser.swatch,
        protect: eraser.protect,
    };
    background_eraser::field(
        &request,
        brush,
        size,
        dabs,
        footprint,
        samples,
        rule(eraser.lab),
        references,
        JobContext::new(control),
    )
}

/// Whether each of `p` is like `reference`.
pub fn like(
    lab: Option<LabGrid>,
    reference: [u16; 4],
    tolerance: u16,
    p: &[[u16; 4]],
) -> Vec<bool> {
    let mut out = vec![false; p.len()];
    blood::eraser_like(rule(lab).code(), &reference, tolerance, p, &mut out);
    out
}

pub fn linear_y(codes: [u16; 4]) -> [f64; 3] {
    lab_stack::linear_y(codes)
}

pub fn vignette_codes(pixel: [u16; 4], stops: f32) -> [u16; 4] {
    lab_stack::vignette_codes(pixel, stops)
}

/// The gained L\*a\*b\* before it is codes.
pub fn vignetted(pixel: [u16; 4], stops: f32) -> [f32; 3] {
    let mut out = [0.0; 3];
    blood::lab_vignetted(&pixel, stops, &mut out);
    out
}

pub fn lightness_gains(gains: &mut [[f32; 3]]) {
    lab_stack::lightness_gains(gains);
}

const FORMS: [LabForm; 7] = [
    LabForm::Lightness,
    LabForm::Channels,
    LabForm::Threshold,
    LabForm::Split,
    LabForm::Chroma,
    LabForm::Desaturate,
    LabForm::Color,
];

type Kernel<'a> = &'a dyn Fn([f32; 3]) -> [f32; 3];

/// `lab_tone::apply` of the form at place `form`.
pub fn tone_apply(form: usize, lab: [f32; 3], kernel: Kernel) -> [f32; 3] {
    lab_tone::apply(FORMS[form], lab, kernel)
}

pub fn tone_split(lab: [f32; 3], kernel: Kernel, channels: Kernel) -> [f32; 3] {
    lab_tone::split(lab, kernel, channels)
}

pub fn tone_chroma(lab: [f32; 3], kernel: Kernel, scale: f32) -> [f32; 3] {
    lab_tone::chroma(lab, kernel, scale)
}

pub fn tone_color(lab: [f32; 3], to_rgb: Kernel, kernel: Kernel, to_lab: Kernel) -> [f32; 3] {
    lab_tone::color(lab, to_rgb, kernel, to_lab)
}

const ENCODINGS: [LabFileEncoding; 3] = [
    LabFileEncoding::Psd,
    LabFileEncoding::CieLab,
    LabFileEncoding::IccLab,
];

/// `lab_encode::storage_code` of the encoding at place `encoding`.
pub fn storage_code(encoding: usize, bits: u16, channel: usize, sample: u16) -> u16 {
    lab_encode::storage_code(ENCODINGS[encoding], bits, channel, sample)
}

pub fn psd_sample(bits: u16, channel: usize, code: u16) -> u16 {
    lab_encode::psd_sample(bits, channel, code)
}

pub fn matte_white(channel: usize, code: u16, alpha: u16) -> u16 {
    lab_encode::matte_white(channel, code, alpha)
}

pub fn tiff_samples8(pixels: &[[u16; 4]], alpha: bool, out: &mut Vec<u8>) {
    lab_encode::tiff_samples8(pixels, alpha, out);
}

pub fn tiff_samples16(pixels: &[[u16; 4]], alpha: bool, out: &mut Vec<u16>) {
    lab_encode::tiff_samples16(pixels, alpha, out);
}
