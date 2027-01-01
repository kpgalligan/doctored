//! A guided pass (`sampling_presence`: Presence's bases and its veil, Smart Sharpen's Reduce Noise, HDR
//! Toning's local adaptation) frees its box sums' rings before it makes the plane it keeps, so its peak
//! is the rings beside the n×16 correction plane and never the kept plane too. Measured under a tracked
//! global allocator; the buffers are Rust's, lent to Blood, so this sees all but a kernel's rows.
#[path = "common/blocks_left.rs"]
mod blocks_left;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use doctored_core::blood::probe_detail::{base_delta, rings_len, veil};
use doctored_core::job_control::DrJobControl;

struct Tracked;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
fn added(bytes: usize) {
    let live = LIVE.fetch_add(bytes, Ordering::Relaxed) + bytes;
    PEAK.fetch_max(live, Ordering::Relaxed);
}
unsafe impl GlobalAlloc for Tracked {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            added(layout.size());
        }
        pointer
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
        unsafe { System.dealloc(pointer, layout) }
    }
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let result = unsafe { System.realloc(pointer, layout, size) };
        if !result.is_null() {
            LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
            added(size);
        }
        result
    }
}
#[global_allocator]
static ALLOCATOR: Tracked = Tracked;

/// The most `pass` held at once beyond what was live before it.
fn peak(pass: impl FnOnce() -> Result<Vec<f32>, String>) -> usize {
    let live = LIVE.load(Ordering::Relaxed);
    PEAK.store(live, Ordering::Relaxed);
    let kept = pass().unwrap();
    assert!(!kept.is_empty());
    PEAK.load(Ordering::Relaxed) - live
}

#[test]
fn a_guided_pass_frees_its_rings_before_its_result() {
    let (size, radius) = ((400, 300), 96);
    let n = 400 * 300;
    let plane: Vec<[f32; 4]> = (0..n)
        .map(|i| [(i % 251) as f32 / 251.0, (i % 83) as f32 / 83.0, 0.5, 1.0])
        .collect();
    let control = DrJobControl::default();
    let (rings, correction, kept) = (rings_len(size, radius) * 8, n * 16, n * 4);
    assert!(rings > kept);
    // Less than half the kept plane is left for everything else.
    let most = rings + correction + kept / 2;
    let base = peak(|| base_delta((&plane, size), radius, 0.05, None, &control));
    assert!(base <= most, "a base held {base} of {most}");
    let veiled = peak(|| veil((&plane, size), [0.9, 0.9, 0.9], radius, &control));
    assert!(veiled <= most, "a veil held {veiled} of {most}");
}
