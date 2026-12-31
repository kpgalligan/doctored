//! The Rust kernel `blood/gen_variations.blood` replaced, kept as its oracle: the core's own code as it stood.

pub fn png_size(png: &[u8]) -> Option<(u32, u32)> {
    if png.len() < 24 || png[..8] != *b"\x89PNG\r\n\x1a\n" || &png[12..16] != b"IHDR" {
        return None;
    }
    let word = |at: usize| u32::from_be_bytes([png[at], png[at + 1], png[at + 2], png[at + 3]]);
    (word(8) == 13).then(|| (word(16), word(20)))
}
