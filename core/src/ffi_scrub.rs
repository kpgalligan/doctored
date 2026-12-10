//! The Layers panel scrub caches' C entry points, the 8-bit one (`doc_scrub`)
//! and its typed twin (`precision_scrub`): make one over an entry, render a
//! tick through it, read its counts, free it.

use std::ffi::c_char;
use std::ptr;

use crate::doc::DrDocument;
use crate::doc_scrub::DrScrubCache;
use crate::ffi_util::{boxed, fallible_op, free_handle, handle_get, produce_op};
use crate::job_control::{DrJobControl, JobContext};
use crate::precision_document::PrecisionDocument;
use crate::precision_image::PrecisionImage;
use crate::precision_scrub::PrecisionScrubCache;
use crate::DrImage;

/// A scrub cache over entry `idx` of `doc`, holding no planes yet. NULL for a
/// NULL `doc` or `idx` past the stack. The cache knows only the index: each
/// render plans from the document it is handed. Free it with
/// `dr_scrub_cache_free`.
///
/// # Safety
/// `doc` must be NULL or a live document for the call.
#[no_mangle]
pub unsafe extern "C" fn dr_scrub_cache_create(
    doc: *const DrDocument,
    idx: usize,
) -> *mut DrScrubCache {
    let Some(document) = (unsafe { doc.as_ref() }) else {
        return ptr::null_mut();
    };
    produce_op(|| DrScrubCache::new(document, idx))
}

/// `dr_doc_flattened(doc, group_buffer_pixels, control, err_out)` through
/// the cache: the same bytes, the same errors and the same cancel ("operation
/// cancelled"), 0 the production group budget. It fills the cache's planes
/// (a memo that never changes a result); a NULL `cache` or `doc` answers NULL
/// with err_out set.
///
/// # Safety
/// `cache` must be NULL or a live cache no other call is using; `doc` NULL or
/// a live document; `control` NULL or a live, unused job control; `err_out`
/// NULL or writable.
#[no_mangle]
pub unsafe extern "C" fn dr_scrub_cache_render(
    cache: *mut DrScrubCache,
    doc: *const DrDocument,
    group_buffer_pixels: u64,
    control: *const DrJobControl,
    err_out: *mut *mut c_char,
) -> *mut DrImage {
    unsafe {
        fallible_op(
            err_out,
            "panic while rendering a scrub tick",
            ptr::null_mut(),
            || {
                let cache = cache.as_mut().ok_or("scrub cache is NULL")?;
                let document = doc.as_ref().ok_or("document is NULL")?;
                let control = control.as_ref();
                let _run = control.map(DrJobControl::begin).transpose()?;
                let job = control.map_or(JobContext::NONE, JobContext::new);
                let budget = if group_buffer_pixels == 0 {
                    crate::doc_group::MAX_GROUP_BUFFER_PIXELS
                } else {
                    group_buffer_pixels
                };
                let pixels = cache.render(document, budget, job)?;
                Ok(DrImage { pixels })
            },
            boxed,
        )
    }
}

/// The cache's counts: planes below the entry built, adjustment target planes
/// built, and renders finished from planes it already held. False with every
/// output untouched for any NULL argument.
///
/// # Safety
/// `cache` must be NULL or a live cache; each output NULL or writable.
#[no_mangle]
pub unsafe extern "C" fn dr_scrub_cache_counts(
    cache: *const DrScrubCache,
    below_builds: *mut u64,
    adjusted_builds: *mut u64,
    reused_renders: *mut u64,
) -> bool {
    if below_builds.is_null() || adjusted_builds.is_null() || reused_renders.is_null() {
        return false;
    }
    let Some(counts) = (unsafe { handle_get(cache, None, |c| Some(c.counts())) }) else {
        return false;
    };
    unsafe {
        *below_builds = counts.below_builds;
        *adjusted_builds = counts.adjusted_builds;
        *reused_renders = counts.reused_renders;
    }
    true
}

/// Frees a scrub cache and its planes; NULL is a no-op.
///
/// # Safety
/// `cache` must be NULL or an unfreed cache no call is using.
#[no_mangle]
pub unsafe extern "C" fn dr_scrub_cache_free(cache: *mut DrScrubCache) {
    unsafe { free_handle(cache) }
}

/// A typed scrub cache over record `idx` of `doc`, holding no planes yet.
/// NULL for a NULL `doc` or `idx` past the records. The cache knows only the
/// index: each render plans from the document it is handed. Free it with
/// `dr_precision_scrub_cache_free`.
///
/// # Safety
/// `doc` must be NULL or a live document for the call.
#[no_mangle]
pub unsafe extern "C" fn dr_precision_scrub_cache_create(
    doc: *const PrecisionDocument,
    idx: usize,
) -> *mut PrecisionScrubCache {
    let Some(document) = (unsafe { doc.as_ref() }) else {
        return ptr::null_mut();
    };
    produce_op(|| PrecisionScrubCache::new(document, idx))
}

/// `dr_precision_doc_render(doc, limit, other_retained_bytes, control,
/// err_out)` through the cache: the same samples, the same errors and the
/// same cancel ("operation cancelled"). It fills the cache's planes (a memo
/// that never changes a result); a NULL `cache` or `doc` answers NULL with
/// err_out set.
///
/// # Safety
/// `cache` must be NULL or a live cache no other call is using; `doc` NULL or
/// a live document; `control` NULL or a live, unused job control; `err_out`
/// NULL or writable.
#[no_mangle]
pub unsafe extern "C" fn dr_precision_scrub_cache_render(
    cache: *mut PrecisionScrubCache,
    doc: *const PrecisionDocument,
    limit: u64,
    other_retained_bytes: u64,
    control: *const DrJobControl,
    err_out: *mut *mut c_char,
) -> *mut PrecisionImage {
    unsafe {
        fallible_op(
            err_out,
            "panic while rendering a typed scrub tick",
            ptr::null_mut(),
            || {
                let cache = cache.as_mut().ok_or("scrub cache is NULL")?;
                let document = doc.as_ref().ok_or("document is NULL")?;
                let control = control.as_ref();
                let _run = control.map(DrJobControl::begin).transpose()?;
                let job = control.map_or(JobContext::NONE, JobContext::new);
                cache.render(document, limit, other_retained_bytes, job)
            },
            boxed,
        )
    }
}

/// The typed cache's counts: planes below the entry built, adjustment target
/// planes built, and renders finished from planes it already held. False
/// with every output untouched for any NULL argument.
///
/// # Safety
/// `cache` must be NULL or a live cache; each output NULL or writable.
#[no_mangle]
pub unsafe extern "C" fn dr_precision_scrub_cache_counts(
    cache: *const PrecisionScrubCache,
    below_builds: *mut u64,
    adjusted_builds: *mut u64,
    reused_renders: *mut u64,
) -> bool {
    if below_builds.is_null() || adjusted_builds.is_null() || reused_renders.is_null() {
        return false;
    }
    let Some(counts) = (unsafe { handle_get(cache, None, |c| Some(c.counts())) }) else {
        return false;
    };
    unsafe {
        *below_builds = counts.below_builds;
        *adjusted_builds = counts.adjusted_builds;
        *reused_renders = counts.reused_renders;
    }
    true
}

/// Frees a typed scrub cache and its planes; NULL is a no-op.
///
/// # Safety
/// `cache` must be NULL or an unfreed cache no call is using.
#[no_mangle]
pub unsafe extern "C" fn dr_precision_scrub_cache_free(cache: *mut PrecisionScrubCache) {
    unsafe { free_handle(cache) }
}
