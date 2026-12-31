//! `core/src/tiff_view.rs` as it was before Blood took the directory walk (`blood/tiff_view.blood`): the parity tests' oracle.

/// Tag numbers this crate looks at inside an EXIF block. Everything else is
/// opaque.
pub const TAG_IMAGE_WIDTH: u16 = 0x0100;
pub const TAG_IMAGE_LENGTH: u16 = 0x0101;
pub const TAG_ORIENTATION: u16 = 0x0112;
pub const TAG_X_RESOLUTION: u16 = 0x011A;
pub const TAG_Y_RESOLUTION: u16 = 0x011B;
pub const TAG_RESOLUTION_UNIT: u16 = 0x0128;
pub const TAG_EXIF_IFD: u16 = 0x8769;
pub const TAG_COLOR_SPACE: u16 = 0xA001;
pub const TAG_PIXEL_X_DIMENSION: u16 = 0xA002;
pub const TAG_PIXEL_Y_DIMENSION: u16 = 0xA003;

/// TIFF field types this crate can size. An unknown code makes an ENTRY
/// unreadable, never the block: the walk skips it rather than guessing a
/// width.
pub const TYPE_SHORT: u16 = 3;
pub const TYPE_LONG: u16 = 4;
pub const TYPE_RATIONAL: u16 = 5;

/// At most this many entries per IFD. A real IFD has tens; a thousand is
/// generous and bounds the work a crafted block can ask for.
pub const MAX_IFD_ENTRIES: usize = 1000;

/// One IFD entry, located rather than decoded: 2-byte tag, 2-byte type, a
/// count (4 bytes classic, 8 BigTIFF), then a value field (4 bytes classic,
/// 8 BigTIFF) that holds the value inline when `count * type size` fits and
/// an offset otherwise.
#[derive(Clone, Copy)]
pub struct Entry {
    pub tag: u16,
    pub kind: u16,
    pub count: u64,
    /// Offset OF the 4- or 8-byte value field, from the start of the TIFF
    /// stream.
    pub field: usize,
}

/// A bounds-checked view over a TIFF stream — the ONE reader, shared by the
/// resolution probe, the TIFF file scan and the export-time normalizer in
/// `metadata_write`. Every offset in the structure is measured from byte 0
/// of the header, which is exactly why an EXIF block can be copied between
/// files intact.
pub struct Tiff<'a> {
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
    pub fn new(bytes: &'a [u8]) -> Option<Tiff<'a>> {
        let t = Tiff::ordered(bytes)?;
        if t.u16_at(2)? != 42 {
            return None;
        }
        let ifd0 = t.u32_at(4)? as usize;
        if ifd0 < 8 || ifd0 >= bytes.len() {
            return None;
        }
        Some(Tiff { ifd0, ..t })
    }

    /// A whole TIFF file: classic exactly as [`Tiff::new`], or BigTIFF —
    /// version 43, an offset bytesize of 8, a zero reserved word, and a u64
    /// IFD0 offset at byte 8 that is at least 16 and inside the file.
    pub fn file(bytes: &'a [u8]) -> Option<Tiff<'a>> {
        let t = Tiff::ordered(bytes)?;
        if t.u16_at(2)? != 43 {
            return Tiff::new(bytes);
        }
        if t.u16_at(4)? != 8 || t.u16_at(6)? != 0 {
            return None;
        }
        let ifd0 = usize::try_from(t.u64_at(8)?).ok()?;
        if ifd0 < 16 || ifd0 >= bytes.len() {
            return None;
        }
        Some(Tiff {
            ifd0,
            big: true,
            ..t
        })
    }

    /// The byte order mark alone; the caller checks the version.
    fn ordered(bytes: &'a [u8]) -> Option<Tiff<'a>> {
        let big_endian = match bytes.get(0..2)? {
            b"II" => false,
            b"MM" => true,
            _ => return None,
        };
        Some(Tiff {
            bytes,
            big_endian,
            big: false,
            ifd0: 0,
        })
    }

    pub fn u16_at(&self, at: usize) -> Option<u16> {
        let s = self.bytes.get(at..at.checked_add(2)?)?;
        let v = [s[0], s[1]];
        Some(if self.big_endian {
            u16::from_be_bytes(v)
        } else {
            u16::from_le_bytes(v)
        })
    }

    pub fn u32_at(&self, at: usize) -> Option<u32> {
        let s = self.bytes.get(at..at.checked_add(4)?)?;
        let v = [s[0], s[1], s[2], s[3]];
        Some(if self.big_endian {
            u32::from_be_bytes(v)
        } else {
            u32::from_le_bytes(v)
        })
    }

    pub fn u64_at(&self, at: usize) -> Option<u64> {
        let s = self.bytes.get(at..at.checked_add(8)?)?;
        let v = [s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]];
        Some(if self.big_endian {
            u64::from_be_bytes(v)
        } else {
            u64::from_le_bytes(v)
        })
    }

    /// The offset stored at `at`: a u32 in a classic stream, a u64 in a
    /// BigTIFF. `None` when it is unreadable or does not fit a `usize`.
    pub fn offset_at(&self, at: usize) -> Option<usize> {
        if self.big {
            usize::try_from(self.u64_at(at)?).ok()
        } else {
            usize::try_from(self.u32_at(at)?).ok()
        }
    }

    /// The width of a value field: 4 bytes classic, 8 BigTIFF.
    fn field_width(&self) -> usize {
        if self.big {
            8
        } else {
            4
        }
    }

    /// The entries of the IFD at `at`, plus the offset of its next-IFD link.
    /// Classic: a u16 count, 12-byte entries, a 4-byte link. BigTIFF: a u64
    /// count, 20-byte entries, an 8-byte link. `None` when the count or the
    /// extent runs past the block, or the count is past [`MAX_IFD_ENTRIES`].
    pub fn ifd(&self, at: usize) -> Option<(Vec<Entry>, usize)> {
        let (count, head, size, value) = if self.big {
            (usize::try_from(self.u64_at(at)?).ok()?, 8, 20, 12)
        } else {
            (usize::from(self.u16_at(at)?), 2, 12, 8)
        };
        if count > MAX_IFD_ENTRIES {
            return None;
        }
        let first = at.checked_add(head)?;
        let link = first.checked_add(count.checked_mul(size)?)?;
        // The link's own bytes must be inside the block too.
        if link.checked_add(self.field_width())? > self.bytes.len() {
            return None;
        }
        let mut entries = Vec::with_capacity(count);
        for i in 0..count {
            let e = first + size * i;
            let entry = Entry {
                tag: self.u16_at(e)?,
                kind: self.u16_at(e + 2)?,
                count: if self.big {
                    self.u64_at(e + 4)?
                } else {
                    u64::from(self.u32_at(e + 4)?)
                },
                field: e + value,
            };
            // An entry whose out-of-line datum leaves the block is corrupt.
            self.data_range(&entry)?;
            entries.push(entry);
        }
        Some((entries, link))
    }

    /// Where the entry's DATA lives: the value field itself when it fits
    /// (4 bytes classic, 8 BigTIFF), the offset it holds otherwise. `None`
    /// for an unreadable extent — which includes an unknown type code, whose
    /// width we refuse to guess.
    pub fn data_range(&self, e: &Entry) -> Option<std::ops::Range<usize>> {
        let width = self.field_width();
        let Some(unit) = type_size(e.kind, self.big) else {
            // An unknown type is skipped, not fatal: the entry stays opaque.
            return Some(e.field..e.field + width);
        };
        let total = usize::try_from(e.count).ok()?.checked_mul(unit)?;
        if total <= width {
            return Some(e.field..e.field + width);
        }
        let at = self.offset_at(e.field)?;
        let end = at.checked_add(total)?;
        if end > self.bytes.len() {
            return None;
        }
        Some(at..end)
    }

    /// The entry's first value as an unsigned integer, for the inline
    /// SHORT/LONG cases this crate reads.
    pub fn scalar(&self, e: &Entry) -> Option<u32> {
        match e.kind {
            TYPE_SHORT => Some(u32::from(self.u16_at(e.field)?)),
            TYPE_LONG => Some(self.u32_at(e.field)?),
            _ => None,
        }
    }
}

/// The width of one value of a TIFF field type; `None` for a code this
/// crate does not know. BigTIFF adds IFD (13, 4 bytes) and the 8-byte
/// LONG8 / SLONG8 / IFD8 (16, 17, 18); a classic stream keeps the classic
/// table.
pub fn type_size(kind: u16, big: bool) -> Option<usize> {
    match kind {
        1 | 2 | 6 | 7 => Some(1),
        3 | 8 => Some(2),
        4 | 9 | 11 => Some(4),
        5 | 10 | 12 => Some(8),
        13 if big => Some(4),
        16..=18 if big => Some(8),
        _ => None,
    }
}
