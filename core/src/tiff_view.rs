//! The ONE bounds-checked TIFF stream reader, moved out of `metadata`.
//!
//! Two entry points, two scopes:
//!
//! * [`Tiff::new`] reads a **classic** TIFF stream (version 42, 4-byte
//!   offsets) — a classic file or an EXIF blob. EXIF blobs are always
//!   classic, so the resolution probe, the export-time normalizer
//!   (`metadata_write::exif_normalized`) and the export preflight
//!   (`metadata_tiff::export_exif`) only ever see this shape.
//! * [`Tiff::file`] reads a **whole file**, classic or BigTIFF (version 43,
//!   8-byte offsets, 20-byte IFD entries with an 8-byte value field). Only
//!   the file scan (`metadata_tiff::scan`), the file orientation, the
//!   carrier header check and the float seam's planar probe use it.
//!
//! Every BigTIFF behaviour is gated on [`Tiff::big`], so a classic stream
//! parses exactly as it did before BigTIFF was read. Every 64-bit count or
//! offset converts to `usize` through `try_from` and every sum is checked:
//! a crafted value refuses the entry or the directory, never panics.
//!
//! the shared TIFF-stream reader, which lives in `tiff_view.rs` (`Tiff::new` classic files and EXIF
//! blobs only, `Tiff::file` whole files classic or BigTIFF; every BigTIFF branch gated on
//! `Tiff::big`).
//!
//! The header, the directory's walk, where an entry's data lives, and what an EXIF block says of its resolution and its lens are
//! Blood's (`blood/tiff_view.blood`); the reads of one number stay in both languages.

use crate::blood;
use crate::blood_host::Lists;
use crate::lens_db::LensIdentity;
use crate::metadata::Resolution;

/// Tag numbers this crate looks at inside an EXIF block. Everything else is
/// opaque.
pub(crate) const TAG_IMAGE_WIDTH: u16 = 0x0100;
pub(crate) const TAG_IMAGE_LENGTH: u16 = 0x0101;
pub(crate) const TAG_ORIENTATION: u16 = 0x0112;
pub(crate) const TAG_X_RESOLUTION: u16 = 0x011A;
pub(crate) const TAG_Y_RESOLUTION: u16 = 0x011B;
pub(crate) const TAG_RESOLUTION_UNIT: u16 = 0x0128;
pub(crate) const TAG_EXIF_IFD: u16 = 0x8769;
pub(crate) const TAG_COLOR_SPACE: u16 = 0xA001;
pub(crate) const TAG_PIXEL_X_DIMENSION: u16 = 0xA002;
pub(crate) const TAG_PIXEL_Y_DIMENSION: u16 = 0xA003;

/// TIFF field types this crate can size. An unknown code makes an ENTRY
/// unreadable, never the block: the walk skips it rather than guessing a
/// width.
pub(crate) const TYPE_SHORT: u16 = 3;
pub(crate) const TYPE_LONG: u16 = 4;
pub(crate) const TYPE_RATIONAL: u16 = 5;

/// At most this many entries per IFD. A real IFD has tens; a thousand is
/// generous and bounds the work a crafted block can ask for.
pub(crate) const MAX_IFD_ENTRIES: usize = 1000;

/// One IFD entry, located rather than decoded: 2-byte tag, 2-byte type, a
/// count (4 bytes classic, 8 BigTIFF), then a value field (4 bytes classic,
/// 8 BigTIFF) that holds the value inline when `count * type size` fits and
/// an offset otherwise.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Entry {
    pub count: u64,
    /// Offset OF the 4- or 8-byte value field, from the start of the TIFF
    /// stream.
    pub field: usize,
    pub tag: u16,
    pub kind: u16,
    unused: u32,
}

/// A bounds-checked view over a TIFF stream — the ONE reader, shared by the
/// resolution probe, the TIFF file scan and the export-time normalizer in
/// `metadata_write`. Every offset in the structure is measured from byte 0
/// of the header, which is exactly why an EXIF block can be copied between
/// files intact.
pub(crate) struct Tiff<'a> {
    pub bytes: &'a [u8],
    pub big_endian: bool,
    /// BigTIFF (version 43): 8-byte offsets, counts and value fields. Only
    /// [`Tiff::file`] ever sets it.
    pub big: bool,
    /// Offset of IFD0.
    pub ifd0: usize,
}

impl<'a> Tiff<'a> {
    /// `None` unless the 8-byte header is well formed: `II` or `MM`, magic
    /// 42 in that order, and an IFD0 offset that is at least 8 and inside
    /// the block. Classic only: an EXIF blob is never BigTIFF.
    pub(crate) fn new(bytes: &'a [u8]) -> Option<Tiff<'a>> {
        Tiff::header(bytes, false)
    }

    /// A whole TIFF file: classic exactly as [`Tiff::new`], or BigTIFF —
    /// version 43, an offset bytesize of 8, a zero reserved word, and a u64
    /// IFD0 offset at byte 8 that is at least 16 and inside the file.
    pub(crate) fn file(bytes: &'a [u8]) -> Option<Tiff<'a>> {
        Tiff::header(bytes, true)
    }

    /// The header, a BigTIFF's too when `whole`.
    fn header(bytes: &'a [u8], whole: bool) -> Option<Tiff<'a>> {
        let (mut form, mut ifd0, mut found) = (0, 0, false);
        blood::tiff_header(bytes, whole.into(), &mut form, &mut ifd0, &mut found);
        found.then_some(Tiff {
            bytes,
            big_endian: form & 1 != 0,
            big: form & 2 != 0,
            ifd0,
        })
    }

    /// The order and the form as Blood takes them.
    fn form(&self) -> u32 {
        u32::from(self.big_endian) | u32::from(self.big) << 1
    }

    pub(crate) fn u16_at(&self, at: usize) -> Option<u16> {
        let s = self.bytes.get(at..at.checked_add(2)?)?;
        let v = [s[0], s[1]];
        Some(if self.big_endian {
            u16::from_be_bytes(v)
        } else {
            u16::from_le_bytes(v)
        })
    }

    pub(crate) fn u32_at(&self, at: usize) -> Option<u32> {
        let s = self.bytes.get(at..at.checked_add(4)?)?;
        let v = [s[0], s[1], s[2], s[3]];
        Some(if self.big_endian {
            u32::from_be_bytes(v)
        } else {
            u32::from_le_bytes(v)
        })
    }

    /// `value` encoded in this stream's byte order.
    pub(crate) fn u16_bytes(&self, value: u16) -> [u8; 2] {
        if self.big_endian {
            value.to_be_bytes()
        } else {
            value.to_le_bytes()
        }
    }

    /// `value` encoded in this stream's byte order.
    pub(crate) fn u32_bytes(&self, value: u32) -> [u8; 4] {
        if self.big_endian {
            value.to_be_bytes()
        } else {
            value.to_le_bytes()
        }
    }

    /// The entries of the IFD at `at`, plus the offset of its next-IFD link.
    /// Classic: a u16 count, 12-byte entries, a 4-byte link. BigTIFF: a u64
    /// count, 20-byte entries, an 8-byte link. `None` when the count or the
    /// extent runs past the block, or the count is past [`MAX_IFD_ENTRIES`].
    pub(crate) fn ifd(&self, at: usize) -> Option<(Vec<Entry>, usize)> {
        let mut entries = vec![Entry::default(); MAX_IFD_ENTRIES];
        let (mut count, mut link, mut found) = (0, 0, false);
        blood::tiff_ifd(
            self.bytes,
            self.form(),
            at,
            &mut entries,
            &mut count,
            &mut link,
            &mut found,
        );
        entries.truncate(count);
        found.then_some((entries, link))
    }

    /// Where the entry's DATA lives: the value field itself when it fits
    /// (4 bytes classic, 8 BigTIFF), the offset it holds otherwise. `None`
    /// for an unreadable extent — which includes an unknown type code, whose
    /// width we refuse to guess.
    pub(crate) fn data_range(&self, e: &Entry) -> Option<std::ops::Range<usize>> {
        let (mut start, mut end, mut found) = (0, 0, false);
        blood::tiff_data_range(
            self.bytes,
            self.form(),
            std::slice::from_ref(e),
            &mut start,
            &mut end,
            &mut found,
        );
        found.then_some(start..end)
    }

    /// The entry's first value as an unsigned integer, for the inline
    /// SHORT/LONG cases this crate reads.
    pub(crate) fn scalar(&self, e: &Entry) -> Option<u32> {
        match e.kind {
            TYPE_SHORT => Some(u32::from(self.u16_at(e.field)?)),
            TYPE_LONG => Some(self.u32_at(e.field)?),
            _ => None,
        }
    }
}

/// The ppi an EXIF block states, when the container itself said nothing.
/// Classic only ([`Tiff::new`]): an EXIF blob is never BigTIFF.
pub(crate) fn resolution_from_exif(blob: &[u8]) -> Option<Resolution> {
    let (mut ppi, mut found) = ([0.0; 2], false);
    blood::tiff_exif_resolution(blob, &mut ppi, &mut found);
    found.then_some(Resolution {
        x: ppi[0],
        y: ppi[1],
    })
}

/// The camera and lens an EXIF block names, for Lensfun matching
/// (v1-lensfun; `lens_db`). An
/// unreadable block or field is unknown, never an error; a zero is "not
/// recorded".
pub(crate) fn lens_identity_from_exif(blob: &[u8]) -> LensIdentity {
    let mut numbers = [0.0; 6];
    let read = |context| blood::tiff_lens_identity(blob, &mut numbers, context);
    // Taking a list refuses nothing.
    let texts = Lists::taken(read).unwrap_or_default().1.texts();
    let text = |i: usize| texts.get(i).filter(|text| !text.is_empty()).cloned();
    let number = |i: usize| Some(numbers[i]).filter(|&v| v > 0.0);
    LensIdentity {
        make: text(0),
        model: text(1),
        lens_make: text(2),
        lens_model: text(3),
        focal_length: number(0),
        f_number: number(1),
        subject_distance: number(2),
        focal_length_35mm: number(3),
        pixel_width: number(4).map(|v| v as u32),
        pixel_height: number(5).map(|v| v as u32),
    }
}
