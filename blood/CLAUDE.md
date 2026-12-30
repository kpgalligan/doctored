# blood/CLAUDE.md — the Blood half of the core

Applies to everything under `blood/`, the Blood package `doctored`. `core/build.rs` builds it as a
static archive inside `libdoctored_core.a`, so the app's link line does not change. The plan, the
phases and the open items are in `designs/blood-port-status.md`. `make blood-test` checks, lints and
tests it (the VM, or native code for a test that calls an extern service; then release code);
`make gate` runs that as `blood-tests`. The compiler is the version `package.blood` pins, from
`$BLOOD`, `~/.blood/bin/blood` or `PATH`.

## Rules

- **Pixels match the Rust kernel bit for bit.** The replaced Rust moves to
  `core/tests/common/<module>_oracle.rs` (`<module>_replaced_oracle.rs` where an independent oracle
  already has that name; never write over one) and a core test compares the two over every input it can
  enumerate. A difference stops the work until the owner decides; no tolerance is added. Decided:
  any NaN equals any other NaN; every number, zeros' signs included, matches.
- **One live implementation.** The Rust module becomes a thin adapter over the Blood export.
- **The boundary is `core/src/blood.rs` alone.** Exports are `drb_<name>`, take slices and numbers,
  and answer a nonzero status (1 done, 2 cancelled, more where a kernel has its own refusals); a
  result goes out through a `mut` argument. Rust declares one as a line of the `exports!` table. A
  trap answers 0, which `blood::status` turns into a panic, so the FFI answers "internal error" as
  for a Rust panic. `boundary.blood` holds the probes and the canaries for known compiler faults;
  the app never calls one.
- **A kernel borrows its large buffers from the caller.** A trap never frees what the Blood call
  owned (anomalyco/blood issue 950). Working memory the Rust kernel allocated (`poisson`'s grids) is
  allocated in Blood the same way. Pixels are `[[f32; 4]]` and the like (`pixels.blood`, with the
  owned `Image`); a struct both sides hold is `@repr(C)` here and `#[repr(C)]` there.
- **Cancellation** is the host's: a kernel checks its `doctored.job.JobContext` at the points the
  Rust kernel polled, and answers 2 when told to stop. The core tests compare the poll counts.
- **Floats as Rust has them** (`float.blood`): `rem_euclid32`, `total_order32`, and a float `sum()`
  starts from −0.
- **Powers, exponentials and trigonometry are the system's** (`libm.blood`), the functions Rust
  calls: Blood's `std` rounds some results the other way. rustc turns `2f64.powf(y)` into `exp2(y)`,
  and `sin_cos`, or a `sin` beside a `cos` of the same value, into one call (`Libm.sin_cos`) whose
  sine is not always `sin`'s.
- **A function as an argument crosses as a code** Blood looks up (`blend_exports.blood`'s `kind_from`),
  never as a pointer, so a kernel runs whole on one side. A caller's closure that reads pixels stays in
  Rust, and what it reads crosses a row at a time (`retouch_brush`). Port what a kernel calls before it.
- **A document's reader stays in Rust.** A kernel that reads layers through a closure is cut at its reads:
  Blood says where to read, Rust fills a buffer (an absent sample as NaN where the kernel then refuses it
  the same way), Blood goes on (`align_distortion_match`).
- **A number an answer hides gets an export for its test.** A search settles before its objective's last
  bits do, and a distance that is only compared never shows them, so the test reads them directly
  (`drb_vignette_objective`, `drb_feature_distance`).
- **A module's `//!` doc stays with the Rust module** while that exists; item docs and the comments in
  the code move to Blood. A Rust module only Blood would call is removed, its doc moving too, with
  its lines in `core/MODULES.md` and `KERNEL_MODULES`.
- **Constants**: an f32 literal takes its `f32` suffix (an annotated one can round wrong, issue 535)
  and an f16 constant is written as raw bits. A comparison that can meet a signaling NaN is not
  joined to another with `||` (issue 1770). The smaller or larger of two floats is
  `doctored.float.min32` and its siblings, never `std`'s.
- **Port, do not rewrite.** A module keeps the Rust's structure, names, order of operations and
  comments wherever Blood can express them; only what the language lacks (`dyn`, stored closures,
  type aliases) changes shape. There is no speed limit on this branch: a slower port is noted in the
  status doc, not tuned. (`brush_overlay` was tuned before this rule and stays as it is.)
- A compiler upgrade is a batch of its own: change the pin, run the canaries, then `make gate`.
