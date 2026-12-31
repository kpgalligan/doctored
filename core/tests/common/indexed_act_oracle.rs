//! The Rust kernel `blood/indexed_act.blood` replaced, kept as its oracle: the core's own code as it stood, but for its JSON.

use crate::indexed_palette_oracle::{Rgb, MAX_COLORS, MIN_COLORS};

/// The bytes of the 256 triples.
pub const ACT_TABLE_BYTES: usize = 768;

/// The bytes of a table with its count and transparent index.
pub const ACT_FILE_BYTES: usize = 772;

/// The transparent-index word meaning "none".
pub const ACT_NO_TRANSPARENT: u16 = 0xFFFF;

/// The table-size sentence (`ColorTable::new`, [`custom`], the `table`
/// option and `set_color_table` share it).
pub const TABLE_SIZE_SENTENCE: &str = "a colour table holds 2 to 256 colours";

/// The Custom palette's refusal when its table leaves no room for the
/// transparent entry.
pub const CUSTOM_FULL_SENTENCE: &str =
    "The Custom palette holds 256 colours, leaving no room for the transparent colour; turn \
     Transparency off or use 255 colours.";

/// An Indexed Color table: 2..=256 entries and an optional transparent index
/// below their count.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColorTable {
    pub colors: Vec<Rgb>,
    pub transparent: Option<u8>,
}

impl ColorTable {
    pub fn new(colors: Vec<Rgb>, transparent: Option<u8>) -> Result<Self, String> {
        if !(MIN_COLORS..=MAX_COLORS).contains(&colors.len()) {
            return Err(TABLE_SIZE_SENTENCE.into());
        }
        if transparent.is_some_and(|t| usize::from(t) >= colors.len()) {
            return Err("the colour table's transparent index is outside the table".into());
        }
        Ok(Self {
            colors,
            transparent,
        })
    }
}

fn be16(bytes: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([bytes[at], bytes[at + 1]])
}

/// The table an `.act` file holds (module doc).
pub fn parse_act(bytes: &[u8]) -> Result<ColorTable, String> {
    let (count, transparent) = match bytes.len() {
        ACT_TABLE_BYTES => (MAX_COLORS, None),
        ACT_FILE_BYTES => {
            let count = usize::from(be16(bytes, ACT_TABLE_BYTES));
            if !(MIN_COLORS..=MAX_COLORS).contains(&count) {
                return Err(format!(
                    "the colour table file holds {count} colours; a colour table holds 2 to 256"
                ));
            }
            let transparent = match be16(bytes, ACT_TABLE_BYTES + 2) {
                ACT_NO_TRANSPARENT => None,
                t if usize::from(t) < count => Some(t as u8),
                t => {
                    return Err(format!(
                        "the colour table file's transparent index {t} is outside its {count} \
                         colours"
                    ))
                }
            };
            (count, transparent)
        }
        n => {
            return Err(format!(
                "a colour table file is {ACT_TABLE_BYTES} or {ACT_FILE_BYTES} bytes, not {n}"
            ))
        }
    };
    let colors = bytes[..count * 3]
        .as_chunks::<3>()
        .0
        .iter()
        .map(|c| [c[0], c[1], c[2]])
        .collect();
    ColorTable::new(colors, transparent)
}

/// The 772-byte `.act` of `table` (module doc).
pub fn encode_act(table: &ColorTable) -> Vec<u8> {
    let mut out = Vec::with_capacity(ACT_FILE_BYTES);
    for rgb in &table.colors {
        out.extend_from_slice(rgb);
    }
    out.resize(ACT_TABLE_BYTES, 0);
    out.extend_from_slice(&(table.colors.len() as u16).to_be_bytes());
    let transparent = table.transparent.map_or(ACT_NO_TRANSPARENT, u16::from);
    out.extend_from_slice(&transparent.to_be_bytes());
    out
}

/// The Custom palette: `table` as it is (2..=256 entries), the transparent
/// entry appended after it by the caller as for every other palette, so a
/// 256-entry table refuses when the image holds a transparent pixel.
pub fn custom(table: &[Rgb], transparent_pixel: bool) -> Result<Vec<Rgb>, String> {
    if !(MIN_COLORS..=MAX_COLORS).contains(&table.len()) {
        return Err(TABLE_SIZE_SENTENCE.into());
    }
    if transparent_pixel && table.len() == MAX_COLORS {
        return Err(CUSTOM_FULL_SENTENCE.into());
    }
    Ok(table.to_vec())
}
