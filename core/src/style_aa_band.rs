//! The anti-aliased-contour band (#2): a band grown `n` px into a byte
//! coverage `u` (the Inner Glow's `shape.inverted()`) measured from the
//! ANTI-ALIASED contour rather than the contour binarized at 1/2. Photoshop
//! reads it so (the fourth identify take, `identify_578_take4.py`): a pixel
//! of partial coverage enters the band at its own coverage, so the band's
//! edge moves with the edge pixel's coverage instead of jumping a whole
//! pixel where the binarized band does.
//!
//! The model it mirrors is the runner's `Field.aa` and INNER JUDGE's BAND
//! TERMS (`scripts/photoshop-probe/glow_aa_578_law_fit.py`), in units of `u
//! / 255`:
//!
//! - `b_full = clamp(n + 1 − d(p, {u = 1}))`: today's band of the fully
//!   covered pixels, `dilate_plane_with_job` on `{u == 255}` (on a binary
//!   plane exactly today's band bytes);
//! - `b_part = clamp(n − min(|p − q| − u_q))` over the partial pixels q (0 <
//!   u_q < 1) with `|p − q| ≤ n + 1`, 0 if none;
//! - the band is `max(b_full, b_part)` (`AaBand::joined`).
//!
//! Each term is rounded once to a byte (`round(255 · b)`), as today's band
//! is. No free number: nothing here was fitted.
//!
//! Why the search is bounded: with `d_part(p)` the distance from p's centre
//! to the nearest partial pixel's centre (0 on a partial pixel), every
//! partial q has `|p − q| − u_q > |p − q| − 1 ≥ d_part − 1` and the nearest
//! one gives at most `d_part`, so `min(|p − q| − u_q)` lies in
//! `(d_part − 1, d_part]`. Where `d_part ≤ n − 1` the term is 1 (255) and
//! where `d_part ≥ n + 1` it is 0, with no search; the 1e-4 margin covers
//! `d_part`'s f32 rounding (`doc_select`'s EDT, the master distance, returns
//! `0.5 − dist` off its members; `d_part = 0.5 − s`). Only the shell
//! `n − 1 < d_part < n + 1` is searched, and only where `b_full` is below
//! 255 (the joined band is 255 there whatever `b_part` is; its partial byte
//! stays 0). The search
//! walks the offsets within `n + 1` sorted by length from `d_part − 1e-4`
//! and stops at the length `min(n + 1, best + 1)`, past which no partial
//! pixel can lower `best`. On a wide feathered rim that is O(perimeter · n)
//! offsets, not the rim's area (`style_inner_glow_aa_parity`'s bench twin
//! holds the cost to its declared bound).
//!
//! Memory: the input plane, the two output byte planes, and the EDT's two
//! f32 planes while it runs (`full`'s dilation frees its own before the
//! partial EDT starts), at most `12·P` bytes for a `P`-pixel plane, inside
//! `precision_style_render::style_scratch`'s charge.
//!
//! The band is Blood's (`blood/style_aa_band.blood`), and only `blood/style_matte.blood` grows one.

use crate::blood;

/// Whether some byte of `u` is partial (1..=254). A plane with none takes
/// today's binarized band, which equals the anti-aliased one there.
pub(crate) fn has_partial(u: &[u8]) -> bool {
    let mut out = false;
    blood::has_partial(u, &mut out);
    out
}
