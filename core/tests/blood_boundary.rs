//! The C boundary between the Rust core and its Blood half (`core/src/blood.rs`,
//! `blood/boundary.blood`): traps, memory after a trap, callbacks, cancellation, threads, and the
//! known compiler faults ("canaries") a new Blood version is checked against.
//!
//! A canary for an OPEN fault asserts the fault: when a Blood upgrade fixes it the test fails,
//! and the workaround it names can go.

#[path = "common/blocks_left.rs"]
mod blocks_left;

#[path = "common/brush_overlay_oracle.rs"]
mod brush_overlay_oracle;

use std::panic::catch_unwind;
use std::sync::{Mutex, PoisonError};

use doctored_core::blood::probe;
use doctored_core::job_control::DrJobControl;

#[repr(C)]
#[derive(Default)]
struct MallocStatistics {
    blocks_in_use: u32,
    size_in_use: usize,
    max_size_in_use: usize,
    size_allocated: usize,
}

extern "C" {
    fn malloc_zone_statistics(zone: *mut std::ffi::c_void, stats: *mut MallocStatistics);
}

/// Held by each test that measures the heap: what the other frees meanwhile would count.
static HEAP: Mutex<()> = Mutex::new(());

/// Bytes in use across every malloc zone of the process.
fn heap_bytes() -> usize {
    let mut stats = MallocStatistics::default();
    // SAFETY: a NULL zone asks for the sum over all zones; `stats` is live.
    unsafe { malloc_zone_statistics(std::ptr::null_mut(), &mut stats) };
    stats.size_in_use
}

fn trap_message(call: impl FnOnce() + std::panic::UnwindSafe) -> String {
    let payload = catch_unwind(call).expect_err("the call traps");
    payload
        .downcast_ref::<String>()
        .cloned()
        .unwrap_or_default()
}

#[test]
fn a_trap_is_a_panic_with_its_message_and_the_next_call_works() {
    let message = trap_message(|| {
        probe::allocate(16, true);
    });
    assert!(message.starts_with("blood trap "), "{message}");
    assert!(message.contains("bounds_check"), "{message}");
    assert_eq!(probe::allocate(16, false), 1);
}

#[test]
fn a_null_with_a_length_is_refused() {
    let (status, code) = probe::null_with_length();
    assert_eq!(status, 0);
    assert_ne!(code, 0);
    assert_eq!(probe::allocate(16, false), 1);
}

/// OPEN (anomalyco/blood issue 950): a trap keeps every buffer the call owned. 32 traps, each
/// while 4 MiB is held, keep 128 MiB. Hence the port's rule, which the next test holds: a kernel
/// borrows its large buffers from the caller.
#[test]
fn canary_a_trap_keeps_what_the_call_owned() {
    const HELD: usize = 4 << 20;
    let _alone = HEAP.lock().unwrap_or_else(PoisonError::into_inner);
    let before = heap_bytes();
    for _ in 0..32 {
        trap_message(|| {
            probe::allocate(HELD as u64, true);
        });
    }
    let grown = heap_bytes().saturating_sub(before);
    assert!(
        grown >= 31 * HELD,
        "fixed upstream: drop the borrowing rule ({grown} bytes)"
    );
}

/// 256 traps in a kernel that borrows 4 MiB: a kept copy each time would hold 1 GiB.
#[test]
fn a_trap_keeps_nothing_of_a_kernel_that_borrows() {
    const SAMPLES: usize = 1 << 20;
    let _alone = HEAP.lock().unwrap_or_else(PoisonError::into_inner);
    let coverage = vec![u16::MAX; SAMPLES];
    let mut out = vec![0u8; SAMPLES * 4 - 4];
    let before = heap_bytes();
    for _ in 0..256 {
        let message = trap_message(std::panic::AssertUnwindSafe(|| {
            // One pixel short, which the kernel's contract refuses.
            probe::overlay(&coverage[..], &[[1, 2, 3]], None, &mut out);
        }));
        assert!(message.starts_with("blood trap "), "{message}");
    }
    let grown = heap_bytes().saturating_sub(before);
    assert!(grown < 400 << 20, "the heap grew by {grown} bytes");
}

#[test]
fn a_kernel_polls_the_hosts_job_control() {
    let samples = vec![3u16; 10_000];
    let control = DrJobControl::default();
    assert_eq!(probe::sum(&samples, &control, 1000), Ok(30_000));
    assert_eq!(control.checkpoints(), 10);
}

/// The worker parks inside the callback, is cancelled there, and Blood returns without a result.
#[test]
fn a_cancel_during_a_callback_ends_the_kernel() {
    let samples = vec![3u16; 10_000];
    let control = DrJobControl::default();
    control.park_at(4);
    let answer = std::thread::scope(|scope| {
        let worker = scope.spawn(|| probe::sum(&samples, &control, 1000));
        let parked = control.wait_parked(std::time::Duration::from_secs(30));
        control.cancel();
        control.release();
        let answer = worker.join().expect("the worker returns");
        assert!(parked, "the worker reached the fourth checkpoint");
        answer
    });
    assert_eq!(answer, Err("operation cancelled".to_string()));
    // The four polls, and the shim's own check that names the error.
    assert_eq!(control.checkpoints(), 5);
}

#[test]
fn a_trap_after_callbacks_leaves_the_control_usable() {
    let control = DrJobControl::default();
    // An empty slice: Blood reads index -1 of its running sums.
    let message = trap_message(std::panic::AssertUnwindSafe(|| {
        let _ = probe::sum(&[], &control, 1);
    }));
    assert!(message.starts_with("blood trap "), "{message}");
    assert_eq!(probe::sum(&[1, 2, 3], &control, 1), Ok(6));
}

#[test]
fn traps_on_many_threads_stay_on_their_own_thread() {
    std::thread::scope(|scope| {
        for worker in 0..8 {
            scope.spawn(move || {
                for _ in 0..200 {
                    if worker % 2 == 0 {
                        let message = trap_message(|| {
                            probe::allocate(64, true);
                        });
                        assert!(message.contains("bounds_check"), "{message}");
                    } else {
                        assert_eq!(probe::allocate(64, false), 1);
                    }
                }
            });
        }
    });
}

/// Every coverage code against every selection byte that matters, then every ink byte at every
/// alpha, against the Rust kernel Blood replaced.
#[test]
fn the_brush_overlay_matches_the_rust_kernel_it_replaced() {
    let coverage: Vec<u16> = (0..=u16::MAX).collect();
    let n = coverage.len();
    let check = |inks: &[[u8; 3]], selection: Option<&[u8]>| {
        let (mut expected, mut actual) = (vec![0u8; n * 4], vec![9u8; n * 4]);
        brush_overlay_oracle::overlay_rgba8_inked(
            &coverage,
            |i| inks[i % inks.len()],
            selection,
            &mut expected,
        );
        probe::overlay(&coverage, inks, selection, &mut actual);
        assert!(
            expected == actual,
            "inks {}, selection {}",
            inks.len(),
            selection.is_some()
        );
    };
    check(&[[255, 128, 1]], None);
    for byte in 0..=255u8 {
        check(&[[byte, 255 - byte, byte / 2]], Some(&vec![byte; n]));
    }
    let varied: Vec<u8> = (0..n).map(|i| (i * 7 + i / 256) as u8).collect();
    let inks: Vec<[u8; 3]> = (0..n)
        .map(|i| [i as u8, (i / 3) as u8, (i / 256) as u8])
        .collect();
    check(&inks, None);
    check(&inks, Some(&varied));

    // Every tail length: the last samples do not fill the kernel's four lanes.
    for length in 0..=9 {
        let (samples, inks, selection) =
            (&coverage[500..500 + length], &inks[..], &varied[..length]);
        for (inks, selection) in [(&inks[..1], None), (inks, None), (inks, Some(selection))] {
            let (mut expected, mut actual) = (vec![0u8; length * 4], vec![9u8; length * 4]);
            brush_overlay_oracle::overlay_rgba8_inked(
                samples,
                |i| inks[i % inks.len()],
                selection,
                &mut expected,
            );
            probe::overlay(samples, inks, selection, &mut actual);
            assert_eq!(expected, actual, "length {length}");
        }
    }
}

/// Fixed in Blood 0.0.26 (anomalyco/blood issue 2786).
#[test]
fn canary_array_slots_hold_their_own_expression() {
    let (w, h, d) = (4.0f32, 8.0f32, 99.9f32);
    let (x, y, z) = (1.0 / w, 1.0 / h, 2.0 / d);
    let expected = [2.0 * x, 0., 0., 0., 2.0 * y, 0., 0., 0., -z * 0.1];
    let actual = probe::array_slots(w, h, d);
    assert_eq!(actual.map(f32::to_bits), expected.map(f32::to_bits));
}

/// OPEN (anomalyco/blood issue 535): an annotated f32 literal is one step off; the suffixed form,
/// which the port writes, is right.
#[test]
fn canary_an_annotated_literal_rounds_wrong_and_a_suffixed_one_right() {
    let (annotated, suffixed) = probe::literals();
    assert_eq!(suffixed, 7.038531e-26f32.to_bits());
    assert_eq!(
        annotated,
        suffixed + 1,
        "fixed upstream: drop the suffix rule"
    );
}

/// OPEN (anomalyco/blood issue 1770): a release build answers false for a signaling NaN beside
/// 0.0, where the second comparison is true. A quiet NaN is right.
#[test]
fn canary_a_signaling_nan_hides_the_second_comparison() {
    let (signaling, quiet) = (f32::from_bits(0x7f80_0001), f32::from_bits(0x7fc0_0000));
    assert!(probe::either_not_positive(quiet, 0.0));
    assert!(
        !probe::either_not_positive(signaling, 0.0),
        "fixed upstream: drop the NaN rule"
    );
}

/// OPEN (Blood 0.0.30): a release build's `max` against a constant answers NaN for a signaling NaN,
/// where a NaN should lose to the number. A quiet NaN is right.
#[test]
fn canary_a_signaling_nan_beats_a_constant() {
    let (signaling, quiet) = (f32::from_bits(0x7f80_0001), f32::from_bits(0x7fc0_0000));
    assert_eq!(probe::max_constant(quiet), 0.5);
    assert!(
        probe::max_constant(signaling).is_nan(),
        "fixed upstream: blood/float.blood can go"
    );
}
