//! `core/src/indexed_encode.rs`' samples and tables as they were before `blood/indexed_encode.blood`.

use crate::job_oracle::reserved_vec;

pub type Rgb = [u8; 3];

/// The least PNG bit depth whose indices reach every one of `entries`.
pub fn png_depth(entries: usize) -> u8 {
    match entries {
        0..=2 => 1,
        3..=4 => 2,
        5..=16 => 4,
        _ => 8,
    }
}

/// The plane's rows packed at `depth` bits, most significant bits first.
pub fn packed_rows(indices: &[u8], (w, h): (u32, u32), depth: u8) -> Result<Vec<u8>, String> {
    let (w, h, depth) = (w as usize, h as usize, usize::from(depth));
    if depth == 8 {
        return Ok(indices.to_vec());
    }
    let line = (w * depth).div_ceil(8);
    let mut out = reserved_vec(line * h)?;
    out.resize(line * h, 0u8);
    for (y, row) in indices.chunks_exact(w).enumerate().take(h) {
        for (x, &index) in row.iter().enumerate() {
            let bit = x * depth;
            out[y * line + bit / 8] |= index << (8 - depth - bit % 8);
        }
    }
    Ok(out)
}

pub fn check_plane(palette: &[Rgb], indices: &[u8], (w, h): (u32, u32)) -> Result<(), String> {
    if indices.len() as u64 != u64::from(w) * u64::from(h) {
        return Err("encoding failed: the index plane does not match the dimensions".into());
    }
    if !(2..=256).contains(&palette.len()) {
        return Err("encoding failed: an Indexed Color palette holds 2 to 256 colours".into());
    }
    Ok(())
}

/// A GIF's colour table, as `gif_polled` made it.
pub fn gif_table(palette: &[Rgb], dims: (u32, u32)) -> Result<Vec<u8>, String> {
    let (Ok(_), Ok(_)) = (u16::try_from(dims.0), u16::try_from(dims.1)) else {
        return Err("encoding failed: a GIF is at most 65535 pixels a side".into());
    };
    let mut table = palette.concat();
    table.resize(palette.len().next_power_of_two().max(2) * 3, 0);
    Ok(table)
}

/// A TIFF's ColorMap, as `encode_tiff` made it.
pub fn color_map(palette: &[Rgb]) -> Vec<u16> {
    let mut map = vec![0u16; 768];
    for (i, rgb) in palette.iter().enumerate() {
        for (c, &v) in rgb.iter().enumerate() {
            map[c * 256 + i] = u16::from(v) * 257;
        }
    }
    map
}

/// Its samples with an alpha.
pub fn with_alpha(indices: &[u8], t: u8) -> Result<Vec<u8>, String> {
    let mut both = reserved_vec(indices.len() * 2)?;
    for &index in indices {
        both.extend_from_slice(&[index, if index == t { 0 } else { 255 }]);
    }
    Ok(both)
}
