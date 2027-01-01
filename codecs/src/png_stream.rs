//! The two zlib streams a PNG's IDAT is written as, row by row: `fdeflate`'s fast compressor, whose output the caller
//! takes between writes, and its stored-only one, which goes back to each block's head and so writes to a [`DrcSink`].

use std::cell::RefCell;
use std::io::Write;
use std::rc::Rc;

use fdeflate::{Compressor, StoredOnlyCompressor};

use crate::{freed, guarded, handle, lent, refused, DrcBytes, DrcSink, DONE, NO_ROOM, REFUSED};

/// The fast compressor's output, shared with the handle, whose caller empties it.
struct Pending(Rc<RefCell<Vec<u8>>>);

impl Write for Pending {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        self.0.borrow_mut().extend_from_slice(data);
        Ok(data.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// A fast stream being written.
pub struct DrcFast {
    /// None once it is finished.
    stream: Option<Compressor<Pending>>,
    pending: Rc<RefCell<Vec<u8>>>,
}

/// Starts a fast stream with `room` bytes set aside for what is not yet taken; [`NO_ROOM`] when they cannot be had.
#[no_mangle]
pub unsafe extern "C" fn drc_fast_new(
    room: usize,
    out: *mut *mut DrcFast,
    error: *mut DrcBytes,
) -> u32 {
    guarded(|| {
        let mut block = Vec::new();
        if block.try_reserve_exact(room).is_err() {
            return NO_ROOM;
        }
        let pending = Rc::new(RefCell::new(block));
        match Compressor::new(Pending(pending.clone())) {
            Ok(stream) => {
                let stream = Some(stream);
                unsafe { out.write(handle(DrcFast { stream, pending })) };
                DONE
            }
            Err(e) => unsafe { refused(error, e) },
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn drc_fast_write(
    fast: *mut DrcFast,
    data: *const u8,
    len: usize,
    error: *mut DrcBytes,
) -> u32 {
    guarded(|| {
        let (fast, data) = unsafe { (&mut *fast, lent(data, len)) };
        match fast.stream.as_mut().map(|stream| stream.write_data(data)) {
            Some(Ok(())) => DONE,
            Some(Err(e)) => unsafe { refused(error, e) },
            None => REFUSED,
        }
    })
}

/// Ends the stream: what is pending is now the rest of it.
#[no_mangle]
pub unsafe extern "C" fn drc_fast_finish(fast: *mut DrcFast, error: *mut DrcBytes) -> u32 {
    guarded(
        || match unsafe { &mut *fast }.stream.take().map(Compressor::finish) {
            Some(Ok(_)) => DONE,
            Some(Err(e)) => unsafe { refused(error, e) },
            None => REFUSED,
        },
    )
}

/// What is written and not yet taken, in the handle: good until its next call.
#[no_mangle]
pub unsafe extern "C" fn drc_fast_pending(
    fast: *const DrcFast,
    data: *mut *const u8,
    len: *mut usize,
) {
    let pending = unsafe { &*fast }.pending.borrow();
    unsafe {
        data.write(pending.as_ptr());
        len.write(pending.len());
    }
}

/// Forgets what was pending, and keeps its room.
#[no_mangle]
pub unsafe extern "C" fn drc_fast_clear(fast: *mut DrcFast) {
    unsafe { &*fast }.pending.borrow_mut().clear();
}

#[no_mangle]
pub unsafe extern "C" fn drc_fast_free(fast: *mut DrcFast) {
    unsafe { freed(fast) };
}

/// A stored-only stream being written.
pub struct DrcStored(Option<StoredOnlyCompressor<DrcSink>>);

/// Starts a stored-only stream into `sink`, whose context has to outlast the handle. It goes back at most over one block,
/// 65,535 bytes, and its head, 5 bytes. The library unwraps the last write of a stream, so a sink that fails there is a
/// panic: one that may fail keeps its failure and answers it after the finish.
#[no_mangle]
pub unsafe extern "C" fn drc_stored_new(
    sink: *const DrcSink,
    out: *mut *mut DrcStored,
    error: *mut DrcBytes,
) -> u32 {
    guarded(|| match StoredOnlyCompressor::new(unsafe { *sink }) {
        Ok(stream) => {
            unsafe { out.write(handle(DrcStored(Some(stream)))) };
            DONE
        }
        Err(e) => unsafe { refused(error, e) },
    })
}

#[no_mangle]
pub unsafe extern "C" fn drc_stored_write(
    stored: *mut DrcStored,
    data: *const u8,
    len: usize,
    error: *mut DrcBytes,
) -> u32 {
    guarded(|| {
        let (stored, data) = unsafe { (&mut *stored, lent(data, len)) };
        match stored.0.as_mut().map(|stream| stream.write_data(data)) {
            Some(Ok(())) => DONE,
            Some(Err(e)) => unsafe { refused(error, e) },
            None => REFUSED,
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn drc_stored_finish(stored: *mut DrcStored, error: *mut DrcBytes) -> u32 {
    guarded(|| {
        match unsafe { &mut *stored }
            .0
            .take()
            .map(StoredOnlyCompressor::finish)
        {
            Some(Ok(_)) => DONE,
            Some(Err(e)) => unsafe { refused(error, e) },
            None => REFUSED,
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn drc_stored_free(stored: *mut DrcStored) {
    unsafe { freed(stored) };
}

/// The length of the stored-only stream of `raw` bytes, as the library counts it: 65,535 short when `raw` is a multiple of 65,535 and
/// not 0.
#[no_mangle]
pub extern "C" fn drc_stored_size(raw: usize) -> usize {
    StoredOnlyCompressor::<()>::compressed_size(raw)
}
