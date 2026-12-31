//! KERNEL: THE integer unpremultiply — one premultiplied (associated) colour
//! sample divided by its alpha at the sample's own depth. Every reader of
//! premultiplied integer samples routes through [`straight`]: the host's
//! premultiplied pixel layouts (`host_pixels::HostLayout`), the CMYK TIFF
//! reader's associated inks (`cmyk_tiff_read`), and the flat RGB, gray and
//! Lab TIFF opens of an alpha declared ExtraSamples 1 ([`straighten_u16`]
//! and [`straighten_u8`]: the 16-bit typed codec `precision_codec`, the Gray
//! document open `gray_io`, the byte open `dr_image`, and the Lab document
//! open `lab_tiff_read`, over a\*/b\* in their unsigned offset form).
//!
//! The rule: `round(v · max / a)`, a half rounding up, capped at `max`; a
//! sample whose alpha is 0 has no recoverable colour and reads 0. The
//! division is done once, in integers wide enough for any 16-bit sample
//! (`65535 · 65535 + 32767` fits a `u64` with room to spare), so the result
//! is exact rather than a float's nearest neighbour. At full alpha it gives
//! the stored sample back unchanged (`(v · max + max / 2) / max = v`).
//!
//! A TIFF's ExtraSamples 1 means the colour was stored multiplied by alpha
//! (TIFF 6.0, "associated alpha"), and the division happens at the file's
//! own depth before any widening, so an 8-bit file's straight code is what
//! is widened. Recorded takes of Photoshop 26.10.0's flat RGB and Grayscale
//! TIFFs with partial transparency measured its stored colour to match
//! `c · a / max` and not straight or white-matted colour, at 8 and 16 bits
//! (`core/tests/fixtures/psd_photoshop/tiff_associated_alpha/README`).
//!
//! The division is Blood's (`blood/unpremultiply.blood`).

use crate::blood;

/// One premultiplied colour sample divided by its alpha (module doc): 0 where
/// `alpha` is 0, else `round(value · maximum / alpha)` capped at `maximum`.
pub fn straight(value: u32, alpha: u32, maximum: u32) -> u32 {
    let mut out = 0;
    blood::straight(value, alpha, maximum, &mut out);
    out
}

/// One interleaved 16-bit pixel whose LAST sample is its alpha, made
/// straight in place: every other sample through [`straight`] at 65535. The
/// slice is a decode's own buffer, never a published image.
pub(crate) fn straighten_u16(pixel: &mut [u16]) {
    blood::straighten_u16(pixel);
}

/// [`straighten_u16`] for an 8-bit pixel, at 255.
pub(crate) fn straighten_u8(pixel: &mut [u8]) {
    blood::straighten_u8(pixel);
}
