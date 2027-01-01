//! The native formats' caps as they were before Phase 4.6 (`core/src/drdc_capacity.rs`), a document's walks left out.

const MAX_PIXELS: u64 = 100_000_000;
const MAX_DRDC_LAYERS: u32 = 1024;
const MAX_CHANNELS: usize = 256;
const MAX_DRDC_GROUP_CANVAS_PIXELS: u64 = 64 * MAX_PIXELS;
const MAX_DRDC_TOTAL_LAYER_PIXELS: u64 = 4 * MAX_PIXELS;
const MAX_DRDC_TOTAL_MASK_PIXELS: u64 = MAX_DRDC_GROUP_CANVAS_PIXELS + MAX_DRDC_TOTAL_LAYER_PIXELS;
const MAX_DRDC_TOTAL_CHANNEL_PIXELS: u64 = 9 * MAX_PIXELS;
const MAX_DRDC_DECODED_BYTES: u64 = MAX_DRDC_TOTAL_LAYER_PIXELS * 4;

pub fn group_pixels(pixels: u64) -> Result<(), String> {
    if pixels > MAX_DRDC_GROUP_CANVAS_PIXELS {
        return Err("layer groups would need more memory than this build allows".to_string());
    }
    Ok(())
}

pub fn canvas_size(width: u32, height: u32) -> Result<(), String> {
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err("invalid canvas size".to_string());
    }
    Ok(())
}

pub fn layer_count(count: usize) -> Result<u32, String> {
    if count == 0 || count > MAX_DRDC_LAYERS as usize {
        return Err(format!(
            "invalid layer count {count} (max {MAX_DRDC_LAYERS})"
        ));
    }
    Ok(count as u32)
}

pub fn layer_pixels(pixels: u64) -> Result<(), String> {
    if pixels > MAX_DRDC_TOTAL_LAYER_PIXELS {
        return Err(format!(
            "total layer pixels exceed {MAX_DRDC_TOTAL_LAYER_PIXELS}; reduce image size or remove layers, or export a flattened copy"
        ));
    }
    Ok(())
}

pub fn mask_dimensions((w, h): (u32, u32)) -> Result<(), String> {
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > MAX_PIXELS {
        return Err("invalid independent mask dimensions".to_string());
    }
    Ok(())
}

pub fn mask_pixels(pixels: u64) -> Result<(), String> {
    if pixels > MAX_DRDC_TOTAL_MASK_PIXELS {
        return Err(format!("total mask pixels exceed {MAX_DRDC_TOTAL_MASK_PIXELS}; remove masks or reduce their dimensions"));
    }
    Ok(())
}

pub fn channel_count(count: usize, width: u32, height: u32) -> Result<u32, String> {
    if count > MAX_CHANNELS {
        return Err(format!(
            "invalid channel count {count}: too many channels (max {MAX_CHANNELS})"
        ));
    }
    if (count as u64)
        .wrapping_mul(u64::from(width))
        .wrapping_mul(u64::from(height))
        > MAX_DRDC_TOTAL_CHANNEL_PIXELS
    {
        return Err(format!("total channel pixels exceed {MAX_DRDC_TOTAL_CHANNEL_PIXELS}; remove saved channels or reduce image size"));
    }
    Ok(count as u32)
}

/// Keep the writer consistent with the image decoder's existing allocation
/// limit. Older files can contain other PNG color types, so the reader checks
/// the decoder's actual output bytes rather than assuming RGBA8 there.
pub fn decoded_bytes(bytes: u64) -> Result<(), String> {
    if image::Limits::default()
        .max_alloc
        .is_some_and(|cap| bytes > cap)
    {
        return Err(
            "layer PNG exceeds the decoder's memory limit; reduce its dimensions".to_string(),
        );
    }
    Ok(())
}

/// WARP retains original planes in addition to every independently decoded
/// serialized fallback plane. The byte writer and reader both use this
/// admission, against the byte format's `MAX_DRDC_DECODED_BYTES`.
pub fn warp_decoded_capacity(
    originals: u64,
    fallback_rgba: u64,
    fallback_masks: u64,
    channels: u64,
    retained_sources: u64,
) -> Result<(), String> {
    let total = [
        originals,
        fallback_rgba,
        fallback_masks,
        channels,
        retained_sources,
    ]
    .into_iter()
    .try_fold(0u64, |sum, bytes| sum.checked_add(bytes))
    .ok_or("WARP decoded capacity overflow")?;
    if total > MAX_DRDC_DECODED_BYTES {
        return Err("WARP originals and fallback exceed native capacity".into());
    }
    Ok(())
}

pub fn slot_length(len: usize, cap: u32, what: &str) -> Result<u32, String> {
    u32::try_from(len)
        .ok()
        .filter(|&len| len <= cap)
        .ok_or_else(|| format!("{what} too large: length {len} out of range (max {cap})"))
}

pub fn total_pixels(dims: impl IntoIterator<Item = (u32, u32)>) -> u64 {
    dims.into_iter().fold(0u64, |sum, (w, h)| {
        sum.saturating_add(u64::from(w) * u64::from(h))
    })
}

/// `layer_dimensions_fit` over what it reads of the document: its layers' sizes and the largest one's bytes. `decode_cap` is the
/// decoder's.
pub fn layers_fit(
    before: &[(u32, u32)],
    dims: &[(u32, u32)],
    [before_source_pixels, after_source_pixels]: [u64; 2],
    largest_before: u64,
    decode_cap: u64,
) -> bool {
    let before_pixels = total_pixels(before.iter().copied()).saturating_add(before_source_pixels);
    dims.len() <= before.len().max(MAX_DRDC_LAYERS as usize)
        && dims.iter().all(|&(w, h)| {
            w > 0 && h > 0 && u64::from(w) * u64::from(h) <= largest_before.max(decode_cap) / 4
        })
        && total_pixels(dims.iter().copied()).saturating_add(after_source_pixels)
            <= before_pixels.max(MAX_DRDC_TOTAL_LAYER_PIXELS)
}

/// `native_masks_fit_dimensions`, `parts` its vector masks' pixels.
pub fn masks_fit(before: &[(u32, u32)], dims: &[(u32, u32)], parts: u64) -> bool {
    let before = total_pixels(before.iter().copied()).saturating_add(parts);
    dims.iter().all(|d| mask_dimensions(*d).is_ok())
        && total_pixels(dims.iter().copied()).saturating_add(parts)
            <= before.max(MAX_DRDC_TOTAL_MASK_PIXELS)
}

/// `native_edit_fits`' comparisons of whole totals.
pub fn edit_fits(masks: [u64; 2], groups: [u64; 2], channels: [u32; 6]) -> bool {
    let [count, width, height, next_count, next_width, next_height] = channels.map(u64::from);
    masks[1] <= masks[0].max(MAX_DRDC_TOTAL_MASK_PIXELS)
        && groups[1] <= groups[0].max(MAX_DRDC_GROUP_CANVAS_PIXELS)
        && next_count
            .wrapping_mul(next_width)
            .wrapping_mul(next_height)
            <= (count.wrapping_mul(width).wrapping_mul(height)).max(MAX_DRDC_TOTAL_CHANNEL_PIXELS)
}
