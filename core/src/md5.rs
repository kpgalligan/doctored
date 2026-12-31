//! RFC 1321 MD5, written out here like `metadata::crc32` rather than pulled
//! in as a dependency, because the crate needs it for exactly one thing: the
//! GUID that names a JPEG's ExtendedXMP packet. Adobe's XMP Specification
//! Part 3 defines that GUID as the 128-bit MD5 digest of the extended
//! packet, spelled as 32 uppercase hexadecimal digits, so a writer that
//! wants Photoshop, Lightroom and exiftool to recognize its chunks has to
//! compute it.
//!
//! It is a FORMAT IDENTIFIER here, not an integrity or security check. MD5
//! has been broken for collision resistance since 2004 and nothing in this
//! crate relies on it for anything a forged digest could exploit: the reader
//! (`blood/metadata_xmp_extended.blood`) only uses the GUID to tell which chunks belong
//! to the standard packet's `xmpNote:HasExtendedXMP`, and deliberately does
//! not verify it — a mismatched digest is exactly what a tool that edited
//! the packet without recomputing it leaves behind.
//!
//! `md5` (`#[doc(hidden)] pub`) is the GUID, a format identifier only. It is Blood's (`blood/md5.blood`), where the split
//! calls it; this is its tests' way in.

use crate::blood;

/// The MD5 digest of `bytes`, RFC 1321.
#[doc(hidden)]
pub fn md5(bytes: &[u8]) -> [u8; 16] {
    let mut out = [0; 16];
    blood::md5(bytes, &mut out);
    out
}
