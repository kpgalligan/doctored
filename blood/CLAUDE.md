# blood/CLAUDE.md — the Blood half of the core

Applies to everything under `blood/`, the Blood package `doctored`. `core/build.rs` builds it as a
static archive inside `libdoctored_core.a`, so the app's link line does not change. The plan, the
phases and the open items are in `designs/blood-port-status.md`. `make blood-test` checks, lints and
tests it (VM, then release code); `make gate` runs that as `blood-tests`. The compiler is the version
`package.blood` pins, from `$BLOOD`, `~/.blood/bin/blood` or `PATH`.

## Rules

- **Pixels match the Rust kernel bit for bit.** The replaced Rust moves to
  `core/tests/common/<module>_oracle.rs` and a core test compares the two over every input it can
  enumerate. A difference stops the work until the owner decides; no tolerance is added.
- **One live implementation.** The Rust module becomes a thin adapter over the Blood export.
- **The boundary is `core/src/blood.rs` alone.** Exports are `drb_<name>`, take slices and numbers,
  and answer a nonzero status (1 done, 2 cancelled). A trap answers 0, which `blood::status` turns
  into a panic, so the FFI answers "internal error" as for a Rust panic. `boundary.blood` holds the
  probes and the canaries for known compiler faults; the app never calls one.
- **A kernel borrows its large buffers from the caller.** A trap never frees what the Blood call
  owned (anomalyco/blood issue 950).
- **Cancellation** is the host's: a kernel calls `drb_host_checkpoint` with the context it was
  given, at the points the Rust kernel polled, and answers 2 when told to stop.
- **Constants**: an f32 literal takes its `f32` suffix (an annotated one can round wrong, issue 535)
  and an f16 constant is written as raw bits. A comparison that can meet a signaling NaN is not
  joined to another with `||` (issue 1770).
- **Speed**: at most 1.25 times the Rust kernel's time. A plain per-byte loop was 4.8 times. What
  brought it level: `std.simd` lanes built with `from_array`, lengths stated once in `requires`,
  each group read through its own slice, `@overflow(wrap)` on arithmetic proved in range, and an
  option tested outside the loop by passing a constant to an `@inline(always)` helper. Compare
  variants in a small program linked to the archive, not through a core build.
- A compiler upgrade is a batch of its own: change the pin, run the canaries, then `make gate`.
