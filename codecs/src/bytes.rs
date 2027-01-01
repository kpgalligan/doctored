//! A buffer a library filled, handed to the caller.

/// A buffer handed over: `len` bytes at `data`. `room` is the library's, for [`drc_bytes_free`]. All three are 0 before a
/// call fills it and after it is freed.
///
/// While the caller is the Rust core, which is linked with this crate into one program and so has its allocator, it may
/// take the three for the `Vec` they are instead (`core/src/codecs.rs`), so that no second copy is made.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DrcBytes {
    pub data: usize,
    pub len: usize,
    pub room: usize,
}

/// Hands `bytes` over; a NULL `out` wants none of them.
///
/// # Safety
/// `out` is NULL or good for a write, and holds nothing.
pub(crate) unsafe fn give(out: *mut DrcBytes, bytes: Vec<u8>) {
    if !out.is_null() {
        let mut bytes = std::mem::ManuallyDrop::new(bytes);
        let (data, len, room) = (bytes.as_mut_ptr() as usize, bytes.len(), bytes.capacity());
        unsafe { out.write(DrcBytes { data, len, room }) };
    }
}

/// A copy of `len` bytes, for a [`crate::DrcSink`] whose caller has no buffer of this crate's to fail with.
#[no_mangle]
pub unsafe extern "C" fn drc_bytes_put(data: *const u8, len: usize, out: *mut DrcBytes) {
    unsafe { give(out, crate::lent(data, len).to_vec()) };
}

/// Copies `len` bytes of a buffer handed over, from its byte `at`, into `into`, for a caller that cannot read the
/// buffer where it is. They are all in it.
#[no_mangle]
pub unsafe extern "C" fn drc_bytes_get(
    bytes: *const DrcBytes,
    at: usize,
    into: *mut u8,
    len: usize,
) {
    let (bytes, into) = unsafe { (&*bytes, crate::lent_mut(into, len)) };
    into.copy_from_slice(&unsafe { crate::lent(bytes.data as *const u8, bytes.len) }[at..][..len]);
}

/// Gives a buffer back, and leaves it empty.
#[no_mangle]
pub unsafe extern "C" fn drc_bytes_free(bytes: *mut DrcBytes) {
    if bytes.is_null() {
        return;
    }
    drop(unsafe { taken(&mut *bytes) });
}

/// The buffer taken back.
///
/// # Safety
/// `bytes` is as [`give`] left it, or empty.
pub(crate) unsafe fn taken(bytes: &mut DrcBytes) -> Vec<u8> {
    let DrcBytes { data, len, room } = std::mem::take(bytes);
    if data == 0 {
        return Vec::new();
    }
    unsafe { Vec::from_raw_parts(data as *mut u8, len, room) }
}
