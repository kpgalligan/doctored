//! Indexed Color's ordered dithers, Pattern and Noise (#1 Indexed phase
//! 3c, KERNEL; `designs/indexed-mode.md`). Adobe has not published
//! either, so both are DECLARED CANDIDATES. Phase 3d's Photoshop take
//! (`scripts/photoshop-probe/indexed_palette_take.py`, `palette-take1`)
//! kept both, its numbers disclosed: Pattern MISSED the gate (≥ 99 % exact on
//! every converted case) — this rule reproduces 99.21 % of Photoshop's Web
//! ramp but 62.88 % of its System (Mac OS) one, and no fitted Bayer or
//! per-cell table passed both — and Photoshop refused every Noise
//! conversion through the action descriptor, so Noise was not measured.
//!
//! Each opaque pixel gets one threshold `t` in [0, 1) from its canvas
//! position and is moved by the same offset on r, g and b:
//! `w_c = clamp(src_c + (t − ½)·DITHER_SPREAD, 0, 255)`, then indexed to the
//! entry nearest `round(w)`. A transparent pixel takes the transparent index.
//!
//! * **Pattern** reads the 8 × 8 Bayer matrix from the canvas origin,
//!   `t = (2·M[y mod 8][x mod 8] + 1)/128`. The matrix is Bitmap's Pattern
//!   Dither's (`blood/bitmap_method.blood`'s `bayer` at 8, the
//!   master copy); this module is its Indexed sibling, not a second matrix.
//! * **Noise** reads Dissolve's canvas-absolute hash
//!   (`blend::dissolve_threshold`, the master copy), so it is deterministic
//!   and needs no seed or scratch.
//!
//! The nearest entry is `indexed_palette::NearestMap`'s (the master copy).
//! With the Exact palette `indexed_convert` runs Dither None instead: every
//! pixel already has its own entry, as Diffusion's zero error leaves it.
//!
//! The rows are Blood's (`blood/indexed_dither.blood`).

use crate::indexed_palette::{NearestMap, Prepared};

/// The two ordered dithers (module doc).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ordered {
    Pattern,
    Noise,
}

/// One row `y` of prepared pixels dithered onto the
/// map's palette (module doc), a transparent one taking `transparent`.
pub(crate) fn ordered_row(
    map: &mut NearestMap,
    kind: Ordered,
    y: u32,
    source: &[Prepared],
    transparent: u8,
    out: &mut [u8],
) {
    let index = map.transparent();
    let noise = kind == Ordered::Noise;
    crate::blood::indexed_ordered_row(
        &map.palette,
        index,
        &mut map.memo,
        noise,
        y,
        source,
        transparent,
        out,
    );
}
