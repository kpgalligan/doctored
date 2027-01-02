//! A caller's reader: what a decoder reads from. Or the whole file, lent.

use std::ffi::c_void;
use std::io::{BufRead, Cursor, Read, Seek, SeekFrom};

use crate::sink::{settled, sought, DrcSeek};
use crate::{lent, DrcFailure};

/// A caller's reader, for a file read as it is needed or one with changes laid over it. Each call answers as a
/// [`crate::DrcSink`]'s does, and none may unwind. `read` says in `read` how much of `into` it filled, which may be less
/// than was asked for and is 0 only at the end; `seek` is a sink's.
///
/// A decoder that looks at what the reader has buffered (PNG, JPEG) calls `fill` for it, bytes that stay where they are until
/// the next call and are none only at the end, then `consume` for how many of them it is past. What `fill` lends at once is the
/// reader's to choose. A reader that only a TIFF is read through may refuse both.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct DrcSource {
    pub context: *mut c_void,
    pub read: unsafe extern "C" fn(
        context: *mut c_void,
        into: *mut u8,
        len: usize,
        read: *mut usize,
        failure: *mut DrcFailure,
    ) -> u32,
    pub seek: DrcSeek,
    pub fill: unsafe extern "C" fn(
        context: *mut c_void,
        data: *mut *const u8,
        len: *mut usize,
        failure: *mut DrcFailure,
    ) -> u32,
    pub consume: unsafe extern "C" fn(context: *mut c_void, count: usize),
}

/// What a decoder's handle reads: a file lent whole, or a caller's reader.
pub(crate) enum From {
    Lent(Cursor<&'static [u8]>),
    Called(DrcSource),
}

impl From {
    /// The file `data`, or where `source` is not NULL what it reads.
    ///
    /// # Safety
    /// `data` is as [`lent`]'s, or `source` a live one, until what this answers is dropped.
    pub(crate) unsafe fn new(data: *const u8, len: usize, source: *const DrcSource) -> Self {
        match unsafe { source.as_ref() } {
            Some(source) => From::Called(*source),
            None => From::Lent(Cursor::new(unsafe { lent(data, len) })),
        }
    }
}

impl Read for From {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        let source = match self {
            From::Lent(file) => return file.read(into),
            From::Called(source) => source,
        };
        let (mut read, mut failure) = (0, DrcFailure::default());
        // SAFETY: the caller's own call, with its context, a slice and two values of this frame.
        let answer = unsafe {
            let (data, len) = (into.as_mut_ptr(), into.len());
            (source.read)(source.context, data, len, &mut read, &mut failure)
        };
        settled(answer, failure).map(|()| read)
    }

    /// A lent file's is as long as it is: the JPEG decoder takes a whole file this way, into a buffer made no larger than that.
    fn read_to_end(&mut self, out: &mut Vec<u8>) -> std::io::Result<usize> {
        match self {
            From::Lent(file) => file.read_to_end(out),
            From::Called(_) => self.take(u64::MAX).read_to_end(out),
        }
    }
}

impl Seek for From {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        match self {
            From::Lent(file) => file.seek(to),
            // SAFETY: as `read`'s.
            From::Called(source) => unsafe { sought(source.context, source.seek, to) },
        }
    }
}

impl BufRead for From {
    fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
        let source = match self {
            From::Lent(file) => return file.fill_buf(),
            From::Called(source) => source,
        };
        let (mut data, mut len, mut failure) = (std::ptr::null(), 0, DrcFailure::default());
        // SAFETY: as `read`'s; the bytes are good until the next call, which needs `self` back from who has them.
        unsafe {
            let answer = (source.fill)(source.context, &mut data, &mut len, &mut failure);
            settled(answer, failure).map(|()| lent(data, len))
        }
    }

    fn consume(&mut self, count: usize) {
        match self {
            From::Lent(file) => file.consume(count),
            // SAFETY: as `read`'s.
            From::Called(source) => unsafe { (source.consume)(source.context, count) },
        }
    }
}
