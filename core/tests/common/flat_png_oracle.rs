//! `core/src/flat_png.rs` as it was before Blood took the chunk walk (`blood/flat_png.blood`): the parity tests' oracle.

/// IHDR's end, the first IDAT's start, the last one's end and IEND's start.
pub fn around(probe: &[u8]) -> Result<[usize; 4], String> {
    // Walk the chunks: (start, end, type) after the 8-byte signature.
    let mut spans = Vec::new();
    let mut at = 8;
    while at + 8 <= probe.len() {
        let len = u32::from_be_bytes([probe[at], probe[at + 1], probe[at + 2], probe[at + 3]]);
        let end = at + 12 + len as usize;
        if end > probe.len() {
            break;
        }
        let kind = [probe[at + 4], probe[at + 5], probe[at + 6], probe[at + 7]];
        spans.push((at, end, kind));
        at = end;
    }
    let ihdr_end = spans
        .iter()
        .find(|(_, _, kind)| kind == b"IHDR")
        .map(|&(_, end, _)| end);
    let first_idat = spans
        .iter()
        .find(|(_, _, kind)| kind == b"IDAT")
        .map(|&(start, _, _)| start);
    let last_idat_end = spans
        .iter()
        .rev()
        .find(|(_, _, kind)| kind == b"IDAT")
        .map(|&(_, end, _)| end);
    let iend = spans
        .iter()
        .find(|(_, _, kind)| kind == b"IEND")
        .map(|&(start, _, _)| start);
    let (Some(ihdr_end), Some(first_idat), Some(last_idat_end), Some(iend)) =
        (ihdr_end, first_idat, last_idat_end, iend)
    else {
        return Err("encoding failed: the PNG encoder wrote no IHDR, IDAT or IEND".into());
    };
    Ok([ihdr_end, first_idat, last_idat_end, iend])
}
