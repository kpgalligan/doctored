//! The Rust `indexed_psd` around its plane as it was before `blood/indexed_psd.blood` replaced it, over the other modules' oracles.

use crate::bitmap_psd_oracle::{reserved_vec, BOOKKEEPING_BYTES};
use crate::indexed_palette_oracle::Rgb;
use crate::indexed_psd_records_oracle::{
    color_mode_data, count_body, read_table, transparent_body, IndexedTable,
};
use crate::psd_container_oracle::Container;
use crate::psd_export_encode_oracle::{encode_plane, plane_worst_case, resource};
use crate::psd_framing_oracle::{rle_rows, unpack_packbits, validate_packbits};
use crate::psd_framing_replaced_oracle::LayeredContainer;

const TABLE_COUNT: u16 = 1046;
const TRANSPARENT_INDEX: u16 = 1047;

/// The export's loss when the layer is not named "Index".
const NAME_LOSS: &str =
    "The layer's name is not written: an Indexed Color PSD holds no layer record, as Photoshop writes it.";

fn pixel_count(width: u32, height: u32) -> Result<usize, String> {
    let count = u64::from(width) * u64::from(height);
    if count == 0 || count > 100_000_000 {
        return Err("precision prototype dimensions exceed the supported pixel limit".into());
    }
    Ok(count as usize)
}

const TIFF_REFUSAL: &str = "An Indexed Color document writes an 8-bit Indexed PSD or PSB; a TIFF \
                            with layers cannot hold it. Save a Copy writes its palette TIFF.";

/// Why an Indexed Color file cannot open, before its table or rows are
/// read: the depth, the channel count, the side limit and the composite's
/// compression.
fn admission(container: &Container<'_>) -> Result<(), String> {
    if container.depth != 8 {
        return Err(format!(
            "an Indexed Color PSD stores 8 bits a pixel; this file declares {}",
            container.depth
        ));
    }
    if container.channels == 0 {
        return Err(
            "an Indexed Color PSD stores at least one channel; this file declares none".into(),
        );
    }
    // `Container::support_refusal`'s side sentences (the master copy, which
    // refuses colour mode 2 before it reaches them).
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
            Err("an Indexed Color PSD's composite is Raw or RLE; this file's uses ZIP".into())
        }
        Some(_) => Err("PSD stored composite uses unsupported compression".into()),
        None => Err("truncated PSD composite".into()),
    }
}

/// The file's colour table, held to `IndexedPolicy::new`'s palette check
/// (an empty plane, so only the palette and the transparent index are
/// asked).
fn table(container: &Container<'_>) -> Result<IndexedTable, String> {
    let table = read_table(
        container.color_mode_data,
        container.resource(TABLE_COUNT)?,
        container.resource(TRANSPARENT_INDEX)?,
    )?;
    // `IndexedPolicy::new`'s palette check.
    if !(2..=256).contains(&table.palette.len()) {
        return Err("an Indexed Color palette holds 2 to 256 colours".into());
    }
    if table
        .transparent
        .is_some_and(|t| usize::from(t) >= table.palette.len())
    {
        return Err("the Indexed Color transparent index is outside the palette".into());
    }
    Ok(table)
}

/// The plane's size and the Raw composite's exact length.
fn raw_lengths(container: &Container<'_>) -> Result<(usize, usize), String> {
    let size = pixel_count(container.width, container.height)?;
    let expected = size
        .checked_mul(usize::from(container.channels))
        .and_then(|v| v.checked_add(2))
        .ok_or("PSD composite size overflow")?;
    Ok((size, expected))
}

/// The stored composite's first channel as the index plane, with the table
/// (module doc).
pub fn composite_indices(container: &Container<'_>) -> Result<(IndexedTable, Vec<u8>), String> {
    admission(container)?;
    let table = table(container)?;
    let line = container.width as usize;
    let height = container.height as usize;
    let (size, expected) = raw_lengths(container)?;
    let indices = if container.composite[1] == 0 {
        if container.composite.len() != expected {
            return Err("PSD raw composite length mismatch".into());
        }
        container.composite[2..2 + size].to_vec()
    } else {
        let rows = rle_rows(
            &container.composite[2..],
            usize::from(container.channels) * height,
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
    if indices
        .iter()
        .any(|&i| usize::from(i) >= table.palette.len())
    {
        return Err("an index is outside the palette".into());
    }
    Ok((table, indices))
}

/// The report's twin of [`composite_indices`] (the open's, which this
/// mirrors check for check, module doc): the admission, the table and its
/// palette check, then the raw composite's length, or every RLE row framed
/// by `validate_packbits`, with no buffer decoded.
pub fn composite_frames(container: &Container<'_>) -> Result<IndexedTable, String> {
    admission(container)?;
    let table = table(container)?;
    let line = container.width as usize;
    let (_, expected) = raw_lengths(container)?;
    if container.composite[1] == 0 {
        if container.composite.len() != expected {
            return Err("PSD raw composite length mismatch".into());
        }
        return Ok(table);
    }
    let rows = rle_rows(
        &container.composite[2..],
        usize::from(container.channels) * container.height as usize,
        container.kind.large(),
    )?;
    for row in &rows {
        validate_packbits(row, line)?;
    }
    Ok(table)
}

/// The first layer record's Pascal name, when the layer information holds
/// a record: a bounded walk of Adobe's fixed record fields to the name and
/// nothing further (the full record walk is `psd_group_records`', which an
/// open of the composite does not run).
pub fn first_record_name(info: &[u8], large: bool) -> Option<String> {
    let u32_at = |bytes: &[u8], at: usize| -> Option<usize> {
        Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize)
    };
    let count = i16::from_be_bytes(info.get(..2)?.try_into().ok()?);
    if count == 0 {
        return None;
    }
    // The count, then the bounds (16 bytes) and the channel count.
    let channels = usize::from(u16::from_be_bytes(info.get(18..20)?.try_into().ok()?));
    let mut at = channels
        .checked_mul(if large { 10 } else { 6 })?
        .checked_add(20)?;
    // The blend signature and key, opacity, clipping, flags and filler.
    at = at.checked_add(12)?;
    let extra_len = u32_at(info, at)?;
    let extra = info.get(at + 4..at.checked_add(4)?.checked_add(extra_len)?)?;
    let mut cursor = u32_at(extra, 0)?.checked_add(4)?;
    cursor = u32_at(extra, cursor)?.checked_add(cursor)?.checked_add(4)?;
    let len = usize::from(*extra.get(cursor)?);
    let name = extra.get(cursor + 1..cursor + 1 + len)?;
    Some(String::from_utf8_lossy(name).into_owned())
}

/// How many records a file counts.
pub fn layer_count(container: &Container<'_>) -> u16 {
    container
        .layer_info()
        .ok()
        .and_then(|info| info.get(..2).map(|b| i16::from_be_bytes([b[0], b[1]])))
        .map_or(0, i16::unsigned_abs)
}

/// What an import does not keep.
pub fn import_losses(channels: u16) -> Vec<String> {
    let mut losses = Vec::<String>::new();
    for channel in 2..=channels {
        losses.push(format!(
            "Saved channel {channel} is not retained: an Indexed Color document holds its index \
             plane only."
        ));
    }
    losses
}

/// The export's refusal, but for a hidden layer's.
pub fn export_refusal(container: LayeredContainer, (w, h): (u32, u32)) -> Option<String> {
    if container == LayeredContainer::Tiff {
        return Some(TIFF_REFUSAL.into());
    }
    // `bitmap_psd_refusal`'s side sentences, word for word (the master
    // copy is `psd_export_preflight::export_refusal`'s).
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

/// What an export does not write; `facts` are guides, metadata, locks, sample sizes and a layer named otherwise.
pub fn export_losses(facts: [bool; 5], channels: usize) -> Vec<String> {
    let [guides, metadata, locks, sizes, named] = facts;
    let mut losses = Vec::<String>::new();
    if channels != 0 {
        losses.push(format!(
            "{} saved channels are not written; an Indexed Color PSD stores the index plane \
                 only.",
            channels
        ));
    }
    if guides {
        losses.push("Guides and the ruler origin are not written.".into());
    }
    if metadata {
        losses.push("EXIF/XMP/IPTC packets are not written.".into());
    }
    if locks {
        losses.push("The layer's locks and colour label are not written.".into());
    }
    if sizes {
        losses.push("Color sampler sample sizes are not written; Photoshop reads every sampler at its own Sample Size.".into());
    }
    if named {
        losses.push(NAME_LOSS.into());
    }
    losses
}

/// Resources 1046 and 1047.
fn tail(palette: &[Rgb], transparent: Option<u8>) -> Vec<u8> {
    let mut out = resource(1046, &count_body(palette.len()));
    out.extend_from_slice(&resource(1047, &transparent_body(transparent)));
    out
}

/// The worst case and the plan of a file whose image resources but for those two are so long.
pub fn figures((w, h): (u32, u32), large: bool, resources: u64) -> Result<[u64; 2], String> {
    let plane = plane_worst_case(u64::from(w), u64::from(h), large);
    let resources = resources + tail(&[], None).len() as u64;
    let worst = (26u64 + 4 + 768 + 4)
        .saturating_add(resources)
        .saturating_add(indexed_section_width(large) as u64)
        .saturating_add(plane);
    let plan = worst
        .saturating_add((pixel_count(w, h)? as u64).saturating_mul(6))
        .saturating_add(BOOKKEEPING_BYTES);
    Ok([worst, plan])
}

fn indexed_section_width(large: bool) -> usize {
    if large {
        8
    } else {
        4
    }
}

/// A file's bytes.
pub fn file(
    (w, h): (u32, u32),
    large: bool,
    shared: &[u8],
    (palette, transparent): (&[Rgb], Option<u8>),
    indices: &[u8],
) -> Result<Vec<u8>, String> {
    let mut resources = shared.to_vec();
    resources.extend_from_slice(&tail(palette, transparent));
    let resources_len = u32::try_from(resources.len())
        .map_err(|_| "PSD image resources exceed the format's 4 GiB section".to_string())?;
    // The empty layer-and-mask section: its length field alone, zero.
    let section = vec![0u8; indexed_section_width(large)];
    let plane = encode_plane(indices, w, h, large);
    let table = color_mode_data(palette);
    let mut out =
        reserved_vec(26 + 4 + table.len() + 4 + resources.len() + section.len() + plane.len())?;
    out.extend_from_slice(b"8BPS");
    out.extend_from_slice(&(if large { 2u16 } else { 1 }).to_be_bytes());
    out.extend_from_slice(&[0; 6]);
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&h.to_be_bytes());
    out.extend_from_slice(&w.to_be_bytes());
    out.extend_from_slice(&8u16.to_be_bytes());
    out.extend_from_slice(&2u16.to_be_bytes());
    out.extend_from_slice(&(table.len() as u32).to_be_bytes());
    out.extend_from_slice(&table);
    out.extend_from_slice(&resources_len.to_be_bytes());
    out.extend_from_slice(&resources);
    out.extend_from_slice(&section);
    out.extend_from_slice(&plane);
    Ok(out)
}
