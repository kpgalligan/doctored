# Blood port: status

An experiment on the branch `blood-port`: all of Doctored's own Rust (the core and `mcp-proxy`) moves
to Blood, from the inside out. Third-party format libraries stay in Rust behind one wrapper crate.
Nothing from it ships in a release. Rules: `blood/CLAUDE.md`.

## Decisions in force

- Phases 0 to 2 are approved; each ends with a go or no-go from the owner, and the phases after the
  pilot are decided on its results.
- The app, `doctored_core.h` and the `dr_*` functions do not change.
- Pixels match bit for bit, with two exceptions. Any NaN equals any other: which NaN an operation on two
  answers is the compiler's choice, Rust's own varies with the optimization level, and no document
  stores one. And where the input pixel already holds a NaN, a NaN may differ from a number when only the
  NaN's bit pattern decided it; a new case of that is reported to the owner.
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

## Phase 3

By family, each batch gated, committed and pushed on its own: 222 kernel modules
(`KERNEL_MODULES` in `scripts/check_layers.py` at the start), of which 212 are ported (eighteen
of them, `adjust_bw8`, `vibrance_law`, `feature_points`, `align_distortion_pair`, `sampling_dehaze`,
`stack_moments`, `matting_laplacian`, `matting_samples`, `puppet_cholesky`, `inpaint_exemplar`,
`patchmatch_nnf`, `edge_trace_corridor`, `edge_trace_cost`, `artwork_pair_sweep`, `path_fit`, `style_aa_band`,
`style_noise` and `style_texture`, are Blood alone).

- The loops that call these for each pixel are mostly in document modules (`doc.rs`,
  `precision_render.rs`, `style_composite.rs`), so they keep the cost of the crossing until Phase 5.
- Next: the rest of the files (3q): the PSD records, file info, SHA-256 and the tile pool.

## Shipped runs

[blood-port.md](blood-port.md) is the settled record of 3a to 3o: what runs in Blood, what stays Rust and why, what later
phases take, and the times. Since:

- 3p, image files: `png_declared`, `png_rows8`, `png_rows8_read`, `flat_png`, `tiff_directory`, `tiff_layer_block`,
  `tiff_layers`, `tiff_pages`, `tiff_spot_samples`, `exr_float`, `radiance_hdr`, `bitmap_codec`, `jxl_encode`. With them, what
  they call: `tiff_view`'s header, directory and data range, `gray_io`'s chunk walk, `psd_spot_records`' polarity.
  - Still Rust in them: the codecs and what is asked of them (all of `exr_float` but its count of non-finite samples; all of
    `jxl_encode` but its alpha test and its three channels), the row loops around the PNG compressors, streams, sinks, tiles
    and files, the sentences, the ICC tags and names of a declared profile, a Radiance line's eight numbers as text, and a
    Gray profile's check, made after Blood has read the rest of a header. `ByteOrder`'s and `Tiff`'s reads of one number stay in
    both languages, as `from_be_bytes` is.
  - None ran on more than one thread. No difference from Rust is excused.
  - For later batches: a parser takes `read(offset, length)`, over a file (`source.find_span`, `blood_host::reading`) or bytes in memory
    (`source.held_span`); `source.span` is a stored payload's read, which may refuse; `tiff_directory.u16_of`, `u32_of` and
    `u64_of` read a number in either order. `psd_spot_records::stored` crosses once a sample from `psd_spot`: 3q can give it runs.
  - Tested: `core/tests/blood_{tiff,png,image}_files.rs` in `suite_blood_2` (about 1.4 million spoilt files, small files cut
    at every length, each limit from both sides, the reads made, and written files whole), `make gate`, and on the Release
    app the TIFF pages, layered TIFF note, spot channel, export (depth, workspace, production), save interruption, mode loss,
    CMYK export, batch, 9D, HDR merge, duplicate, Indexed, Bitmap, Grayscale and Lab drives (Lab without its fixture checks).
    PSD exchange (AUTHORED), Duotone, 11D, v1 formats and 11F (F36, F46; its other gates pass, F43 needs a photo) each fail at
    a check the all-Rust app fails too. The CMYK files drive did not run (its take was absent), and no decoder here reads a
    JPEG XL file, so its bytes are the parity test's to hold.
  - Time against Rust, best of 9 on 1.5 megapixels: the row filters 15 (24 ms), so an 8-bit PNG 5 (29 ms); a TIFF's first directory 2.8
    (1.4 µs), a 1-bit plane's flip 1.7, a spot plane written 1.5 and read 0.8, JPEG XL 1.4, the count 1.2, the layer scan and
    a chain of pages 1.2, a Radiance header 1.0.

## Open, upstream

- A trap keeps the memory the call owned: [anomalyco/blood#950](https://github.com/anomalyco/blood/issues/950).
  Phase 5 needs an answer, since Blood would then own document pixels.
- Blood 0.0.26 refuses `.len()` on a `view` slice field of a struct; `.len` works (`poisson.blood`).
- A release build's `max` or `min` against a constant answers NaN for a signaling NaN; the port calls
  `blood/float.blood`, and `blood_boundary.rs` has the canary.
- Two compiler faults with workarounds:
  [#535](https://github.com/anomalyco/blood/issues/535) and
  [#1770](https://github.com/anomalyco/blood/issues/1770).
