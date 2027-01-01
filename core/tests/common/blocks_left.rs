//! No test binary may end with a counted block left (`core/src/block.rs`). Every `[[test]]` root mounts this, itself or through
//! `mod common;` (`tests/test_layout.rs` fails on one that does not), and nothing calls it: it arms itself before `main`.
//!
//! The check runs when the process exits, after the last test's thread has ended and whatever its verdict, and turns the exit
//! status into a failure.

extern "C" {
    fn atexit(call: extern "C" fn()) -> i32;
    fn _exit(status: i32) -> !;
}

#[used]
#[link_section = "__DATA,__mod_init_func"]
static ARM: extern "C" fn() = {
    extern "C" fn arm() {
        // SAFETY: registers a function that lives as long as the process.
        unsafe { atexit(look) };
    }
    arm
};

extern "C" fn look() {
    // What a cached view or a content box is known by is a weak handle of a plane or a raster that is gone by now.
    doctored_core::block::probe::forget_keys();
    let mut left = doctored_core::block::live();
    // A worker a test did not join may be about to let go of its last; two seconds is more than any needs.
    for _ in 0..40 {
        if left == (0, 0) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        left = doctored_core::block::live();
    }
    let (blocks, heads) = left;
    if left != (0, 0) {
        eprintln!("blocks left at the end of the process: {blocks}, and {heads} heads (core/src/block.rs)");
        // SAFETY: ends the process with a failure; what was printed is not buffered.
        unsafe { _exit(101) };
    }
}
