//! The Duotone document in the typed `.rz` (#1 Duotone phase 1a, DRDC
//! 109).
//!
//! Word 109 replaces the Gray word 106 in the CMYK slot — the FIRST word
//! inside the identity wrapper 46 — written iff the document is Duotone (a
//! Gray document with a description); the slot holds one of 82–88 or
//! 106–109. The body is the Gray document's own (u16 storage, its profile
//! the Gray profile's twin), and where the CMYK table goes the `GRAY` table
//! (`gray_native`) is followed by the `DUOT` table: `"DUOT"`, u32 schema 1,
//! u8 ink count 1–4; per ink a u16 name byte length and its UTF-8, 3 × f64
//! LE Lab, 13 × (u8 set flag + f64 LE output percent); then u8 overprint
//! count (2ⁿ − 1 − n for n inks) and per combination (`duotone_ink`'s
//! order) a u8 authored flag and 3 × f64 LE Lab (zeros when not authored).
//! The reader requires both tables iff the word, u16 storage ("native
//! Duotone document storage must be 8 or 16 bits") and a table
//! `DuotoneInks::new` accepts, else it refuses by name; the writer runs the
//! same [`check`] first. A reader that knows no 109 meets it where it
//! expects a body version and refuses the file; every earlier file reads
//! unchanged. `DRDC_VERSION` stays 89: 109 is a conditional word like 90 to
//! 108.

use crate::blood;
use crate::drdc::Reader;
use crate::duotone_ink::{DuotoneInk, DuotoneInks};
use crate::job_control::JobContext;
use crate::native_stream::gather;
use crate::precision_native::append;

/// The Duotone document word.
pub(crate) const WORD: u32 = 109;

/// The `DUOT` table's bytes (module doc).
pub(crate) fn table_bytes(inks: &DuotoneInks) -> Result<Vec<u8>, String> {
    let (list, overprints) = (inks.inks(), inks.overprints());
    let names: Vec<_> = list.iter().map(|ink| ink.name.len()).collect();
    let labs: Vec<_> = list.iter().map(|ink| ink.lab).collect();
    let curves: Vec<_> = (list.iter())
        .map(|ink| ink.curve.map(|slot| slot.unwrap_or(0.0)))
        .collect();
    let set: Vec<_> = (list.iter())
        .map(|ink| ink.curve.map(|slot| u8::from(slot.is_some())))
        .collect();
    let authored: Vec<_> = overprints
        .iter()
        .map(|lab| u8::from(lab.is_some()))
        .collect();
    let overprints: Vec<_> = (overprints.iter())
        .map(|lab| lab.unwrap_or([0.0; 3]))
        .collect();
    let own: Vec<_> = list.iter().map(|ink| ink.name.as_bytes()).collect();
    let mut out = Vec::new();
    let table = |fields, _| {
        blood::duotone_table_encode(&names, &labs, &curves, &set, &overprints, &authored, fields)
    };
    gather(&mut out, table, &own)?;
    Ok(out)
}

/// Writes the `DUOT` table for a Duotone document; nothing otherwise.
pub(crate) fn encode(
    inks: Option<&DuotoneInks>,
    out: &mut Vec<u8>,
    bound: u64,
    job: JobContext<'_>,
) -> Result<(), String> {
    match inks {
        Some(inks) => append(out, &table_bytes(inks)?, bound, job),
        None => Ok(()),
    }
}

/// Reads the `DUOT` table. A schema, count, name, flag or value this build
/// does not admit refuses before any pixel decodes.
pub(crate) fn parse(reader: &mut Reader<'_>) -> Result<DuotoneInks, String> {
    let (takes, [list]) = reader.lend(|context, cursor, [list], refusal| {
        blood::duotone_table_parse(context, cursor, list, refusal)
    })?;
    let (mut numbers, mut flags) = (list.numbers.into_iter(), list.bytes.into_iter());
    let mut number = || numbers.next().unwrap_or_default();
    let mut set = || flags.next() == Some(1);
    let inks: Vec<_> = (list.counts.iter())
        .map(|&place| DuotoneInk {
            // Blood has found it to be UTF-8.
            name: String::from_utf8_lossy(takes[place]).into_owned(),
            lab: std::array::from_fn(|_| number()),
            curve: std::array::from_fn(|_| {
                let value = number();
                set().then_some(value)
            }),
        })
        .collect();
    let combinations = (1 << inks.len()) - 1 - inks.len();
    let overprints = (0..combinations)
        .map(|_| {
            let lab = std::array::from_fn(|_| number());
            set().then_some(lab)
        })
        .collect();
    DuotoneInks::new(inks, overprints).map_err(|e| format!("native Duotone document: {e}"))
}

/// Refuses float storage under the word.
pub(crate) fn check_storage(float: bool) -> Result<(), String> {
    crate::native_modes::check(WORD, &[float])
}

/// The reader's (and writer's) checks (module doc): u16 storage and a
/// description `DuotoneInks::new` accepts.
pub(crate) fn check(inks: &DuotoneInks, float: bool) -> Result<(), String> {
    check_storage(float)?;
    DuotoneInks::new(inks.inks().to_vec(), inks.overprints().to_vec())
        .map(|_| ())
        .map_err(|e| format!("native Duotone document: {e}"))
}
