//! Full-rectangle PSD raster storage at 8, 16 and 32 bits (a 32-bit plane's
//! samples are big-endian f32, decoded by `psd_import_float`). The bounded record walk lends the
//! original channel bytes; Adobe's exclusive signed bounds remain authoritative.
//! Raw samples copy directly, PackBits rows come from `psd_framing::rle_rows` and the one
//! in-crate decoder, and ZIP planes from `psd_zip`. Ordinary masks share its channel validation.
//! A PSB's planes (`LayerPixels::large`) carry u32 row counts and the 300000-pixel side limit.
//!
//! The same walk lends original channel slices/exclusive signed bounds to an admitted
//! full-rectangle raster seam; a tiny metadata-only decoder view preserves names/tree/properties
//! without its channel/geometry bugs. Raw copies and the in-crate PackBits and ZIP decoders
//! retain exact straight RGBA, absent alpha255 and off-canvas storage. Per-layer/aggregate native
//! caps and a conservative decode envelope (`psd_layer_pixels::import_envelope_bytes()`, the
//! process working limit) precede metadata/codec/output allocation (the FFI source read and
//! unrelated host state are outside it). Reversed/one-side-zero rectangles, incomplete raster
//! storage and malformed channel rows refuse; a both-sides-zero rectangle is a pixel-less record
//! handled per record (omitted adjustment/fill or empty layer), and such a record never carries the
//! "pixels irrelevant" marker. The decode envelope's arithmetic is the shared
//! `psd_layer_pixels::peak_forecast` (now scaled by `sample_bytes`), evaluated again by the export
//! preflight on the file it is about to write, so import admission and export disclosure can never
//! drift apart.
//!
//! What is admitted, the framing, the forecast and where each sample goes are `blood/psd_layer_pixels.blood`'s. The planes' memory,
//! the inflate between them and the working limit are here.

use image::{Rgba, RgbaImage};

use crate::blood;
use crate::blood_host::refusable;
use crate::cmyk_image::CmykSample;
use crate::precision_image::{gib_text, process_working_limit};

pub struct Channel<'a> {
    pub kind: i16,
    pub bytes: &'a [u8], // compression word, optional row table, encoded samples
}

pub struct LayerPixels<'a> {
    pub bounds: [i32; 4], // top, left, exclusive bottom, exclusive right
    pub channels: Vec<Channel<'a>>,
    /// The record came from a PSB: RLE row counts are u32 and a side may
    /// reach 300000 pixels (`psd_framing`).
    pub large: bool,
}

/// One decoded 8-, 16- or 32-bit plane's bytes, row-major, for any admitted
/// compression word: Raw is borrowed, RLE and ZIP are decoded here. `bytes`
/// starts at the compression word, exactly as the record walk lent it.
pub(crate) fn plane_bytes<'b>(
    bytes: &'b [u8],
    row_bytes: usize,
    height: usize,
    sample_bytes: usize,
    large: bool,
) -> Result<std::borrow::Cow<'b, [u8]>, String> {
    let word = u16::from_be_bytes(bytes[..2].try_into().unwrap());
    Ok(match word {
        0 => std::borrow::Cow::Borrowed(&bytes[2..]),
        1 => {
            let mut out = vec![0; row_bytes * height];
            refusable(|refusal| {
                blood::plane_unpack_rows(&bytes[2..], height, row_bytes, large, &mut out, refusal)
            })?;
            std::borrow::Cow::Owned(out)
        }
        // One zlib stream per channel, with the per-row prediction on word 3
        // (Photoshop's byte-plane form at 32 bits, `psd_zip`).
        _ if sample_bytes == 4 => std::borrow::Cow::Owned(crate::psd_zip::unpack_zip32(
            &bytes[2..],
            row_bytes,
            height,
            word == 3,
        )?),
        _ if sample_bytes == 2 => std::borrow::Cow::Owned(crate::psd_zip::unpack_zip16(
            &bytes[2..],
            row_bytes,
            height,
            word == 3,
        )?),
        _ => std::borrow::Cow::Owned(crate::psd_zip::unpack_zip8(
            &bytes[2..],
            row_bytes,
            height,
            word == 3,
        )?),
    })
}

/// A mask plane's decoded bytes, through the same seam raster planes use.
pub(crate) fn mask_plane_bytes(
    bytes: &[u8],
    width: u32,
    height: u32,
    sample_bytes: usize,
    large: bool,
) -> Result<std::borrow::Cow<'_, [u8]>, String> {
    plane_bytes(
        bytes,
        width as usize * sample_bytes,
        height as usize,
        sample_bytes,
        large,
    )
}

impl LayerPixels<'_> {
    /// Photoshop's pixel-less record: the rectangle is zero on BOTH sides
    /// (`right == left` and `bottom == top`), which is what an adjustment,
    /// fill or empty layer writes. Any other zero, negative or oversized side
    /// stays malformed and refuses through [`dimensions`](Self::dimensions).
    pub fn is_empty(&self) -> bool {
        let [top, left, bottom, right] = self.bounds;
        right == left && bottom == top
    }

    pub fn dimensions(&self) -> Result<(u32, u32), String> {
        let mut size = [0; 2];
        refusable(|refusal| {
            blood::raster_dimensions(&self.bounds, self.large, &mut size, refusal)
        })?;
        Ok((size[0], size[1]))
    }

    /// The rectangle, the colour channels it must have and each channel's framing. A pixel-less record has no rectangle to admit.
    pub fn validate(&self, color: u16, sample_bytes: u64) -> Result<(), String> {
        let kinds: Vec<i16> = self.channels.iter().map(|c| c.kind).collect();
        let (mut size, color) = ([0; 2], u32::from(color));
        refusable(|refusal| {
            blood::raster_rectangle(&self.bounds, &kinds, color, self.large, &mut size, refusal)
        })?;
        for channel in &self.channels {
            refusable(|refusal| {
                blood::raster_channel(
                    channel.bytes,
                    channel.kind,
                    color,
                    &size,
                    sample_bytes,
                    self.large,
                    refusal,
                )
            })?;
        }
        Ok(())
    }

    /// All layers/rows and the complete peak envelope have already passed
    /// admission. Store straight samples without alpha multiplication or clipping.
    pub fn decode(&self, color: u16) -> Result<RgbaImage, String> {
        let (width, height) = self.dimensions()?;
        let mut out = RgbaImage::from_pixel(width, height, Rgba([0, 0, 0, 255]));
        for channel in &self.channels {
            if channel.kind < -1 {
                continue;
            }
            let plane = plane_bytes(
                channel.bytes,
                width as usize,
                height as usize,
                1,
                self.large,
            )?;
            let pixels = out.as_flat_samples_mut().samples.as_chunks_mut().0;
            blood::plane_place8(&plane, channel.kind, color == 1, pixels);
        }
        Ok(out)
    }
}

/// The 16-bit twin of [`LayerPixels::decode`]: straight RGBA16 samples, hidden
/// RGB kept, absent alpha defaulting to 65535, through the same plane seam at
/// a doubled row width; samples are big-endian pairs.
impl LayerPixels<'_> {
    pub fn decode16(&self) -> Result<Vec<[u16; 4]>, String> {
        let (width, height) = self.dimensions()?;
        let row_bytes = width as usize * 2;
        let mut out = vec![[0u16, 0, 0, 65535]; width as usize * height as usize];
        for channel in &self.channels {
            if channel.kind < -1 {
                continue;
            }
            let plane = plane_bytes(channel.bytes, row_bytes, height as usize, 2, self.large)?;
            blood::plane_place16(&plane, channel.kind, &mut out);
        }
        Ok(out)
    }
}

/// A gray raster's straight samples as RGBA16 with R = G = B (#1 phase
/// 3a): channel 0 is the gray plane, `-1` the transparency, and a record
/// with none is opaque. An 8-bit sample is its code ×257. `validate` has
/// already required channel 0 and refused any other colour channel.
impl LayerPixels<'_> {
    pub fn decode_gray(&self, sample_bytes: usize) -> Result<Vec<[u16; 4]>, String> {
        let (width, height) = self.dimensions()?;
        let row_bytes = width as usize * sample_bytes;
        let mut out = vec![[0u16, 0, 0, 65535]; width as usize * height as usize];
        for channel in &self.channels {
            if !matches!(channel.kind, -1 | 0) {
                continue;
            }
            let plane = plane_bytes(
                channel.bytes,
                row_bytes,
                height as usize,
                sample_bytes,
                self.large,
            )?;
            blood::plane_place_gray(&plane, sample_bytes, channel.kind, &mut out);
        }
        Ok(out)
    }
}

/// A CMYK raster's straight CMYKA16 INK (#1 phase 3): a PSD stores each ink
/// plane as `max − ink`, flipped here; channel `-1` is the transparency, and
/// a record with none is opaque. An 8-bit sample is its code ×257. `validate`
/// has already required the four ink planes.
impl LayerPixels<'_> {
    pub fn decode_cmyk(&self, sample_bytes: usize) -> Result<Vec<CmykSample>, String> {
        let (width, height) = self.dimensions()?;
        let row_bytes = width as usize * sample_bytes;
        let mut out = vec![[0u16, 0, 0, 0, 65535]; width as usize * height as usize];
        for channel in &self.channels {
            if channel.kind < -1 {
                continue;
            }
            let plane = plane_bytes(
                channel.bytes,
                row_bytes,
                height as usize,
                sample_bytes,
                self.large,
            )?;
            blood::plane_place_ink(&plane, sample_bytes, channel.kind, &mut out);
        }
        Ok(out)
    }
}

/// What one record asks of the decode, for Blood: its rectangle, its largest channel's bytes, and `flags`, 1 from a PSB, 2 omitted and
/// 4 a canvas raster.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Extent {
    bounds: [i32; 4],
    encoded: u64,
    flags: u64,
}

/// Bound retained storage before any wrapper, codec channel copy or RGBA plane
/// is allocated. Source bytes have already been read by the FFI; this is not an
/// admission of that read or of unrelated documents retained by the host.
#[allow(clippy::too_many_arguments)]
pub(crate) fn admit(
    layers: &[LayerPixels<'_>],
    // Parallel to `layers`: a record Import Layers drops entirely
    // (`GroupRecords::omitted`) retains nothing at all.
    omitted: &[bool],
    // Parallel to `layers`: a retained record that imports as a canvas-sized
    // raster (`GroupRecords::canvas_raster`), charged as the canvas whatever
    // its rectangle.
    canvas_rasters: &[bool],
    groups: usize,
    source_bytes: usize,
    metadata_bytes: usize,
    canvas_pixels: u64,
    masks: crate::psd_raster_masks::MaskBudget,
    sample_bytes: u64,
    // The planes a raster decodes to: 4 (RGBA or gray), 5 for CMYK.
    planes: u64,
    // Bytes beside the forecast a carried fill's render prepares (a solid's
    // encoders, `GroupRecords::fill_scratch_bytes`).
    extra_scratch: u64,
) -> Result<(), String> {
    let flag = |flags: &[bool], index: usize| u64::from(flags.get(index).copied().unwrap_or(false));
    let extent = |(index, layer): (usize, &LayerPixels<'_>)| Extent {
        bounds: layer.bounds,
        encoded: layer
            .channels
            .iter()
            .map(|c| c.bytes.len() as u64)
            .max()
            .unwrap_or(0),
        flags: u64::from(layer.large)
            | flag(omitted, index) << 1
            | flag(canvas_rasters, index) << 2,
    };
    let extents: Vec<Extent> = layers.iter().enumerate().map(extent).collect();
    let mut inputs = PeakInputs {
        source_bytes: source_bytes as u64,
        metadata_bytes: metadata_bytes as u64,
        pixels: groups as u64, // native group placeholders are also stored
        mask_pixels: masks.pixels,
        largest: masks.largest,
        encoded: masks.encoded,
        canvas_pixels,
        sample_bytes,
        planes,
    };
    let mut peak = 0;
    refusable(|refusal| blood::raster_admit(&extents, &mut inputs, &mut peak, refusal))?;
    let peak = peak.saturating_add(extra_scratch);
    let envelope = import_envelope_bytes();
    if peak > envelope {
        return Err(format!(
            "PSD layered import exceeds the {} GiB decode memory envelope",
            gib_text(envelope)
        ));
    }
    Ok(())
}

/// The layered-import decode envelope [`admit`] refuses above: the process
/// working limit. The export preflight evaluates the same forecast on the
/// file it is ABOUT to write, so a document Doctored could not reopen
/// layered is reported rather than refused (`psd_export`).
pub(crate) fn import_envelope_bytes() -> u64 {
    process_working_limit()
}

/// The measured inputs of one layered decode: the file's own byte count, the
/// exact framed record metadata, retained layer/mask/group plane pixels, the
/// largest single plane, the largest encoded channel and the canvas.
#[repr(C)]
pub struct PeakInputs {
    pub source_bytes: u64,
    pub metadata_bytes: u64,
    pub pixels: u64,
    pub mask_pixels: u64,
    pub largest: u64,
    pub encoded: u64,
    pub canvas_pixels: u64,
    /// 1 for an 8-bit container, 2 for a 16-bit one: every retained plane and
    /// decode copy is that many times larger.
    pub sample_bytes: u64,
    /// The planes one decoded pixel holds: 4 for RGB or gray (RGBA), 5 for
    /// CMYK (four inks and alpha, #1 phase 3).
    pub planes: u64,
}

/// The ONE peak-memory forecast, shared by import admission and the export
/// preflight so neither can drift from the other. Saturation makes arithmetic
/// overflow a larger forecast, never a smaller one.
pub(crate) fn peak_forecast(inputs: PeakInputs) -> u64 {
    let mut peak = 0;
    blood::raster_peak(&[inputs], &mut peak);
    peak
}
