//! `core/src/metadata_xmp.rs` as it was before Blood took the byte search (`blood/metadata_xmp.blood`): the parity tests' oracle.

/// The value span of `name="…"`, given the offset just past the name.
/// `None` unless what follows is optional whitespace, `=`, optional
/// whitespace and a quote with a closing partner.
pub fn attribute_value(blob: &[u8], after_name: usize) -> Option<std::ops::Range<usize>> {
    let mut i = skip_space(blob, after_name);
    if *blob.get(i)? != b'=' {
        return None;
    }
    i = skip_space(blob, i + 1);
    let quote = *blob.get(i)?;
    if quote != b'"' && quote != b'\'' {
        return None;
    }
    let start = i + 1;
    let end = start + blob.get(start..)?.iter().position(|&b| b == quote)?;
    Some(start..end)
}

pub fn skip_space(blob: &[u8], mut at: usize) -> usize {
    while matches!(blob.get(at), Some(b) if b.is_ascii_whitespace()) {
        at += 1;
    }
    at
}

/// The first offset at or after `from` where `needle` occurs.
pub fn find(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if from > haystack.len() || needle.is_empty() {
        return None;
    }
    haystack[from..]
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|at| at + from)
}
