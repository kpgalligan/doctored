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
//!   UTF-8 name (`psd_export_encode::truncated_name`, as a layer record's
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
//! The four bodies are Blood's both ways, and the polarity a run at a time (`blood/psd_spot_records.blood`). A name as text,
//! the refusals and the resource blocks around the bodies are here.

use crate::blood;
use crate::psd_export_encode::{resource, truncated_name};

/// Image resource: the saved channels' Pascal names.
pub(crate) const NAMES: u16 = 1006;
/// Image resource: the saved channels' Unicode names.
pub(crate) const UNICODE_NAMES: u16 = 1045;
/// Image resource: the saved channels' DisplayInfo.
pub(crate) const DISPLAY_INFO: u16 = 1077;
/// Image resource: the saved channels' identifiers.
pub(crate) const ALPHA_IDENTIFIERS: u16 = 1053;
/// DisplayInfo's colour space for Lab (take1: every spot ink).
pub(crate) const LAB_SPACE: u16 = 7;
/// DisplayInfo's kind for a spot channel (take1: every spot channel).
pub(crate) const KIND_SPOT: u8 = 2;

/// One DisplayInfo record's bytes, after the version's four.
const DISPLAY_RECORD: usize = 13;
/// The merged transparency's entry (module doc).
const TRANSPARENCY_NAME: &str = "Transparency";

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

/// One saved channel: its name and its DisplayInfo.
#[derive(Clone, Debug)]
pub(crate) struct SavedChannel {
    pub name: String,
    pub display: DisplayInfo,
}

/// 1045's names, trailing NUL units stripped.
fn unicode_names(body: &[u8]) -> Result<Vec<String>, String> {
    let (mut units, mut ends) = (vec![0; body.len() / 2], vec![0; body.len() / 4]);
    let mut count = 0;
    if blood::spot_unicode_names(body, &mut units, &mut ends, &mut count) != blood::DONE {
        return Err("truncated unicode channel name".into());
    }
    let mut from = 0;
    let name =
        |&end: &usize| String::from_utf16_lossy(&units[std::mem::replace(&mut from, end)..end]);
    Ok(ends[..count].iter().map(name).collect())
}

/// 1006's names, a byte per code point.
fn pascal_names(body: &[u8]) -> Result<Vec<String>, String> {
    let (mut ends, mut count) = (vec![0; body.len()], 0);
    if blood::spot_pascal_names(body, &mut ends, &mut count) != blood::DONE {
        return Err("truncated channel name".into());
    }
    let mut from = 0;
    let name = |&end: &usize| {
        let bytes = &body[std::mem::replace(&mut from, end) + 1..end];
        bytes.iter().map(|&b| char::from(b)).collect()
    };
    Ok(ends[..count].iter().map(name).collect())
}

fn display_records(body: &[u8]) -> Result<Vec<DisplayInfo>, String> {
    let mut records = vec![DisplayInfo::default(); body.len() / DISPLAY_RECORD];
    let mut count = 0;
    match blood::spot_display_records(body, &mut records, &mut count) {
        blood::DONE => {}
        3 => return Err("truncated DisplayInfo record".into()),
        _ => return Err("unknown DisplayInfo version".into()),
    }
    records.truncate(count);
    Ok(records)
}

/// The file's `count` saved channels, named from 1045 (else 1006) and
/// described by 1077. With `merged_alpha`, lists carrying `count + 1`
/// entries lead with the merged transparency's, which is set aside (module
/// doc). `Err` when 1077 or both name lists are absent, a list is
/// malformed, or a list does not hold exactly that many entries.
pub(crate) fn read_saved(
    pascal: Option<&[u8]>,
    unicode: Option<&[u8]>,
    display: Option<&[u8]>,
    count: usize,
    merged_alpha: bool,
) -> Result<Vec<SavedChannel>, String> {
    let names = match (unicode, pascal) {
        (Some(body), _) => unicode_names(body)?,
        (None, Some(body)) => pascal_names(body)?,
        (None, None) => return Err("no channel names".into()),
    };
    let records = display_records(display.ok_or("no DisplayInfo")?)?;
    let (lists, mut led) = ((names.len(), records.len()), 0);
    if blood::spot_set_aside(lists.0, lists.1, count, merged_alpha, &mut led) != blood::DONE {
        return Err("the saved-channel lists differ from the channel count".into());
    }
    Ok(names
        .into_iter()
        .zip(records)
        .skip(led)
        .map(|(name, display)| SavedChannel { name, display })
        .collect())
}

/// A spot ink's D50 Lab and Solidity from its record: colour space 7 and an
/// opacity of at most 100, else `None`. The Lab range is the caller's
/// (`SpotInk::new`).
pub(crate) fn spot_lab(display: &DisplayInfo) -> Option<([f64; 3], u8)> {
    let (mut lab, mut solidity, mut found) = ([0.0; 3], 0, false);
    blood::spot_lab(&[*display], &mut lab, &mut solidity, &mut found);
    found.then_some((lab, solidity))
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
    // Each entry's name as 1006 and as 1045 hold it, and where each ends.
    let (mut shorts, mut units) = (Vec::new(), Vec::new());
    let (mut short_ends, mut unit_ends) = (Vec::new(), Vec::new());
    let led = transparency.then_some(TRANSPARENCY_NAME);
    for name in led.into_iter().chain(spots.iter().map(|spot| spot.0)) {
        shorts.extend_from_slice(truncated_name(name).as_bytes());
        units.extend(name.encode_utf16());
        short_ends.push(shorts.len());
        unit_ends.push(units.len());
    }
    let entries = short_ends.len();
    let mut pascal = vec![0; shorts.len() + entries];
    let mut unicode = vec![0; units.len() * 2 + entries * 6];
    let mut display = vec![0; 4 + entries * DISPLAY_RECORD];
    let mut identifiers = vec![0; entries * 4];
    blood::spot_resources(
        &inks,
        transparency,
        &shorts,
        &short_ends,
        &units,
        &unit_ends,
        &mut pascal,
        &mut unicode,
        &mut display,
        &mut identifiers,
    );
    let mut out = resource(NAMES, &pascal);
    out.extend_from_slice(&resource(UNICODE_NAMES, &unicode));
    out.extend_from_slice(&resource(DISPLAY_INFO, &display));
    out.extend_from_slice(&resource(ALPHA_IDENTIFIERS, &identifiers));
    out
}

/// THE polarity (module doc) of a run of a plane's samples, turned where they are, both directions: bytes, or big-endian
/// words when `sixteen`.
pub(crate) fn stored_run(run: &mut [u8], sixteen: bool) {
    if sixteen {
        blood::psd_stored16(run);
    } else {
        blood::psd_stored8(run);
    }
}

/// 16-bit coverage as a file stores it, at 8 bits when `eight` (`psd_export_cmyk::Depth`).
pub(crate) fn stored_words(run: &[u16], eight: bool) -> Vec<u8> {
    let mut out = vec![0; if eight { run.len() } else { run.len() * 2 }];
    blood::psd_stored_run(run, eight, &mut out);
    out
}
