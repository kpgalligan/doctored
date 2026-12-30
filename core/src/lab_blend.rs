//! KERNEL: the Lab arms of the one compositor (#1 phase 3), the Lab
//! sibling of `blend.rs` as `blend_float.rs` is its float one. A Lab Color
//! document's layers, merges, flatten, render, paint, Fade, the Clone Stamp,
//! the Art History Brush and layer effects composite through [`kind_in`] /
//! [`fill_in`] / [`lab_fade_blend`]; every other document gets exactly the
//! `blend.rs` / `blend_float.rs` / `blend_fill.rs` answer it got before.
//!
//! Inputs are the stored unit codes `u = [L̂, â, b̂]` (`lab_document`): L\* =
//! 100·L̂, a\* = 255·â − 128. Each arm is the first candidate in declared order
//! that met Photoshop 26.10.0 within one 8-bit code per channel at every
//! cell centre at 8 AND 16 bits, in ONE declared take
//! (`scripts/photoshop-probe/lab_blend_take.py`, `lab-blend-681/take2`,
//! VALID; take1 was INVALID by its readback check and decided nothing):
//!
//! - Dissolve, Overlay, Soft Light (plain Fill), Hard Light, Linear Light and
//!   Pin Light — C0, `blend.rs` on every code: [`blend::blend_kind`] itself.
//! - Multiply and Screen — C5: L̂ by the mode, a\* = a\*b + a\*s − |a\*b|·a\*s/128
//!   (and b\*), the same expression for both modes ([`chroma_c5`]).
//! - Linear Burn and Linear Dodge (Add) — C2b with the folded Fill: L̂ by the
//!   mode, a\* = a\*b + a\*s ([`chroma_sum`]).
//! - Vivid Light — VL-INT8 with the folded Fill: at 8 bits `b_vivid_light`'s
//!   halves on the 8-bit codes, truncated to an integer code
//!   ([`vivid_int8`]); at 16 bits C4, L̂ by `b_vivid_light` and a\*/b\* by its
//!   unclamped halves on y = ½ − a\*/256 ([`chroma_vivid16`]).
//! - Hard Mix — HM-DEPTH: at 8 bits C0; at 16 bits C2a, `b_hard_mix` on
//!   y = ½ + a\*/255 ([`chroma_hard_mix16`]). Photoshop thresholds each
//!   depth's own integer codes, so a\*b = 1 over a\*s = −2 is a\* max at 8
//!   bits and a\* min at 16.
//! - Darker Color / Lighter Color — the source where its L\* is lower / higher,
//!   a tie keeping the backdrop. Color — (L_b, a_s, b_s). Luminosity — (L_s,
//!   a_b, b_b). Hue — (L_b, (a_s, b_s)·M_b/M_s) and Saturation — (L_b, (a_b,
//!   b_b)·M_s/M_b), M = max(|a\*|, |b\*|) (CHEB-H, CHEB-S).
//!
//! Every a\*/b\* result is clipped to −128…127. The separable functions are
//! `blend.rs`'s (the master); the chroma forms here are their own formulas.
//!
//! The kernel is Blood's (`blood/lab_blend.blood`, under the same names); this module is its Rust
//! face.

use crate::blend::{BlendKind, BlendMode, Table};
use crate::blend_fill::{fill_blend, FillBlend};
use crate::blend_float::blend_kind_at;
use crate::fade::FadeBlend;

/// The grid a Lab document stores: its declared depth. Vivid Light and Hard
/// Mix depend on it (module doc).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabGrid {
    Eight,
    Sixteen,
}

impl LabGrid {
    fn table(self) -> Table {
        match self {
            LabGrid::Eight => Table::Lab8,
            LabGrid::Sixteen => Table::Lab16,
        }
    }
}

/// The blend behaviour of `mode` in a Lab document on `grid` (module doc):
/// a Lab arm where the take's verdict is not C0, else `blend::blend_kind`.
pub fn lab_blend_kind(mode: BlendMode, grid: LabGrid) -> BlendKind {
    BlendKind::of(mode, grid.table())
}

/// [`lab_blend_kind`] on the 8-bit grid: the Art History Brush's, which
/// paints only an 8-bit Lab document (`precision_art_history`).
pub fn lab_blend_kind8(mode: BlendMode) -> BlendKind {
    lab_blend_kind(mode, LabGrid::Eight)
}

/// The kind every compositing site asks: [`lab_blend_kind`] in a Lab
/// document, else `blend_float::blend_kind_at(mode, float)` unchanged.
pub fn kind_in(mode: BlendMode, float: bool, lab: Option<LabGrid>) -> BlendKind {
    match lab {
        Some(grid) => lab_blend_kind(mode, grid),
        None => blend_kind_at(mode, float),
    }
}

/// The special Fill every compositing site asks: the Lab rule (Linear Burn,
/// Linear Dodge and Vivid Light, folded toward the neutral colour) in a Lab document, else `blend_fill::fill_blend(mode, fill, float)` unchanged.
pub fn fill_in(mode: BlendMode, fill: f32, float: bool, lab: Option<LabGrid>) -> Option<FillBlend> {
    match lab {
        Some(grid) => FillBlend::special(mode, fill, grid.table()),
        None => fill_blend(mode, fill, float),
    }
}

/// Edit ▸ Fade's blend in a Lab document (`fade::fade_blend`'s shape): Pass
/// Through blends nothing, Normal replaces, every other mode composites by
/// [`lab_blend_kind`].
pub fn lab_fade_blend(mode: BlendMode, grid: LabGrid) -> Option<FadeBlend> {
    match mode {
        BlendMode::PassThrough => None,
        BlendMode::Normal => Some(FadeBlend::Replace),
        _ => Some(FadeBlend::Mode(lab_blend_kind(mode, grid))),
    }
}
