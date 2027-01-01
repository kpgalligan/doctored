//! A caller's reader: what a decoder reads from. Or the whole file, lent.

use std::ffi::c_void;
use std::io::{Cursor, Read, Seek, SeekFrom};

use crate::sink::{settled, sought, DrcSeek};
use crate::DrcFailure;

/// A caller's reader, for a file read as it is needed or one with changes laid over it. Each call answers as a
/// [`crate::DrcSink`]'s does, and none may unwind. `read` says in `read` how much of `into` it filled, which may be less
/// than was asked for and is 0 only at the end; `seek` is a sink's.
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
}

/// What a decoder's handle reads: a file lent whole, or a caller's reader.
pub(crate) enum From {
    Lent(Cursor<&'static [u8]>),
    Called(DrcSource),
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
