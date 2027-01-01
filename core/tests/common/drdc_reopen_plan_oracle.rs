//! The 8-bit reader's capacity plan as it was before Phase 4.8 (`core/src/drdc_reopen_plan.rs`), over what its walk counts.

use doctored_core::blood::probe_drdc_read::Counted;

const OVERFLOW: &str = "native reopen plan overflow";
const DECODE_OVERHEAD_BYTES: u64 = 64 * 1024 * 1024;
const NATIVE_STREAM_WINDOW_BYTES: u64 = 4 * 1024 * 1024;
const FLOAT_REOPEN_MARGIN_PER_PIXEL: u64 = 9;
const NATIVE_BAND_ROWS: u64 = 16;
const NATIVE_FIXED: u64 = 4 * 1024 * 1024;

fn add(a: u64, b: u64) -> Result<u64, String> {
    a.checked_add(b).ok_or_else(|| OVERFLOW.to_string())
}

fn sub(a: u64, b: u64) -> Result<u64, String> {
    a.checked_sub(b).ok_or_else(|| OVERFLOW.to_string())
}

fn band_scratch8(width: u32, channels: u8) -> u64 {
    NATIVE_BAND_ROWS * (u64::from(channels) * u64::from(width) + 1) + NATIVE_FIXED
}

fn native_png_band_scratch((width, height): (u32, u32)) -> Result<u64, String> {
    let pixels = u64::from(width) * u64::from(height);
    if pixels == 0 || pixels > 100_000_000 {
        return Err("precision prototype dimensions exceed the supported pixel limit".into());
    }
    Ok(NATIVE_BAND_ROWS * (8 * u64::from(width) + 1) + NATIVE_FIXED)
}

fn decode_figure(held: u64, serialized: u64, transient: u64) -> Result<u64, String> {
    add(
        add(add(held, serialized)?, transient)?,
        DECODE_OVERHEAD_BYTES,
    )
}

fn decode_transient(c: &Counted) -> Result<u64, String> {
    let mut transient = 0u64;
    for &width in &c.widths {
        transient = transient.max(band_scratch8(width, 4));
    }
    if let Some(width) = c.channels {
        transient = transient.max(band_scratch8(width, 1));
    }
    for &(dimensions, depth) in &c.assets {
        let stage = match depth {
            16 => native_png_band_scratch(dimensions)?,
            8 => band_scratch8(dimensions.0, 4),
            _ => 0,
        };
        transient = transient.max(stage);
    }
    Ok(transient)
}

/// What the reader serializes, what it retains and its peak.
pub fn plan(c: &Counted) -> Result<[u64; 3], String> {
    let mut serialized = c.total;
    for &bytes in &c.absent {
        serialized = sub(serialized, bytes)?;
    }
    for &bytes in &c.written {
        serialized = add(serialized, bytes)?;
    }
    let mut retained = serialized;
    for &bytes in &c.adopted {
        retained = sub(retained, bytes)?;
    }
    let transient = decode_transient(c)?;
    let float_pixels = c
        .assets
        .iter()
        .filter(|a| a.1 == 32)
        .map(|a| u64::from(a.0 .0) * u64::from(a.0 .1))
        .fold(0u64, u64::saturating_add);
    let [encoded_bound, streamed_bound] = c.bounds;
    let held = add(
        sub(encoded_bound, streamed_bound)?,
        NATIVE_STREAM_WINDOW_BYTES,
    )?;
    let decode = add(
        decode_figure(held, serialized, transient)?,
        float_pixels.saturating_mul(FLOAT_REOPEN_MARGIN_PER_PIXEL),
    )?;
    Ok([serialized, retained, decode])
}
