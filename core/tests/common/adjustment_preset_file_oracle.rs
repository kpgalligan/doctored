//! The Rust `adjustment_preset_file`'s reading as it was before `blood/adjustment_preset_file.blood` replaced it: the extension's record and
//! the reframe. The record's own decode is `psd_adjustment`'s, which the test asks of the core.

/// File extension (lowercase, no dot) → the PSD record key its body is.
const EXTENSIONS: [(&str, [u8; 4]); 6] = [
    ("acv", *b"curv"),
    ("alv", *b"levl"),
    ("ahu", *b"hue2"),
    ("eap", *b"expA"),
    ("blw", *b"blwh"),
    ("cha", *b"mixr"),
];

/// The most curves an `.acv` may hold (Photoshop's multichannel ceiling is
/// far below this; the bound only keeps a hostile count from walking far).
pub const MAX_CURVES: u16 = 32;

/// The curves `curv`'s channel bitmask can name: composite, red, green, blue.
const RGB_CURVES: u16 = 4;

/// The only curve accepted past the fourth: two points, (output 0, input 0)
/// and (output 255, input 255), big-endian.
const IDENTITY_POINTS: [u8; 8] = [0, 0, 0, 0, 0, 255, 0, 255];

pub const TRUNCATED: &str = "curves preset is truncated";

/// The PSD record key of a file's extension.
pub fn key_of(extension: &str) -> Option<[u8; 4]> {
    let lower = extension.to_ascii_lowercase();
    let found = EXTENSIONS.iter().find(|(candidate, _)| *candidate == lower);
    found.map(|(_, key)| *key)
}

/// The big-endian u16 at `at`, or the truncation refusal.
pub fn u16_at(bytes: &[u8], at: usize) -> Result<u16, String> {
    let pair = bytes
        .get(at..at.checked_add(2).ok_or(TRUNCATED)?)
        .ok_or(TRUNCATED)?;
    Ok(u16::from_be_bytes([pair[0], pair[1]]))
}

/// The `curv` record body an `.acv` file's curves reframe to (module doc).
pub fn curves_body(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let version = u16_at(bytes, 0)?;
    let count = u16_at(bytes, 2)?;
    if !matches!(version, 1 | 4) {
        return Err(format!("curves preset version {version} is not 1 or 4"));
    }
    if !(1..=MAX_CURVES).contains(&count) {
        return Err(format!(
            "curves preset holds {count} curves; expected 1 to {MAX_CURVES}"
        ));
    }
    let kept = count.min(RGB_CURVES);
    let mut at = 4usize;
    let mut kept_end = at;
    for index in 0..count {
        let points = usize::from(u16_at(bytes, at)?);
        let start = at + 2;
        let end = start + points * 4;
        let curve = bytes.get(start..end).ok_or(TRUNCATED)?;
        if index >= RGB_CURVES && (points != 2 || curve != IDENTITY_POINTS) {
            return Err(format!(
                "curves preset curve {} is not identity; only RGB presets (at most four \
                 curves) are supported",
                index + 1
            ));
        }
        at = end;
        if index + 1 == kept {
            kept_end = at;
        }
    }
    let mut body = Vec::with_capacity(kept_end + 4);
    body.push(0);
    body.extend_from_slice(&version.to_be_bytes());
    body.extend_from_slice(&((1u32 << kept) - 1).to_be_bytes());
    body.extend_from_slice(&bytes[4..kept_end]);
    body.push(0);
    Ok(body)
}
