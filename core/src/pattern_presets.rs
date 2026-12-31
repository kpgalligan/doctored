//! KERNEL: the four frozen pattern presets — their ids, display names and
//! tiles (`pattern_tile::PatternTile`). A `.rz` stores only a preset's id, so
//! the definitions never change. The texels are Blood's (`blood/pattern_presets.blood`).

use crate::pattern_tile::PatternTile;

/// The four presets, FROZEN: `(id, display name)` in popup order.
pub const PRESETS: [(&str, &str); 4] = [
    ("checkerboard", "Checkerboard"),
    ("stripes", "Stripes"),
    ("dots", "Dots"),
    ("grid", "Grid"),
];

/// The presets' sides, in [`PRESETS`]' order.
const SIDES: [u32; 4] = [16, 8, 12, 10];

/// The preset `id`'s tile; `None` for an unknown id. The definitions are
/// frozen (a `.rz` stores only the id).
pub fn preset_tile(id: &str) -> Option<PatternTile> {
    let at = PRESETS.iter().position(|(preset, _)| *preset == id)?;
    let side = SIDES[at];
    let mut rgba = vec![0; side as usize * side as usize * 4];
    crate::blood::pattern_preset(at as u32, side as usize, &mut rgba);
    Some(PatternTile {
        width: side,
        height: side,
        rgba: rgba.into(),
        samples: None,
    })
}
