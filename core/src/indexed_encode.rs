//! The encoders of an Indexed Color document's kept-Indexed export (#1
//! Indexed phase 1b, `indexed_export`): the palette, the transparent index
//! and the index plane written as they are, with no render and no
//! quantization. Free functions over one byte a pixel.
//!
//! * **PNG** — colour type 3 at the least bit depth of 1, 2, 4 or 8 that
//!   holds the palette, rows packed most significant bits first. `PLTE` is
//!   exactly the palette; with a transparent index t, `tRNS` holds t + 1
//!   alphas, 255 but 0 at t. The ICC (`iCCP`) and EXIF (`eXIf`) go through
//!   the `png` encoder's own chunks; XMP, `pHYs` and IPTC are spliced by the
//!   same injector a Gray PNG uses (`gray_encode::injector`).
//! * **GIF** — GIF89a with the palette as the global colour table, padded
//!   with black to a power of two of at least 2 entries, and one frame of the
//!   whole plane whose Graphic Control Extension carries t. A GIF carries no
//!   profile and no metadata.
//! * **TIFF** — 8-bit RGB Palette (Photometric 3) with a ColorMap of 3 × 256
//!   SHORTs, entry c as c·257, padded with black to 256 entries
//!   (`tiff_encode::encode_palette8`). With t, a second sample tagged
//!   straight alpha is 0 at t and 255 elsewhere: TIFF records transparency
//!   per pixel, so a t no pixel uses is not recorded.
//!
//! Each writes through `cancel_io::Polled`, polling `job` as its bytes move
//! (the TIFF while it streams, the PNG and GIF while they copy out); a cancel
//! answers exactly `operation cancelled`.
//!
//! What each file holds of the palette, the index and the plane is Blood's (`blood/indexed_encode.blood`); the encoders and the packets
//! are here.

use std::borrow::Cow;
use std::io::Write;

use crate::blood;
use crate::blood_host::refusable;
use crate::cancel_io::{settle, Polled};
use crate::dr_image::Format;
use crate::indexed_palette::Rgb;
use crate::job_control::JobContext;
use crate::metadata_write::EncodeSidecar;
use crate::precision_image::filled;

/// The plane's rows packed at `depth` bits, `line` bytes each, most significant bits first.
pub(crate) fn packed_rows(
    indices: &[u8],
    (w, h): (u32, u32),
    depth: u32,
    line: usize,
) -> Result<Vec<u8>, String> {
    if depth == 8 {
        return Ok(indices.to_vec());
    }
    let mut out = filled(line * h as usize, 0u8)?;
    blood::indexed_packed_rows(indices, w as usize, h as usize, depth as usize, &mut out);
    Ok(out)
}

pub(crate) fn check_plane(
    palette: &[Rgb],
    indices: &[u8],
    (w, h): (u32, u32),
) -> Result<(), String> {
    refusable(|refusal| blood::indexed_check_plane(palette.len(), indices.len(), w, h, refusal))
        .map(|_| ())
}

/// A palette PNG (module doc).
pub(crate) fn encode_png(
    palette: &[Rgb],
    transparent: Option<u8>,
    indices: &[u8],
    dims: (u32, u32),
    side: &EncodeSidecar<'_>,
    job: JobContext<'_>,
) -> Result<Vec<u8>, String> {
    check_plane(palette, indices, dims)?;
    let (mut depth, mut line) = (0, 0);
    blood::indexed_png_form(palette.len(), dims.0 as usize, &mut depth, &mut line);
    let mut info = png::Info::with_size(dims.0, dims.1);
    info.color_type = png::ColorType::Indexed;
    info.bit_depth = match depth {
        1 => png::BitDepth::One,
        2 => png::BitDepth::Two,
        4 => png::BitDepth::Four,
        _ => png::BitDepth::Eight,
    };
    info.palette = Some(Cow::Owned(palette.concat()));
    info.trns = transparent.map(|t| {
        let mut alphas = vec![255u8; usize::from(t) + 1];
        alphas[usize::from(t)] = 0;
        Cow::Owned(alphas)
    });
    info.icc_profile = side.icc.map(|icc| Cow::Owned(icc.to_vec()));
    info.exif_metadata = side.exif.clone().map(Cow::Owned);
    let data = packed_rows(indices, dims, depth, line)?;
    let mut injected = crate::gray_encode::injector(Format::Png, side);
    let fail = |e: png::EncodingError| format!("encoding failed: {e}");
    let written = (|| {
        let encoder =
            png::Encoder::with_info(Polled::new(&mut injected, job), info).map_err(fail)?;
        let mut writer = encoder.write_header().map_err(fail)?;
        writer.write_image_data(&data).map_err(fail)?;
        writer.finish().map_err(fail)
    })();
    settle(job, written)?;
    Ok(injected.finish()?.into_inner())
}

/// A palette GIF (module doc).
pub(crate) fn encode_gif(
    palette: &[Rgb],
    transparent: Option<u8>,
    indices: &[u8],
    dims: (u32, u32),
    job: JobContext<'_>,
) -> Result<Vec<u8>, String> {
    settle(job, gif_polled(palette, transparent, indices, dims, job))
}

fn gif_polled(
    palette: &[Rgb],
    transparent: Option<u8>,
    indices: &[u8],
    dims: (u32, u32),
    job: JobContext<'_>,
) -> Result<Vec<u8>, String> {
    check_plane(palette, indices, dims)?;
    let mut entries = 0;
    refusable(|refusal| {
        blood::indexed_gif_entries(palette.len(), dims.0, dims.1, &mut entries, refusal)
    })?;
    let (w, h) = (dims.0 as u16, dims.1 as u16);
    let mut table = palette.concat();
    table.resize(entries * 3, 0);
    let fail = |e: gif::EncodingError| format!("encoding failed: {e}");
    let mut encoder =
        gif::Encoder::new(Polled::new(Vec::new(), job), w, h, &table).map_err(fail)?;
    let frame = gif::Frame {
        width: w,
        height: h,
        transparent,
        buffer: Cow::Borrowed(indices),
        ..Default::default()
    };
    encoder.write_frame(&frame).map_err(fail)?;
    let mut out = encoder.into_inner().map_err(fail)?;
    out.flush().map_err(|e| format!("encoding failed: {e}"))?;
    Ok(out.into_inner())
}

/// A palette TIFF (module doc).
pub(crate) fn encode_tiff(
    palette: &[Rgb],
    transparent: Option<u8>,
    indices: &[u8],
    dims: (u32, u32),
    side: &EncodeSidecar<'_>,
    job: JobContext<'_>,
) -> Result<Vec<u8>, String> {
    check_plane(palette, indices, dims)?;
    let mut map = vec![0u16; 768];
    blood::indexed_color_map(palette, &mut map);
    let samples: Cow<'_, [u8]> = match transparent {
        None => Cow::Borrowed(indices),
        Some(t) => {
            let mut both = filled(indices.len() * 2, 0)?;
            blood::indexed_with_alpha(indices, t, &mut both);
            Cow::Owned(both)
        }
    };
    let mut injected = crate::gray_encode::injector(Format::Tiff, side);
    let written = crate::tiff_encode::encode_palette8(
        &samples,
        transparent.is_some(),
        &map,
        dims,
        &mut Polled::new(&mut injected, job),
        side,
    );
    settle(job, written)?;
    Ok(injected.finish()?.into_inner())
}
