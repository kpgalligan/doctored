//! The binary duotone specification (#1 Duotone phase 1b,
//! `designs/duotone-mode.md`): the colour-mode data of a colour-mode-8
//! PSD or PSB, which is also the body of a Photoshop Duotone Options (`.ado`)
//! file, read into a [`DuotoneInks`] and written from one.
//!
//! # Source
//!
//! Adobe's file format specification
//! (<https://www.adobe.com/devnet-apps/photoshop/fileformatashtml/>, "Color
//! Mode Data Section") says only that a duotone image's colour data is the
//! duotone specification, undocumented, and that a reader should preserve
//! it. Its colour records are the specification's "Color structure" (a
//! 2-byte colour space, then four 2-byte components). The layout below is
//! the one Photoshop 26.10.0 writes, read off the Duotone PSDs of the four
//! #1 1b smokes (`scripts/photoshop-probe/duotone_take.py`, whose inks,
//! names and overprints were known), 524 bytes, big-endian:
//!
//! | offset | bytes | field |
//! |---|---|---|
//! | 0 | 2 | version, 1 |
//! | 2 | 2 | the ink count, 1–4 |
//! | 4 | 4 × 10 | each ink's colour record; an unused slot is space 65535, all zero |
//! | 44 | 4 × 64 | each ink's name, a Pascal string (a length byte, then the bytes) |
//! | 300 | 4 × 28 | each ink's curve: 13 `i16` for the inputs 0, 5, 10, 20, …, 90, 95, 100 % in tenths of a percent, −1 blank, then one `i16` (0) |
//! | 412 | 2 | the dot gain, 20 |
//! | 414 | 11 × 10 | the overprint colours, one per [`overprint_subsets`] entry of the ink count, then unused slots; a blank one is space 65535 |
//!
//! **Read** ([`read_spec`]): the version, the count, each used ink's colour
//! (Lab, space 7: `L·100` unsigned, `a·100` and `b·100` signed, exactly; RGB,
//! space 0, and HSB, space 1, as 16-bit sRGB components and through sRGB
//! into Lab; Gray, space 8, `0…10000` as ink percent, so `L* = 100 − v/100`;
//! any other space refuses, naming the ink and the space), its name (UTF-8,
//! else each byte as Latin-1) and its curve, and each overprint of the count.
//! An overprint record equal, at the file's precision, to the default
//! [`write_spec`] would write for those inks reads back blank (`None`), so
//! it keeps following the inks; a blank record reads blank and any other
//! reads as authored. Carried opaque (not read, kept whole by the PSD carry
//! and by an `.ado` saved from an unchanged read): the curves' fourteenth
//! word, the dot gain, the unused slots and any bytes past 524.
//!
//! **Write** ([`write_spec`]): Lab inks and every overprint (the authored one,
//! else the default the view computes), each quantized to the file's fields
//! — Lab in steps of 0.01, curve points in steps of 0.1 % — the fields the
//! model lacks as Photoshop wrote them (the fourteenth curve word 0, the dot
//! gain 20, an unused slot blank with Photoshop's default curve 0 % / 100 %).
//! A name longer than the record's 63 bytes is cut at a character boundary.
//! The overprint slot order for three and four inks is `overprint_subsets`'
//! (by size, then lexicographic); the smokes measured the two-ink slot only.
//!
//! The fields are Blood's both ways (`blood/duotone_ado.blood`); the names' text, the sentences and the way from sRGB to
//! Lab, which is the built-in profile's, are here.

use crate::blood;
use crate::duotone_ink::{overprint_subsets, DuotoneInk, DuotoneInks, CURVE_INPUTS, MAX_INKS};

/// The bytes of a duotone specification Photoshop writes.
pub(crate) const SPEC_BYTES: usize = 524;

/// The image resources Adobe's table lists for a duotone image (1014
/// halftoning, 1017 transfer functions, 1018 image information) and 1063,
/// which #1 1b's request named; Photoshop 26.10.0's own Duotone PSD holds
/// 1014 and 1017.
pub(crate) const DUOTONE_RESOURCE_IDS: [u16; 4] = [1014, 1017, 1018, 1063];

/// The file block a description was read from: the colour-mode data and the
/// duotone resources, verbatim, so an unchanged description writes them
/// back byte for byte (`duotone_files`).
#[derive(Clone, Debug)]
pub(crate) struct DuotoneFileBlock {
    pub mode_data: Vec<u8>,
    pub resources: Vec<(u16, Vec<u8>)>,
}

/// A colour record's fields as Blood read them.
#[derive(Default)]
struct Record {
    lab: [f64; 3],
    srgb: [f32; 3],
    space: u16,
}

impl Record {
    /// The record `read` answers for as D50 Lab (module doc), `None` for a blank one, or the refusal
    /// naming `what`.
    fn lab(read: impl FnOnce(&mut Self) -> i32, what: &str) -> Result<Option<[f64; 3]>, String> {
        let mut record = Self::default();
        match read(&mut record) {
            blood::DONE => Ok(Some(record.lab)),
            3 => crate::lab::srgb_to_lab(record.srgb)
                .map(|lab| Some(lab.map(f64::from)))
                .ok_or_else(|| format!("{what}'s colour cannot be read through sRGB")),
            4 => Err(format!(
                "{what}'s colour is in colour space {}, which Doctored does not read (Lab, RGB, HSB and Gray only)",
                record.space
            )),
            _ => Ok(None),
        }
    }
}

fn name_of(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => bytes.iter().map(|&b| char::from(b)).collect(),
    }
}

/// The description a duotone specification holds (module doc). A refusal
/// names the field.
pub(crate) fn read_spec(bytes: &[u8]) -> Result<DuotoneInks, String> {
    if bytes.len() < SPEC_BYTES {
        return Err(format!(
            "the duotone specification is {} bytes, shorter than the {SPEC_BYTES} Photoshop writes",
            bytes.len()
        ));
    }
    let (mut version, mut count) = (0, 0);
    blood::ado_head(bytes, &mut version, &mut count);
    if version != 1 {
        return Err(format!(
            "the duotone specification's version is {version}, not 1"
        ));
    }
    let count = usize::from(count);
    if !(1..=MAX_INKS).contains(&count) {
        return Err(format!(
            "the duotone specification holds {count} inks; a Duotone holds 1 to {MAX_INKS}"
        ));
    }
    let mut inks = Vec::with_capacity(count);
    for i in 0..count {
        let what = format!("ink {}", i + 1);
        let lab = Record::lab(
            |r| blood::ado_ink_colour(bytes, i, &mut r.lab, &mut r.srgb, &mut r.space),
            &what,
        )?
        .unwrap_or_default();
        let (mut start, mut length) = (0, 0);
        if blood::ado_ink_name(bytes, i, &mut start, &mut length) != blood::DONE {
            return Err(format!("{what}'s name is longer than its 63-byte record"));
        }
        let name = name_of(&bytes[start..start + length]);
        let (mut slots, mut slot, mut raw) = ([0.0; 13], 0, 0);
        if blood::ado_ink_curve(bytes, i, &mut slots, &mut slot, &mut raw) != blood::DONE {
            let input = CURVE_INPUTS[slot];
            return Err(format!(
                "{what}'s curve slot {input} % holds {raw}, outside 0 to 1000 tenths of a percent"
            ));
        }
        let curve = slots.map(|v: f64| (!v.is_nan()).then_some(v));
        inks.push(DuotoneInk { name, lab, curve });
    }
    // The defaults `write_spec` would write for these inks, at the file's
    // precision: a record equal to one reads back blank.
    let defaults = DuotoneInks::new(inks.clone(), vec![None; overprint_subsets(count).len()])?
        .overprint_colours();
    let mut overprints = Vec::with_capacity(defaults.len());
    for (j, (subset, default)) in overprint_subsets(count).iter().zip(&defaults).enumerate() {
        let key: Vec<String> = subset.iter().map(|i| (i + 1).to_string()).collect();
        let what = format!("overprint {}", key.join("+"));
        overprints.push(Record::lab(
            |r| blood::ado_overprint(bytes, j, default, &mut r.lab, &mut r.srgb, &mut r.space),
            &what,
        )?);
    }
    DuotoneInks::new(inks, overprints)
}

/// The duotone specification of `inks` (module doc), [`SPEC_BYTES`] long.
pub(crate) fn write_spec(inks: &DuotoneInks) -> Vec<u8> {
    let list = inks.inks();
    // A blank overprint is written as the default of the inks AS WRITTEN
    // (their Lab at the file's precision), the default `read_spec` compares
    // with, so it reads back blank.
    let written: Vec<DuotoneInk> = list
        .iter()
        .map(|ink| {
            let mut lab = [0.0; 3];
            blood::ado_as_written(&ink.lab, &mut lab);
            DuotoneInk { lab, ..ink.clone() }
        })
        .collect();
    let defaults = DuotoneInks::new(written, vec![None; inks.overprints().len()])
        .map(|d| d.overprint_colours())
        .unwrap_or_else(|_| inks.overprint_colours());
    let overprints: Vec<[f64; 3]> = inks
        .overprints()
        .iter()
        .zip(&defaults)
        .map(|(authored, default)| authored.unwrap_or(*default))
        .collect();
    let labs: Vec<[f64; 3]> = list.iter().map(|ink| ink.lab).collect();
    let curves: Vec<[f64; 13]> = list.iter().map(DuotoneInk::curve_codes).collect();
    let (mut names, mut ends) = (Vec::new(), Vec::new());
    for ink in list {
        names.extend_from_slice(ink.name.as_bytes());
        ends.push(names.len());
    }
    let mut out = vec![0u8; SPEC_BYTES];
    blood::ado_write(&labs, &curves, &names, &ends, &overprints, &mut out);
    out
}
