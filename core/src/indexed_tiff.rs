//! Palette TIFFs as Indexed Color documents (#1 Indexed phase 1b): which
//! TIFFs are one ([`palette_tiff`], header work only through the shared
//! `tiff_directory` walk), their decode to indices and a transparent index
//! ([`decode`]), the open's plan ([`open_plan`]) and the export preview's
//! decode ([`preview_rgba8`]). `indexed_io` owns the open itself.
//!
//! # Which files
//!
//! A classic TIFF whose first directory has PhotometricInterpretation 3
//! (RGB Palette) stored as a SHORT; SamplesPerPixel 1 with BitsPerSample
//! 1, 2, 4 or 8, or SamplesPerPixel 2 with [8, 8] and ExtraSamples [2] (an
//! unassociated alpha); PlanarConfiguration 1; SampleFormat absent or all
//! 1; a Compression the `tiff` crate decodes losslessly
//! (`tiff_directory.decodes` of `blood/`); a ColorMap (320) of 3·2^bits SHORTs,
//! entry i `code8` of R[i], G[i] and B[i]; and an ICC (34675, at most
//! 16 MiB) that is an RGB profile (`indexed_document::is_rgb_profile`), or
//! none (sRGB, with the typed open's untagged sentence). Every other file
//! answers `None` and keeps today's open.
//!
//! # The decode
//!
//! The `tiff` crate refuses Photometric 3, so the file is decoded through
//! the shared `Overlay` with Photometric patched to 1 (BlackIsZero): the
//! raw samples are the indices, 1/2/4-bit rows unpacked as a PNG's are
//! (`indexed_io::unpack_rows`). With alpha, every alpha is 0 or 255; no
//! alpha-0 pixel means no transparent index, and otherwise the alpha-0
//! pixels must be exactly the pixels of one index, which becomes the
//! transparent index; anything else refuses.
//!
//! The directory's rule, the samples and the plan are Blood's (`blood/indexed_tiff.blood`); the decoder, the profile and the preview's
//! image are here.

use crate::blood;
use crate::blood_host::{reading, refusable};
use crate::dr_image::DrImage;
use crate::indexed_io::{Facts, FileFacts};
use crate::precision_image::filled;
use crate::tiff_directory::{bytes_reader, Overlay};

/// Which palette TIFF the bytes `read` serves are (module doc), header work
/// only; `None` for every other file.
pub(crate) fn palette_tiff(read: &mut dyn FnMut(u64, usize) -> Option<Vec<u8>>) -> Option<Facts> {
    let read = std::cell::RefCell::new(read);
    Facts::found(
        |palette, out, found| {
            reading(&mut **read.borrow_mut(), |context| {
                blood::indexed_tiff_facts(palette, out, found, context)
            });
        },
        |offset, length| (read.borrow_mut())(offset, length),
    )
}

/// The palette TIFF the bytes are, when they are one.
pub(crate) fn palette_tiff_of(bytes: &[u8]) -> Option<Facts> {
    palette_tiff(&mut bytes_reader(bytes))
}

/// The stored indices, one byte a pixel, and the transparent index (module
/// doc).
pub(crate) fn decode(
    bytes: &[u8],
    tiff: &Facts,
    path: &str,
) -> Result<(Vec<u8>, Option<u8>), String> {
    let fail = |what: String| format!("failed to decode {path}: {what}");
    let samples = 1 + usize::from(tiff.has_alpha());
    let FileFacts {
        width,
        height,
        depth,
        patch,
        ..
    } = tiff.file;
    let patches = crate::flat_open::overlaid(&[patch]);
    let decoder = tiff::decoder::Decoder::new(Overlay::new(bytes, &patches))
        .map_err(|e| fail(e.to_string()))?;
    let mut decoder = decoder.with_limits(crate::flat_open::decoding_limits(
        width,
        height,
        samples as u64,
    ));
    let stored = decoder.dimensions().map_err(|e| fail(e.to_string()))?;
    if stored != (width, height) {
        return Err(fail("the directory's dimensions disagree".into()));
    }
    let raw = match decoder.read_image().map_err(|e| fail(e.to_string()))? {
        tiff::decoder::DecodingResult::U8(raw) => raw,
        _ => return Err(fail("the palette TIFF's samples are not 8-bit".into())),
    };
    let (w, h) = (width as usize, height as usize);
    let miscounted = || fail("the sample count differs from the dimensions".into());
    if !tiff.has_alpha() {
        let line = (w * depth as usize).div_ceil(8);
        let indices =
            crate::indexed_io::unpack_rows(raw, w, h, depth, line).ok_or_else(miscounted)?;
        return Ok((indices, None));
    }
    if raw.len() < w * h * 2 {
        return Err(miscounted());
    }
    let (mut indices, mut transparent) = (filled(w * h, 0)?, -1);
    refusable(|refusal| {
        let path = path.as_bytes();
        blood::indexed_split_alpha(&raw, &mut indices, &mut transparent, path, refusal)
    })?;
    Ok((indices, u8::try_from(transparent).ok()))
}

/// The admitted plan of opening a palette TIFF of these facts from a file
/// of `encoded` bytes: the indexed open's own charge plus the decoded raw
/// samples (pixels × samples).
pub(crate) fn open_plan(tiff: &Facts, encoded: u64) -> Result<u64, String> {
    let (FileFacts { width, height, .. }, alpha) = (tiff.file, tiff.has_alpha());
    let mut out = 0;
    refusable(|refusal| {
        blood::indexed_tiff_plan(width, height, alpha, encoded, &mut out, refusal)
    })?;
    Ok(out)
}

/// An encoded export's preview when its bytes are a palette TIFF (the
/// generic decoder refuses Photometric 3): the palette colours, alpha 0 at
/// the transparent index. `None` for every other file.
pub(crate) fn preview_rgba8(bytes: &[u8]) -> Option<Result<DrImage, String>> {
    let tiff = palette_tiff_of(bytes)?;
    Some((|| {
        let path = "the encoded export";
        let (indices, transparent) = decode(bytes, &tiff, path)?;
        let mut pixels = filled(indices.len() * 4, 0)?;
        refusable(|refusal| {
            let (palette, transparent) = (&tiff.palette, transparent.map_or(-1, i32::from));
            let path = path.as_bytes();
            blood::indexed_preview(&indices, palette, transparent, &mut pixels, path, refusal)
        })?;
        let pixels = crate::pixels::RgbaImage::from_raw(tiff.file.width, tiff.file.height, pixels)
            .ok_or("failed to decode the encoded export: the preview's size is invalid")?;
        Ok(DrImage { pixels })
    })())
}
