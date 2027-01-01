//! The byte save plan as it was before Phase 4.7 (`core/src/drdc_save_plan.rs`, with `png_rows8::scratch_bytes`), over a document's
//! lengths and counts.

use doctored_core::blood::probe_codecs::png_sizes;
use doctored_core::blood::probe_drdc::Planned;
use doctored_core::blood::probe_native::image_sizes;

const MAX_DRDC_NAME_LEN: u32 = 64 * 1024;
const NATIVE_STREAM_WINDOW_BYTES: u64 = 4 * 1024 * 1024;
const BOOKKEEPING_BYTES: u64 = 1024 * 1024;
const NATIVE_FIXED: u64 = 4 * 1024 * 1024;
const OVERFLOW: &str = "native save plan overflow";
/// The unattributed footprint of a byte save beside its buffers. Gate S
/// measured 16.5–20.6 MB.
pub const SAVE_OVERHEAD_BYTES: u64 = 32 * 1024 * 1024;
/// The fixed fields of the body (see the module doc).
const FIXED_BYTES: u64 = 256;
/// Four bytes for each of the 13 conditional version words, all counted.
const VERSION_WORD_BYTES: u64 = 13 * 4;
/// The two 64 KiB descriptor JSON transients.
const DESCRIPTOR_TRANSIENT_BYTES: u64 = 128 * 1024;
fn add(a: u64, b: u64) -> Result<u64, String> {
    a.checked_add(b).ok_or_else(|| OVERFLOW.to_string())
}

fn mul(a: u64, b: u64) -> Result<u64, String> {
    a.checked_mul(b).ok_or_else(|| OVERFLOW.to_string())
}

/// A layer (channels 4) or channel (channels 1) PNG: px·(channels + 1) + 4096.
/// Bounds the written PNG (≤ stored-only size + framing); the spare byte per
/// pixel is file-length slack only.
pub fn byte_png_bound(dimensions: (u32, u32), channels: u32) -> Result<u64, String> {
    let px = u64::from(dimensions.0) * u64::from(dimensions.1);
    add(mul(px, u64::from(channels) + 1)?, 4096)
}

/// What [`scratch_bytes`] charges beside the rows: the 64 KiB output block,
/// the stored pass's IDAT window and the compressor, rounded up.
const ROW_FIXED_BYTES: u64 = 1024 * 1024;
/// The rows [`scratch_bytes`] charges: three held, two for the output block's
/// overshoot by one row's compressed bytes (at most ⌈3/2⌉ of it, fdeflate's
/// longest literal code being 12 bits).
const ROWS_HELD: u64 = 5;

/// The encoder's transient beside the sink for a `width`-wide plane of
/// `channels` (module doc): `5·(c·w + 1) + 1 MiB`.
fn scratch_bytes(width: u32, channels: u8) -> u64 {
    ROWS_HELD * (u64::from(channels) * u64::from(width) + 1) + ROW_FIXED_BYTES
}

fn name_len(name: u64) -> u64 {
    name.min(u64::from(MAX_DRDC_NAME_LEN))
}

/// `precision_codec::native_png_encode_scratch`.
fn native_png_encode_scratch(dimensions: (u32, u32)) -> Result<u64, String> {
    png_sizes(dimensions)?;
    Ok(8 * u64::from(dimensions.0) + NATIVE_FIXED)
}

pub fn save_plan(p: &Planned) -> Result<[u64; 3], String> {
    let [profile, guides, sources, sources_held, comps, projective, refusals, samplers, warp, path_bound, path_held, generated, streamed_tables, words] =
        p.counts;
    let mut encoded = FIXED_BYTES + VERSION_WORD_BYTES;
    let mut streamed = 0u64;
    let mut transient = 0u64;
    let mut largest_style = 0u64;
    for &(dims, name, [mask, meta, style]) in &p.layers {
        let g = byte_png_bound(dims, 4)?;
        encoded = add(encoded, add(64 + name_len(name), g)?)?;
        streamed = add(streamed, g)?;
        if let Some(mask) = mask {
            encoded = add(encoded, add(64, mask)?)?;
            streamed = add(streamed, mask)?;
        }
        if let Some(meta) = meta {
            encoded = add(encoded, add(5, meta)?)?;
        }
        if let Some(len) = style {
            largest_style = largest_style.max(len);
            encoded = add(encoded, add(5, len)?)?;
        }
        transient = transient.max(scratch_bytes(dims.0, 4));
    }
    if !p.channels.is_empty() {
        let g = byte_png_bound(p.canvas, 1)?;
        for &name in &p.channels {
            encoded = add(encoded, add(32 + name_len(name as u64), g)?)?;
            streamed = add(streamed, g)?;
        }
        transient = transient.max(scratch_bytes(p.canvas.0, 1));
    }
    encoded = add(encoded, profile)?;
    for &blob in &p.packets {
        encoded = add(encoded, add(5, blob as u64)?)?;
    }
    encoded = add(encoded, mul(9, guides)?)?;

    if !p.masters.is_empty() {
        encoded = add(encoded, add(sources, 16)?)?;
        for &(dims, depth) in &p.masters {
            let g = image_sizes(dims, depth as u8).1?;
            encoded = add(encoded, g)?;
            streamed = add(streamed, g)?;
            let t = if depth == 32 {
                // A float master's raw payload has no codec: `g` is
                // its exact `w · h · 16` bytes.
                0
            } else if depth == 16 {
                native_png_encode_scratch(dims)?
            } else {
                scratch_bytes(dims.0, 4)
            };
            transient = transient.max(t);
        }
    }
    let paths = match path_bound {
        0 => 0,
        table => add(table, 4)?,
    };
    let variations = match generated {
        0 => 0,
        table => add(table, 4)?,
    };
    let comps_header = match comps {
        0 => 0,
        payload => add(16, payload)?,
    };
    for term in [
        streamed_tables,
        comps_header,
        projective,
        warp,
        refusals,
        samplers,
        paths,
        variations,
        mul(4, words)?,
    ] {
        encoded = add(encoded, term)?;
    }

    let mut held = add(warp, samplers)?;
    // The GVAR table's Vec, built before the body is assembled.
    held = add(held, variations)?;
    held = add(held, comps)?;
    held = add(held, mul(add(refusals, projective)?, 2)?)?;
    held = add(held, mul(32, p.layers.len() as u64)?)?;
    held = add(held, largest_style)?;
    held = add(held, DESCRIPTOR_TRANSIENT_BYTES)?;
    held = add(held, sources_held)?;
    held = add(held, path_held)?;

    // The writer's scratch `Vec` holds at most the bytes that are not a
    // plane (the module doc's `W − S`).
    let pending = encoded
        .checked_sub(streamed)
        .ok_or_else(|| OVERFLOW.to_string())?;
    let mut base = add(pending, held)?;
    for term in [
        transient,
        NATIVE_STREAM_WINDOW_BYTES,
        BOOKKEEPING_BYTES,
        SAVE_OVERHEAD_BYTES,
    ] {
        base = add(base, term)?;
    }
    Ok([encoded, streamed, base])
}
