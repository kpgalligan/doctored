//! `core/src/psd_comp_records.rs` as it was before Blood took the `shmd` block's framing (`blood/psd_comp_records.blood`): the parity tests' oracle.

/// The `cmls` item's data of a record's `shmd` body, or `None` when the body
/// holds no `cmls` item.
pub fn cmls(shmd: &[u8]) -> Result<Option<&[u8]>, String> {
    const SHORT: &str = "layer metadata is shorter than its layout";
    let word = |at: usize| -> Result<usize, String> {
        let bytes = shmd.get(at..at + 4).ok_or(SHORT)?;
        Ok(u32::from_be_bytes(bytes.try_into().map_err(|_| SHORT)?) as usize)
    };
    let count = word(0)?;
    let mut at = 4usize;
    for _ in 0..count.min(4096) {
        if shmd.get(at..at + 4) != Some(b"8BIM") {
            return Err("layer metadata item has no 8BIM signature".into());
        }
        let key = shmd.get(at + 4..at + 8).ok_or(SHORT)?;
        let len = word(at + 12)?;
        let start = at + 16;
        let data = shmd
            .get(start..start.checked_add(len).ok_or(SHORT)?)
            .ok_or(SHORT)?;
        if key == b"cmls" {
            return Ok(Some(data));
        }
        at = start + len;
    }
    Ok(None)
}

/// The end of `write_shmd`: the item around its descriptor's bytes.
pub fn framed(mut data: Vec<u8>) -> Vec<u8> {
    data.resize(data.len().next_multiple_of(4), 0);
    let mut out = 1u32.to_be_bytes().to_vec();
    out.extend_from_slice(b"8BIMcmls");
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(&data);
    out
}
