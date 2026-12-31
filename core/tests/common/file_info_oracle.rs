//! `core/src/file_info.rs` as it was before Blood took the walk of a property's entries (`blood/file_info.blood`): the parity tests' oracle.

use crate::metadata_xmp_oracle::{attribute_value, find};

/// `list_items`' walk, over a property that ends where `body` does.
pub fn list_items(body: &[u8], start: usize) -> Vec<(bool, String)> {
    const OPEN: &[u8] = b"<rdf:li";
    const CLOSE: &[u8] = b"</rdf:li";
    let mut items = Vec::new();
    let mut at = start;
    while let Some(open) = find(body, OPEN, at) {
        let after = open + OPEN.len();
        at = after;
        // The name must be whole: `<rdf:list` is a different element.
        if !matches!(body.get(after), Some(b) if b.is_ascii_whitespace() || *b == b'>' || *b == b'/')
        {
            continue;
        }
        let Some(tag_end) = tag_close(body, after) else {
            break;
        };
        at = tag_end + 1;
        if body[tag_end - 1] == b'/' {
            continue;
        }
        let Some(close) = find(body, CLOSE, tag_end + 1) else {
            break;
        };
        let default_lang = find(&body[..tag_end], b"xml:lang", after)
            .and_then(|lang| attribute_value(body, lang + b"xml:lang".len()))
            .is_some_and(|value| &body[value] == b"x-default");
        if let Some(text) = item_text(&body[tag_end + 1..close]) {
            items.push((default_lang, text));
        }
        at = close + CLOSE.len();
    }
    items
}

/// The offset of the `>` that closes a start tag, given an offset inside
/// it; a `>` inside a quoted attribute value does not count.
fn tag_close(body: &[u8], from: usize) -> Option<usize> {
    let mut quote = None;
    for (index, byte) in body.iter().enumerate().skip(from) {
        match quote {
            Some(q) if *byte == q => quote = None,
            Some(_) => {}
            None if *byte == b'"' || *byte == b'\'' => quote = Some(*byte),
            None if *byte == b'>' => return Some(index),
            None => {}
        }
    }
    None
}

/// The text of one `rdf:li`: plain text with its entities decoded, or the
/// inside of a single CDATA section. `None` for any other markup.
fn item_text(raw: &[u8]) -> Option<String> {
    const CDATA: &[u8] = b"<![CDATA[";
    if !raw.contains(&b'<') {
        return Some(unescaped(raw));
    }
    let trimmed = raw.trim_ascii();
    let inner = trimmed.strip_prefix(CDATA)?.strip_suffix(b"]]>")?;
    (find(inner, b"]]>", 0).is_none()).then(|| String::from_utf8_lossy(inner).into_owned())
}

/// XML character data with the five named entities and numeric character
/// references decoded — the inverse of `metadata_xmp::escaped`. Anything
/// that is not a well-formed reference is kept as it stands.
pub fn unescaped(raw: &[u8]) -> String {
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0usize;
    while i < raw.len() {
        if raw[i] == b'&' {
            // The longest reference is `&#x10FFFF;`.
            let semi = raw[i..].iter().take(12).position(|&b| b == b';');
            if let Some(semi) = semi {
                let name = &raw[i + 1..i + semi];
                let decoded = match name {
                    b"amp" => Some('&'),
                    b"lt" => Some('<'),
                    b"gt" => Some('>'),
                    b"quot" => Some('"'),
                    b"apos" => Some('\''),
                    _ => std::str::from_utf8(name).ok().and_then(|name| {
                        let code = match name.strip_prefix("#x").or(name.strip_prefix("#X")) {
                            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                            None => name.strip_prefix('#')?.parse::<u32>().ok()?,
                        };
                        char::from_u32(code)
                    }),
                };
                if let Some(c) = decoded {
                    let mut buffer = [0u8; 4];
                    out.extend_from_slice(c.encode_utf8(&mut buffer).as_bytes());
                    i += semi + 1;
                    continue;
                }
            }
        }
        out.push(raw[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}
