//! THE CMYK TIFF sample reader (#1 phase 3): the one decode of a CMYK
//! TIFF's own samples, which the CMYK document open (`cmyk_io`) and the flat
//! open's sRGB conversion (`open_profile::cmyk_tiff_to_srgb8`) both read
//! through. The gate (`open_profile::cmyk_tiff_layout`) has already admitted
//! the file and described it as a [`CmykTiffLayout`].
//!
//! * **Layout.** Chunky (PlanarConfiguration 1, the four inks interleaved
//!   with any extra samples) or planar (2, one plane per sample), 8 or 16
//!   bits, through `tiff`'s own whole-image readout (`read_image_to_buffer`,
//!   which keeps the colour type's samples — the inks and the transparency —
//!   in either layout and never decodes the samples past them). A planar
//!   file whose strip or tile list is not one set per sample is refused by
//!   name ([`PLANAR_STRIPS`]; `tiff` itself refuses it before any colour
//!   type is known, so [`planar_shortfall`] reads the directory alone).
//! * **Alpha.** The FIRST extra sample is the transparency when its
//!   ExtraSamples value is 1 (associated) or 2 (unassociated) — `tiff`'s own
//!   CMYKA rule. Associated (premultiplied) ink is unpremultiplied at the
//!   file's own depth through `unpremultiply::straight` (`round(v · max /
//!   a)` capped at `max`), and a pixel at alpha 0 is paper (ink 0): it has
//!   no recoverable ink. Photoshop's Save Transparency writes associated
//!   alpha (`doctored-fixtures/photoshop/cmyk-psd-547/take1`,
//!   `alpha8.tif`/`alpha16.tif`). Every other extra sample (a spot or saved
//!   alpha channel) is counted, never read.
//! * **Samples** come back as straight CMYKA16 ink: an 8-bit code ×257,
//!   alpha 65535 when the file has none.
//!
//! All but the decode is Blood's (`blood/cmyk_tiff_read.blood`).

use std::io::Cursor;

use tiff::decoder::{Decoder, DecodingResult};

use crate::blood;
use crate::cmyk_image::CmykSample;
use crate::precision_image::filled;

/// How the first extra sample stores the transparency.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AlphaKind {
    /// ExtraSamples 1: the inks are premultiplied by alpha.
    Associated = 1,
    /// ExtraSamples 2: straight inks.
    Unassociated = 2,
}

/// A CMYK TIFF as the gate describes it (`open_profile::cmyk_tiff_layout`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct CmykTiffLayout {
    pub width: u32,
    pub height: u32,
    /// Bytes a sample: 1 or 2.
    pub bytes: u64,
    /// SamplesPerPixel, 4…56.
    pub samples: u16,
    /// PlanarConfiguration 2.
    pub planar: bool,
    pub alpha: Option<AlphaKind>,
    /// Extra samples past the four inks and the transparency, not read.
    pub extras: u16,
}

/// The refusal of a planar CMYK TIFF without one strip or tile set a sample.
pub(crate) const PLANAR_STRIPS: &str = "a planar CMYK TIFF needs one strip or tile set per sample";

/// True for a separated (Photometric 5) planar TIFF whose strip or tile
/// offsets are not one set per sample — header bytes only, both byte orders,
/// the first directory. `false` for anything it cannot read.
pub(crate) fn planar_shortfall(bytes: &[u8]) -> bool {
    let mut out = false;
    blood::cmyk_planar_shortfall(bytes, &mut out);
    out
}

impl CmykTiffLayout {
    /// The alpha's ExtraSamples value, 0 for none.
    fn alpha_code(&self) -> u32 {
        self.alpha.map_or(0, |kind| kind as u32)
    }

    fn decoded(&self) -> (u64, u64) {
        let (mut all, mut extra) = (0, 0);
        let alpha = self.alpha_code();
        blood::cmyk_decoded_bytes(
            self.width,
            self.height,
            self.bytes,
            alpha,
            &mut all,
            &mut extra,
        );
        (all, extra)
    }

    /// The bytes `tiff` decodes the whole image into (its output buffer).
    pub(crate) fn decoded_bytes(&self) -> u64 {
        self.decoded().0
    }

    /// The decoded bytes past the four inks — the transparency — which an
    /// open's plan charges beside its ink.
    pub(crate) fn extra_decoded_bytes(&self) -> u64 {
        self.decoded().1
    }
}

/// The file's straight CMYKA16 samples, row-major, in STORED orientation
/// (module doc). `Err` names `path`.
pub(crate) fn read_samples(
    bytes: &[u8],
    path: &str,
    layout: &CmykTiffLayout,
) -> Result<Vec<CmykSample>, String> {
    let fail = |what: String| format!("failed to decode {path}: {what}");
    let decoder = Decoder::new(Cursor::new(bytes)).map_err(|e| fail(e.to_string()))?;
    let mut decoder = decoder.with_limits(crate::open_profile::image_tiff_limits(
        layout.decoded_bytes(),
    ));
    let mut data = if layout.bytes == 1 {
        DecodingResult::U8(Vec::new())
    } else {
        DecodingResult::U16(Vec::new())
    };
    let preference = decoder
        .read_image_to_buffer(&mut data)
        .map_err(|e| fail(e.to_string()))?;
    if data.as_buffer(0).as_bytes().len() < preference.complete_len {
        return Err(short(path));
    }
    let raw = match &data {
        DecodingResult::U8(raw) => Ok(raw.as_slice()),
        DecodingResult::U16(raw) => Err(raw.as_slice()),
        _ => return Err(fail("CMYK samples changed representation".into())),
    };
    samples_of(raw, path, layout)
}

/// The decoder's samples, of 8 bits or of 16, as the document's (module doc).
pub(crate) fn samples_of(
    raw: Result<&[u8], &[u16]>,
    path: &str,
    layout: &CmykTiffLayout,
) -> Result<Vec<CmykSample>, String> {
    let (alpha, planar) = (layout.alpha_code(), layout.planar);
    let count = layout.width as usize * layout.height as usize;
    let mut out = filled(count, CmykSample::default())?;
    let answer = match raw {
        Ok(raw) => blood::cmyk_samples8(raw, alpha, planar, &mut out),
        Err(raw) => blood::cmyk_samples16(raw, alpha, planar, &mut out),
    };
    if answer != blood::DONE {
        return Err(short(path));
    }
    Ok(out)
}

/// The refusal of a decode that holds fewer samples than the image.
fn short(path: &str) -> String {
    format!("failed to decode {path}: the image data is shorter than its dimensions")
}
