//! A layered TIFF's blocks and bytes, a flat one's spot channels and paths, and a Gray document's figures, for
//! `core/tests/blood_tiff_{layers,writing,records}.rs` and `blood_gray_edits.rs`: each through the core's own adapter under plain types.

use std::sync::Arc;

pub use super::probe_files::SpotLayout;
pub use super::probe_psd_export::{Block, Record, ResourceBlock};
pub use super::probe_psd_records::Spots;
use crate::blood;
use crate::blood_host::{refusable, Lists};
use crate::doc::GrayRaster;
use crate::gray_profile;
use crate::job_control::{DrJobControl, JobContext};
use crate::metadata::{Metadata, Resolution};
use crate::metadata_write::EncodeSidecar;
use crate::precision_geometry::GeometryEdit;
use crate::precision_mask::PrecisionPlane;
use crate::tiff_layers::{self as layers, tails, ByteOrder, LayeredTiff, Strip};
use crate::tiff_spot_samples::{LayoutRecord, SpotCoverage};
use crate::{tiff_layers_order as order, tiff_paths as paths, tiff_spot as spots};

// ----------------------------------------------------------- the layered TIFF --

pub fn big_endian_form(bytes: &[u8]) -> Result<Option<Vec<u8>>, String> {
    order::big_endian_form(bytes)
}

/// Everything about a layered TIFF but its layer information, its strip and its spot channels' planes.
#[derive(Clone, Copy)]
pub struct Layered<'a> {
    pub size: (u32, u32),
    pub depth: u16,
    pub color: u16,
    pub icc: &'a [u8],
    pub resolution: Resolution,
    pub resources: &'a [u8],
    pub tail: &'a [Block],
    pub little: bool,
    pub spots: u16,
}

/// Appends a part of the file.
pub type Append<'a> = dyn Fn(&mut Vec<u8>) -> Result<(), String> + 'a;

pub fn write_with(
    file: &Layered<'_>,
    info_len: usize,
    info: &Append<'_>,
    strip_len: Option<usize>,
    strip: &Append<'_>,
) -> Result<Vec<u8>, String> {
    let file = LayeredTiff {
        width: file.size.0,
        height: file.size.1,
        depth: file.depth,
        color: file.color,
        icc: file.icc,
        resolution: file.resolution,
        resources: file.resources,
        tail: &tails(file.tail),
        order: if file.little {
            ByteOrder::Little
        } else {
            ByteOrder::Big
        },
        spots: file.spots,
    };
    layers::write_with(&file, info_len, info, strip_len, strip)
}

/// A spot channel's coverage, at 8 bits or at 16.
pub struct Plane {
    pub size: (u32, u32),
    pub samples: Result<Vec<u8>, Vec<u16>>,
}

/// Appends a row of the flat picture.
pub type AppendRow<'a> = dyn Fn(u32, &mut Vec<u8>) -> Result<(), String> + 'a;

/// `write_spots`, the strip whole or a row at a time; the file's order and its count of spots are not asked. Each of `spots` stands
/// for a channel, so one plane may be many.
pub fn write_spots(
    file: &Layered<'_>,
    records: &[Record],
    merged_alpha: bool,
    strip: Result<&[u8], &AppendRow<'_>>,
    spots: &[&Plane],
) -> Result<Vec<u8>, String> {
    let bytes = |plane: &Plane| {
        let samples = plane.samples.as_ref().ok()?;
        let image = crate::pixels::GrayImage::from_raw(plane.size.0, plane.size.1, samples.clone());
        Some(GrayRaster::new(image.expect("a whole plane")))
    };
    let words = |plane: &Plane| {
        let samples = plane.samples.as_ref().err()?;
        let plane = PrecisionPlane::adopt(plane.size.0, plane.size.1, samples.clone());
        Some(plane.expect("a whole plane"))
    };
    let mut held: Vec<(*const Plane, Option<GrayRaster>, Option<PrecisionPlane>)> = Vec::new();
    for &plane in spots {
        if !held.iter().any(|(at, ..)| std::ptr::eq(*at, plane)) {
            held.push((plane, bytes(plane), words(plane)));
        }
    }
    let coverage = |plane: &&Plane| {
        let (_, eight, sixteen) = held.iter().find(|(at, ..)| std::ptr::eq(*at, *plane))?;
        let eight = eight.as_ref().map(SpotCoverage::Eight);
        eight.or(sixteen.as_ref().map(SpotCoverage::Sixteen))
    };
    let spots: Vec<SpotCoverage<'_>> = spots.iter().filter_map(coverage).collect();
    let strip = match strip {
        Ok(samples) => Strip::Samples(samples),
        Err(rows) => Strip::Rows(rows),
    };
    layers::write_spots(
        file.size.0,
        file.size.1,
        file.depth,
        file.color,
        file.icc,
        file.resolution,
        file.resources,
        records,
        merged_alpha,
        strip,
        file.tail,
        &spots,
    )
}

// ----------------------------------------------------------- the spot channels --

pub fn spot_records(bytes: &[u8], run: Option<&[u8]>) -> Option<(SpotLayout, Spots)> {
    let (layout, read) = spots::tiff_spot_records(bytes, run)?;
    let kept = read.kept.into_iter();
    let kept = kept.map(|(index, name, ink)| (index, name, ink.lab(), ink.solidity()));
    Some((
        (
            [layout.width, layout.height],
            [layout.colour, layout.bytes, layout.samples],
            layout.transparency,
            [layout.planar, layout.upright, layout.compression_read],
        ),
        (kept.collect(), read.alpha, read.losses),
    ))
}

/// Whether the saved channels of a file are described by a run and all kept, whatever its image data.
pub fn spots_described(bytes: &[u8], run: &[u8]) -> bool {
    spots::described(bytes, run)
}

pub fn spot_extras(count: usize, transparency: bool) -> Vec<u16> {
    let mut out = vec![9; count + usize::from(transparency)];
    blood::tiff_spot_extras(count, transparency, &mut out);
    out
}

/// What an open that keeps `n` spot channels of a file is charged, when the file has a layout.
pub fn spot_read_bytes(bytes: &[u8], n: u64, (w, h): (u32, u32)) -> Option<u64> {
    let (mut record, mut found, mut out) = ([LayoutRecord::default()], false, 0);
    blood::spot_layout(bytes, &mut record, &mut found);
    blood::tiff_spot_read_bytes(&record, n, &[w, h], &mut out);
    found.then_some(out)
}

pub fn spot_scratch(
    (count, units): (u64, u64),
    (w, h): (u32, u32),
    sample_bytes: u64,
    colour_samples: u64,
) -> u64 {
    let (strip, mut out) = (crate::tiff_encode::SPOT_STRIP_BYTES, 0);
    blood::tiff_spot_scratch(
        count,
        units,
        &[w, h],
        sample_bytes,
        colour_samples,
        strip,
        &mut out,
    );
    out
}

pub fn transparent8(run: &[[u8; 4]]) -> bool {
    let mut out = false;
    blood::transparent8(run, &mut out);
    out
}

pub fn transparent16(run: &[[u16; 4]]) -> bool {
    spots::has_transparency(run)
}

/// Samples of an 8-bit file as a typed document's codes and as bytes.
pub fn spot_samples(plane: &[u16]) -> (Vec<u16>, Vec<u8>) {
    let (mut wide, mut bytes) = (plane.to_vec(), vec![9; plane.len()]);
    blood::tiff_spot_widened(&mut wide);
    blood::tiff_spot_bytes(plane, &mut bytes);
    (wide, bytes)
}

// ------------------------------------------------------------------- the paths --

/// A run and a canvas's metadata around it.
fn metadata(run: Option<&[u8]>) -> Metadata {
    Metadata {
        iptc: run.map(Arc::from),
        ..Metadata::default()
    }
}

pub fn path_lines(bytes: &[u8], run: Option<&[u8]>) -> Vec<String> {
    paths::report_lines(bytes, run)
}

pub fn canvas_moved(run: Option<&[u8]>) -> Option<Vec<u8>> {
    paths::canvas_moved(&metadata(run))
        .iptc
        .map(|run| run.to_vec())
}

/// What a JPEG's open of `orientation` leaves of its run, and its line.
pub fn jpeg_opened(run: Option<&[u8]>, orientation: u8) -> (Option<Vec<u8>>, Option<String>) {
    let (left, line) = paths::jpeg_opened(metadata(run), orientation);
    (left.iptc.map(|run| run.to_vec()), line)
}

/// Whether the edit a request names moves the canvas.
pub fn moves_canvas(request: &str) -> Result<bool, String> {
    Ok(paths::moves_canvas(&GeometryEdit::parse(request)?))
}

pub fn path_run(blocks: &[ResourceBlock]) -> Vec<u8> {
    paths::blocks_run(blocks)
}

/// A save's inherited run and its path resources once they are attached.
pub fn attached(run: Option<Vec<u8>>, own: Vec<u8>) -> (Option<Vec<u8>>, Vec<u8>) {
    let mut side = EncodeSidecar {
        iptc: run,
        ..EncodeSidecar::NONE
    };
    paths::attach(&mut side, own);
    (side.iptc, side.paths)
}

// -------------------------------------------------------------- a Gray document --

/// The refusal of a profile of `name` that is CMYK's or else RGB's.
pub fn gray_foreign(name: &str, cmyk: bool) -> String {
    Lists::text(|context| blood::gray_foreign_profile(name.as_bytes(), cmyk, context))
}

/// An edit's refusals: without a profile, and on a document that is not Gray. 0 is Assign, 1 Convert, and a depth its bits.
pub fn gray_op_refusals(op: u32) -> [String; 2] {
    [false, true].map(|mode| Lists::text(|context| blood::gray_op_refusal(op, mode, context)))
}

pub fn gray_duotone(op: u32, from: u32) -> Option<String> {
    refusable(|refusal| blood::gray_duotone_checked(op, from, refusal)).err()
}

pub fn gray_depth_step(from: u32, to: u32) -> Result<u32, String> {
    let mut step = 9;
    refusable(|refusal| blood::gray_depth_step(from, to, &mut step, refusal)).map(|_| step)
}

pub fn gray_eight_terms(pixels: u64, planes: u64) -> Option<u64> {
    gray_profile::eight_terms(pixels, planes)
}

pub fn gray_plan_bytes(stage: u64, pixels: u64, float_result: bool, profile: u64) -> u64 {
    gray_profile::plan_bytes(stage, pixels, float_result, profile)
}

pub fn gray_neutral(run: &[[u16; 4]], eight_bits: bool) -> Vec<[u16; 4]> {
    let mut out = vec![[9; 4]; run.len()];
    blood::gray_neutral_run(run, eight_bits, &mut out);
    out
}

pub fn on_eight_grid(run: &[u16]) -> Vec<u16> {
    let mut out = vec![9; run.len()];
    blood::on_eight_grid(run, &mut out);
    out
}

pub fn gray_export_refusal(format: &str) -> Option<String> {
    refusable(|refusal| blood::gray_export_checked(format.as_bytes(), refusal)).err()
}

pub fn gray_export_bytes(pixels: u64) -> u64 {
    crate::gray_export::export_bytes(pixels)
}

pub fn gray_samples8(
    composite: &[u8],
    channels: usize,
    alpha: bool,
    control: &DrJobControl,
) -> Result<Vec<u8>, String> {
    crate::gray_export::gray8_samples(composite, channels, alpha, JobContext::new(control))
}

pub fn gray_samples16(run: &[[u16; 4]], alpha: bool) -> Vec<u16> {
    let mut out = vec![9; run.len() * if alpha { 2 } else { 1 }];
    blood::gray_samples16(run.as_flattened(), alpha, &mut out);
    out
}
