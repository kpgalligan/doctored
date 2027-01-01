//! A caller's writer: what an encoder writes to.

use std::ffi::c_void;
use std::io::{Error, ErrorKind, Seek, SeekFrom, Write};

use crate::bytes::{taken, DrcBytes};
use crate::DONE;

/// Why a caller's reader or writer failed: a kind the libraries act on, [`INTERRUPTED`] (tried again) or [`END_OF_FILE`]
/// (a file that ends too soon), or any other number for none, and the text, which they pass on.
#[repr(C)]
#[derive(Default)]
pub struct DrcFailure {
    pub kind: u32,
    pub text: DrcBytes,
}

pub const INTERRUPTED: u32 = 1;
pub const END_OF_FILE: u32 = 2;

/// Where a seek starts from.
pub const FROM_START: u32 = 0;
pub const FROM_END: u32 = 1;
pub const FROM_HERE: u32 = 2;

/// A caller's seek, for a [`DrcSink`] and a [`crate::DrcSource`].
pub type DrcSeek = unsafe extern "C" fn(
    context: *mut c_void,
    from: u32,
    by: i64,
    at: *mut u64,
    failure: *mut DrcFailure,
) -> u32;

/// A caller's writer. Each call answers [`DONE`], or anything else with `failure` filled. None may unwind. `write` says in
/// `taken` how much it took, which may be less than it was offered; `seek` where it now is (`by` from the start is the
/// bits of a `u64`). A codec that only writes forward leaves `seek` alone.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct DrcSink {
    pub context: *mut c_void,
    pub write: unsafe extern "C" fn(
        context: *mut c_void,
        data: *const u8,
        len: usize,
        taken: *mut usize,
        failure: *mut DrcFailure,
    ) -> u32,
    pub flush: unsafe extern "C" fn(context: *mut c_void, failure: *mut DrcFailure) -> u32,
    pub seek: DrcSeek,
}

pub(crate) fn settled(answer: u32, mut failure: DrcFailure) -> std::io::Result<()> {
    // SAFETY: the caller filled it as `give` does, or left it empty.
    let text = unsafe { taken(&mut failure.text) };
    if answer == DONE {
        return Ok(());
    }
    let kind = match failure.kind {
        INTERRUPTED => ErrorKind::Interrupted,
        END_OF_FILE => ErrorKind::UnexpectedEof,
        _ => ErrorKind::Other,
    };
    let text = String::from_utf8(text)
        .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
    Err(Error::new(kind, text))
}

impl Write for DrcSink {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        let (mut taken, mut failure) = (0, DrcFailure::default());
        // SAFETY: the caller's own call, with its context, a slice and two values of this frame.
        let answer = unsafe {
            (self.write)(
                self.context,
                data.as_ptr(),
                data.len(),
                &mut taken,
                &mut failure,
            )
        };
        settled(answer, failure).map(|()| taken)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        let mut failure = DrcFailure::default();
        // SAFETY: as `write`'s.
        let answer = unsafe { (self.flush)(self.context, &mut failure) };
        settled(answer, failure)
    }
}

/// A caller's seek.
///
/// # Safety
/// `seek` and `context` are of one [`DrcSink`] or [`crate::DrcSource`].
pub(crate) unsafe fn sought(
    context: *mut c_void,
    seek: DrcSeek,
    to: SeekFrom,
) -> std::io::Result<u64> {
    let (from, by) = match to {
        SeekFrom::Start(at) => (FROM_START, at as i64),
        SeekFrom::End(by) => (FROM_END, by),
        SeekFrom::Current(by) => (FROM_HERE, by),
    };
    let (mut at, mut failure) = (0, DrcFailure::default());
    let answer = unsafe { seek(context, from, by, &mut at, &mut failure) };
    settled(answer, failure).map(|()| at)
}

impl Seek for DrcSink {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        // SAFETY: as `write`'s.
        unsafe { sought(self.context, self.seek, to) }
    }
}
