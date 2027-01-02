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
4. Doctored's own formats (ICC, metadata, DRDC, PSD, TIFF) and the `psd` crate; 4b, the codec wrapper (done).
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

Finished with 3q. By family, each batch gated, committed and pushed on its own: all 222 kernel modules
(`KERNEL_MODULES` in `scripts/check_layers.py` at the start) are ported, 203 of them still a Rust adapter and nineteen
(`adjust_bw8`, `vibrance_law`, `feature_points`, `align_distortion_pair`, `sampling_dehaze`,
`stack_moments`, `matting_laplacian`, `matting_samples`, `puppet_cholesky`, `inpaint_exemplar`,
`patchmatch_nnf`, `edge_trace_corridor`, `edge_trace_cost`, `artwork_pair_sweep`, `path_fit`, `style_aa_band`,
`style_noise`, `style_texture` and, since 4.4, `file_info_legacy`) Blood alone.

What the adapters still compute in Rust is what [blood-port.md](blood-port.md), "Decisions in force", leaves there: plans and
buffer sizes, a request's sliders in the kernel's units, the walk of a document's own pixels up to the kernel's reads, and
what goes on around a third-party call.

## Phase 4

The formats' own code: ICC, metadata, PNG and gray, `.doctored`, the `psd` crate, PSD, TIFF, the colour modes' files. Batches 4.1 to 4.19
have shipped, and the last of them, 4.17c, looked through every module for format code and found none left but what is named below. What remains
is the final measurement of time and memory, which closes the phase. The whole core was compared with the all-Rust one: nine test suites with
every document, sentence, plan, reservation and check recorded, and some 140,000 whole files and buffers. Only a layer's id can differ, since a float PSD's report
asks once, not twice, whether an adjustment builds, and each asking takes an id from the process's counter.

## Phase 5, documents

It began as a trial (2027-01-01) on tile storage and the 8-bit document. The trial is over and the owner's verdict of 2027-01-02 is to go on: the rest of
the 8-bit document, then typed and colour-mode documents, which have the tile store alone so far. No batch is held for speed; what may not
change is an algorithm's order of growth. The batches after 5-4b are still to be listed here.

| Batch | What | State |
|---|---|---|
| 5-1 | counted blocks, nurseries, `TilePlane` over them | shipped |
| 5-2 | `LayerRaster` and `GrayRaster` as one handle each: identity, alpha facts, tiled or contiguous | shipped |
| 5-5a | the byte compositor in one walk of records Rust tells, before 5-3, which it does not need | shipped |
| 5-5b | the regional compositor (`doc_regional_*`), what the canvas draws with, by runs of samples | shipped |
| 5-3 | the document's two forms: Blood's block, and the Rust struct as a view of it; reverted if 5-4 is not done | shipped |
| 5-4a | the stack's structural operations whole in Blood: group, ungroup, move, arrange, remove, duplicate | shipped |
| 5-4b | the plain setters, the checks after every edit, and the C getters, from the block | shipped |
| B4 | a styled layer whole in Blood, in a composite and a merge; which entries punch through and to what | shipped |

Decisions in force (rules for the code: `blood/CLAUDE.md`, "Blocks"; the layout and the counts: `core/src/block.rs`):

- Pixels, and later layers and documents, live in counted blocks whose layout both languages know; either side retains, releases and reads
  one in place. Blood's own `Shared` is out: a trap leaks what it holds, one handle is one thread's, and there are 65,514 of them at most.
- What a call makes belongs to its nursery, which the Rust adapter drops however the call ends. This is the answer to
  [#950](https://github.com/anomalyco/blood/issues/950), which now costs a trap small lists and no pixels.
- Counts and memory are Rust's until Phase 7. Before it, Blood needs atomics by address, or a few lines of C.
- The tile pool, the view cache, the memos, the id counters and the working limit stay Rust: Blood has no process-wide state. Phase 6 finds
  them a home.
- A raster is one block over a plane or a picture, and `raster.rs` is both kinds of raster: a layer block takes one through `block.blood`'s
  `hold`, as a plane takes a tile. `Layer`, `Channel` and `SourceAsset` are smaller than they were and are counted at their old sizes.
- A stack is told as one `Entry` a layer, in the stack's own order (`composite_walk.blood`), which a document block can hold as it is. The walk has the
  order of a composite and its pixels; buffers, their budget, derived masks, an adjustment's parameters and a style's planes stay Rust's, asked for
  by the entry or the run of 256 pixels.
- A styled entry is the walk's too (`style_walk.blood`): Rust dresses it (the style's numbers, its effects' planes and inks, the derived mask, a styled adjustment's shape
  and frame) and lends its buffers, until B5 to B7 take those. The whole canvas has one member loop and one order of a style; a region's are `composite_region*`'s, by
  samples, and B5's to join or to keep.
- A region is a walk of its own (`composite_region.blood`) over the tree its admission resolved, told flat, and shares the whole canvas's runs
  (`over_run`, `landed`, `body_run`, `laid_run`, `routed_run`), not its order: the two differ for a few documents, in the original too, and a region keeps its
  own bytes. A run's samples are `Samples`, a step apart; `Window` has none. Plans, budgets, drivers, polls and reports are Rust's.
- A document is a `DocumentView` or a block or both (`doc_block.rs`), each made when first asked for, in a `OnceLock` of its own: of two threads that
  ask at once one makes it. A write drops the block. Names are text blocks; descriptions, packets, styles, sources, a mask's memos, comps and paths are foreign
  blocks around their `Arc`. A name's room stands in the document's block, not the layer's, so that states share the layer. Every plain edit and what is in
  the stack are whole in Blood (`document.blood`, `document_stack.blood`, `document_setters.blood`), and so is what follows every edit (`document_checks.blood`).
- A rule of the stack's depths has one home, `doc_group.blood`, which Rust's readers ask through `doc_group.rs`; whether a file has room for what an edit
  makes has one too, `drdc_capacity.rs`'s walks. A typed document's records have rules of their own (`precision_structure_ops`), as they always had.
- Figures, checkpoints, sharing, "nothing changed" and refusals are the original Rust's. Where a struct a figure counts must change, its old
  size is frozen (`resources::Counted`). Block heads are not counted, as an `Arc`'s was not.

After an edit that is whole in Blood the view is still made, in 344 of the 415 such edits of sixteen drives, first by:

- the resource report the app's history asks for after every edit, 268 times: `resources::document` and `cache_inventory`, and above all the estimate of a
  projection's scratch (`render_scratch::projection_scratch_bytes`, `group_bytes`, `style_knockout::snapshot_pixels`), which walks the stack as a composite does;
- a flat composite (`doc::composited`, `doc_evaluation::transfer`), 63 times, and the style's setter (`set_layer_style`), 13 times.

Behind these come a flat save's losses and sidecar, content boxes (`layer_bounds`), the paint writers, a set's duplicate (`drdc_capacity`), comps' edits,
and the regional walk the canvas draws with.

## What Phases 4 to 7 inherit

`blood-port.md`, "What later phases take", has the per-pixel crossings and the walks of Phase 5 and the two sorts of Phase 7. Beside
them:

- **Phase 4b, the codec crate, is done:** [blood-port-codecs.md](blood-port-codecs.md) has its decisions and what to watch. Every codec is behind it,
  with `image`'s resize, blur, turns and conversions, and nothing of them is ported. The pixel buffers are the core's own (`pixels.rs`), still Rust, their
  turns, flips, crop and paste included. Left in Rust around the codecs: the sinks with their splices, the polled readers, the planes lent to a decoder,
  the order of the flat open's steps (it hands on profiles and packets that are Rust's types), and the bands of the byte blur and of the typed sharpen.
- **Phase 5, the tile pool's files.** `tile_pool` keeps every file, flush, lock and map in Rust. What they need, an exclusive create
  with a mode, a positioned read, an append, the barrier flush and a rename, `std.os` has (tried with 0.0.30).
- **Phase 5, the walks of a layered export** (`psd_export`, `psd_export16`, `psd_export_cmyk`): which records a document becomes, each
  one's blocks, flags and rectangle, and the facts its preflight is told (`psd_export_preflight::Entries`).
- **Phase 5, a layered import's build** (`psd`, `psd_import*`): each layer from its record (an open asks `psd_import_rules`), what the report is
  told of it (`psd_import_report::Importer`), and whether its document holds a `LayerStyle` or an adjustment.
- **Phase 5, a style contribution's landing in the typed sampler** (`style_inside_layer`), one pixel at a time; a byte document's is a plane or a run
  (`composite_style.blood`). And Generative Expand's `65535 − alpha` (`gen_fill`), called from `doc_gen_expand`'s loop.
- **Phase 5, numbers that sit in a walk of a document:** `raw_source_geometry` (`MapPlan`'s checks, taps and work and both maps' pixels, 330 lines),
  `raw_local_effective`'s feathered plane, `pool_skeleton` (DRSK), the charges of a typed clipboard's window, trim and conversion
  (`precision_clipboard*`) and `doc_tiff_pages`' stack of pages.
- **Phase 5, sizes that are fixed:** `resources::Counted` holds what four values took before their fields were laid out for Blood, and
  `indexed_palette::grown` and `blood_host::worded` the room a list and a sentence had, since a document's figures count both.
- **Phase 6, an export's stages:** the request, its refusals, sizes, names and plans (`doc_export*`, `gray_export`, `bitmap_export`,
  `cmyk_export*`, `lab_save`, `export_sharpen`, `contact_sheet`), and the ink a spot channel prints over (`spot_cmyk`).

## Shipped runs

[blood-port-shipped.md](blood-port-shipped.md) has the batches since 4.6; [blood-port.md](blood-port.md) is the settled record of Phase 3 and of 4.1 to 4.6.

## Open, upstream

Each checked again with Blood 0.0.30, and still there.

- A trap keeps the memory the call owned: [anomalyco/blood#950](https://github.com/anomalyco/blood/issues/950).
  Document pixels are in blocks, which a trap frees ("Phase 5, documents").
- Blood refuses `.len()` on a `view` slice field of a struct; `.len` works (`poisson.blood`).
- A release build's `max` or `min` against a constant answers NaN for a signaling NaN; the port calls
  `blood/float.blood`, and `blood_boundary.rs` has the canary.
- Two compiler faults with workarounds:
  [#535](https://github.com/anomalyco/blood/issues/535) and
  [#1770](https://github.com/anomalyco/blood/issues/1770).
- A static archive is refused for a package whose manifest names a library in `libs`
  ([#4051](https://github.com/anomalyco/blood/issues/4051)); `blood/package.blood` names none.
