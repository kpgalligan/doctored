//! Exact EXIF orientation permutation, shared by every decoder intake path
//! that turns a stored raster upright: the integer opens, the preserving
//! PNG/TIFF intake and the 32-bit float TIFF open (`float_io`).
//!
//! The permutation is Blood's (`blood/pixel_orientation.blood`); the readers still in Rust cross for each pixel.

use crate::blood;

pub(crate) fn dimensions(w: usize, h: usize, orientation: u8) -> (usize, usize) {
    let mut out = [0; 2];
    blood::orientation_dimensions(w, h, orientation, &mut out);
    out.into()
}
pub(crate) fn source(x: usize, y: usize, w: usize, h: usize, orientation: u8) -> (usize, usize) {
    let mut out = [0; 2];
    blood::orientation_source(x, y, w, h, orientation, &mut out);
    out.into()
}
