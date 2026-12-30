//! The blend functions a 32-bit FLOAT document composites with where Photoshop's
//! 32-bit formula differs from the `blend.rs` master, and [`blend_kind_at`], the
//! depth-aware selector the float render and Fill…/Stroke… paths ask instead of
//! `blend::blend_kind`.
//!
//! Every formula here was MEASURED, not chosen: `scripts/photoshop-probe/float_blend.py`
//! composited float sources over float backdrops (values 0, above 1, negative,
//! and tiny sources) in Photoshop 26.10.0 and fitted each mode's candidates at
//! 1e-4 relative (receipt `doctored-fixtures/photoshop/float-blend-473/take3`).
//! The verdicts:
//!
//! * Linear Dodge (Add) and Subtract are UNCLAMPED: `cb + cs` and `cb − cs`.
//!   The masters clamp at 1 and at 0, which a float scene's highlights and
//!   negatives would cut.
//! * Hue, Saturation, Color and Luminosity use the master's W3C luminosity
//!   weights (0.3, 0.59, 0.11) in the document's own linear primaries — the
//!   Rec. 709 and profile-Y-row candidates both missed, on sRGB and on ProPhoto
//!   alike — and NO ClipColor: SetLum is the plain shift. The master's
//!   ClipColor pulls every triple into [0, 1], which is not Photoshop at 32
//!   bits.
//! * Darker Color, Lighter Color and Dissolve match their masters exactly
//!   (W3C weights, a tie keeps the backdrop; the canvas-absolute dither), so
//!   they get no variant: [`blend_kind_at`] hands back `blend_kind` for them.
//! * Linear Burn `cb + cs − 1` and Linear Light `cb + 2·cs − 1` are
//!   UNCLAMPED (decision B, not measured): the masters clamp to 0…1,
//!   which would cut a highlight and a negative. Pin Light keeps its master
//!   (`min` / `max` against `2·cs` and `2·cs − 1`, no clamp of its own).
//! * Divide is `clamp(cb / max(cs, 1/65504), −65504, 65504)` (decision
//!   B): the master's `min(·, 1)` would cut a highlight, and the floor
//!   on the divisor keeps a black or negative source from dividing by zero or
//!   flipping the sign, so a black source writes `cb·65504` held to the
//!   stored range.
//!
//! The nine modes whose formula inverts about white (`1 − v`) or divides by
//! `1 − v` (Screen, Overlay, Soft Light, Hard Light, Color Dodge, Color Burn,
//! Vivid Light, Hard Mix, Exclusion) have no meaning above 1.0 and are
//! refused (`float_document::admitted_blend`).
//!
//! A LAYER EFFECT's colour composites through [`effect_blend_kind_at`], which
//! is [`blend_kind_at`] except for two measured effect variants
//! (`scripts/photoshop-probe/float_styles.py`, receipt
//! `doctored-fixtures/photoshop/float-styles-473/take6`): a 32-bit effect in
//! Darken keeps the backdrop wherever the effect's component is 1 — 4.0 under
//! a white component reads 4.0, not 1 — and one in Lighten wherever it is 0
//! (−0.25 under a black component reads −0.25). Components of 254/255 and
//! 1/255 take the masters' `min` / `max`, and a LAYER in Darken or Lighten
//! takes the masters everywhere (`layer_modes`, take 5: a source of 1.0 over
//! 8.0 reads 1.0), so the variants are the effect's alone.
//!
//! Every variant is finite for every finite input with `|v| ≤ 65504`: the sums
//! and differences are, `lum` is a weighted sum, and the one division (inside
//! the master's `set_sat`) divides a span by a larger-or-equal span. A result
//! outside the extended range is refused downstream
//! (`precision_image::extended_pixel`); nothing here repairs one.
//!
//! The kernel is Blood's (`blood/blend_float.blood`, under the same names); this module is its Rust
//! face.

use crate::blend::{BlendKind, BlendMode, Table};

/// The blend behaviour for `mode` at the scene's depth. `float == false` is
/// `blend::blend_kind(mode)` untouched, so every byte and u16 caller stays
/// bit-identical; `float == true` swaps in the measured float variant for a
/// mode whose Photoshop verdict differs from its master and otherwise answers
/// the master too. Whether the mode is ADMITTED at float is
/// `float_document::admitted_blend`'s question, not this one's.
pub fn blend_kind_at(mode: BlendMode, float: bool) -> BlendKind {
    BlendKind::of(mode, if float { Table::Float } else { Table::Plain })
}

/// The blend behaviour of a LAYER EFFECT's colour at the scene's depth (module
/// doc): `float == false` is `blend::blend_kind(mode)` untouched; at float the
/// two measured effect variants, else [`blend_kind_at`]. Whether the mode is
/// ADMITTED on an effect is `float_document::style_refusal`'s question.
pub fn effect_blend_kind_at(mode: BlendMode, float: bool) -> BlendKind {
    BlendKind::of(mode, if float { Table::Effect } else { Table::Plain })
}
