# Blood port: status

An experiment on the branch `blood-port`: all of Doctored's own Rust (the core and `mcp-proxy`) moves
to Blood, from the inside out. Third-party format libraries stay in Rust behind one wrapper crate.
Nothing from it ships in a release. Rules: `blood/CLAUDE.md`.

## Decisions in force

- Phases 0 to 2 are approved; each ends with a go or no-go from the owner, and the phases after the
  pilot are decided on its results.
- The app, `doctored_core.h` and the `dr_*` functions do not change.
- Pixels match bit for bit. There are no standing exceptions.
- A kernel may take at most 1.25 times the Rust kernel's time.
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

## Open, upstream

- A trap keeps the memory the call owned: [anomalyco/blood#950](https://github.com/anomalyco/blood/issues/950).
  Phase 5 needs an answer, since Blood would then own document pixels.
- Two compiler faults with workarounds:
  [#535](https://github.com/anomalyco/blood/issues/535) and
  [#1770](https://github.com/anomalyco/blood/issues/1770).
