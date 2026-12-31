//! A classic TIFF's first directory, read header-only, and the byte
//! [`Overlay`] that presents patched directory values to the `tiff` decoder
//! (#1: moved verbatim out of `lab_tiff_read.rs` so the Lab and the
//! palette TIFF opens share one walk; leaf, std only).
//!
//! [`Directory::first`] reads the header (`II` or `MM`, 42, never BigTIFF)
//! and the first directory's entries through a `read(offset, length)`
//! callback that returns exactly `length` bytes or `None`
//! ([`bytes_reader`] over bytes already read, [`file_reader`] over a file,
//! bounded by its size so a forged count cannot size an allocation). Each
//! caller applies its own checks over the entries: `scalar` reads a SHORT
//! or LONG of count 1, `shorts` a SHORT array and where each value lives
//! in the file, so a caller can patch it. The [`Overlay`] lays those patches over the file's bytes
//! as the decoder reads them, the file itself untouched and never copied.
//!
//! The walk, the values and the laying of a patch are Blood's (`blood/tiff_directory.blood`), a SHORT or LONG array's
//! (`unsigned`) for `tiff_spot_samples` alone; the readers and the stream are here.

use std::fs::File;
use std::io::{Cursor, Read, Seek, SeekFrom};

use crate::blood;
use crate::blood_host::reading;

/// A directory this large is not a photograph's; refuse rather than walk it.
pub(crate) const MAX_ENTRIES: usize = 4096;

/// The compressions the `tiff` crate decodes losslessly on raw samples:
/// none, LZW, Deflate (8 and the old 32946) and PackBits.
pub(crate) const COMPRESSIONS: &[u32] = &[1, 5, 8, 32946, 32773];

/// One directory entry: its field type, its count, the value field's
/// absolute offset and the value field's four bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Entry {
    pub at: u64,
    pub count: u32,
    pub tag: u16,
    pub kind: u16,
    pub value: [u8; 4],
    unused: u32,
}

/// The first directory of a classic TIFF (module doc).
pub(crate) struct Directory {
    big: bool,
    entries: Vec<Entry>,
}

impl Directory {
    /// The header and the first directory's entries; `None` for anything
    /// but a classic TIFF whose first directory reads whole.
    pub(crate) fn first(read: &mut dyn FnMut(u64, usize) -> Option<Vec<u8>>) -> Option<Self> {
        let mut entries = vec![Entry::default(); MAX_ENTRIES];
        let (mut big, mut count, mut found) = (0, 0, false);
        reading(&mut *read, |context| {
            blood::tiff_directory(&mut big, &mut entries, &mut count, &mut found, context)
        });
        entries.truncate(count);
        found.then_some(Directory {
            big: big != 0,
            entries,
        })
    }

    /// The entry of `tag`, when the directory holds one.
    pub(crate) fn entry(&self, tag: u16) -> Option<&Entry> {
        self.entries.iter().rev().find(|entry| entry.tag == tag)
    }

    /// A SHORT or LONG of count 1.
    pub(crate) fn scalar(&self, tag: u16) -> Option<u32> {
        let (mut out, mut found) = (0, false);
        blood::tiff_scalar(self.big.into(), &self.entries, tag, &mut out, &mut found);
        found.then_some(out)
    }

    /// A SHORT array's values and where each lives in the file:
    /// `Some(None)` when the tag is absent, `None` when it is not a SHORT
    /// array of 1..=`max` values or its values cannot be read.
    pub(crate) fn shorts(
        &self,
        tag: u16,
        max: u32,
        read: &mut dyn FnMut(u64, usize) -> Option<Vec<u8>>,
    ) -> Option<Option<Vec<(u16, u64)>>> {
        let mut values = vec![0; max as usize];
        let (mut count, mut start) = (0, 0);
        let answer = reading(&mut *read, |context| {
            blood::tiff_shorts(
                self.big.into(),
                &self.entries,
                tag,
                max,
                &mut values,
                &mut count,
                &mut start,
                context,
            )
        });
        match answer {
            blood::DONE => {
                values.truncate(count);
                let at = (0..).map(|i| start + i * 2);
                Some(Some(values.into_iter().zip(at).collect()))
            }
            3 => Some(None),
            _ => None,
        }
    }

    /// `value` as a SHORT in the file's byte order (a patch's bytes).
    pub(crate) fn short_bytes(&self, value: u16) -> Vec<u8> {
        if self.big {
            value.to_be_bytes().to_vec()
        } else {
            value.to_le_bytes().to_vec()
        }
    }

    /// A LONG's value field read as an offset (an out-of-line array's).
    pub(crate) fn offset_of(&self, entry: &Entry) -> u64 {
        u64::from(if self.big {
            u32::from_be_bytes(entry.value)
        } else {
            u32::from_le_bytes(entry.value)
        })
    }
}

/// The reader over bytes already read.
pub(crate) fn bytes_reader(bytes: &[u8]) -> impl FnMut(u64, usize) -> Option<Vec<u8>> + '_ {
    move |offset, length| {
        let start = usize::try_from(offset).ok()?;
        bytes
            .get(start..start.checked_add(length)?)
            .map(<[u8]>::to_vec)
    }
}

/// The reader over the file at `path`, bounded by its size. `Err` only when
/// the file cannot be opened.
pub(crate) fn file_reader(path: &str) -> Result<impl FnMut(u64, usize) -> Option<Vec<u8>>, String> {
    let file = File::open(path).map_err(|e| format!("failed to read {path}: {e}"))?;
    let size = file
        .metadata()
        .map_err(|e| format!("failed to read {path}: {e}"))?
        .len();
    Ok(open_reader(file, size))
}

/// The reader over an open file of `size` bytes.
pub(crate) fn open_reader(mut file: File, size: u64) -> impl FnMut(u64, usize) -> Option<Vec<u8>> {
    move |offset, length| {
        // Bounded by the file, so a forged count cannot size an allocation.
        if offset.checked_add(length as u64)? > size {
            return None;
        }
        file.seek(SeekFrom::Start(offset)).ok()?;
        let mut out = vec![0u8; length];
        file.read_exact(&mut out).ok()?;
        Some(out)
    }
}

/// The file's bytes with a walk's patches laid over them as they are read
/// (module doc): the file itself untouched.
pub(crate) struct Overlay<'a> {
    inner: Cursor<&'a [u8]>,
    patches: &'a [(u64, Vec<u8>)],
}

impl<'a> Overlay<'a> {
    /// `bytes` read with `patches` (offset, replacement) laid over them.
    pub(crate) fn new(bytes: &'a [u8], patches: &'a [(u64, Vec<u8>)]) -> Self {
        Overlay {
            inner: Cursor::new(bytes),
            patches,
        }
    }
}

impl Read for Overlay<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let start = self.inner.position();
        let n = self.inner.read(buf)?;
        for (at, bytes) in self.patches {
            blood::tiff_overlay(&mut buf[..n], start, *at, bytes);
        }
        Ok(n)
    }
}

impl Seek for Overlay<'_> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.inner.seek(to)
    }
}
