//! `core/src/indexed_tiff.rs` as it was before Blood took the directory's rule and the samples (`blood/indexed_tiff.blood`).

use doctored_core::blood::probe_modes as live;
use doctored_core::icc::IccProfile;

use crate::job_oracle::reserved_vec;
use crate::precision_png_oracle::pixel_count;
use crate::tiff_directory_oracle::{bytes_reader, Directory, COMPRESSIONS};

/// The largest embedded profile read (the TIFF Lab and RGB opens' cap).
pub const MAX_ICC_BYTES: u32 = 16 * 1024 * 1024;

pub type Rgb = [u8; 3];

/// `indexed_palette::code8`.
pub fn code8(v: u16) -> u8 {
    ((u32::from(v) + 128) / 257) as u8
}

/// A palette TIFF's facts (`palette_tiff`) and the overlay's patch.
pub struct PaletteTiff {
    pub width: u32,
    pub height: u32,
    pub bits: u16,
    pub alpha: bool,
    pub palette: Vec<Rgb>,
    pub icc: Option<Vec<u8>>,
    pub patches: Vec<(u64, Vec<u8>)>,
}

/// Which palette TIFF the bytes `read` serves are (module doc), header work
/// only; `None` for every other file.
pub fn palette_tiff(read: &mut dyn FnMut(u64, usize) -> Option<Vec<u8>>) -> Option<PaletteTiff> {
    let found = Directory::first(read)?;
    let photometric = found.entry(262)?;
    if photometric.kind != 3 || found.scalar(262)? != 3 {
        return None;
    }
    let width = found.scalar(256)?;
    let height = found.scalar(257)?;
    let samples = found.scalar(277).unwrap_or(1);
    if !COMPRESSIONS.contains(&found.scalar(259).unwrap_or(1))
        || found.scalar(284).unwrap_or(1) != 1
    {
        return None;
    }
    let bits: Vec<u16> = match found.shorts(258, 2, read)? {
        Some(values) => values.into_iter().map(|(v, _)| v).collect(),
        None => vec![1; samples as usize],
    };
    let extras: Vec<u16> = found
        .shorts(338, 2, read)?
        .unwrap_or_default()
        .into_iter()
        .map(|(v, _)| v)
        .collect();
    let (depth, alpha) = match (samples, bits.as_slice(), extras.as_slice()) {
        (1, [b], []) if matches!(b, 1 | 2 | 4 | 8) => (*b, false),
        (2, [8, 8], [2]) => (8, true),
        _ => return None,
    };
    if let Some(formats) = found.shorts(339, 2, read)? {
        if formats.iter().any(|(v, _)| *v != 1) {
            return None;
        }
    }
    let entries = 1usize << depth;
    let map: Vec<u16> = found
        .shorts(320, 768, read)??
        .into_iter()
        .map(|(v, _)| v)
        .collect();
    if map.len() != 3 * entries {
        return None;
    }
    let palette = (0..entries)
        .map(|i| {
            [
                code8(map[i]),
                code8(map[entries + i]),
                code8(map[2 * entries + i]),
            ]
        })
        .collect();
    let icc = match found.entry(34675).copied() {
        None => None,
        Some(entry) => {
            if !matches!(entry.kind, 1 | 7) || entry.count <= 4 || entry.count > MAX_ICC_BYTES {
                return None;
            }
            let bytes = read(found.offset_of(&entry), entry.count as usize)?;
            let profile = IccProfile::parse(&bytes)?;
            if !live::is_rgb_profile(&profile) {
                return None;
            }
            Some(bytes)
        }
    };
    let patches = vec![(photometric.at, found.short_bytes(1))];
    Some(PaletteTiff {
        width,
        height,
        bits: depth,
        alpha,
        palette,
        icc,
        patches,
    })
}

/// The palette TIFF the bytes are, when they are one.
pub fn palette_tiff_of(bytes: &[u8]) -> Option<PaletteTiff> {
    if !(bytes.starts_with(b"II*\0") || bytes.starts_with(b"MM\0*")) {
        return None;
    }
    palette_tiff(&mut bytes_reader(bytes))
}

/// The admitted plan of opening a palette TIFF of these facts from a file
/// of `encoded` bytes: the indexed open's own charge plus the decoded raw
/// samples (pixels × samples).
pub fn open_plan(tiff: &PaletteTiff, encoded: u64) -> Result<u64, String> {
    let pixels = pixel_count(tiff.width, tiff.height)? as u64;
    Ok(
        crate::indexed_io_oracle::open_scratch(tiff.width, tiff.height, encoded)?
            + pixels * (1 + u64::from(tiff.alpha)),
    )
}

/// The decoded pairs of an index and its alpha, as `decode` took them apart.
pub fn split_alpha(
    raw: &[u8],
    w: usize,
    h: usize,
    path: &str,
) -> Result<(Vec<u8>, Option<u8>), String> {
    let fail = |what: String| format!("failed to decode {path}: {what}");
    let alpha_refusal = || fail("the palette TIFF's alpha is not one transparent index".into());
    let mut indices = reserved_vec(w * h)?;
    // Which indices have a clear pixel and which an opaque one.
    let mut clear = [false; 256];
    let mut opaque = [false; 256];
    for pixel in raw[..w * h * 2].as_chunks::<2>().0 {
        let (index, alpha) = (pixel[0], pixel[1]);
        match alpha {
            0 => clear[usize::from(index)] = true,
            255 => opaque[usize::from(index)] = true,
            _ => return Err(alpha_refusal()),
        }
        indices.push(index);
    }
    let mut cleared = (0..256).filter(|&i| clear[i]);
    let transparent = match (cleared.next(), cleared.next()) {
        (None, _) => None,
        (Some(t), None) if !opaque[t] => Some(t as u8),
        _ => return Err(alpha_refusal()),
    };
    Ok((indices, transparent))
}

/// The export preview's pixels, as `preview_rgba8` made them.
pub fn preview(
    indices: &[u8],
    palette: &[Rgb],
    transparent: Option<u8>,
) -> Result<Vec<u8>, String> {
    let mut pixels = reserved_vec(indices.len() * 4)?;
    for &index in indices {
        let rgb = palette
            .get(usize::from(index))
            .ok_or("failed to decode the encoded export: an index is outside the palette")?;
        let alpha = if Some(index) == transparent { 0 } else { 255 };
        pixels.extend_from_slice(&[rgb[0], rgb[1], rgb[2], alpha]);
    }
    Ok(pixels)
}
