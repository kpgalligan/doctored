//! The Rust `bitmap_psd` around its plane as it was before `blood/bitmap_psd.blood` replaced it, over the other modules' oracles.

use crate::bitmap_codec_oracle::flip_polarity;
use crate::psd_container_oracle::Container;
use crate::psd_export_encode_oracle::{encode_plane, plane_worst_case};
use crate::psd_framing_oracle::{rle_rows, unpack_packbits, validate_packbits};
use crate::psd_framing_replaced_oracle::LayeredContainer;

pub const BOOKKEEPING_BYTES: u64 = 1024 * 1024;

fn stride(width: u32) -> usize {
    (width as usize).div_ceil(8)
}

pub fn reserved_vec<T>(count: usize) -> Result<Vec<T>, String> {
    Ok(Vec::with_capacity(count))
}

const TIFF_REFUSAL: &str =
    "A Bitmap document writes a 1-bit PSD or PSB; a TIFF with layers cannot \
                            hold it. Save a Copy writes its 1-bit TIFF.";

/// Why a Bitmap file cannot open, before its rows are read: the depth, the
/// side limit and the composite's compression.
fn admission(container: &Container<'_>) -> Result<(), String> {
    if container.depth != 1 {
        return Err(format!(
            "a Bitmap PSD stores 1 bit a pixel; this file declares {}",
            container.depth
        ));
    }
    // `Container::support_refusal`'s side sentences (the master copy, which
    // refuses colour mode 0 before it reaches them).
    let side = container.kind.max_side();
    if container.width > side || container.height > side {
        return Err(match container.kind {
            LayeredContainer::Psd => {
                "PSD canvas exceeds the classic format's 30000-pixel dimension limit".into()
            }
            kind => format!(
                "{} canvas exceeds the format's {side}-pixel dimension limit",
                kind.name()
            ),
        });
    }
    match container.composite.get(..2) {
        Some([0, 0] | [0, 1]) => Ok(()),
        Some([0, 2] | [0, 3]) => {
            Err("a Bitmap PSD's composite is Raw or RLE; this file's uses ZIP".into())
        }
        Some(_) => Err("PSD stored composite uses unsupported compression".into()),
        None => Err("truncated PSD composite".into()),
    }
}

/// The stored composite's first channel as the plane (module doc): rows of
/// `stride(width)` bytes, the PSD's 1-black inverted to 1-white, pad bits 0.
pub fn composite_plane(container: &Container<'_>) -> Result<Vec<u8>, String> {
    admission(container)?;
    let line = stride(container.width);
    let height = container.height as usize;
    let channels = usize::from(container.channels);
    let size = line
        .checked_mul(height)
        .ok_or("PSD composite size overflow")?;
    let stored = if container.composite[1] == 0 {
        let expected = size
            .checked_mul(channels)
            .and_then(|v| v.checked_add(2))
            .ok_or("PSD composite size overflow")?;
        if container.composite.len() != expected {
            return Err("PSD raw composite length mismatch".into());
        }
        container.composite[2..2 + size].to_vec()
    } else {
        let rows = rle_rows(
            &container.composite[2..],
            channels * height,
            container.kind.large(),
        )?;
        let mut out = reserved_vec(size)?;
        for (index, row) in rows.iter().enumerate() {
            if index < height {
                out.extend_from_slice(&unpack_packbits(row, line)?);
            } else {
                validate_packbits(row, line)?;
            }
        }
        out
    };
    Ok(flip_polarity(&stored, container.width))
}

/// The report's twin of [`composite_plane`] (the open's, which this mirrors
/// check for check): the admission, then the raw composite's length, or
/// every RLE row framed by `validate_packbits`, with no buffer decoded, so
/// the report refuses exactly what the open refuses by the same sentence.
pub fn composite_frames(container: &Container<'_>) -> Result<(), String> {
    admission(container)?;
    let line = stride(container.width);
    let height = container.height as usize;
    let channels = usize::from(container.channels);
    let size = line
        .checked_mul(height)
        .ok_or("PSD composite size overflow")?;
    if container.composite[1] == 0 {
        let expected = size
            .checked_mul(channels)
            .and_then(|v| v.checked_add(2))
            .ok_or("PSD composite size overflow")?;
        if container.composite.len() != expected {
            return Err("PSD raw composite length mismatch".into());
        }
        return Ok(());
    }
    let rows = rle_rows(
        &container.composite[2..],
        channels * height,
        container.kind.large(),
    )?;
    for row in &rows {
        validate_packbits(row, line)?;
    }
    Ok(())
}

/// What an import does not keep.
pub fn import_losses(channels: u16) -> Vec<String> {
    let mut losses = Vec::new();
    let extra = channels.saturating_sub(1);
    if extra > 0 {
        losses.push(format!(
            "{extra} additional saved channels detected in the header; the Bitmap open does not \
             retain them."
        ));
    }
    losses
}

/// The export's refusal.
pub fn export_refusal(container: LayeredContainer, (w, h): (u32, u32)) -> Option<String> {
    if container == LayeredContainer::Tiff {
        return Some(TIFF_REFUSAL.into());
    }
    // `psd_export_preflight::export_refusal`'s side sentence, word for
    // word (the master copy, private to the preflight's inventory).
    let max_side = container.max_side();
    if w > max_side || h > max_side {
        return Some(match container {
            LayeredContainer::Psd => format!(
                "This canvas is {w} x {h} pixels; the classic PSD format stores at most \
                     {max_side} pixels per side. Export it as a Large Document (PSB), which \
                     stores up to 300000."
            ),
            _ => format!(
                "This canvas is {w} x {h} pixels; the PSB format stores at most {max_side} \
                     pixels per side."
            ),
        });
    }
    None
}

/// What an export does not write; `facts` are guides, metadata and sample sizes.
pub fn export_losses(facts: [bool; 3], gray: Option<&str>) -> Vec<String> {
    let [guides, metadata, sizes] = facts;
    let mut losses = Vec::<String>::new();
    if let Some(gray) = gray {
        losses.push(format!(
            "The Gray profile “{}” is not embedded; a Bitmap PSD stores no profile.",
            gray
        ));
    }
    if guides {
        losses.push("Guides and the ruler origin are not written.".into());
    }
    if sizes {
        losses.push("Color sampler sample sizes are not written; Photoshop reads every sampler at its own Sample Size.".into());
    }
    if metadata {
        losses.push("EXIF/XMP/IPTC packets are not written.".into());
    }
    losses
}

/// The worst case and the plan of a file whose image resources are so long.
pub fn figures((w, h): (u32, u32), large: bool, resources: u64) -> [u64; 2] {
    let layers: u64 = if large { 8 } else { 4 };
    let worst = (26 + 4 + 4 + resources + layers).saturating_add(plane_worst_case(
        stride(w) as u64,
        u64::from(h),
        large,
    ));
    let plan = worst
        .saturating_add(stride(w) as u64 * u64::from(h))
        .saturating_add(BOOKKEEPING_BYTES);
    [worst, plan]
}

/// A file's bytes.
pub fn file(
    (w, h): (u32, u32),
    large: bool,
    resources: &[u8],
    packed: &[u8],
) -> Result<Vec<u8>, String> {
    let resources_len = u32::try_from(resources.len())
        .map_err(|_| "PSD image resources exceed the format's 4 GiB section".to_string())?;
    let inverted = flip_polarity(packed, w);
    let plane = encode_plane(&inverted, stride(w) as u32, h, large);
    drop(inverted);
    let mut out = reserved_vec(26 + 4 + 4 + resources.len() + 8 + plane.len())?;
    out.extend_from_slice(b"8BPS");
    out.extend_from_slice(&(if large { 2u16 } else { 1 }).to_be_bytes());
    out.extend_from_slice(&[0; 6]);
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&h.to_be_bytes());
    out.extend_from_slice(&w.to_be_bytes());
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&0u32.to_be_bytes());
    out.extend_from_slice(&resources_len.to_be_bytes());
    out.extend_from_slice(resources);
    if large {
        out.extend_from_slice(&0u64.to_be_bytes());
    } else {
        out.extend_from_slice(&0u32.to_be_bytes());
    }
    out.extend_from_slice(&plane);
    Ok(out)
}
