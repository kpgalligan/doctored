# Blood port: status

An experiment on the branch `blood-port`: all of Doctored's own Rust (the core and `mcp-proxy`) moves
to Blood, from the inside out. Third-party format libraries stay in Rust behind one wrapper crate.
Nothing from it ships in a release. Rules: `blood/CLAUDE.md`.

## Decisions in force

- Phases 0 to 2 are approved; each ends with a go or no-go from the owner, and the phases after the
  pilot are decided on its results.
- The app, `doctored_core.h` and the `dr_*` functions do not change.
- Pixels match bit for bit. The one exception: any NaN equals any other. Which NaN an operation on two
  answers is the compiler's choice, Rust's own varies with the optimization level, and no document
  stores one.
- Code is ported as it stands, not rewritten, and there is no speed limit on this branch.
- Each phase is committed and pushed when `make gate` passes.
- `main` is merged in weekly. `publish.yml` does not install Blood, so the branch is never pushed to
  `publish`.

## Phases

0. Prove the boundary (below).
1. Port `mcp-proxy`.
2. Pilot kernels: Blood's pixel buffer types, then `blend.rs`, `adjust_levels.rs` and `poisson.rs`.
   The main decision point.
3. The remaining kernels, by family.
4. Doctored's own formats (ICC, metadata, DRDC, PSD, TIFF) and the `psd` crate; 4b, the codec wrapper.
5. Document state, tile storage first.
6. The exports, jobs and the agent server.
7. The tests, then removal of the Rust core and `mcp-proxy`.

## Phase 0

- The Blood archive links into the core through `core/build.rs`. One live kernel, `brush_overlay`
  (the 8-bit Pencil's overlay), runs in Blood, with the same pixels as the Rust it replaced.
- Built and tested: `make gate`, and the Pencil and brush-dynamics drives on the Release app.
- `core/tests/blood_boundary.rs` holds the boundary: traps, NULLs, threads, callbacks, cancellation.
- Kernel time against Rust on an M-series Mac, 12 million samples, best of 15: one ink 1.00, with a
  selection 1.17, coloured 1.10.

## Phase 1

- `doctored-mcp` is a Blood program (`mcp-proxy/`); the black-box suite that judged the Rust one now
  builds and drives it, unchanged but for its `open` arguments test, now in Blood.
- Against the Rust helper on 124 unusual inputs and broken replies, the answers match except: the
  wording after "is not JSON"; an integer past 64 bits keeps its digits (Rust made it a float); and
  two inputs Rust refused are forwarded, a number past f64's range as written and a lone surrogate
  escape as U+FFFD.
- An environment entry that is not UTF-8 is not passed on to a launched instance.

## Phase 2

- `blend.rs`, `adjust_levels.rs` and `poisson.rs` run in Blood, with the toe Levels shares with Color
  Balance. Rust keeps what the rest of the core reads as Rust: `BlendMode`, the luma constants, the
  JSON of a Levels and `Region`.
- `core/tests/blood_{blend,levels,poisson}.rs` hold each to the Rust it replaced: values, checkpoint
  counts, cancels and errors.
- `blood/pixels.blood` has the pixel types. These three kernels borrow every pixel, so its owned
  `Image` is first used in Phase 3.
- `powf`, `pow`, `exp2` and `cosf` are the system's (`blood/libm.blood`). Blood's own differ from them
  in the last bit.
- Built and tested: `make gate`, and the retouch, spot-heal type and native adjustment drives on the
  Release app.
- Time against Rust on an M-series Mac, best of 9. A kernel that takes the whole buffer keeps pace:
  compositing 1 MP 1.00 to 1.15, a million-unknown heal 1.08. One called for each pixel pays for the
  crossing, about 14 ns: compositing 2.0 to 6.4, Levels 2.1 (16-bit) and 3.5 (8-bit). Those crossings
  go when the loops around them are ported.
- The float and Lab blend variants are Rust still, so a Blood compositing step calls them back for
  each pixel. Phase 3 should port `blend_float.rs` and `lab_blend.rs` first.

## Open, upstream

- A trap keeps the memory the call owned: [anomalyco/blood#950](https://github.com/anomalyco/blood/issues/950).
  Phase 5 needs an answer, since Blood would then own document pixels.
- Blood 0.0.26 refuses `.len()` on a `view` slice field of a struct; `.len` works (`poisson.blood`).
- Two compiler faults with workarounds:
  [#535](https://github.com/anomalyco/blood/issues/535) and
  [#1770](https://github.com/anomalyco/blood/issues/1770).
