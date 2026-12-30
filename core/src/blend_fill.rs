//! KERNEL: Fill on six of the "special eight" modes (#2 take1,
//! the FILL BUILD: rule F1, form Fb). For Color Burn, Linear Burn, Color
//! Dodge, Linear Dodge (Add), Vivid Light and Linear Light a Fill `f` below 1
//! is not a plain alpha factor: it folds into the blend, pulling the source
//! toward the mode's NEUTRAL `n` before blending —
//! `B(cb, n + f · (cs − n))`, `n` = 1 for the burns, 0 for the dodges, ½ for
//! Vivid Light and Linear Light — and composites the result at the layer's
//! alpha × opacity where the backdrop is opaque, the Fill reappearing only as
//! the source's own coverage over a transparent backdrop
//! (`blend::composite_blended_split`: `sa · f` on the `(1 − ab)` term, `sa`
//! on the rest). take1 measured it within 1 code at 8 bits and 0.016 at 16 on
//! every Fill tile of the first five (opaque backdrops and a Normal group's
//! transparent buffer alike). An 8-bit RGB document's byte pass
//! ([`fill_blend_byte`]) blends Vivid Light and Linear Light on codes
//! (`blend::blend_kind_byte`), so their neutral there is code 128, not ½;
//! with that, take1's Linear Light Fill tiles were rejudged within 1 code at
//! 8 bits, and within 0.008 at 16 with the float fold (59 codes under the
//! plain Fill at both depths). On every code pair (the code-lattice take,
//! `blend_code_forms_2_take.py` take1) the 8-bit fold is within 4 codes for
//! Vivid Light and 2 / 0.65 mean for Linear Light at Fill 25 %, so a PSD
//! claims both only at 100 % Fill (`psd_export_preflight`). Hard Mix and
//! Difference keep the plain Fill (no candidate met their tiles), as do 32-bit
//! float scenes and CMYK, which take1 did not measure.
//!
//! The separable kernels are `blend.rs`'s (`b_color_burn`, `b_linear_burn`,
//! `b_color_dodge`, `b_addition`, `b_vivid_light`, `b_linear_light` and the
//! 8-bit `b_vivid_light8`, `b_linear_light8`), the master; this module only
//! moves the source and splits the composite.
//!
//! The kernel is Blood's (`blood/blend_fill.blood`, under the same names); this module is its Rust
//! face.

use crate::blend::{BlendMode, Table};
use crate::blood;

/// One pixel pass's special Fill (module doc): its mode's code and the layer's Fill, in (0, 1).
#[derive(Clone, Copy)]
pub struct FillBlend {
    code: i32,
    fill: f32,
}

/// The special Fill of `mode` at `fill`: `Some` only for the six modes of
/// the module doc at a Fill below 1 in a scene that is not 32-bit float.
pub fn fill_blend(mode: BlendMode, fill: f32, float: bool) -> Option<FillBlend> {
    FillBlend::special(mode, fill, if float { Table::Float } else { Table::Plain })
}

/// The byte pixel pass's special Fill: `encoded` (no linear-light transfer)
/// gives Vivid Light and Linear Light their code kinds on `128/255 + fill ·
/// (cs − 128/255)`; everything else, and `!encoded`, is
/// [`fill_blend`]`(mode, fill, false)`.
pub fn fill_blend_byte(mode: BlendMode, fill: f32, encoded: bool) -> Option<FillBlend> {
    FillBlend::special(mode, fill, if encoded { Table::Byte } else { Table::Plain })
}

impl FillBlend {
    /// The special Fill `table` has for `mode` at `fill`.
    pub fn special(mode: BlendMode, fill: f32, table: Table) -> Option<FillBlend> {
        let (code, mut found) = (table.code(mode), false);
        blood::fill_is_special(code, fill, &mut found);
        found.then_some(FillBlend { code, fill })
    }

    /// One source pixel `cs` at `sa` (alpha × coverage × weight × opacity,
    /// WITHOUT the Fill) onto the straight pixel `dst` (`[r, g, b, a]`).
    pub fn composite(&self, dst: &mut [f32], cs: &[f32; 3], sa: f32) {
        blood::fill_composite(self.code, self.fill, dst, cs, sa);
    }
}
