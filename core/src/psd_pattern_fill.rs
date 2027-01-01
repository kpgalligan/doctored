//! Photoshop's `patternFill` layer effect and its `fxrp` reference point:
//! the Pattern Overlay's PSD form in both directions, the same pattern fill
//! inside a Pattern Stroke's `FrFX`, and a Bevel & Emboss texture inside its
//! `ebbl`. The pattern raster itself travels in the `Patt` table
//! (`psd_patterns`); the effect names it by `Nm  ` and `Idnt`.
//!
//! `patternFill` = Objc `patternFill` {`enab`, `Md  ` enum `BlnM`, `Opct`
//! `#Prc`, `Ptrn` Objc `Ptrn` {`Nm  ` TEXT, `Idnt` TEXT}, `Angl` `#Ang` = the
//! angle (read from `UntF` or `doub`, the same sign as the JSON's `angle`),
//! `Scl ` `#Prc` scale × 100, `Algn` bool = Link with Layer, `phase` Objc
//! `Pnt ` {`Hrzn`, `Vrtc` doub}, `present`/`showInDialog` true}. It is one
//! single key in both `lfx2` and `lmfx` (not a repeating kind).
//!
//! A Pattern Stroke's `FrFX` (single or in `frameFXMulti`) is `PntT` enum
//! `FrFl` `Ptrn` followed by the SAME fill items (`fill_items` /
//! `read_fill`) with one difference: Link with Layer is `Lnkd` (bool,
//! absent = linked), not `Algn` — `stroke_fill_take.py`'s take1 readback,
//! where `Angl` is also present on every pattern stroke. Its tile rides in
//! the same `Patt`/`Pat2` table, and its linked anchor follows the same
//! `fxrp` rule.
//!
//! A bevel's texture (`texture_items` / `read_texture`) is `ebbl`'s
//! `useTexture` bool ↔ `texture_enabled`, then, when it is on, the fill
//! items with `Algn` as the link key (absent = linked) and no `Angl` (the
//! texture has none), with `textureDepth` `#Prc` (depth × 100) after `Scl `
//! and `InvT` bool ↔ `invert`. The texture is read whenever `Ptrn` is
//! present: a pattern the file does not carry declines with
//! `TEXTURE_MISSING` when `useTexture` is true and drops the texture when
//! it is false. Its tile rides in `Patt`/`Pat2`, and its linked anchor and
//! the record's `fxrp` follow the overlay's rule.
//!
//! `fxrp` = two big-endian f64, x then y: the record's point, moved by its
//! translations since the layer was MADE (take2 measured Photoshop writing it
//! on every record: P0 (0, 0), P2 and P5 (7, 3)) and mapped by Image Size,
//! Canvas Size, Crop, the angled crop, turns, flips and Free Transform
//! (`reference_point`; Photoshop keeps the fraction), the place its linked
//! tile follows; a turn's or a flip's turned tile is a new `Patt` entry under
//! the same name. Reading
//! sets every record's reference point (`Layer::reference`, rounded and
//! clamped; (0, 0) without one, `psd_group_records`), and a linked overlay's
//! anchor = the record's top left − round(fxrp), which renders Photoshop's
//! files within 0.004 codes (READ); Photoshop reads ours back the same
//! (take2's inspect). A linked overlay in a record without `fxrp` takes
//! anchor = top left. Writing ([`record_reference`]): beside a linked
//! placed tile (the first in effect order: an overlay, a Pattern stroke or an
//! enabled bevel texture, `style_pattern_fill::placed_fill`) offset −
//! anchor (MOVE), else the record's reference when it moved, on
//! every raster and group record of every mode, so an unstyled moved layer
//! keeps its point through a round trip; a record that never moved writes
//! none, so its bytes are the prior writer's.
//!
//! A Pattern Fill LAYER's `PtFl` record (`psd_fill_layer`)
//! holds the same fill keys (`fill_items` / `read_fill`) in its own
//! descriptor, its tile in the same table.
//!
//! Import declines, each naming its reason: a pattern the file does not
//! carry (the overlay's `MISSING`, the stroke's `STROKE_MISSING`, an
//! enabled texture's `TEXTURE_MISSING`), and a pattern whose tile
//! `psd_patterns` could not read.

//!
//! The items, both ways, and the `fxrp` body are `blood/psd_pattern_fill.blood`'s. Here is what a document holds: the tile a reference
//! names, a fill told for the writer, and which reference a record has.

use serde_json::Value;

use crate::blood;
use crate::psd_descriptor::Told;
use crate::psd_layer_effects::Block;
use crate::psd_patterns::{pattern_id, PatternTable};
use crate::style::{LayerStyle, Pattern, PatternFill, PatternSource};
use crate::style_pattern_fill::{pattern_value, placed_fill};

/// The pattern a fill names, at `place` in the file's table, as `style_pattern_fill` JSON: `name` and `id` are the reference's.
pub(crate) fn pattern_of(table: &PatternTable, place: usize, name: String, id: &str) -> Value {
    let tile = table
        .tile(place)
        .expect("a fill names a pattern whose tile was read");
    // A preset Doctored wrote comes back as that preset.
    let preset = crate::pattern_presets::PRESETS.iter().find_map(|(p, _)| {
        Pattern::preset(p).filter(|pattern| pattern_id(pattern) == id && *pattern.tile == *tile)
    });
    let pattern = preset.unwrap_or_else(|| Pattern {
        source: PatternSource::Custom { name },
        tile: std::sync::Arc::new(tile.clone()),
    });
    pattern_value(&pattern)
}

/// A pattern fill as `psd_style_records.hear_fill` hears it.
pub(crate) fn tell_fill(told: &mut Told, fill: &PatternFill) {
    told.piece(fill.pattern.name().as_bytes());
    told.piece(pattern_id(&fill.pattern).as_bytes());
    told.number(f64::from(fill.angle));
    told.number(f64::from(fill.scale));
    told.flag(fill.link_with_layer);
    told.number(f64::from(fill.phase[0]));
    told.number(f64::from(fill.phase[1]));
}

/// The record's `fxrp` body (module doc): when `style` holds a LINKED
/// placed tile (the first in effect order, an overlay's, a Pattern
/// stroke's or an enabled bevel texture's), offset − anchor (the move its
/// tile follows); else, when the
/// record moved since it was made, its `reference`; else `None`.
pub(crate) fn record_reference(
    style: Option<&LayerStyle>,
    offset: (i32, i32),
    reference: (i32, i32),
) -> Option<Block> {
    let linked = style.and_then(|style| {
        style
            .effects
            .iter()
            .filter_map(placed_fill)
            .find(|fill| fill.link_with_layer)
    });
    let (x, y) = match linked {
        Some(p) => {
            let anchor = p.anchor.unwrap_or([offset.0, offset.1]);
            (
                f64::from(offset.0) - f64::from(anchor[0]),
                f64::from(offset.1) - f64::from(anchor[1]),
            )
        }
        None if reference != (0, 0) => (f64::from(reference.0), f64::from(reference.1)),
        None => return None,
    };
    let mut body = vec![0; 16];
    blood::reference_body(x, y, &mut body);
    Some((*b"fxrp", body))
}

/// A record's `fxrp` body as (x, y); `None` unless it is two f64.
pub(crate) fn reference_of(body: &[u8]) -> Option<(f64, f64)> {
    let (mut point, mut found) = ([0.0; 2], false);
    blood::reference_of(body, &mut point, &mut found);
    found.then_some((point[0], point[1]))
}
