//! `core/src/png_rows8_read.rs`'s decode of a plane as it was before Blood took its steps and the codec crate its decoder: `png` called
//! directly, the rows one after another instead of into tiles.

use std::io::{Cursor, Read};

/// The bytes before a writer's-form PNG's first stored block: the signature, IHDR, the IDAT's length and type and the zlib header.
const STREAM_HEAD_BYTES: usize = 33 + 8 + 2;
const BLOCK: u64 = 65_535;

pub fn decode(
    png: &[u8],
    (width, height): (u32, u32),
    channels: u8,
    limit: usize,
) -> Result<Vec<u8>, String> {
    let limits = png::Limits { bytes: limit };
    let mut decoder = png::Decoder::new_with_limits(Cursor::new(png), limits);
    decoder.set_transformations(png::Transformations::IDENTITY);
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let info = reader.info();
    let colour = if channels == 4 {
        png::ColorType::Rgba
    } else {
        png::ColorType::Grayscale
    };
    if info.interlaced
        || (info.width, info.height) != (width, height)
        || info.bit_depth != png::BitDepth::Eight
        || info.color_type != colour
    {
        return Err("PNG header changed after preflight".into());
    }
    let row_bytes = usize::from(channels) * width as usize;
    let mut out = Vec::new();
    for _ in 0..height {
        let data = reader
            .next_row()
            .map_err(|e| e.to_string())?
            .ok_or("PNG is truncated")?
            .data();
        if data.len() != row_bytes {
            return Err("PNG row length differs".into());
        }
        out.extend_from_slice(data);
    }
    if reader.next_row().map_err(|e| e.to_string())?.is_some() {
        return Err("PNG has extra rows".into());
    }
    Ok(out)
}

/// The rows of a plane behind a short IDAT length, out of its stored blocks.
pub fn decode_stored(
    png: &[u8],
    (width, height): (u32, u32),
    channels: u8,
) -> Result<Vec<u8>, String> {
    let row_bytes = usize::from(channels) * width as usize;
    let raw = (row_bytes as u64 + 1) * u64::from(height);
    let zlib = raw + raw.div_ceil(BLOCK) * 5 + 6;
    if 33 + 12 + zlib + 12 != png.len() as u64 {
        return Err("PNG header changed after preflight".into());
    }
    let mut blocks = crate::png_rows8_read_oracle::StoredBlocks {
        input: png,
        left: 0,
    };
    let read = |e: std::io::Error| e.to_string();
    let head = &mut [0_u8; STREAM_HEAD_BYTES];
    blocks.input.read_exact(head).map_err(read)?;
    let mut line = vec![0; row_bytes + 1];
    let mut out = Vec::new();
    for _ in 0..height {
        blocks.fill(&mut line).map_err(read)?;
        out.extend_from_slice(&line[1..]);
    }
    Ok(out)
}
