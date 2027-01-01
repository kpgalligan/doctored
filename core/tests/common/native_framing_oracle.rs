//! What frames the native file's larger tables as it was before Phase 4.7: `core/src/{generated,path,warp}_native.rs` as they are
//! written, with `gen_variations.rs`'s caps, over plain values where a document's were read.

use std::sync::Arc;

use doctored_core::blood::probe_drdc::{GeneratedVariations, WarpSizes};

const MAX_PIXELS: u64 = 100_000_000;
const MAX_DRDC_META_LEN: u32 = 16 * 1024 * 1024;
const MAX_DESCRIPTION: usize = 64 * 1024;

type Entry = (usize, Arc<GeneratedVariations>);

/// The most variations one layer keeps: eight generated sets of three.
const MAX_VARIATIONS: usize = 24;
/// The largest one stored picture (module doc).
const MAX_VARIATION_PNG_BYTES: u64 = 80 << 20;
/// The most stored picture bytes one layer keeps (module doc).
const MAX_LAYER_VARIATION_BYTES: u64 = 256 << 20;
/// The most stored picture bytes one document keeps (module doc).
const MAX_DOCUMENT_VARIATION_BYTES: u64 = 1 << 30;

/// The caps one layer's table must meet, from its pictures' PNG lengths:
/// at most [`MAX_VARIATIONS`], none over [`MAX_VARIATION_PNG_BYTES`], all
/// together at most [`MAX_LAYER_VARIATION_BYTES`]. A test seam: the writer,
/// the reader and every op that grows a table call it.
pub fn check_caps(png_lengths: &[u64]) -> Result<(), String> {
    if png_lengths.len() > MAX_VARIATIONS {
        return Err(format!(
            "a generative layer keeps at most {MAX_VARIATIONS} variations"
        ));
    }
    if png_lengths.iter().any(|&n| n > MAX_VARIATION_PNG_BYTES) {
        return Err("a generative variation is over 80 MiB".into());
    }
    let total = png_lengths
        .iter()
        .fold(0u64, |sum, &n| sum.saturating_add(n));
    if total > MAX_LAYER_VARIATION_BYTES {
        return Err("a generative layer keeps at most 256 MiB of variations".into());
    }
    Ok(())
}

/// The document cap over every live table's PNG bytes.
pub fn check_document(total: u64) -> Result<(), String> {
    if total > MAX_DOCUMENT_VARIATION_BYTES {
        return Err("a document keeps at most 1 GiB of generative variations".into());
    }
    Ok(())
}

/// The tag, the schema and the entry count.
const GVAR_FRAMING_BYTES: u64 = 12;
/// One entry's fixed fields.
const GVAR_ENTRY_BYTES: u64 = 61;
/// One variation's size and its two lengths.
const GVAR_VARIATION_BYTES: u64 = 16;

/// The table's encoded size; 0 when there is nothing to write.
pub fn encoded_len(entries: &[Entry]) -> u64 {
    if entries.is_empty() {
        return 0;
    }
    entries.iter().fold(GVAR_FRAMING_BYTES, |n, (_, table)| {
        table.items.iter().fold(n + GVAR_ENTRY_BYTES, |n, v| {
            n + GVAR_VARIATION_BYTES + v.tag.len() as u64 + v.png.len() as u64
        })
    })
}

/// The table, or an empty Vec when there is nothing to write. It re-checks
/// the reader's caps so the writer never emits a file its reader refuses.
pub fn encode(entries: &[Entry]) -> Result<Vec<u8>, String> {
    if entries.is_empty() {
        return Ok(Vec::new());
    }
    let mut total = 0u64;
    for (_, table) in entries {
        let lengths: Vec<u64> = table.items.iter().map(|v| v.png.len() as u64).collect();
        check_caps(&lengths)?;
        if table.items.is_empty()
            || table.selected >= table.items.len()
            || table.items.iter().any(|v| v.tag.len() > MAX_DESCRIPTION)
        {
            return Err("a generative layer's variations are not a valid table".into());
        }
        total = total.saturating_add(table.png_bytes());
    }
    check_document(total)?;
    let mut out = Vec::with_capacity(encoded_len(entries) as usize);
    out.extend_from_slice(b"GVAR");
    out.extend_from_slice(&1_u32.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    for (layer, table) in entries {
        let words = [
            *layer as u32,
            table.raster.0,
            table.raster.1,
            table.rect[0],
            table.rect[1],
            table.rect[2],
            table.rect[3],
            table.crop[0],
            table.crop[1],
            table.crop[2],
            table.crop[3],
            table.native.0,
            table.native.1,
        ];
        for word in words {
            out.extend_from_slice(&word.to_le_bytes());
        }
        out.push(u8::from(table.ink));
        out.extend_from_slice(&(table.selected as u32).to_le_bytes());
        out.extend_from_slice(&(table.items.len() as u32).to_le_bytes());
        for v in table.items.iter() {
            out.extend_from_slice(&v.size.0.to_le_bytes());
            out.extend_from_slice(&v.size.1.to_le_bytes());
            out.extend_from_slice(&(v.tag.len() as u32).to_le_bytes());
            out.extend_from_slice(v.tag.as_bytes());
            out.extend_from_slice(&(v.png.len() as u32).to_le_bytes());
            out.extend_from_slice(&v.png);
        }
    }
    Ok(out)
}

/// The same checks over pictures by their tags' and PNGs' bytes.
pub fn variation_check(
    pictures: &[[u64; 2]],
    selected: usize,
    mut total: u64,
) -> (Result<(), String>, u64) {
    let lengths: Vec<u64> = pictures.iter().map(|v| v[1]).collect();
    if let Err(why) = check_caps(&lengths) {
        return (Err(why), total);
    }
    if pictures.is_empty()
        || selected >= pictures.len()
        || pictures.iter().any(|v| v[0] > MAX_DESCRIPTION as u64)
    {
        let why = "a generative layer's variations are not a valid table";
        return (Err(why.into()), total);
    }
    total = total.saturating_add(lengths.iter().sum());
    (Ok(()), total)
}

/// The tag, the schema, the JSON length and the plane count.
const FRAMING_BYTES: u64 = 16;
/// `{"paths":[],"vector_masks":[]}` is 30 bytes.
const WRAPPER_BYTES: u64 = 64;
/// One entry's keys, quotes and separators around its name and subpaths
/// (63 bytes with the longest kind and fill rule).
const ENTRY_BYTES: u64 = 96;
/// `{"anchors":[],"closed":false},` is 30 bytes.
const SUBPATH_BYTES: u64 = 30;
/// A subpath's operation key, `,"op":"intersect"` at its longest (17 bytes),
/// charged per subpath only when some shape holds operations.
const OP_BYTES: u64 = 20;
/// One anchor with every coordinate at its twelve-character longest
/// (`-999999.9999`), its keys and its separator.
const ANCHOR_BYTES: u64 = 118;
/// One vector-mask record around its subpaths: its own keys (about 90
/// bytes) and a raster part with two eleven-character offsets and two f32s
/// printed as f64 (about 190).
const MASK_BYTES: u64 = 400;
/// A plane's width and height.
const PLANE_FRAMING_BYTES: u64 = 8;
/// The clipping path's key, `,"clipping":{"tail":""}` (24 bytes) and its
/// tail at two hex digits a byte, charged once: a list holds at most one
/// (`doc_path::list_refusal`).
const CLIPPING_BYTES: u64 = 32 + 2 * 64;

fn plane_bytes(planes: &[[u32; 2]], sample_bytes: u64) -> u64 {
    planes.iter().fold(0u64, |n, &[w, h]| {
        n.saturating_add(PLANE_FRAMING_BYTES)
            .saturating_add((u64::from(w) * u64::from(h)).wrapping_mul(sample_bytes))
    })
}

/// `encoded_bound` and `transient_bound` of a list by what it holds.
pub fn path_sizes(
    [entries, masks, names, subpaths, anchors, clipping, ops]: [u64; 7],
    planes: &[[u32; 2]],
    sample_bytes: u64,
) -> [u64; 2] {
    if entries == 0 && masks == 0 {
        return [0, 0];
    }
    let clipping = if clipping != 0 { CLIPPING_BYTES } else { 0 };
    let ops = if ops != 0 { OP_BYTES * subpaths } else { 0 };
    let bound = FRAMING_BYTES
        + WRAPPER_BYTES
        + ENTRY_BYTES * entries
        + 6 * names
        + clipping
        + ops
        + MASK_BYTES * masks
        + SUBPATH_BYTES * subpaths
        + ANCHOR_BYTES * anchors
        + plane_bytes(planes, sample_bytes);
    let shapes = entries + masks;
    [bound, 2 * bound + 1024 * (2 * shapes + subpaths + anchors)]
}

pub fn path_plane_fits(w: u32, h: u32) -> bool {
    w > 0 && h > 0 && u64::from(w) * u64::from(h) <= MAX_PIXELS
}

pub fn path_head(
    text: &[u8],
    planes: &[[u32; 2]],
    sample_bytes: u64,
) -> Result<(Vec<u8>, u64), String> {
    let length = u32::try_from(text.len())
        .ok()
        .filter(|&length| length <= MAX_DRDC_META_LEN)
        .ok_or("the document's paths exceed the native path table limit")?;
    let bound = text.len() as u64 + FRAMING_BYTES + plane_bytes(planes, sample_bytes);
    let mut output = Vec::new();
    output.extend_from_slice(b"PATH");
    output.extend_from_slice(&1_u32.to_le_bytes());
    output.extend_from_slice(&length.to_le_bytes());
    output.extend_from_slice(text);
    output.extend_from_slice(&(planes.len() as u32).to_le_bytes());
    Ok((output, bound))
}

pub fn path_plane(
    [w, h]: [u32; 2],
    sample_bytes: u64,
    held: u64,
    held_sample: u64,
) -> Result<Vec<u8>, String> {
    let samples = w as usize * h as usize;
    let mut output = Vec::new();
    output.extend_from_slice(&w.to_le_bytes());
    output.extend_from_slice(&h.to_le_bytes());
    if held_sample == sample_bytes && held == samples as u64 * sample_bytes {
        Ok(output)
    } else {
        Err("a vector mask's raster part does not match its dimensions".to_string())
    }
}

pub fn warp_capacity(entries: &[WarpSizes], sample_bytes: u64) -> Result<(u64, u64), String> {
    if entries.is_empty() {
        return Ok((0, 0));
    }
    let mut encoded = 16u64; // version word, tag, schema, count
    let mut originals = 0u64;
    for &((columns, rows), pixels, mask) in entries {
        encoded = encoded
            .checked_add(18 + u64::from(columns) * u64::from(rows) * 16)
            .ok_or("WARP capacity overflow")?;
        for (dims, channels) in [pixels.map(|p| (p, 4)), mask.map(|m| (m, 1))]
            .into_iter()
            .flatten()
        {
            let n = u64::from(dims.0) * u64::from(dims.1) * channels * sample_bytes;
            originals = originals
                .checked_add(n)
                .ok_or("WARP original capacity overflow")?;
            encoded = encoded
                .checked_add(24 + n)
                .ok_or("WARP encoded capacity overflow")?;
        }
    }
    Ok((encoded, originals))
}

/// One raw original's header: the present flag, offset, dimensions and the
/// payload's byte length.
fn put_raw_header(out: &mut Vec<u8>, offset: (i32, i32), dims: (u32, u32), len: u64) {
    out.push(1);
    out.extend_from_slice(&offset.0.to_le_bytes());
    out.extend_from_slice(&offset.1.to_le_bytes());
    out.extend_from_slice(&dims.0.to_le_bytes());
    out.extend_from_slice(&dims.1.to_le_bytes());
    out.extend_from_slice(&len.to_le_bytes());
}

/// An entry up to its samples; `mask`, `bicubic` and `linked` are its `form`.
#[allow(clippy::too_many_arguments)]
pub fn warp_entry(
    count: usize,
    layer: usize,
    [mask, bicubic, linked]: [bool; 3],
    outside: u8,
    [columns, rows]: [u32; 2],
    displacements: &[[f64; 2]],
    plane: Option<((i32, i32), (u32, u32))>,
    bytes: u64,
) -> Vec<u8> {
    let mut out = Vec::new();
    if count != 0 {
        out.extend_from_slice(b"WARP");
        out.extend_from_slice(&1u32.to_le_bytes());
        out.extend_from_slice(&(count as u32).to_le_bytes());
    }
    out.extend_from_slice(&(layer as u32).to_le_bytes());
    out.push(if !mask { 0 } else { 1 });
    out.push(if !bicubic { 0 } else { 1 });
    out.push(u8::from(linked));
    out.push(outside);
    out.extend_from_slice(&columns.to_le_bytes());
    out.extend_from_slice(&rows.to_le_bytes());
    for d in displacements {
        out.extend_from_slice(&d[0].to_le_bytes());
        out.extend_from_slice(&d[1].to_le_bytes());
    }
    match plane {
        Some((offset, dims)) => {
            let len = u64::from(dims.0) * u64::from(dims.1) * bytes;
            put_raw_header(&mut out, offset, dims, len);
        }
        None => out.push(0),
    }
    out
}
