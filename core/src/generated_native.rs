//! Conditional `GVAR` table (M3b phase 2): a document's Generative
//! Layer VARIATIONS in `.rz`, at both depths, with one framing
//! (`path_native`'s precedent).
//!
//! Word [`WORD`] 92 is a conditional word inside the identity wrapper 45,
//! after 93 and ahead of 91 (`45 -> (93) -> (92) -> (91) -> (90) -> (89) ->
//! …`), and in a typed file the word after the CMYK slot inside 46 in the
//! same place (`46 -> [CMYK rung] -> (93) -> (92) -> (91) -> …`), a CMYK
//! document's too: as with 93, 91 and 90 there is no CMYK rung for it, and
//! a CMYK entry's `ink` is 1. Byte `GVAR` follows `PATH` and precedes `LREF`,
//! the last table before `LIDS`; typed it follows `PATH` and precedes `LREF`
//! and the `CMYK` table. A document holding no live
//! variations (`doc_gen_variations`) writes neither the word nor the table,
//! so its bytes stay exactly the prior writer's.
//!
//! Wire format, little-endian: `GVAR`, u32 schema = 1, u32 entry count, then
//! per entry u32 layer index (byte: the layer index; typed: the bottom-first
//! record index `vector_mask_table` uses), u32 raster w, h, the covered rect
//! and the crop (four u32 each, x, y, w, h), u32 native w, h, u8 ink, u32
//! selected, u32 count, then per variation u32 w, h, u32 tag length and the
//! UTF-8 tag, u32 PNG length and the PNG (straight RGBA8).
//!
//! The reader checks every entry before any layer pixel decodes: the index
//! names a raster of a generated tag whose dimensions are `raster`, masked by
//! a `raster`-sized plane at (0, 0) — the live rule, so a reopened entry is
//! live; 1 ≤ count ≤ 24; selected < count; each PNG's IHDR equals its size
//! inside `gen_fill::RESULT_SIDES`; each tag passes `doc_gen_fill::check_tag`;
//! the caps (`gen_variations::check_caps`, and the document's 1 GiB); no
//! index repeats; `ink` matches the document's model. A word with no table
//! refuses as "invalid native generative variations table tag or schema" and a table with no entry as
//! "invalid native generative variations word"; an entry's own fault answers "invalid native generative
//! variations table: {reason}". The word has no "requires" sentence: a file
//! stripped of 92 meets `GVAR` where the next table's tag should be and
//! refuses there. An older build refuses 92 by its number.
//!
//! The table is laid out, sized, read and checked in Blood (`blood/generated_native.blood`), which asks here for what a layer offers and
//! for the check of a tag's JSON.

use std::sync::Arc;

use crate::blood;
use crate::blood_host::refusable;
use crate::doc_gen_fill::check_tag;
use crate::drdc::Reader;
use crate::gen_variations::{check_document, GeneratedVariations, Variation};
use crate::native_stream::gather;

/// The conditional `.rz` word at both depths, CMYK included (module doc).
pub(crate) const WORD: u32 = 92;

/// One live entry the writer stores: its layer index and its table.
pub(crate) type Entry = (usize, Arc<GeneratedVariations>);

/// What a layer offers the reader's checks: its raster's dimensions and
/// whether it holds a generated tag and a mask the live rule admits.
#[derive(Clone, Copy)]
pub(crate) struct Candidate {
    pub(crate) raster: (u32, u32),
    pub(crate) tagged: bool,
    pub(crate) mask: Option<((u32, u32), (i32, i32))>,
}

/// A stored picture by its sizes (`Picture` in `blood/generated_native.blood`).
#[repr(C)]
pub(crate) struct Picture {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) tag: u64,
    pub(crate) png: u64,
}

fn pictures(table: &GeneratedVariations) -> impl Iterator<Item = Picture> + '_ {
    table.items.iter().map(|v| Picture {
        width: v.size.0,
        height: v.size.1,
        tag: v.tag.len() as u64,
        png: v.png.len() as u64,
    })
}

/// The table's encoded size; 0 when there is nothing to write.
pub(crate) fn encoded_len(entries: &[Entry]) -> u64 {
    let pictures: Vec<_> = entries.iter().flat_map(|(_, t)| pictures(t)).collect();
    let mut out = 0;
    blood::generated_size(entries.len(), &pictures, &mut out);
    out
}

/// The table, or an empty Vec when there is nothing to write. It re-checks
/// the reader's caps so the writer never emits a file its reader refuses.
pub(crate) fn encode(entries: &[Entry]) -> Result<Vec<u8>, String> {
    if entries.is_empty() {
        return Ok(Vec::new());
    }
    let mut total = 0u64;
    for (_, table) in entries {
        let pictures: Vec<_> = pictures(table).collect();
        refusable(|refusal| {
            blood::generated_check(&pictures, table.selected, &mut total, refusal)
        })?;
    }
    check_document(total)?;
    let mut out = crate::drdc_save_plan::reserved(encoded_len(entries))?;
    let head = |fields, _| blood::generated_head(entries.len(), fields);
    gather(&mut out, head, &[])?;
    for (layer, table) in entries {
        let ([x, y, w, h], [left, top, width, height]) = (table.rect, table.crop);
        let (raster, native) = (table.raster, table.native);
        let words = [
            *layer as u32,
            raster.0,
            raster.1,
            x,
            y,
            w,
            h,
            left,
            top,
            width,
            height,
            native.0,
            native.1,
        ];
        let pictures: Vec<_> = pictures(table).collect();
        let own: Vec<&[u8]> = (table.items.iter())
            .flat_map(|v| [v.tag.as_bytes(), &v.png])
            .collect();
        let entry = |fields, _| {
            blood::generated_entry(&words, table.ink, table.selected, &pictures, fields)
        };
        gather(&mut out, entry, &own)?;
    }
    Ok(out)
}

fn invalid(reason: &str) -> String {
    format!("invalid native generative variations table: {reason}")
}

/// An entry up to its pictures (`Entry` in `blood/generated_native.blood`).
#[repr(C)]
#[derive(Default)]
pub(crate) struct EntryRecord {
    pub(crate) layer: u32,
    pub(crate) raster: [u32; 2],
    pub(crate) rect: [u32; 4],
    pub(crate) crop: [u32; 4],
    pub(crate) native: [u32; 2],
    pub(crate) ink: u32,
    pub(crate) selected: u32,
    pub(crate) items: u32,
}

/// A [`Candidate`] as Blood takes it (`Candidate` there).
#[repr(C)]
pub(crate) struct Offered {
    pub(crate) raster: [u32; 2],
    pub(crate) mask: [u32; 2],
    pub(crate) mask_at: [i32; 2],
    pub(crate) held: u32,
}

impl Offered {
    fn of(candidate: Candidate) -> Self {
        let (mask, at) = candidate.mask.unwrap_or_default();
        Self {
            raster: candidate.raster.into(),
            mask: mask.into(),
            mask_at: at.into(),
            held: u32::from(candidate.tagged) | u32::from(candidate.mask.is_some()) << 1,
        }
    }
}

/// Reads the table of a document of `layer_count` records whose model is
/// CMYK when `ink`; `candidate` answers what record `i` offers. Copies each
/// picture once; decodes none.
pub(crate) fn parse(
    r: &mut Reader<'_>,
    layer_count: usize,
    ink: bool,
    candidate: impl Fn(usize) -> Option<Candidate>,
) -> Result<Vec<(usize, GeneratedVariations)>, String> {
    let mut count = 0;
    r.lend(|context, cursor, [], refusal| {
        blood::generated_open(context, cursor, layer_count, &mut count, refusal)
    })?;
    let mut seen = Vec::with_capacity(count as usize);
    let mut out = Vec::with_capacity(count as usize);
    let mut total = 0u64;
    for _ in 0..count {
        let mut entry = [EntryRecord::default()];
        r.lend(|context, cursor, [], refusal| {
            blood::generated_read_entry(context, cursor, &seen, &mut entry, refusal)
        })?;
        let layer = entry[0].layer as usize;
        seen.push(entry[0].layer);
        let offered = (layer < layer_count).then(|| candidate(layer)).flatten();
        let offered: Vec<_> = offered.map(Offered::of).into_iter().collect();
        refusable(|refusal| blood::generated_check_entry(&entry, &offered, ink, refusal))?;
        let [entry] = entry;
        let items = entry.items as usize;
        let mut variations = Vec::with_capacity(items);
        let mut lengths = Vec::with_capacity(items);
        for _ in 0..items {
            let (mut size, mut place) = ([0; 2], 0);
            let (takes, []) = r.lend(|context, cursor, [], refusal| {
                blood::generated_read_tag(context, cursor, &mut size, &mut place, refusal)
            })?;
            // Blood has found it to be UTF-8.
            let tag = std::str::from_utf8(takes[place]).unwrap_or_default();
            check_tag(tag).map_err(|e| invalid(&e))?;
            let (takes, []) = r.lend(|context, cursor, [], refusal| {
                blood::generated_read_png(context, cursor, &size, &mut place, refusal)
            })?;
            let png = takes[place];
            lengths.push(png.len() as u64);
            variations.push(Variation {
                png: Arc::from(png),
                size: size.into(),
                tag: Arc::from(tag),
            });
        }
        refusable(|refusal| blood::generated_check_pictures(&lengths, &mut total, refusal))?;
        out.push((
            layer,
            GeneratedVariations {
                raster: entry.raster.into(),
                rect: entry.rect,
                crop: entry.crop,
                native: entry.native.into(),
                ink,
                selected: entry.selected as usize,
                items: Arc::new(variations),
            },
        ));
    }
    Ok(out)
}

/// The stored bytes the parsed entries hold (their pictures and tags).
pub(crate) fn held_bytes(entries: &[(usize, GeneratedVariations)]) -> u64 {
    entries
        .iter()
        .flat_map(|(_, t)| t.items.iter())
        .map(|v| v.png.len() as u64 + v.tag.len() as u64)
        .sum()
}
