//! A RAW local's shapes and a Develop Filter's map, the flat opens' gray and CMYK samples with the CMYK TIFF gate, a JPEG's pixels and density,
//! the flat save's scans and Quick Mask's strokes, for `core/tests/blood_local_shapes.rs` and `blood_flat_files.rs`: each through the core's
//! own adapter under plain types.

use crate::blood;
use crate::blood_host::Lists;
use crate::cmyk_tiff_read::AlphaKind;
use crate::codecs_picture::{Picture, PictureLimits, PNG};
use crate::icc_transform::Curve;
use crate::job_control::{DrJobControl, JobContext};
use crate::pixels::{Orientation, RgbaImage};
use crate::precision_image::process_working_limit;
use crate::raw_local_coverage::Command;
use crate::{develop_filter_masks, dr_image, open_profile, selection_paint};

/// A command's work on a plane, and what the Develop Filter's plan is told of it.
pub fn command_work(text: &str, w: u32, h: u32) -> Result<u64, String> {
    Command::parse(text, w, h)?.validate(w, h)
}

pub fn map_coverage(
    size: (u32, u32),
    from: (u32, u32),
    samples: &[u8],
    control: &DrJobControl,
) -> Result<Vec<u8>, String> {
    develop_filter_masks::map_coverage(size, from, samples, JobContext::new(control))
}

/// The gate's layout of a CMYK TIFF: its size, bytes a sample, samples a pixel, whether planar, the alpha's kind (1 associated, 2 not)
/// and the extra samples.
pub type Layout = ((u32, u32), u64, u16, bool, u32, u16);

pub fn cmyk_layout(bytes: &[u8]) -> Result<Layout, String> {
    let mut tiff = crate::codecs::Tiff::open(bytes)?;
    let layout = open_profile::cmyk_tiff_layout(&mut tiff, "a file")?;
    let alpha = match layout.alpha {
        None => 0,
        Some(AlphaKind::Associated) => 1,
        Some(AlphaKind::Unassociated) => 2,
    };
    Ok((
        (layout.width, layout.height),
        layout.bytes,
        layout.samples,
        layout.planar,
        alpha,
        layout.extras,
    ))
}

pub fn tiff_limits(bytes: u64) -> [usize; 3] {
    let limits = open_profile::image_tiff_limits(bytes);
    [limits.decoding, limits.intermediate, limits.value]
}

/// Of a PNG's picture.
pub fn gray_to_srgb8(png: &[u8], curve: &Curve) -> Result<RgbaImage, String> {
    let mut picture = Picture::open(PNG, png, PictureLimits::NONE)?;
    let size = picture.info().size();
    let (upright, job) = (Orientation::NoTransforms, JobContext::NONE);
    let most = process_working_limit();
    dr_image::decoded(&mut picture, false, upright, most, "a file", job)?;
    open_profile::gray_to_srgb8(&mut picture, size, curve, "a file")
}

/// The keys, device values and alphas of a batch of samples.
pub type Inks = (Vec<u64>, Vec<[f64; 4]>, Vec<u8>);

pub fn cmyk_inks(samples: &[[u16; 5]], eight: bool) -> Inks {
    let n = samples.len();
    let (mut keys, mut device, mut alpha) = (vec![0; n], vec![[0.0; 4]; n], vec![0; n]);
    blood::cmyk_open_inks(samples, eight, &mut keys, &mut device, &mut alpha);
    (keys, device, alpha)
}

pub fn jpeg_inks(ink: &[[u8; 4]]) -> Inks {
    let (mut keys, mut device) = (vec![0; ink.len()], vec![[0.0; 4]; ink.len()]);
    blood::cmyk_open_inks8(ink, &mut keys, &mut device);
    (keys, device, Vec::new())
}

pub fn over_white(image: &RgbaImage) -> Vec<u8> {
    dr_image::composite_over_white(image)
}

pub fn jfif_header(ppi: [f32; 2]) -> Vec<u8> {
    Lists::bytes(|context| blood::jfif_header(&ppi, context))
}

pub fn interleaved(run: &[[u16; 5]], eight: bool) -> Vec<u16> {
    let mut out = vec![0; 4 * run.len()];
    blood::cmyk_interleaved(run, eight, &mut out);
    out
}

/// A run's two pictures for the output sharpen.
pub fn ink_split(run: &[[u16; 5]]) -> [Vec<[u16; 4]>; 2] {
    let mut out = [vec![[0; 4]; run.len()], vec![[0; 4]; run.len()]];
    let [inks, black] = &mut out;
    blood::ink_split(run, inks, black);
    out
}

/// The two pictures as ink again.
pub fn ink_joined(inks: &[[u16; 4]], black: &[[u16; 4]]) -> Vec<[u16; 5]> {
    let mut out = vec![[0; 5]; inks.len()];
    blood::ink_joined(inks, black, &mut out);
    out
}

fn scanned(scan: impl FnOnce(&mut u32) -> i32) -> [bool; 3] {
    let mut found = 0;
    scan(&mut found);
    [1, 2, 4].map(|fact| found & fact != 0)
}

pub fn scan8(run: &[[u8; 4]]) -> [bool; 3] {
    scanned(|found| blood::flat_scan8(run, found))
}

pub fn scan16(run: &[[u16; 4]]) -> [bool; 3] {
    scanned(|found| blood::flat_scan16(run, found))
}

pub fn scan32(run: &[[f32; 4]]) -> [bool; 3] {
    scanned(|found| blood::flat_scan32(run, found))
}

pub fn scan_ink(run: &[[u16; 5]]) -> [bool; 3] {
    scanned(|found| blood::flat_scan_ink(run, found))
}

pub fn paint_scalar(before: u64, gray: u64, alpha: u64, maximum: u64) -> u64 {
    selection_paint::paint_scalar(before, gray, alpha, maximum)
}

pub fn paint_overlay(mask: &mut [u8], overlay: &[u8], scale: u8) -> bool {
    selection_paint::paint_overlay(mask, overlay, scale)
}

pub fn paint_runs(mask: &mut [u8], runs: &[u8]) -> bool {
    selection_paint::paint_runs(mask, runs)
}

pub fn label_block(label: u8) -> Option<([u8; 4], Vec<u8>)> {
    crate::psd_locks::label_block(label)
}
