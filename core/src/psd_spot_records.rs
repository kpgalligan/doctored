//! KERNEL (#1 spot channels 1b-1): the ONE reader and writer of a PSD's
//! saved-channel resources — 1006 (Pascal names), 1045 (Unicode names), 1077
//! (DisplayInfo) and 1053 (alpha identifiers) — and the sample polarity of a
//! saved-channel plane. `psd_spot` adapts it to the container and the two
//! document types; nothing here names a document.
//!
//! The forms are Photoshop 26.10.0's own, measured by
//! `scripts/photoshop-probe/spot_psd_take.py` take1 (seven files: RGB, CMYK
//! and Grayscale at 8 and 16 bits, PSD and PSB), on top of Adobe's file
//! format specification:
//!
//! - 1006: one Pascal string per saved channel, no padding between them.
//!   Photoshop writes it in Mac Roman ("é" is 0x8E); this writer writes the
//!   UTF-8 name (`psd_export_encode.truncated_end`, as a layer record's
//!   Pascal name), and the reader decodes a byte per code point. Both
//!   readers prefer 1045, which every Photoshop file carries.
//! - 1045: per saved channel a u32 count of UTF-16 units, the count
//!   INCLUDING one trailing NUL, then the big-endian units.
//! - 1077: a u32 version (1), then per saved channel 13 bytes: u16 colour
//!   space, four u16 colour words, u16 opacity (Solidity, percent), u8 kind
//!   (2 = spot). A spot ink is colour space 7 (Lab): L × 100 in the first
//!   word, a × 100 and b × 100 as signed words, the fourth word 0.
//! - 1053: a u32 identifier per saved channel; Photoshop numbered a merged
//!   transparency 0 and its saved channels from 3.
//! - With a merged transparency (a negative layer count), every one of the
//!   four lists carries ONE more entry, FIRST: "Transparency", kind 1,
//!   colour space 0 (red, 65535), opacity 100, identifier 0. Its plane is the
//!   merged alpha, not a saved channel; [`read_saved`] sets it aside and
//!   [`encode_resources`] writes it when asked.
//!
//! THE POLARITY ([`stored_run`]): Photoshop stores a spot channel's plane
//! INVERTED, `max − coverage` (255 or 65535 = no ink, 0 = full ink), the way
//! it stores CMYK ink planes. take1's verdict was H1 on every file: the
//! rectangle spot exact, the ramp spot exact at 8 bits and within 1 code of
//! `257 v` at 16 (Photoshop's own 8 → 16 conversion). The map is its own
//! inverse, so ONE function reads and writes it.
//!
//! The four resources are Blood's both ways, and the polarity a run at a time (`blood/psd_spot_records.blood`).

use crate::blood;
use crate::blood_host::Lists;

/// Image resource: the saved channels' DisplayInfo.
pub(crate) const DISPLAY_INFO: u16 = 1077;

/// One saved channel's DisplayInfo record, as stored.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct DisplayInfo {
    pub color_space: u16,
    pub color: [u16; 4],
    pub opacity: u16,
    pub kind: u8,
    unused: u8,
}

/// A spot channel to write, as Blood takes it.
#[repr(C)]
pub(crate) struct InkRecord {
    lab: [f64; 3],
    solidity: u64,
}

/// Resources 1006, 1045, 1077 and 1053 for `spots` (name, D50 Lab,
/// Solidity), whole resource blocks in Photoshop's order; with
/// `transparency` (the file declares merged alpha) each list leads with the
/// merged transparency's entry (module doc). Empty when `spots` is.
pub(crate) fn encode_resources(spots: &[(&str, [f64; 3], u8)], transparency: bool) -> Vec<u8> {
    if spots.is_empty() {
        return Vec::new();
    }
    let mut inks = Vec::with_capacity(spots.len());
    for &(_, lab, solidity) in spots {
        inks.push(InkRecord {
            lab,
            solidity: solidity.into(),
        });
    }
    let (mut names, mut ends) = (Vec::new(), Vec::new());
    for (name, _, _) in spots {
        names.extend_from_slice(name.as_bytes());
        ends.push(names.len());
    }
    Lists::bytes(|context| blood::spot_resources(&inks, transparency, &names, &ends, context))
}

/// THE polarity (module doc) of a run of a plane's samples, turned where they are, both directions: bytes, or big-endian
/// words when `sixteen`.
pub(crate) fn stored_run(run: &mut [u8], sixteen: bool) {
    blood::psd_stored_samples(run, sixteen);
}

/// 16-bit coverage as a file stores it, at 8 bits when `eight` (`psd_export_cmyk::Depth`).
pub(crate) fn stored_words(run: &[u16], eight: bool) -> Vec<u8> {
    let mut out = vec![0; if eight { run.len() } else { run.len() * 2 }];
    blood::psd_stored_run(run, eight, &mut out);
    out
}
