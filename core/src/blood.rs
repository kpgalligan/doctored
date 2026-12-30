//! The boundary to the Blood half of the core (`../blood`, linked by `build.rs`): every
//! `extern "C"` declaration of a Blood export, and the one rule for calling them.
//!
//! THE RULE: a Blood export answers a nonzero status ([`DONE`], [`CANCELLED`]) and a trap (an
//! index out of bounds, an overflow, a NULL with a length) answers 0. [`status`] turns that 0
//! into a panic carrying the trap's message, so a trap takes the path a Rust panic takes: the
//! FFI's `catch_unwind` answers "internal error". A Rust function Blood calls back
//! (`drb_host_checkpoint`) catches its own panics, since none may unwind through Blood frames.

use std::ffi::{c_char, CStr};
use std::panic::{catch_unwind, AssertUnwindSafe};

use crate::job_control::JobContext;

/// The export finished.
pub(crate) const DONE: i32 = 1;
/// The host's checkpoint answered no; nothing was written.
pub(crate) const CANCELLED: i32 = 2;

extern "C" {
    fn drb_rt_last_trap_code() -> i32;
    fn drb_rt_last_trap_msg() -> *const c_char;
    fn drb_brush_overlay(
        coverage: *const u16,
        coverage_len: usize,
        inks: *const u8,
        inks_len: usize,
        selection: *const u8,
        selection_len: usize,
        out: *mut u8,
        out_len: usize,
    ) -> i32;
    fn drb_probe_allocate(bytes: u64, trap: bool) -> i32;
    fn drb_probe_sum(
        samples: *const u16,
        samples_len: usize,
        context: u64,
        interval: u64,
        total: *mut u64,
        total_len: usize,
    ) -> i32;
    fn drb_canary_annotated_literal() -> u32;
    fn drb_canary_suffixed_literal() -> u32;
    fn drb_canary_either_not_positive(w: f32, h: f32) -> i32;
    fn drb_canary_array_slots(w: f32, h: f32, d: f32, out: *mut f32, out_len: usize) -> i32;
}

/// `answer`, or a panic with the trap's message when it is 0 (module doc). Call it on the thread
/// that made the call, before another: the trap record is per thread.
fn status(answer: i32) -> i32 {
    if answer != 0 {
        return answer;
    }
    // SAFETY: both read this thread's trap record; the message is NUL-terminated or NULL and is
    // copied before any other Blood call.
    let (code, message) = unsafe {
        let message = drb_rt_last_trap_msg();
        let text = if message.is_null() {
            "no message".into()
        } else {
            CStr::from_ptr(message).to_string_lossy().into_owned()
        };
        (drb_rt_last_trap_code(), text)
    };
    panic!("blood trap {code}: {message}");
}

/// `doctored.brush_overlay.write`: `inks` is one ink of 4 bytes (RGB, then one
/// unread), or one per coverage sample; an empty
/// `selection` selects everything.
pub(crate) fn brush_overlay(coverage: &[u16], inks: &[u8], selection: &[u8], out: &mut [u8]) {
    // SAFETY: each pointer and length is one live slice, and `out` is disjoint from the others.
    status(unsafe {
        drb_brush_overlay(
            coverage.as_ptr(),
            coverage.len(),
            inks.as_ptr(),
            inks.len(),
            selection.as_ptr(),
            selection.len(),
            out.as_mut_ptr(),
            out.len(),
        )
    });
}

/// The checkpoint a Blood kernel polls: 1 to go on, 0 when the job is cancelled or the check
/// panicked. `context` is the `&JobContext` the caller of the kernel passed as an integer.
#[no_mangle]
extern "C" fn drb_host_checkpoint(context: u64, _done: u64) -> i32 {
    // SAFETY: only this module passes `context`, from a reference that outlives the Blood call.
    let context = unsafe { &*(context as usize as *const JobContext) };
    catch_unwind(AssertUnwindSafe(|| i32::from(context.check().is_ok()))).unwrap_or(0)
}

/// The probes `core/tests/blood_boundary.rs` drives (`blood/boundary.blood`); no kernel or FFI
/// export reaches them.
#[doc(hidden)]
pub mod probe {
    use super::*;
    use crate::job_control::DrJobControl;

    /// Allocates `bytes` in Blood, and traps while they are held when `trap` is set.
    pub fn allocate(bytes: u64, trap: bool) -> i32 {
        // SAFETY: scalars only.
        status(unsafe { drb_probe_allocate(bytes, trap) })
    }

    /// The sum of `samples`, polling `control` every `interval` samples.
    pub fn sum(samples: &[u16], control: &DrJobControl, interval: u64) -> Result<u64, String> {
        let context = JobContext::new(control);
        let mut total = [0u64];
        // SAFETY: live disjoint slices, and `context` outlives the call.
        let answer = status(unsafe {
            drb_probe_sum(
                samples.as_ptr(),
                samples.len(),
                std::ptr::from_ref(&context) as usize as u64,
                interval,
                total.as_mut_ptr(),
                total.len(),
            )
        });
        if answer == CANCELLED {
            context.check()?;
        }
        debug_assert_eq!(answer, DONE);
        Ok(total[0])
    }

    /// The raw status and trap code of a NULL pointer with a length.
    pub fn null_with_length() -> (i32, i32) {
        let inks = [0u8; 4];
        let mut out = [0u8; 4];
        // SAFETY: Blood refuses a NULL with a length on entry, which is what this measures.
        unsafe {
            let answer = drb_brush_overlay(
                std::ptr::null(),
                1,
                inks.as_ptr(),
                inks.len(),
                std::ptr::null(),
                0,
                out.as_mut_ptr(),
                out.len(),
            );
            (answer, drb_rt_last_trap_code())
        }
    }

    /// `brush_overlay` through its two entries: one ink, or one per sample.
    pub fn overlay(coverage: &[u16], inks: &[[u8; 3]], selection: Option<&[u8]>, out: &mut [u8]) {
        match inks {
            [ink] => crate::brush_overlay::overlay_rgba8(coverage, *ink, selection, out),
            _ => crate::brush_overlay::overlay_rgba8_inked(coverage, |i| inks[i], selection, out),
        }
    }

    /// The bits of one f32 literal: typed by an annotation, and by its suffix.
    pub fn literals() -> (u32, u32) {
        // SAFETY: no arguments.
        unsafe {
            (
                drb_canary_annotated_literal(),
                drb_canary_suffixed_literal(),
            )
        }
    }

    /// `w <= 0.0 || h <= 0.0`.
    pub fn either_not_positive(w: f32, h: f32) -> bool {
        // SAFETY: scalars only.
        unsafe { drb_canary_either_not_positive(w, h) == 1 }
    }

    /// Nine slots of one array literal, three of them computed.
    pub fn array_slots(w: f32, h: f32, d: f32) -> [f32; 9] {
        let mut out = [0f32; 9];
        // SAFETY: one live slice.
        status(unsafe { drb_canary_array_slots(w, h, d, out.as_mut_ptr(), out.len()) });
        out
    }
}
