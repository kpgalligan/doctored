//! `core/src/psd_framing.rs` as it was before Blood took the row walk and PackBits (`blood/psd_framing.blood`): the parity tests' oracle.

/// The rows of one RLE plane, borrowed and undecoded. `plane` is the bytes
/// AFTER the compression word: `rows` byte counts (u16, or u32 when `large`)
/// and then the rows themselves, which must end exactly where the plane does.
/// A truncated table or row, or bytes after the last row, is `Err`.
pub fn rle_rows(plane: &[u8], rows: usize, large: bool) -> Result<Vec<&[u8]>, String> {
    let width = if large { 4 } else { 2 };
    let table_end = rows.checked_mul(width).ok_or("PSD RLE size overflow")?;
    let table = plane
        .get(..table_end)
        .ok_or("truncated PSD RLE row table")?;
    let mut out = Vec::with_capacity(rows);
    let mut offset = table_end;
    for count in table.chunks_exact(width) {
        let count = if large {
            u32::from_be_bytes([count[0], count[1], count[2], count[3]]) as usize
        } else {
            usize::from(u16::from_be_bytes([count[0], count[1]]))
        };
        let end = offset.checked_add(count).ok_or("PSD RLE size overflow")?;
        out.push(plane.get(offset..end).ok_or("truncated PSD RLE row")?);
        offset = end;
    }
    if offset != plane.len() {
        return Err("PSD plane has trailing RLE data".into());
    }
    Ok(out)
}

/// The decode twin of [`validate_packbits`], which stays the MASTER copy of
/// the control-byte interpretation: identical run/literal/no-op handling, with
/// an output buffer. It is the ONE in-crate PackBits decoder, used by every
/// plane at both depths. `row_bytes` is the decoded row length in BYTES.
/// `pub` only so `psd_container` can keep re-exporting it for the black-box
/// tests that decode a written plane with it.
pub fn unpack_packbits(bytes: &[u8], row_bytes: usize) -> Result<Vec<u8>, String> {
    validate_packbits(bytes, row_bytes)?;
    let mut out = Vec::with_capacity(row_bytes);
    let mut cursor = 0;
    while cursor < bytes.len() {
        let control = bytes[cursor] as i8;
        cursor += 1;
        match control {
            0..=127 => {
                let count = control as usize + 1;
                out.extend_from_slice(&bytes[cursor..cursor + count]);
                cursor += count;
            }
            -127..=-1 => {
                let count = (1i16 - i16::from(control)) as usize;
                out.extend(std::iter::repeat_n(bytes[cursor], count));
                cursor += 1;
            }
            -128 => {}
        }
    }
    Ok(out)
}

/// Validate one PackBits row's decoded length. This is framing, not a second
/// decompressor: no output buffer is produced and no samples are interpreted.
pub fn validate_packbits(bytes: &[u8], width: usize) -> Result<(), String> {
    let (mut cursor, mut output) = (0, 0usize);
    while cursor < bytes.len() {
        let control = bytes[cursor] as i8;
        cursor += 1;
        let (input, count) = match control {
            0..=127 => (control as usize + 1, control as usize + 1),
            -127..=-1 => (1, (1i16 - i16::from(control)) as usize),
            -128 => (0, 0),
        };
        cursor = cursor.checked_add(input).ok_or("PSD RLE row overflow")?;
        output = output.checked_add(count).ok_or("PSD RLE row overflow")?;
        if cursor > bytes.len() || output > width {
            return Err("invalid PSD RLE row".into());
        }
    }
    if output != width {
        return Err("PSD RLE row has incorrect decoded width".into());
    }
    Ok(())
}
