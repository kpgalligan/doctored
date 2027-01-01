//! The typed native file's capacity plan as it was before Phase 4.18 (`core/src/precision_native_plan.rs`, and the counting of a plane
//! in `precision_native.rs`, `float_native.rs` and `cmyk_native.rs`), over a document's lengths and counts. Where release Rust
//! wrapped, it wraps here.

use doctored_core::blood::probe_typed::{Headed, Planes};

use crate::native_sources_oracle::{
    byte_source_png_encode_scratch, png_bound, source_plane_capacity,
};
use crate::precision_png_oracle::{
    native_png_band_scratch, native_png_decode_scratch, native_png_encode_scratch, pixel_count,
};

const MAX_DECODED_BYTES: u64 = 8 * 1024 * 1024 * 1024;
const MAX_NATIVE_BYTES: u64 = 8 * 1024 * 1024 * 1024;
const MAX_DRDC_PNG_LEN: u32 = 1024 * 1024 * 1024;
const MAX_DRDC_NAME_LEN: u32 = 64 * 1024;
const MAX_DRDC_BLOB_LEN: u32 = 16 * 1024 * 1024;
const MAX_DRDC_TOTAL_CHANNEL_PIXELS: u64 = 900_000_000;
const MAX_DRDC_TOTAL_MASK_PIXELS: u64 = 6_800_000_000;
const NATIVE_STREAM_WINDOW_BYTES: u64 = 4 * 1024 * 1024;
const BOOKKEEPING_BYTES: u64 = 1024 * 1024;
const CMYK_BYTES_PER_PIXEL: u64 = 10;
const CMYK_REOPEN_MARGIN_PER_PIXEL: u64 = 25;
const FLOAT_REOPEN_MARGIN_PER_PIXEL: u64 = 9;
const MAX_RECORDS: usize = 1024;

type NativeColorPlanes<'a> = (&'a [(u32, u32)], &'a [((u32, u32), u8)]);

/// Shared static record-capacity rule, before encoding and before decoding.
/// A 16-bit plane never passes through an `image` decoder (the banded reader
/// decodes rows straight into tiles), so no `image::Limits` cap applies:
/// `pixel_count` bounds one plane (`MAX_PIXELS`, 800 MB) and
/// [`MAX_DECODED_BYTES`], the typed format's own cap, bounds their sum.
pub fn plane_capacity(dimensions: (u32, u32), total: &mut u64) -> Result<(), String> {
    let bytes = pixel_count(dimensions.0, dimensions.1)? as u64 * 8;
    *total = total
        .checked_add(bytes)
        .ok_or("high-depth native pixel sum overflow")?;
    if *total > MAX_DECODED_BYTES {
        return Err("high-depth native serialized pixels exceed the shared byte limit; remove layers or reduce dimensions".into());
    }
    Ok(())
}

pub fn scalar_capacity(dimensions: (u32, u32), total: &mut u64) -> Result<u64, String> {
    let pixels = pixel_count(dimensions.0, dimensions.1)? as u64;
    *total = total
        .checked_add(pixels * 2)
        .ok_or("typed native scalar byte overflow")?;
    if *total > MAX_DECODED_BYTES {
        return Err("high-depth native serialized pixels exceed the shared byte limit".into());
    }
    Ok(pixels)
}

/// The raw payload of one float raster: `w · h · 16` bytes.
pub fn float_raster_capacity(dimensions: (u32, u32), total: &mut u64) -> Result<u64, String> {
    let pixels = pixel_count(dimensions.0, dimensions.1)? as u64;
    let bytes = pixels
        .checked_mul(16)
        .ok_or("float native raster byte overflow")?;
    *total = total
        .checked_add(bytes)
        .ok_or("float native raster byte overflow")?;
    if *total > MAX_DECODED_BYTES {
        return Err(
            "high-depth native serialized pixels exceed the shared byte limit; remove layers or reduce dimensions"
                .into(),
        );
    }
    Ok(bytes)
}

/// One CMYK raster's raw payload, `w · h · 10` bytes, counted against the
/// typed format's decoded cap.
pub fn cmyk_raster_capacity(dimensions: (u32, u32), total: &mut u64) -> Result<u64, String> {
    let bytes = pixel_count(dimensions.0, dimensions.1)? as u64 * CMYK_BYTES_PER_PIXEL;
    *total = total
        .checked_add(bytes)
        .ok_or("CMYK native raster byte overflow")?;
    if *total > MAX_DECODED_BYTES {
        return Err(
            "high-depth native serialized pixels exceed the shared byte limit; remove layers or reduce dimensions"
                .into(),
        );
    }
    Ok(bytes)
}

/// The reopen's scratch beside `retained` (`# Banded reopen`):
/// base = `retained + held + banded + BOOKKEEPING_BYTES`, the whole-plane
/// figure = `retained + held + whole + BOOKKEEPING_BYTES`, where `held` is
/// what the streamed reader holds beside the decoded planes (its small takes
/// and its window, `native_stream`; once the whole file); the figure is
/// the whole-plane one plus `float_raster_pixels ·
/// FLOAT_REOPEN_MARGIN_PER_PIXEL` for a float document (unbanded), else
/// `base + ⌈base/4⌉`, with no cap at the whole-plane figure (the 16-bit arm
/// ignores `float_raster_pixels`).
/// Returns figure − `retained`. Monotone in every input, so the plan's figure
/// (built from inputs that dominate the reader's) covers the reader's.
pub fn reopen_scratch(
    retained: u64,
    held: u64,
    banded: u64,
    whole: u64,
    float: bool,
    float_raster_pixels: u64,
    cmyk: bool,
) -> Result<u64, String> {
    const OVERFLOW: &str = "typed native reopen scratch overflow";
    let figure = |decode: u64| {
        retained
            .checked_add(held)
            .and_then(|v| v.checked_add(decode))
            .and_then(|v| v.checked_add(BOOKKEEPING_BYTES))
            .ok_or(OVERFLOW)
    };
    // A CMYK document's raw rasters take the float figure's shape with
    // their own margin (`cmyk_native::REOPEN_MARGIN_PER_PIXEL`).
    let margin = if cmyk {
        CMYK_REOPEN_MARGIN_PER_PIXEL
    } else {
        FLOAT_REOPEN_MARGIN_PER_PIXEL
    };
    let figure = if float || cmyk {
        float_raster_pixels
            .checked_mul(margin)
            .and_then(|margin| figure(whole).ok()?.checked_add(margin))
            .ok_or(OVERFLOW)?
    } else {
        let base = figure(banded)?;
        base.checked_add(base.div_ceil(4)).ok_or(OVERFLOW)?
    };
    Ok(figure - retained)
}

/// The reopen `admit`'s refusal: the plan alone reaches the whole
/// working limit, so closing other documents cannot help.
pub fn too_large_to_reopen(float: bool, limit: u64) -> String {
    format!(
        "At {} bits the result needs more than the {} GB working limit to save and reopen on its own, so closing other documents will not help. Use a smaller image or fewer layers, masks or channels.",
        if float { 32 } else { 16 },
        gib_text(limit)
    )
}

/// Every fixed-cap refusal of the plan.
pub fn too_large_to_save(float: bool) -> String {
    format!(
        "At {} bits the result is too large to save and reopen on its own, so closing other documents will not help. Use a smaller image or fewer layers, masks or channels.",
        if float { 32 } else { 16 }
    )
}

/// `bytes` in GiB for a refusal sentence: whole GiB as `"2"`, else one
/// decimal as `"2.7"`.
pub fn gib_text(bytes: u64) -> String {
    const GIB: u64 = 1024 * 1024 * 1024;
    if bytes.is_multiple_of(GIB) {
        format!("{}", bytes / GIB)
    } else {
        format!("{:.1}", bytes as f64 / GIB as f64)
    }
}

pub fn admit(retained: u64, scratch: u64, other: u64, limit: u64) -> Result<(), String> {
    if limit == 0 {
        return Err("precision working limit must be positive".into());
    }
    let total = retained
        .checked_add(other)
        .and_then(|v| v.checked_add(scratch))
        .ok_or("precision working-memory calculation overflow")?;
    if total > limit {
        return Err(format!("precision operation needs {total} bytes including retained inputs; working limit is {limit} bytes"));
    }
    Ok(())
}

/// [`checked_plan`] with every refusal mapped to one of the two plain
/// sentences: the reopen admit's own, else [`too_large_to_save`].
#[allow(clippy::too_many_arguments)]
pub fn finish_plan(
    canvas: (u32, u32),
    planes: NativeColorPlanes<'_>,
    masks: &[(u32, u32)],
    channel_count: usize,
    header: u64,
    preparation: u64,
    profile_bytes: usize,
    float: bool,
    warp_originals: u64,
    cmyk: bool,
    limit: u64,
) -> Result<[u64; 5], String> {
    checked_plan(
        canvas,
        planes,
        masks,
        channel_count,
        header,
        preparation,
        profile_bytes,
        float,
        warp_originals,
        cmyk,
        limit,
    )
    .map_err(|e| {
        if e == too_large_to_reopen(float, limit) {
            e
        } else {
            too_large_to_save(float)
        }
    })
}

#[allow(clippy::too_many_arguments)]
fn checked_plan(
    canvas: (u32, u32),
    (rasters, originals): NativeColorPlanes<'_>,
    masks: &[(u32, u32)],
    channel_count: usize,
    header: u64,
    preparation: u64,
    profile_bytes: usize,
    float: bool,
    warp_originals: u64,
    cmyk: bool,
    limit: u64,
) -> Result<[u64; 5], String> {
    let (mut decoded, mut raw, mut mask_pixels) = (0, 0, 0);
    for dims in masks {
        let n = scalar_capacity(*dims, &mut decoded)?;
        raw += 2 * n;
        mask_pixels += n;
    }
    if mask_pixels > MAX_DRDC_TOTAL_MASK_PIXELS {
        return Err("typed masks exceed the shared native pixel limit".into());
    }
    // What release Rust answered: the sum wraps.
    let channel_pixels =
        (u64::from(canvas.0) * u64::from(canvas.1)).wrapping_mul(channel_count as u64);
    if channel_pixels > MAX_DRDC_TOTAL_CHANNEL_PIXELS {
        return Err("typed channels exceed the shared native pixel limit".into());
    }
    for _ in 0..channel_count {
        let n = scalar_capacity(canvas, &mut decoded)?;
        raw += 2 * n;
    }
    let (mut encoded, mut banded, mut whole, mut transient) = (0_u64, 0_u64, 0_u64, 0_u64);
    let mut float_raster_pixels = 0_u64;
    // The span bodies the reader records and never holds (`native_stream`):
    // every mask and channel body, each f32 body and each PNG bound. A
    // vector mask's raster-part plane (in `masks`) is the one mask body the
    // reader takes rather than spans (`path_native::parse`); `header` covers
    // it, since it charges the PATH table's `transient_bound` at two bytes a
    // sample, which counts every such plane twice.
    let mut streamed = raw;
    let rasters: &[(u32, u32)] = if float {
        // A float raster is RAW: `w · h · 16` bytes serialized and the same
        // again retained, with no codec bound and no codec scratch on either
        // side (`float_native`). Only the layer rasters: an embedded 8/16-bit
        // master is a PNG at every document depth (`native_sources_assets`),
        // so it takes the PNG terms below, as the reader's `inspect_pixels`
        // charges it. A 32-bit float master is raw too (below).
        for dimensions in rasters {
            let bytes = float_raster_capacity(*dimensions, &mut decoded)?;
            encoded += 16 + bytes;
            streamed += bytes;
            float_raster_pixels += u64::from(dimensions.0) * u64::from(dimensions.1);
        }
        &[]
    } else if cmyk {
        // A CMYK raster is RAW too: `w · h · 10` bytes serialized and
        // retained, no codec bound or scratch (`cmyk_native`); its reopen is
        // charged on the float figure's terms (the decode holds one row
        // beside the tiles).
        for dimensions in rasters {
            let bytes = cmyk_raster_capacity(*dimensions, &mut decoded)?;
            encoded += 16 + bytes;
            streamed += bytes;
            float_raster_pixels += u64::from(dimensions.0) * u64::from(dimensions.1);
        }
        &[]
    } else {
        rasters
    };
    for (dimensions, depth) in rasters
        .iter()
        .map(|d| (*d, 16))
        .chain(originals.iter().copied())
    {
        if depth == 32 {
            // A 32-bit float master is charged as a float
            // raster: `w · h · 16` raw bytes serialized and retained, no
            // codec bound, transient or decode scratch. Its u64 length word
            // is already in the source table's `header_bytes`.
            let bytes = float_raster_capacity(dimensions, &mut decoded)?;
            encoded += bytes;
            streamed += bytes;
            float_raster_pixels += u64::from(dimensions.0) * u64::from(dimensions.1);
            continue;
        }
        if depth == 16 {
            plane_capacity(dimensions, &mut decoded)?;
        } else {
            source_plane_capacity(dimensions, depth, &mut decoded, MAX_DECODED_BYTES)?;
        }
        let bound = png_bound(dimensions, depth)?;
        if bound > u64::from(MAX_DRDC_PNG_LEN) {
            return Err("high-depth native PNG bound exceeds the record limit".into());
        }
        // The banded writer's row (16-bit planes) or the 8-bit original's
        // encode, beside the file.
        transient = transient.max(if depth == 16 {
            native_png_encode_scratch(dimensions)?
        } else {
            byte_source_png_encode_scratch(dimensions)?
        });
        // The banded reader's rows for a 16-bit plane; an 8-bit original
        // still decodes whole.
        let decode = native_png_decode_scratch(dimensions)?;
        whole = whole.max(decode);
        banded = banded.max(if depth == 16 {
            native_png_band_scratch(dimensions)?
        } else {
            decode
        });
        encoded += bound;
        streamed += bound;
    }
    decoded = decoded
        .checked_add(warp_originals)
        .ok_or("WARP decoded capacity overflow")?;
    if decoded > MAX_DECODED_BYTES {
        return Err("WARP originals and fallback exceed native capacity".into());
    }
    let serialized_pixel_bytes = decoded;
    let encoded_bound = header.wrapping_add(raw).wrapping_add(encoded);
    if encoded_bound > MAX_NATIVE_BYTES {
        return Err("high-depth native file exceeds the encoded size bound".into());
    }
    // Header bytes (a RAW payload among them) are charged here AND in the
    // held term below on purpose: the reader holds them twice, its small
    // takes and their copies (the module doc's record).
    let reopen_retained = decoded
        .wrapping_add(header)
        .wrapping_add((profile_bytes as u64).wrapping_mul(3))
        .wrapping_add(BOOKKEEPING_BYTES)
        .wrapping_add(preparation);
    // What the streamed reader holds (`native_stream`): every byte but the
    // span bodies, and its window. `encoded_bound − streamed` dominates the
    // reader's small takes, since each span's planned length is at least
    // its actual one.
    let held = encoded_bound
        .wrapping_sub(streamed)
        .checked_add(NATIVE_STREAM_WINDOW_BYTES)
        .ok_or("typed native reopen scratch overflow")?;
    let decode_scratch_bytes = reopen_scratch(
        reopen_retained,
        held,
        banded,
        whole,
        float,
        float_raster_pixels,
        cmyk,
    )?;
    admit(reopen_retained, decode_scratch_bytes, 0, limit)
        .map_err(|_| too_large_to_reopen(float, limit))?;
    // The streamed save holds, beside the retained tiles, the
    // pre-built header tables and one scratch table (each at most `header`),
    // one writer transient (a 16-bit plane's row, an 8-bit original's encode;
    // 0 for a float raster) and the sink's window, plus bookkeeping; a
    // quarter above that, at both depths (the module doc's record).
    let base = header
        .checked_mul(2)
        .and_then(|v| v.checked_add(transient))
        .and_then(|v| v.checked_add(NATIVE_STREAM_WINDOW_BYTES + BOOKKEEPING_BYTES))
        .ok_or("typed native write scratch overflow")?;
    let write_scratch_bytes = base.wrapping_add(base.div_ceil(4));
    Ok([
        encoded_bound,
        serialized_pixel_bytes,
        reopen_retained,
        decode_scratch_bytes,
        write_scratch_bytes,
    ])
}

/// [`finish_plan`] of a file by its planes; `beside` is the header, the preparation, the profile's bytes and the WARP originals'.
pub fn plan(
    planes: &Planes,
    beside: [u64; 4],
    [float, cmyk]: [bool; 2],
    limit: u64,
) -> Result<[u64; 5], String> {
    let [header, preparation, profile, warp] = beside;
    finish_plan(
        planes.canvas,
        (&planes.rasters, &planes.originals),
        &planes.masks,
        planes.channels,
        header,
        preparation,
        profile as usize,
        float,
        warp,
        cmyk,
        limit,
    )
}

/// A plane counted by its kind: a 16-bit raster, a mask or a channel, a float raster or a CMYK one.
pub fn capacity(kind: u32, size: (u32, u32), mut total: u64) -> (Result<u64, String>, u64) {
    let made = match kind {
        0 => plane_capacity(size, &mut total).map(|()| u64::from(size.0) * u64::from(size.1) * 8),
        1 => scalar_capacity(size, &mut total),
        2 => float_raster_capacity(size, &mut total),
        _ => cmyk_raster_capacity(size, &mut total),
    };
    (made, total)
}

/// The start of `native_geometry_plan`.
pub fn counts_fit(
    canvas: [u32; 2],
    rasters: usize,
    masks: usize,
    channel_count: usize,
) -> Result<(), String> {
    pixel_count(canvas[0], canvas[1])?;
    if rasters > MAX_RECORDS || masks > MAX_RECORDS || channel_count > 256 {
        return Err("typed native mask/channel count exceeds its limit".into());
    }
    Ok(())
}

/// The check of `preflight_raster_addition`, and what it adds.
pub fn addition(records: usize, name: usize) -> Result<u64, String> {
    if records >= MAX_RECORDS {
        return Err("too many high-depth document records".into());
    }
    Ok(37 + name as u64)
}

/// The header `flattened_plan` counted.
pub fn flattened(profile: usize, packets: &[usize]) -> Result<u64, String> {
    if profile > MAX_DRDC_BLOB_LEN as usize {
        return Err("high-depth profile exceeds the native byte limit".into());
    }
    let mut header = 32 + 4 + profile as u64 + 8 + 3 + 4 + 37 + 10;
    for &bytes in packets {
        if bytes > MAX_DRDC_BLOB_LEN as usize {
            return Err("high-depth metadata packet exceeds the native limit".into());
        }
        header += 4 + bytes as u64;
    }
    Ok(header)
}

/// A table of `each` bytes an entry, with its word, tag, schema and count; 0 for none.
fn entries(count: u64, each: u64) -> u64 {
    if count == 0 {
        0
    } else {
        16 + count * each
    }
}

/// The header `native_geometry_plan` counted, each module's `header_bytes` and `encoded_len` as it stood.
pub fn header(h: &Headed) -> Result<u64, String> {
    let [hypothetical, float, linear_light, background, lab, multichannel, channel_metadata] =
        h.form;
    let [guides, locks, closed, labels, references, spots, clipped, outside, blend_ifs, blended, comps, profile, extra, cmyk, gray, overprints, colors, indices, packed, projective, refusals, refusal_bytes, samplers, variations, paths, paths_held, sources, warp, words] =
        h.counts;
    let most = |count: u64, most: u64| if hypothetical { most } else { count };
    let policy = |length: u64| if length == u64::MAX { 0 } else { 17 + length };
    let mut header = 16
        + 8 * h.records
        + if guides == u64::MAX {
            0
        } else {
            32 + guides * 9
        }
        + entries(locks, 8)
        + entries(closed, 4)
        + if h.light == [120.0, 30.0] { 0 } else { 20 }
        + if comps == 0 { 0 } else { 16 + comps }
        + entries(most(labels, h.records), 8)
        + entries(most(references, h.records), 12)
        + entries(spots, 29)
        + if background { 20 } else { 0 }
        + if float { 20 } else { 0 }
        + policy(cmyk)
        + policy(gray)
        + if lab { 13 } else { 0 }
        + if packed == u64::MAX { 0 } else { 16 + packed }
        + if float || linear_light { 16 } else { 0 }
        + entries(most(outside, h.masks as u64), 4)
        + entries(most(clipped, h.records), 4)
        + entries(
            most(blend_ifs, h.records),
            if multichannel { 8 + 12 * 8 } else { 16 },
        )
        + entries(blended, 8)
        + 4 * words
        + 32
        + 4
        + profile
        + 8
        + 3
        + extra
        + 4;
    if !h.inks.is_empty() {
        // `DUOT`'s table as it was made: each ink's name, its Lab and its slots, then the overprints.
        header += 4 + 4 + 1;
        for name in &h.inks {
            header += 2 + *name as u64 + 3 * 8 + 13 * (1 + 8);
        }
        header += 1 + overprints * (1 + 3 * 8);
    }
    if colors > 0 {
        header += 4 + 4 + 4 + 2 + 3 * colors + 2 + 4 + 4 + indices;
    }
    if !h.styles.is_empty() {
        header += 16 + h.styles.iter().map(|&s| 8 + s as u64).sum::<u64>();
        if hypothetical {
            header += h.styles.len() as u64 * 128;
        }
    }
    for &length in &h.packets {
        header += 4 + length as u64;
    }
    for &[kind, name, description] in &h.nodes {
        header += 21 + name;
        header += match kind {
            0 => 16,
            3 => 4 + description,
            _ => 4,
        };
    }
    header += h.masks as u64 * 36;
    for &name in &h.names[..h.channels] {
        header += 12
            + if hypothetical {
                u64::from(MAX_DRDC_NAME_LEN)
            } else {
                name as u64
            };
    }
    header += if hypothetical {
        12 + h.channels as u64 * (12 + 32 * 1024)
    } else if channel_metadata {
        12 + h.provenances.iter().map(|&s| 12 + s as u64).sum::<u64>()
    } else {
        0
    };
    let artwork: u64 = h.descriptions.iter().map(|&s| 8 + s as u64).sum();
    let artwork = if artwork == 0 { 0 } else { 12 + artwork };
    let with_word = |table: u64| table + if table == 0 { 0 } else { 4 };
    header += with_word(if projective == 0 {
        0
    } else {
        12 + projective * 76
    });
    header += with_word(if refusals == 0 {
        0
    } else {
        12 + 8 * refusals + refusal_bytes
    });
    header += with_word(if samplers == 0 { 0 } else { 12 + 9 * samplers });
    header += with_word(variations);
    header += paths + paths_held + if paths == 0 { 0 } else { 4 };
    header += sources
        + if matches!(h.version, 22 | 24) {
            artwork.max(12) - 4
        } else {
            artwork
        };
    Ok(header
        .checked_add(warp)
        .ok_or("WARP native header capacity overflow")?)
}
