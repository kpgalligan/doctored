//! Image ▸ Trim's kept rectangle: the one bounding-box scan behind
//! `dr_image_trim_rect` (8-bit composite) and `dr_precision_image_trim_rect`
//! (16-bit and float projection). A kernel: it names no document type and
//! reads a CMYK composite only through the caller's closure.
//!
//! A pixel is TRIMMABLE when, for basis
//! * [`TRIM_TRANSPARENT`] — its alpha sample is exactly zero;
//! * [`TRIM_TOP_LEFT`] / [`TRIM_BOTTOM_RIGHT`] — all of its samples (four, or a
//!   CMYK composite's five, `cmyk_trim`) equal that corner pixel's exactly. Exact, not within a tolerance: Trim removes
//!   a border of one colour, and a tolerance would eat into soft content. The
//!   float samples compare as bit patterns, so
//!   `-0.0` and `0.0` differ there as they do on disk.
//!
//! The kept rectangle is the bounding box of the non-trimmable pixels, with
//! every edge the caller did not check left where the canvas has it.
//!
//! The scan is `blood/trim_bounds.blood`'s.

use crate::blood;
use crate::blood_host::{Hosted, Inks};

/// Basis: fully transparent pixels.
pub const TRIM_TRANSPARENT: u32 = 0;
/// Basis: pixels equal to the top-left pixel.
pub const TRIM_TOP_LEFT: u32 = 1;
/// Basis: pixels equal to the bottom-right pixel.
pub const TRIM_BOTTOM_RIGHT: u32 = 2;

/// Edge bits of the `edges` mask.
pub const TRIM_TOP: u32 = 1;
pub const TRIM_BOTTOM: u32 = 2;
pub const TRIM_LEFT: u32 = 4;
pub const TRIM_RIGHT: u32 = 8;

/// An image's samples, row-major.
pub enum Samples<'a> {
    Rgba8(&'a [[u8; 4]]),
    Rgba16(&'a [[u16; 4]]),
    Rgba32(&'a [[f32; 4]]),
    /// A CMYK composite's five ink and alpha codes: fills the row it is asked for.
    Cmyk(&'a Inks<'a>),
}

/// The kept rectangle `(x, y, width, height)` of a `w`×`h` image. `None` for an empty image, an
/// unknown `basis`, or an image whose every pixel is trimmable (there is nothing to
/// keep). Edges whose bit is clear in `edges` never move; a result equal to
/// the whole image is still `Some` — the host decides that is no change.
pub fn trim_rect(
    w: u32,
    h: u32,
    samples: Samples<'_>,
    basis: u32,
    edges: u32,
) -> Option<(u32, u32, u32, u32)> {
    let (size, mut out, mut found) = ([w, h], [0; 4], false);
    match samples {
        Samples::Rgba8(p) => blood::trim_u8(p, &size, basis, edges, &mut out, &mut found),
        Samples::Rgba16(p) => blood::trim_u16(p, &size, basis, edges, &mut out, &mut found),
        Samples::Rgba32(p) => blood::trim_f32(p, &size, basis, edges, &mut out, &mut found),
        Samples::Cmyk(row) => {
            let host = Hosted::<Inks>::new(row);
            let answer =
                blood::trim_cmyk(host.context(), &size, basis, edges, &mut out, &mut found);
            // The closure cannot refuse; a panic of its resumes here.
            host.settle(answer).ok()?;
            answer
        }
    };
    let [x, y, w, h] = out;
    found.then_some((x, y, w, h))
}
