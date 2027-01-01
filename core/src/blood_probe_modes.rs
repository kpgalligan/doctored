//! The colour modes' flat files, float interchange, a host's pixels and the modes' clipboard streams, for
//! `core/tests/blood_{indexed_files,mode_files,float_host,mode_clipboards}.rs`: each through the core's own adapter under plain types.

use std::io::Read;

use crate::blood;
use crate::blood_host::{refusable, Lists};
use crate::cmyk_clipboard_codec::{AnyClipboardPayload, CmykClipboardPayload};
use crate::cmyk_document::{CmykDepth, CmykPolicy};
use crate::cmyk_image::CmykImage;
use crate::cmyk_tiff_read::{AlphaKind, CmykTiffLayout};
use crate::float_io::FloatForm;
pub use crate::float_io::Stored as FloatStored;
use crate::gray_document::{GrayDepth, GrayPolicy};
use crate::hdr_transfer::HdrTransfer;
pub use crate::host_pixels::{HostLayout, HostPixelPlan};
use crate::icc::IccProfile;
use crate::indexed_io::{self, Facts};
use crate::indexed_palette::Rgb;
use crate::job_control::{DrJobControl, JobContext};
use crate::metadata::Resolution;
use crate::precision_clipboard::ClipboardPayload;
use crate::{gray_clipboard as gray, indexed_tiff, lab_tiff_read};

pub fn is_rgb_profile(profile: &IccProfile) -> bool {
    crate::indexed_document::is_rgb_profile(profile)
}

pub fn single_image_capacity(dimensions: (u32, u32), depth: u8) -> Result<(), String> {
    crate::native_sources::single_image_capacity(dimensions, depth)
}

// --------------------------------------------------------------- Indexed --

/// An indexed file's facts: which container, its size, depth, palette, transparent index and profile, and a TIFF's alpha and patch.
#[derive(Clone, Debug, PartialEq)]
pub struct Indexed {
    pub source: u32,
    pub size: (u32, u32),
    pub depth: u32,
    pub palette: Vec<Rgb>,
    pub transparent: Option<u8>,
    pub icc: Option<Vec<u8>>,
    pub alpha: bool,
    pub patches: Vec<(u64, Vec<u8>)>,
}

fn told(source: u32, facts: Facts) -> Indexed {
    let file = facts.file;
    Indexed {
        source,
        size: (file.width, file.height),
        depth: file.depth,
        transparent: u8::try_from(file.transparent).ok(),
        alpha: facts.has_alpha(),
        patches: match source {
            3 => crate::flat_open::overlaid(&[file.patch]),
            _ => Vec::new(),
        },
        palette: facts.palette,
        icc: facts.icc,
    }
}

pub fn indexed_facts(bytes: &[u8]) -> Option<Indexed> {
    indexed_io::facts(bytes).map(|(source, facts)| told(source as u32, facts))
}

/// A GIF's, read from a stream.
pub fn gif_facts_read(reader: &mut impl Read) -> Option<Indexed> {
    indexed_io::gif_facts_read(reader).map(|facts| told(2, facts))
}

pub fn palette_tiff(read: &mut dyn FnMut(u64, usize) -> Option<Vec<u8>>) -> Option<Indexed> {
    indexed_tiff::palette_tiff(read).map(|facts| told(3, facts))
}

pub fn indexed_scratch(width: u32, height: u32, encoded: u64) -> Result<u64, String> {
    indexed_io::open_scratch(width, height, encoded)
}

pub fn indexed_tiff_plan(size: (u32, u32), alpha: bool, encoded: u64) -> Result<u64, String> {
    let mut out = 0;
    refusable(|refusal| {
        blood::indexed_tiff_plan(size.0, size.1, alpha, encoded, &mut out, refusal)
    })?;
    Ok(out)
}

pub fn unpack_rows(packed: Vec<u8>, w: usize, h: usize, depth: u8, line: usize) -> Option<Vec<u8>> {
    indexed_io::unpack_rows(packed, w, h, depth.into(), line)
}

pub fn turned(
    stored: &[u8],
    (w, h): (usize, usize),
    orientation: u8,
    control: &DrJobControl,
) -> Result<Vec<u8>, String> {
    let (job, mut out) = (JobContext::new(control), vec![0; w * h]);
    let host = blood::host(&job);
    blood::finished(blood::indexed_turned(
        stored,
        w,
        h,
        orientation,
        &mut out,
        host,
    ))?;
    Ok(out)
}

pub fn inside(indices: &[u8], entries: usize, path: &str) -> Result<(), String> {
    refusable(|refusal| blood::indexed_inside(indices, entries, path.as_bytes(), refusal))
        .map(|_| ())
}

pub fn split_alpha(raw: &[u8], count: usize, path: &str) -> Result<(Vec<u8>, Option<u8>), String> {
    let (mut indices, mut transparent) = (vec![0; count], -1);
    refusable(|refusal| {
        blood::indexed_split_alpha(
            raw,
            &mut indices,
            &mut transparent,
            path.as_bytes(),
            refusal,
        )
    })?;
    Ok((indices, u8::try_from(transparent).ok()))
}

pub fn preview(
    indices: &[u8],
    palette: &[Rgb],
    transparent: Option<u8>,
) -> Result<Vec<u8>, String> {
    let (clear, mut out) = (
        transparent.map_or(-1, i32::from),
        vec![0; indices.len() * 4],
    );
    let path = b"the encoded export";
    refusable(|refusal| blood::indexed_preview(indices, palette, clear, &mut out, path, refusal))?;
    Ok(out)
}

pub fn check_plane(palette: &[Rgb], indices: &[u8], dims: (u32, u32)) -> Result<(), String> {
    crate::indexed_encode::check_plane(palette, indices, dims)
}

/// A PNG's depth and its packed rows.
pub fn png_rows(entries: usize, indices: &[u8], dims: (u32, u32)) -> Result<(u8, Vec<u8>), String> {
    let (mut depth, mut line) = (0, 0);
    blood::indexed_png_form(entries, dims.0 as usize, &mut depth, &mut line);
    let rows = crate::indexed_encode::packed_rows(indices, dims, depth, line)?;
    Ok((depth as u8, rows))
}

/// A GIF's table.
pub fn gif_table(palette: &[Rgb], dims: (u32, u32)) -> Result<Vec<u8>, String> {
    let mut entries = 0;
    refusable(|refusal| {
        blood::indexed_gif_entries(palette.len(), dims.0, dims.1, &mut entries, refusal)
    })?;
    let mut table = palette.concat();
    table.resize(entries * 3, 0);
    Ok(table)
}

pub fn color_map(palette: &[Rgb]) -> Vec<u16> {
    let mut map = vec![0; 768];
    blood::indexed_color_map(palette, &mut map);
    map
}

pub fn with_alpha(indices: &[u8], transparent: u8) -> Vec<u8> {
    let mut out = vec![0; indices.len() * 2];
    blood::indexed_with_alpha(indices, transparent, &mut out);
    out
}

pub fn export_refusal(hidden: bool, bit_depth: u8, changed: bool) -> Option<String> {
    crate::indexed_export::kept_refusal(hidden, changed, bit_depth.into())
}

pub fn export_scratch(w: u32, h: u32) -> Result<u64, String> {
    let mut out = 0;
    refusable(|refusal| blood::indexed_export_scratch(w, h, &mut out, refusal))?;
    Ok(out)
}

pub fn paste_scratch(rgb: Option<u64>, payload: u64, canvas: u64, reindex: u64) -> u64 {
    let mut out = 0;
    let term = rgb.unwrap_or(0);
    blood::indexed_paste_scratch(rgb.is_some(), term, payload, canvas, reindex, &mut out);
    out
}

/// The refusal of an `.act` of `length` bytes.
pub fn act_refusal(path: &str, length: u64) -> Option<String> {
    refusable(|refusal| blood::act_file_checked(path.as_bytes(), length, refusal)).err()
}

// ------------------------------------------------- Bitmap, Lab and Duotone --

pub fn bitmap_scratch(width: u32, height: u32, encoded: u64) -> Result<u64, String> {
    crate::bitmap_io::open_scratch(width, height, encoded)
}

pub fn bitmap_turned(
    stored: Vec<u8>,
    size: (u32, u32),
    orientation: u8,
    control: &DrJobControl,
) -> Result<(Vec<u8>, u32, u32), String> {
    crate::bitmap_io::oriented(stored, size, orientation, JobContext::new(control))
}

/// A flat Lab TIFF's facts; `encoding` is a `LabFileEncoding`'s place.
#[derive(Clone, Debug, PartialEq)]
pub struct Lab {
    pub size: (u32, u32),
    pub bits: u16,
    pub encoding: u32,
    pub alpha: bool,
    pub associated: bool,
    pub patches: Vec<(u64, Vec<u8>)>,
}

fn lab_facts(of: &Lab) -> lab_tiff_read::FileFacts {
    lab_tiff_read::FileFacts {
        width: of.size.0,
        height: of.size.1,
        bits: of.bits.into(),
        encoding: of.encoding,
        alpha: of.alpha.into(),
        associated: of.associated.into(),
        ..Default::default()
    }
}

pub fn lab_tiff(read: &mut dyn FnMut(u64, usize) -> Option<Vec<u8>>) -> Option<Lab> {
    let facts = lab_tiff_read::walk(read)?;
    Some(Lab {
        size: (facts.width, facts.height),
        bits: facts.bits as u16,
        encoding: facts.encoding,
        alpha: facts.alpha != 0,
        associated: facts.associated != 0,
        patches: crate::flat_open::overlaid(&facts.patches[..facts.patch_count]),
    })
}

pub fn lab_plan(of: &Lab, encoded: u64) -> Result<u64, String> {
    lab_tiff_read::open_plan(&lab_facts(of), encoded)
}

pub fn lab_codes8(of: &Lab, mut raw: Vec<u8>) -> Vec<u16> {
    let mut out = vec![0; raw.len()];
    blood::lab_tiff_codes8(&[lab_facts(of)], &mut raw, &mut out);
    out
}

pub fn lab_codes16(of: &Lab, mut raw: Vec<u16>) -> Vec<u16> {
    blood::lab_tiff_codes16(&[lab_facts(of)], &mut raw);
    raw
}

pub fn lab_row(
    codes: &[u16],
    samples: usize,
    (sw, sh): (usize, usize),
    orientation: u8,
    y: u32,
    row: &mut [[u16; 4]],
) {
    blood::lab_tiff_row(codes, samples, &[sw, sh], orientation, y as usize, row);
}

pub fn duotone_container(tiff: bool, color: u32) -> Option<String> {
    refusable(|refusal| blood::duotone_container(tiff, color, refusal)).err()
}

pub fn duotone_file(
    gray: &[u8],
    mode_data: &[u8],
    resources: &[(u16, Vec<u8>)],
) -> Result<Vec<u8>, String> {
    crate::duotone_files::laid(gray, mode_data, resources)
}

pub fn ado_refusal(path: &str, length: u64) -> Option<String> {
    refusable(|refusal| blood::ado_file_checked(path.as_bytes(), length, refusal)).err()
}

// ------------------------------------------------------------------ CMYK --

pub fn planar_shortfall(bytes: &[u8]) -> bool {
    crate::cmyk_tiff_read::planar_shortfall(bytes)
}

pub fn jpeg_header(reader: &mut impl Read) -> Option<Vec<u8>> {
    crate::cmyk_source::jpeg_header(reader)
}

/// The layout of a TIFF whose `alpha` is its ExtraSamples value, 0 for none.
fn cmyk_layout(size: (u32, u32), bytes: u64, planar: bool, alpha: u32) -> CmykTiffLayout {
    CmykTiffLayout {
        width: size.0,
        height: size.1,
        bytes,
        samples: 4,
        planar,
        alpha: match alpha {
            1 => Some(AlphaKind::Associated),
            2 => Some(AlphaKind::Unassociated),
            _ => None,
        },
        extras: 0,
    }
}

/// The bytes decoded, and those past the inks.
pub fn cmyk_decoded(size: (u32, u32), bytes: u64, alpha: u32) -> (u64, u64) {
    let layout = cmyk_layout(size, bytes, false, alpha);
    (layout.decoded_bytes(), layout.extra_decoded_bytes())
}

/// The samples of 8 bits, or of 16, as the document's.
pub fn cmyk_samples(
    raw: Result<&[u8], &[u16]>,
    size: (u32, u32),
    planar: bool,
    alpha: u32,
) -> Result<Vec<[u16; 5]>, String> {
    let layout = cmyk_layout(size, if raw.is_ok() { 1 } else { 2 }, planar, alpha);
    crate::cmyk_tiff_read::samples_of(raw, "a.tif", &layout)
}

pub fn cmyk_jpeg_ink(samples: &mut [u8], form: u32) {
    blood::cmyk_jpeg_ink(samples, form);
}

pub fn cmyk_scratch(w: u32, h: u32, encoded: usize, extra: u64) -> Result<u64, String> {
    crate::cmyk_io::open_scratch(w, h, encoded, extra)
}

pub fn cmyk_save_scratch(pixels: u64, width: u32, per_pixel: u64, stack: u64) -> u64 {
    let mut out = 0;
    blood::cmyk_save_scratch(pixels, width, per_pixel, stack, &mut out);
    out
}

pub fn cmyk_turned(
    samples: Vec<[u16; 5]>,
    size: (u32, u32),
    orientation: image::metadata::Orientation,
) -> (Vec<[u16; 5]>, (u32, u32)) {
    crate::cmyk_io::oriented(samples, size, orientation)
}

pub fn cmyk_opaque(ink: &[u8]) -> Vec<[u16; 5]> {
    let mut out = vec![[0; 5]; ink.len() / 4];
    blood::cmyk_opaque(ink, &mut out);
    out
}

pub fn cmyk_flat_row(row: &[[f32; 5]], eight: bool) -> Vec<u16> {
    let mut out = vec![0; row.len() * 4];
    blood::cmyk_flat_row(row, eight, &mut out);
    out
}

pub fn cmyk_narrowed(codes: &[u16]) -> Vec<u8> {
    let mut out = vec![0; codes.len()];
    blood::cmyk_narrowed(codes, &mut out);
    out
}

pub fn cmyk_stored_planes(samples: &[u16], eight: bool) -> [Vec<u8>; 4] {
    crate::cmyk_io::stored_planes(samples, samples.len() / 4, eight)
}

// --------------------------------------------- floats and a host's pixels --

pub fn float_problem(container: u32, category: &str, label: &str, error: &str) -> String {
    let (category, label) = (category.as_bytes(), label.as_bytes());
    Lists::text(|context| {
        blood::float_problem(container, category, label, error.as_bytes(), context)
    })
}

pub fn float_scratch(container: u32, size: (u32, u32), seam: u64) -> Result<u64, String> {
    let mut out = 0;
    refusable(|refusal| {
        blood::float_open_scratch(container, size.0, size.1, seam, &mut out, refusal)
    })?;
    Ok(out)
}

/// A stored float source: its size, channels, orientation, whether its alpha is associated, and its matrix.
pub fn float_stored(
    (width, height): (u32, u32),
    channels: usize,
    orientation: u8,
    associated: bool,
    matrix: Option<[[f64; 3]; 3]>,
) -> FloatStored {
    FloatStored::new(
        (width as usize, height as usize),
        channels,
        orientation,
        associated,
        matrix,
    )
}

/// Its rows, `width` pixels each, and how many samples they bounded.
pub fn float_rows(
    samples: &[f32],
    of: FloatStored,
    (width, height): (usize, usize),
    control: &DrJobControl,
) -> Result<(Vec<[f32; 4]>, u64), String> {
    let (job, mut out, mut clamped) = (JobContext::new(control), vec![[0.0; 4]; width * height], 0);
    for (y, row) in out.chunks_exact_mut(width).enumerate() {
        let host = blood::host(&job);
        blood::finished(blood::float_row(samples, &[of], y, row, &mut clamped, host))?;
    }
    Ok((out, clamped))
}

/// A PQ export's codes of light cut into `runs`, and its brightest component.
pub fn pq_codes(
    runs: &[&[[f32; 4]]],
    matrix: &[[f64; 3]; 3],
    control: &DrJobControl,
) -> Result<(Vec<[u16; 4]>, f64), String> {
    let (job, mut from, mut peak) = (JobContext::new(control), 0, 1.0);
    let mut out = vec![[0; 4]; runs.iter().map(|run| run.len()).sum()];
    for run in runs {
        let (codes, host) = (&mut out[from..from + run.len()], blood::host(&job));
        blood::finished(blood::pq_run(run, from, matrix, &mut peak, codes, host))?;
        from += run.len();
    }
    Ok((out, peak))
}

/// A gain-map export's brightest component.
pub fn float_peak(runs: &[&[[f32; 4]]]) -> f32 {
    let mut peak = 1.0;
    for run in runs {
        blood::float_peak(run, &mut peak);
    }
    peak
}

pub fn pixel_count_of(width: u32, height: u32) -> Result<usize, String> {
    crate::precision_image::pixel_count(width, height)
}

/// What a host's decoded still is charged beside its tiles.
pub fn host_still_seam(width: u32, height: u32, profile_length: usize) -> Result<u64, String> {
    let mut seam = 0;
    refusable(|refusal| blood::host_still_seam(width, height, profile_length, &mut seam, refusal))?;
    Ok(seam)
}

/// An export's samples in the form at place `form` of `FloatForm`.
pub fn float_export(
    runs: &[&[[f32; 4]]],
    form: usize,
    control: &DrJobControl,
) -> Result<Vec<f32>, String> {
    let (form, channels) = [
        (FloatForm::Straight, 4),
        (FloatForm::Premultiplied, 4),
        (FloatForm::Opaque, 3),
        (FloatForm::Gray, 1),
        (FloatForm::GrayAlpha, 2),
    ][form];
    let count: usize = runs.iter().map(|run| run.len()).sum();
    let (mut out, mut from) = (vec![0.0; count * channels], 0);
    for run in runs {
        form.append(run, from, &mut out, JobContext::new(control))?;
        from += run.len();
    }
    Ok(out)
}

pub fn float_translucent(run: &[[f32; 4]]) -> bool {
    let mut out = false;
    blood::float_translucent(run, &mut out);
    out
}

pub fn host_layout(name: &str) -> Result<HostLayout, String> {
    HostLayout::parse(name)
}

/// A layout's depth, and whether its samples are floats.
pub fn host_form(layout: HostLayout) -> (u8, bool) {
    (layout.depth(), layout.is_float())
}

/// A buffer's plan; `profiled` refuses a profile of no bytes.
pub fn host_plan(
    dimensions: (u32, u32),
    row_bytes: usize,
    length: usize,
    layout: HostLayout,
    orientation: u32,
    profile_length: usize,
    profiled: bool,
) -> Result<HostPixelPlan, String> {
    let plan = if profiled {
        HostPixelPlan::new
    } else {
        HostPixelPlan::hdr
    };
    plan(
        dimensions,
        row_bytes,
        length,
        layout,
        orientation,
        profile_length,
    )
}

/// The upright size and the scratch.
pub fn host_told(plan: &HostPixelPlan) -> ((u32, u32), u64) {
    ((plan.width, plan.height), plan.scratch_bytes)
}

pub fn host_byte(
    plan: &HostPixelPlan,
    input: &[u8],
    control: &DrJobControl,
) -> Result<Vec<u8>, String> {
    let (job, count) = (
        JobContext::new(control),
        plan.width as usize * plan.height as usize,
    );
    let (mut out, host) = (vec![0; count * 4], blood::host(&job));
    blood::finished(blood::host_byte(input, &[*plan], &mut out, host))?;
    Ok(out)
}

pub fn host_typed(
    plan: &HostPixelPlan,
    input: &[u8],
    control: &DrJobControl,
) -> Result<Vec<[u16; 4]>, String> {
    let (job, count) = (
        JobContext::new(control),
        plan.width as usize * plan.height as usize,
    );
    let (mut out, host) = (vec![[0; 4]; count], blood::host(&job));
    refusable(|refusal| blood::host_typed(input, &[*plan], &mut out, host, refusal))?;
    Ok(out)
}

pub fn host_linear(
    plan: &HostPixelPlan,
    input: &[u8],
    control: &DrJobControl,
) -> Result<Vec<[f32; 4]>, String> {
    let (job, count) = (
        JobContext::new(control),
        plan.width as usize * plan.height as usize,
    );
    let (mut out, host) = (vec![[0.0; 4]; count], blood::host(&job));
    refusable(|refusal| blood::host_linear(input, &[*plan], &mut out, host, refusal))?;
    Ok(out)
}

pub fn host_signal(
    plan: &HostPixelPlan,
    input: &[u8],
    transfer: HdrTransfer,
    luma: [f64; 3],
    control: &DrJobControl,
) -> Result<Vec<[f32; 4]>, String> {
    let (job, count) = (
        JobContext::new(control),
        plan.width as usize * plan.height as usize,
    );
    let (mut out, host) = (vec![[0.0; 4]; count], blood::host(&job));
    let hlg = transfer == HdrTransfer::Hlg;
    refusable(|refusal| blood::host_signal(input, &[*plan], hlg, &luma, &mut out, host, refusal))?;
    Ok(out)
}

// ------------------------------------------------------- the clipboards --

fn cmyk_depth(bits: u32) -> Result<CmykDepth, String> {
    CmykDepth::from_bits(bits).ok_or_else(|| format!("no CMYK depth is {bits}"))
}

/// Whether a CMYK document takes the profile.
pub fn cmyk_policy(profile: &[u8], bits: u32) -> Result<(), String> {
    CmykPolicy::new(profile, cmyk_depth(bits)?).map(|_| ())
}

/// The twin of a Gray profile.
pub fn gray_twin(profile: &[u8], bits: u32) -> Result<Vec<u8>, String> {
    let depth = GrayDepth::from_bits(bits).ok_or_else(|| format!("no Gray depth is {bits}"))?;
    Ok(GrayPolicy::new(profile, depth)?.twin().bytes().to_vec())
}

pub fn lab_twin_bytes() -> Vec<u8> {
    crate::lab_document::lab_twin().bytes().to_vec()
}

/// A CMYK payload's own fields: its window, its ink, where it is, its resolution, its coverage and its section.
pub type Ink = (
    (u32, u32),
    Vec<[u16; 5]>,
    (i32, i32),
    [f32; 2],
    Option<Vec<u16>>,
    Option<String>,
);

/// Any payload the clipboard holds.
#[derive(Clone)]
pub struct Clip(AnyClipboardPayload);

impl Clip {
    pub fn decode(bytes: &[u8], limit: u64, other: u64) -> Result<Self, String> {
        AnyClipboardPayload::decode(bytes, limit, other).map(Self)
    }
    /// The version's own reader, whatever the stream says it is.
    pub fn decode_as(version: u32, bytes: &[u8], limit: u64) -> Result<Self, String> {
        Ok(Self(match version {
            4 => AnyClipboardPayload::Cmyk(CmykClipboardPayload::decode(bytes, limit, 0)?),
            5 => AnyClipboardPayload::Gray(gray::GrayClipboardPayload::decode(bytes, limit, 0)?),
            _ => AnyClipboardPayload::Lab(crate::lab_clipboard::LabClipboardPayload::decode(
                bytes, limit, 0,
            )?),
        }))
    }
    pub fn cmyk(ink: Ink, profile: &[u8], bits: u32) -> Result<Self, String> {
        let ((w, h), samples, offset, [x, y], coverage, editable) = ink;
        let row = w as usize;
        let image = CmykImage::from_rows(w, h, |y, out| {
            out.copy_from_slice(&samples[y as usize * row..][..row]);
            Ok(())
        })?;
        let depth = cmyk_depth(bits)?;
        Ok(Self(AnyClipboardPayload::Cmyk(CmykClipboardPayload {
            image,
            policy: std::sync::Arc::new(CmykPolicy::new(profile, depth)?),
            depth,
            offset,
            resolution: Resolution { x, y },
            coverage: coverage.map(std::sync::Arc::new),
            editable: editable.map(std::sync::Arc::from),
        })))
    }
    pub fn encode(&self) -> Result<Vec<u8>, String> {
        self.0.encode()
    }
    pub fn profile(&self) -> &[u8] {
        self.0.profile_bytes()
    }
    /// The stream's version and the declared depth; 3 and 0 for an RGB payload.
    pub fn kind(&self) -> (u32, u32) {
        match &self.0 {
            AnyClipboardPayload::Rgb(_) => (3, 0),
            AnyClipboardPayload::Cmyk(p) => (4, p.depth().bits()),
            AnyClipboardPayload::Gray(p) => (5, p.policy.depth().bits()),
            AnyClipboardPayload::Lab(p) => (6, p.policy.depth().bits()),
        }
    }
    /// The payload of every mode but CMYK.
    pub fn inner(&self) -> Option<&ClipboardPayload> {
        match &self.0 {
            AnyClipboardPayload::Rgb(p) => Some(p),
            AnyClipboardPayload::Cmyk(_) => None,
            AnyClipboardPayload::Gray(p) => Some(&p.rgb),
            AnyClipboardPayload::Lab(p) => Some(&p.rgb),
        }
    }
    pub fn ink(&self) -> Option<Ink> {
        let AnyClipboardPayload::Cmyk(p) = &self.0 else {
            return None;
        };
        let (w, h) = p.dimensions();
        let samples = p
            .image()
            .read_rect((0, 0, w, h), JobContext::NONE)
            .expect("a whole window");
        let ppi = p.resolution();
        Some((
            (w, h),
            samples,
            p.offset(),
            [ppi.x, ppi.y],
            p.coverage().map(<[u16]>::to_vec),
            p.editable().map(String::from),
        ))
    }
    /// A CMYK payload trimmed; `None` where there is nothing to trim.
    pub fn trimmed(&self, limit: u64) -> Option<Result<Option<Self>, String>> {
        let AnyClipboardPayload::Cmyk(p) = &self.0 else {
            return None;
        };
        let trimmed = p.trim(limit, 0);
        Some(trimmed.map(|made| made.map(|p| Self(AnyClipboardPayload::Cmyk(p)))))
    }
}

/// Where a trimmed payload is, and what it holds.
pub fn cmyk_trimmed(
    own: (i32, i32),
    (x, y, w, h): (u32, u32, u32, u32),
    coverage: bool,
    profile: usize,
) -> Result<((i32, i32), u64), String> {
    let (offset, window, mut place, mut retained) =
        (<[i32; 2]>::from(own), [x, y, w, h], [0; 2], 0);
    refusable(|refusal| {
        blood::cmyk_clip_trimmed(
            &offset,
            &window,
            coverage,
            profile,
            &mut place,
            &mut retained,
            refusal,
        )
    })?;
    Ok((place.into(), retained))
}

pub fn clip_conversion(held: u64, per: u64, tables: u64) -> Result<u64, String> {
    gray::conversion_scratch(held, per, tables)
}

pub fn clip_insertion(pixels: u64, margin: u64) -> Result<u64, String> {
    let mut out = 0;
    refusable(|refusal| blood::clip_insertion(pixels, margin, &mut out, refusal))?;
    Ok(out)
}

pub fn clip_holding(other: u64, held: u64, times: u64) -> Result<u64, String> {
    gray::holding(other, held, times)
}

/// The one-channel TIFF's 8-bit samples, with the alpha when a pixel is not opaque.
pub fn gray_samples8(run: &[[u16; 4]]) -> (bool, Vec<u8>) {
    let mut alpha = false;
    blood::gray_clip_translucent(run, &mut alpha);
    let mut out = vec![0; run.len() * if alpha { 2 } else { 1 }];
    blood::gray_clip_samples8(run, alpha, &mut out);
    (alpha, out)
}

pub fn gray_pixels(samples: &[u16], channels: usize) -> Vec<[u16; 4]> {
    let count = samples.len() / channels;
    let mut out = vec![[0; 4]; count];
    blood::gray_row(samples, channels, &[count, 1], 1, 0, &mut out);
    out
}
