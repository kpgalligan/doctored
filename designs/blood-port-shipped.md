# Blood port: shipped runs

The settled record of the batches since 4.6; [blood-port-status.md](blood-port-status.md) has the plan, the decisions in force and what is open,
and [blood-port.md](blood-port.md) the record of Phase 3 and of 4.1 to 4.6. Rules: `blood/CLAUDE.md`.

- 4.7, the native file's writer: `drdc` (the words' order and every record), `drdc_save_plan`, `doc_guide`'s sanitizers; both ways the
  tables `EVAL`, `MOUT`, `LLBL`, `LIDS`, `LBKG`, `LREF`, `SPOT`, `CSMP`, `RSPR`, `RSPJ`; as written, what frames `LCMP`, `GVAR`, `PATH`, `WARP`.
  - Still Rust: the walk of a document, what decides a word with no table (it reads a `LayerStyle` or `serde_json`'s tree), the JSON, planes
    and sinks. For 4.8: the readers of the last four, and `drdc.WORDS` for the chain of words. Five sentences of a count past 32 bits are gone.
  - Tested: `core/tests/blood_drdc_{tables,layout}.rs` (400,000 tables read, 300,000 plans, every pair of words). All that nine suites write
    and read (4,037 writes, 454,000 stopped ones) is the same as the commit before's; so is a 45-megapixel save's memory. 63 drives of the
    Release app pass, but for checks the all-Rust app fails: 11F (F36, F46), Duotone (the Bitmap sentence), 12F-1b (e3, e7), Stroke (rgb8 S1).

- 4.8, the native file's reader: `drdc_read` (the words, each record), `drdc_reopen_plan`, the readers of `LCMP`, `GVAR`, `PATH`, `WARP`; what
  they ask: a word's two-way check (`native_words`, both depths'), `warp`'s rules and bounds, a mask's numbers, a stack's structure. The
  counts stay.
  - Still Rust: what a word with no table claims (a `LayerStyle`, `serde_json`'s tree), the JSON, binding comps, PNG, layers; `warp`'s
    inverse, a pixel at a time.
  - Tested: `core/tests/blood_drdc_{read,readers}.rs`, now in `suite_blood_5`. Beside the commit before, over 165 files with every version and word: cut at EVERY
    length (1.8 million cuts), all but two shrunk once open at each too. Sampled: 336,000 chains of words, 994,000 random spoilings; in the
    159 up to 15 KB each byte made 6 values, in the 152 up to 6 KB the u32 at each byte 28. 12.4 million cases: the same documents, plans,
    sentences and reads, no trap. Peak memory as Rust's. What nine suites write and read is the same too, and 60 of 64 drives pass;
    Duotone, 12F-1b, 11F and Stroke fail where the all-Rust app does. No difference is excused.

- 4.9, the `psd` crate: `psd_layer_records` replaces it, and it is a dev-dependency now, the oracle. Of its 4,000 lines the core used one
  call, over `GroupRecords::metadata_psd`'s view: the header's depth and mode, and the layers' and groups' names, flags, blends and nesting.
  Its composite, pixels, flattening and image resources were never asked for, so they are not ported.
  - Every panic of the crate was caught as one sentence; the port refuses with it, in the same order among the crate's own errors.
  - Tested: `core/tests/blood_psd_layers.rs` in `suite_blood_4`: every PSD, PSB and layered TIFF fixture, files of every mode, channel id,
    compression, divider order and UTF-16 unit, cut at every length, each length and count at its edges, and about 450,000 spoilt. The
    reports and opens of 246 fixtures and 72,000 spoilings of them are the same as the commit before. No difference is excused.

- 4.10, the PSD containers: `psd_descriptor`, `psd_comp_records` whole, over the blend ids of `psd_blend_ids`; `psd_container`, `psd_zip`,
  `psd_layer_pixels`, `psd_raster_masks`, `psd_samplers`, `psd_locks`, `psd_feature_markers`, `psd_framing`'s limits. The counts stay.
  - Still Rust: inflate, deflate, planes' memory, profiles, layers. In both languages until their readers move: the descriptor tree, the
    blend ids, `MAX_PSD_CHANNELS`.
  - Tested: `core/tests/blood_psd_{descriptors,containers,planes}.rs` in `suite_blood_4`: every cut, each length, count and cap at its
    edges, 2 million spoilings. 250 whole files and 72,000 spoilings report, open and save as the commit before; 17 native saves of
    layer comps differ in layer ids alone, a counter's. No difference is excused.
  - Peak memory: as Rust's at 24 megapixels. A style library (`.asl`) crafted to be all items takes twice Rust's while its tree crosses,
    which 4.12 removes. No charge covers it: an `.asl` has a 64 MiB cap and no plan. A PSD's charge, 8 times its metadata, comes after its
    descriptors are read and was under the Rust tree's 8 to 12 times already.

- 4.12, the PSD styles: `psd_layer_effects`, `_fx`, `psd_contour` (Rust's file gone), `psd_patterns`, `psd_pattern_fill`, `psd_gradient_fill`,
  `psd_fill_layer`, `asl`, `asl_write`. The counts stay.
  - Still Rust: the style, fill and library JSON with its parser (`style_json*`), a colour through a document's profile, the tiles, a
    fill's description and render, and sentences of titles or floats. The Rust descriptor tree is left for 4.11 and 4.13.
  - Tested: `core/tests/blood_{psd_styles,psd_fills,asl}.rs` in `suite_blood_4`: every effect, blend, contour, gradient, pattern and fill
    in every colour mode, whole, odd, cut anywhere, every byte of small ones spoilt, 700,000 spoilings more; 49,000 styles, fills,
    patterns and libraries written byte for byte and read back. Whole files: as 4.10's, over 246 fixtures. No difference is excused.
  - Peak memory: a library crafted to be all items takes Rust's or less (515 MB of 40 MB, where 4.10 took 979).

- 4.11, the PSD adjustments: `psd_adjustment` and its halves `_cmyk`, `_extra`, `_grdm`, `_mixr` (their Rust files gone), with what they call:
  a colour's spelling (`style_names`), `lab_to_srgb8`. The counts stay.
  - Blood reads an op's `params` in the host's tree, and tells those it builds (`json_value`). Still Rust: the kinds' names, the meta's text, the
    parsers with the last word on a range (so `adjust_parse` and `parse_map` are in both), a photo filter's colour through a profile.
  - Tested: `core/tests/blood_psd_adjustments.rs` in `suite_blood_3`: every record of the fixtures; of each kind 20,000 whole, 40 cut at every
    length, four with every byte at every value, 30,000 spoilt; every value of each word of eight kinds; 360,000 layers written and read
    back. Whole files: 6,000 made of random records, 270 others, 1,900 spoilt, as 4.8's. No difference is excused.
  - Peak memory: as Rust's for a crafted 40 MB record and for a crafted 16 MB meta (a huge curve 467 MB for 453: the body is handed over whole).

- 4.13, the PSD records: `psd_group_records` (the walk, the metadata view), `psd_comps`, `psd_comp_limits`' weights, `psd_paths`, `psd_spot`,
  `psd_record_notes`, `psd_background`, `psd_vector_mask_bake`. The Rust descriptor tree is gone. The counts stay.
  - Blood words every sentence. Still Rust: a note's bullets, joined where the names are; the record codes (`serde_json`); what compares or
    parses a `LayerStyle`; every walk of a document, so `psd_typed_exchange` whole.
  - Tested: `core/tests/blood_psd_{groups,comps,paths,spots,notes}.rs` in the new `suite_blood_6`: every limit from both sides, every cut,
    each byte of small ones, 800,000 spoilings, every record written. Whole files: 246 fixtures and 49,000 spoilings as the commit before,
    ids too. No difference is excused.
  - Peak memory: crafted files at the caps (40 MB of comps, 64 MB of names, 3 million paths, 40 million channel names) as Rust's or less.

- 4.14, PSD writing: `psd_export_encode` (PackBits, records, resources, the files' framing), the planes and mattes of every mode and depth,
  `psd_export_preflight` (costs, refusals, every sentence), the save plans, Gray's own form, the blend keys' second table, `truncated_name`
  and the spot resources.
  - Still Rust: the record walks, renders and stamps, `LayerStyle`, the report's JSON, a colour through a profile, the save.
  - Tested: `core/tests/blood_psd_export_{encode,planes,preflight}.rs` in the new `suite_blood_8`: every short row, each limit from both
    sides, 250,000 files, 1.3 million reports. Whole files: 1,800 generated documents in twelve modes, 246 fixtures and 5,900 spoilings
    as the commit before. 32 drives; four fail where the all-Rust app does (PSD exchange, gradient fill, 11F's F36, Duotone).
    No difference is excused.
  - Peak memory: as Rust's in every mode; with one name of 90 MB, less.

- 4.18, the typed native file, writing: `precision_native_write` (`WORDS`, every record), `precision_native_plan`, and both ways the tables
  `LBLD`, `LBIF`, `LCLP`, `LOPN`, `LGDE`, `LGLT`, `LLNK`, `LSTY`, `CHPR`, `ADSC`, `CMYK`, `GRAY`, `LAB `, `DUOT`, `INDX`, `BTMP`, `FLOT`, with
  `native_modes`. The counts stay.
  - Still Rust: what a word with no table claims (so `levels_native`, `noise_native` and their like have no Blood half), JSON, planes and
    walks. 4.19 has `precision_native_read` alone. The refusal of an index past 32 bits is gone.
  - Tested: `core/tests/blood_typed_{tables,layout,plan}.rs` in `suite_blood_5`: 340,000 tables written, 2.6 million read, every pair of
    words, 3 million plans. Beside the commit before: 39,000 documents made of all that nine suites write, in every mode and depth, with
    40 features alone, in pairs and together, each read back; 1.3 million stopped saves, 77,000 plans. No difference is excused.
  - Peak memory: as Rust's for saves and opens of 24 to 100 megapixels and of 1,024 records at their caps. 62 drives of
    the Release app pass; Duotone, 12F-1b, 11F and Stroke fail where the all-Rust app does.

- 4.15, PSD reading: `psd`'s tree and blend keys; of `psd_import` and its modes' files which records an open keeps, the blend and Blend If rules,
  the plans, the 32-bit and Lab planes and composites, every sentence; `float_document::sanitize`, the documents' blend lists.
  - Still Rust: each layer's build, whether a document holds a style or an adjustment, `gray_meta`, profiles, renders, the order of the
    admissions, the report's JSON, `fingerprint`, the 32-bit repair warnings (`retained_bytes` counts a text's room).
  - Tested: `core/tests/blood_psd_import{,_report}.rs` in `suite_blood_8`. Whole files, as the commit before: 23,000 generated in every mode and
    depth, 246 fixtures, 25,000 spoilings. No difference is excused. 26 drives pass; four fail
    where the all-Rust app does (PSD exchange, gradient fill, Duotone, 11F's F36 and F46).
  - Peak memory: as Rust's in every mode and at the caps; a Duotone's report less.

- 4.19, the typed native file, reading: `precision_native_read` (the words, the head, records, channels) and `precision_native_attach` (what
  a table may give a record, what the words claim, the sums). The counts stay.
  - Still Rust: the tables' order, `LayerStyle`, JSON, profiles, layers, planes. A source bound to a record that is declared and not there
    panics in both, as before.
  - Tested: `core/tests/blood_typed_read.rs` in the new `suite_blood_7`. Whole files beside the commit before: 48,900 of every mode saved and
    read back, 5.6 million cuts, 5.3 million chains of words, 350,000 stopped, limited or shrunk, 107,000 spoilt, and what nine suites
    read. No difference is excused.
  - Peak memory: as Rust's in every mode and at the caps; 1,024 records take 0.35 MB more.

- 4.16, TIFF layers, paths and spots, Gray's edits: `tiff_layers_order`, `tiff_layers_write`, `tiff_paths`, `tiff_spot`, `gray_profile`,
  `gray_export`. The counts stay.
  - Still Rust: documents, profiles, the `tiff` decoder, the deflate of a 32-bit plane, a Gray edit's JSON, files, and the three
    sentences whose room a document counts.
  - Tested: `core/tests/blood_tiff_{layers,writing,records}.rs`, `blood_gray_edits.rs` in the new `suite_blood_10`: every block kind, mode,
    depth and order, 200,000 cuts, 1.7 million spoilings, 260,000 writes, every refusal and its order. Whole files, as the commit before:
    39,000 generated, 1,100 documents in twelve modes with their saves, exports and Gray edits, 246 fixtures, 23,000 spoilings. No difference is
    excused. 26 drives pass; CMYK geometry, 12F-1b, Duotone, 11F (F36, F46) and PSD exchange fail where the all-Rust app does.
  - Peak memory: as Rust's for saves, flat opens and Gray's edits; a little-endian layered open less.

- 4.17b, the last PSD files and small formats: `indexed_psd`, `bitmap_psd`, `adjust_lut` (its lookup too) with `cube_file` and `base64`,
  `adjustment_preset_file`, `cmyk_preset_file`, `hdr_toning_preset_file`, `heif_container`, `zip_store`, `raw_local_mask`, `raw_local_remap`. The counts stay.
  - Still Rust: documents, profiles, deflate, CRC-32, JSON, files, a name's Unicode lower case, an f32's shortest decimal, the walks through a map.
  - Tested: `core/tests/blood_{one_plane_psd,cube_files,small_files,local_masks}.rs` in `suite_blood_10`. Whole files, as the all-Rust core: 1,200
    one-plane PSDs, 570 fixtures, 600 looks, 750 bundles. No difference is excused.
  - An Indexed PSD's palette holds no spare room: since 3o a document counted up to 762 bytes too many.
  - Peak memory: as Rust's at the caps. 16 drives pass; PSD exchange and HDR Toning fail where the all-Rust app does.

- 4.17a, the modes' files and clipboards: `indexed_{io,tiff,encode,act,export}`, `bitmap_io`, `lab_tiff_read`, `cmyk_{tiff_read,source,jpeg,io}`,
  `duotone_{ado,files}`, `float_io`, `host_pixels`, RZCB v4 to v6.
  - Still Rust: documents, profiles, pastes, codecs with their refusals, JSON, sentences a document keeps.
  - Tested: `suite_blood_9`. Whole files, as the commit before: 60,000, 27,000 host buffers, 90 documents in every mode. No difference is
    excused. 31 drives pass; CMYK geometry, Duotone, 11D, v1 formats, HDR Toning, 11F (F36, F46), 12G (g23) fail where the all-Rust
    app does.
  - Peak memory: as Rust's or less. 4.19's large Lab open, not measured then, is level.

- 4.17c, the close: what format code was left (`raw_local_coverage`, `develop_filter_masks`, `open_profile`, `dr_image`, the flat-file scans,
  `cmyk_export_ink`, `selection_paint`, the HDR exports' codes, an export's preview). Still Rust, by phase: `blood-port-status.md`.
  - Against the all-Rust core: the nine suites' records, 120,000 whole files, 24,000 host buffers, 1,600 documents in every mode, 35,000 exports,
    450,000 clipboards. Fixed: four values' counted size, the room of palettes, hue tables and kept sentences. Left: layer ids (a float
    PSD's report asks once if an adjustment builds). No pixel, file or figure is excused.
  - Tested: `core/tests/blood_{flat_files,local_shapes,kept_room}.rs` in `suite_blood_10`, `blood_float_host.rs`.
  - 27 drives pass. PSD exchange (AUTHORED) and phase 2 fail where the all-Rust app does; two RAW local drives lack their camera files.

- Blood 0.0.30 (from 0.0.28): the pins alone; no source changed. Every fault the port works around is still there (`blood-port-status.md`).
  - Tested: all 902 parity tests, and against the commit before, nine suites' records one test at a time, whole files, documents in every
    mode, clipboards and exports; what the port takes from `std` (number parsing and formatting, case, rounding, order, a list's room); the
    crafted files' peak memory. No difference.
  - File calls Phase 5's tile pool needs are in `std.os`, tried in both versions: `open_bytes` with flags and a mode, `Fd.pread`, `O_APPEND`,
    `sync_as(fd, .Ordered)` (the barrier flush), `rename_bytes`.

- 4b-1, the codec crate (`codecs/`, [blood-port-codecs.md](blood-port-codecs.md)): `miniz_oxide`, `fdeflate`, `crc32fast`, `gif`, `zune-jpeg` and
  `zune-jpegxl` are behind its C interface. Blood calls it for a PSD's ZIP planes, the pool's and a bundle's inflate, a PNG's deflated XMP,
  profile and IHDR; `core/src/codecs.rs` is Rust's one way to it. The counts stay.
  - Tested: `core/tests/blood_codecs.rs` in the new `suite_blood_12`, each library called directly beside the crate. Whole files, as the commit
    before: 14,000 with spoilings, 1,500 documents saved, pooled and rebuilt, 600 bundles, 69,000 small streams, 20 MP ones. No
    difference is excused.
  - Peak memory: as before, but that a JPEG decoder's 29 KB are on the heap, not the stack.
  - Found, in the all-Rust core as well, and since fixed from `main` (below): an 8-bit PNG stored uncompressed had a wrong IDAT length when its filtered rows come to a
    multiple of 65,535 bytes (64 × 255 RGBA), since fdeflate's `compressed_size` leaves out a last full block. Such a document did not reopen.
- 4b-2, the core's own pixel buffers (`core/src/pixels.rs`): `RgbaImage`, `GrayImage`, `Rgba`, `Luma`, whole turns, flips, crop and paste,
  `Orientation` and `FilterType` in place of the `image` crate's, whose resize, blur and codecs read them where they lie.
  Rust; the counts stay. A buffer takes 32 bytes where `image`'s took 40, and is counted at 40.
  - Tested: `core/tests/blood_pixels.rs`, each method, panic and room against `image`'s. As the commit before and the all-Rust core:
    nine suites' records, whole files, documents in every mode, and 1,350 random stacks turned, cropped, resized, filtered, saved and
    exported. No difference; a 24 MP picture's peak memory is the same in 23 operations.
  - Drives: 34 pass; PSD exchange (AUTHORED) and 12F-1b (e3, e7) fail as the all-Rust app does; 8C lacks its camera files.
- **The fix of a stored PNG's length, from `main` (465422bf).** The recognition of the damage, the mending of a flat PNG, the
  stored size and the step through full blocks are `blood/png_rows8_read.blood` and `precision_png.blood`; the rows' read came
  with 4b-3. Tested: `blood_png_stored.rs`, `stored_png_length.rs`; 4,000 random documents and flat PNGs
  as the commit before.
- 5-1, counted blocks (`block.rs`, `block.blood`) and nurseries; `tile_store`'s operations over them, one body for the six sample types.
  The pool's memo and the view cache know a tile and a plane by weak blocks. 24 bytes a plane, 8 a tile; no caller changed.
  - Still Rust: counts and memory, and what lends samples in place (`row_segments`, `sample_at`, `tile`).
  - Tested: `blood_tile_store.rs` (the old store, every edge, rect and cancel), `blood_blocks.rs`, `block_faults.rs` (each trap, refusal and
    cancel), also under Thread- and AddressSanitizer; no binary ends with a block. Nine suites and 97,000 whole files and buffers against
    the original Rust: figures, plans and checks the same.
  - Peak memory of 24 MP 8- and 16-bit and 100 MP Indexed open, edit, undo, save: within 0.1 %.
  - Slower: a call is 0.03 µs more, minting an index of 384 tiles 5 µs. Comparing is 3 to 20 times as fast (`memcmp`).

- 4b-4, reading a TIFF behind the codec crate (`codecs/src/tiff.rs`, `source.rs`): every open of one but the flat open's (`image`, 4b-7). The
  tags of a CMYK layout, a float TIFF, a gray one and a 16-bit one are asked from Blood, with the sentences about them. The counts stay.
  - Tested: `core/tests/blood_codec_tiff.rs`, each answer against `tiff`'s own over 15,744 forms, cuts, spoilings, limits, and readers that
    stop or panic. Whole opens as the commit before and, most of them, as the all-Rust core: 20,000 forms and fixtures, 360,000 cut or
    with a byte spoilt, 85,000 spoilt at random, a cancel at each checkpoint, limits. No difference.
  - Peak memory of 20 MP opens in each mode: as before, and 520 bytes of decoder on the heap.
  - Found and left: many a planar RGB TIFF in tiles panics in the library inside the flat open (an internal error).

- 4b-3, PNG both ways behind the codec crate (`codecs/src/png.rs`, `picture.rs`), but for the flat open and save (4b-7). `png` has left the
  core's dependencies. The steps of a native plane's decode, a short IDAT's stored rows and the check of an embedded 8-bit source are
  Blood's, which asks the decoder itself. The counts stay.
  - Tested: `blood_codec_png.rs`, `blood_png_rows8.rs`, against `png` and `image` called directly. Whole runs as the commit before and,
    most of them, as the all-Rust core: 1,500 forms and fixtures, 208,000 cut or with a byte spoilt, 122,000 spoilt at random, 100,000
    native files with a PNG replaced, every export, cancels, limits. No difference.
  - Peak memory: as before, and about 1 KB of decoder on the heap.

- 5-2, rasters (`raster.rs`, `raster.blood`): `LayerRaster` and `GrayRaster` are one generic handle of 8 bytes (they were 40 and 32) over a plane
  or, for a picture in one piece, a foreign block that lends Blood its samples. Identity, keys and alpha facts are the block's.
  - Still Rust: what lends samples in place, the view cache, a contiguous write's copy, the alpha facts' one-time cell.
  - Tested: `blood_raster.rs` (the old two, both forms), `blood_raster_blocks.rs`, 14 more operations in `block_faults.rs`, both sanitizers.
    Nine suites and 97,000 whole files and buffers as the original Rust's, but for layer ids.
  - Peak memory of 24 MP, tiled and contiguous, edited, flattened, exported, saved: within 0.1 %.
  - Slower: adopting a picture 0.09 µs for 0.01. Reads as 5-1's.

- 4b-5, writing a TIFF behind the codec crate (`codecs/src/tiff_write.rs`): every flat TIFF and the packet a TIFF's EXIF is relocated to. The
  fields, their order, the strips and the sentences are Blood's, which calls the writer. `tiff` has left the core's dependencies.
  - Still Rust: the sink, the halves' buffer, and the spot planes laid into a strip when Blood asks for one.
  - Tested: `blood_codec_tiff_write.rs`, `blood_tiff_write.rs`, against `tiff` and the old writers: each write, seek and sentence, sinks
    that fail for good or once at any call, 4 GiB, 400,000 EXIF blobs. 41,000 whole saves and exports, with
    cancels, as the commit before and the all-Rust core; 400,000 cut or spoilt TIFFs as the commit before, a sixth also as that core.
  - Peak memory of 12 MP saves in each mode: level; 8 MB less with 25 MB of packets. 368 bytes of encoder on the heap.

- 5-5a, the byte compositor (`composite_walk`, `composite_layer`, `composite_style`.blood): one call walks a stack, its groups, clip runs, masks, adjustments,
  styles, and the encode. An adjustment's export takes a run of colours.
  - Still Rust: buffers and budget, derived masks, a guide's backdrop, a style's planes, `BandBackdrop`; a gradient's or a pattern's ink is told a run at a time.
  - Tested: `blood_compositor.rs` (the old walk: numbers, bytes, cancels, budgets), `block_faults.rs`; 2.3 million random documents, and nine suites, as the
    original Rust's. 24 MP peaks as before.
  - Time of a flatten by the original's (busy Mac): 0.5 to 1.3, where it was 3 to 9; Hue/Saturation 1.4 (`float.min32`) and a
    Classic Gradient Map 1.6 to 1.9 (its closures). `scripts/compositor_bench.py`.
  - Found: the region render differs from the whole canvas for a few routed styles in ten thousand, in the original too.
- 5-5b, the byte regional compositor (`composite_region`, `composite_region_style`.blood): a resolved tree is told as flat records, and a run of samples a
  divisor apart goes through it whole, staged cursors too. `doc_regional_run` and every byte sample body are gone.
  - Still Rust: plans, budgets, polls, reports, the tree, held planes. Asked by the run: an adjustment, an effect's planes.
  - Tested: `blood_region.rs` (the old sampler, number by number; whole canvases), `block_faults.rs`; 1.2 million random documents, and nine suites, as the
    original Rust's. 24 MP peaks as before.
  - Time by the original's (busy Mac, 2000 x 1300 of 24 MP, 1:1 to 1:8): 0.4 to 1.3, where it was 2 to 9; Hue/Saturation 1.5, a Classic Gradient Map 1.5 to 2
    (5-5a's causes). `compositor_bench.py --views`.
  - Found: a whole canvas takes a Background out of its clipped run when the run is a group's; a region does not.

- 4b-6, OpenEXR, Radiance and half floats (`codecs/src/{exr,radiance}.rs`, `codecs_float.rs`, `exr_float.blood`, `radiance_hdr.blood`): Blood picks the part,
  plans, words the refusals and calls the codec; pixels cross as runs of a row. Halves are Blood's. `exr` and `half` have left the core's dependencies.
  - Still Rust: the planes, the sink, `PRIMARIES=`'s eight numbers as text, the sentences that quote a Radiance header.
  - Tested: `blood_codec_float.rs` against the Rust that called the libraries, by sample, sentence, write and seek; 225,000 spoilt files and every byte of 23;
    all 2^32 floats to halves; 19,500 whole opens out of 62,000 tried, with exports, previews and cancels as the commit before and the all-Rust core.
  - 24 MP peaks level; a Radiance open or export 288 MB less (no second plane).

- 5-3, the document's two forms (`doc_block*.rs`, `document.blood`): `DrDocument` is its block, its `DocumentView` or both. Names and opacity are whole in Blood;
  everything else reads and writes the view, unchanged.
  - Still Rust: what is shared (descriptions, packets, styles, sources, memos, comps, paths, profile), as foreign blocks that know their type.
  - Tested: `blood_document.rs` (each field at odd values, 227 planted faults), `block_faults.rs`. The suite with every read through a block (`--cfg two_forms`), nine
    suites and 46,000 edits of random documents with saves, PSDs, undo, comps and figures as the original Rust's, both ways.
  - 385 bytes a layer, once for the states that share it, and 8 a state. 24 MP peaks within 1 %.
  - Time by the original's clone (busy Mac, 20 to 5,000 layers): a seal 3 to 5, a view 0.9 to 1.1, an edit of a sealed document and its next read 1.3 to 2.2 (was 1).

- 4b-7, the flat open and save, `image`'s resize and blur (`codecs/src/{picture,picture_write,resample}.rs`, `codecs_picture.rs`), and the close of Phase 4b:
  the core names no codec. Blood opens, decodes, straightens, turns, writes each file, and words the refusals and what is done with a profile.
  - Still Rust: the order of an open's steps, the sinks, a converted profile's memo, the blur's bands.
  - Tested: `blood_codec_picture.rs` against `image`: every format and orientation, every call of readers and writers, cuts, spoilings, limits; resizes and blurs. As
    the commit before and the all-Rust core: 6,300 whole opens with cancels, 760,000 files cut or spoilt, 400 documents saved and exported in each format.
  - Peak memory of 24 MP opens, resizes and blurs, and of 12 MP saves: level. A flat file whose stated size is over the working limit
    is refused in Blood before its pixels are allocated (`decode`, from main; `flat_open_bound.rs`).

- 5-4a, what is in the byte stack (`document_stack.blood`): group, ungroup, move, arrange, remove and duplicate, block to block, and the depths' rules
  (`doc_group.blood`) for Rust's readers too.
  - Still Rust: whether a file has room for a copy, so the loop over a set's copies; a new group's raster and memos; the id counter.
  - Tested: `blood_document_stack.rs` (each at every index, malformed stacks, 1,030 entries, threads; 43 planted faults), `block_faults.rs`, the suite by
    `two_forms`. 79,000 edits of random documents, and nine suites, as the original Rust's.
  - Core Rust 297 lines less and 148 more, Blood 412 more. Time with the next read by the original's (busy Mac, 2 to 1,000 layers): 0.7 to 3; 1.6 to 5 after
    a Rust edit, which the seal costs.

- 5-4b, the byte document's plain edits (`document_setters.blood`: every property of an entry, masks' numbers, moves, links, guides, samplers, light,
  resolution), what runs after every edit (`document_checks.blood`), the bindings' rules (`doc_bindings.blood`) and the getters, from the block.
  - Still Rust: a file's table of sources, a description's kind, the bake around a vector mask, a profile's and a style's setters, align's boxes.
  - Tested: `blood_document_{setters,checks}.rs` against the replaced Rust, every getter after every edit, caps to the pixel; 128
    planted faults, of which one cannot show; `block_faults.rs`. 88,000 edits of random documents, whole files and nine suites as the original Rust's.
  - Of 415 such edits in sixteen drives 71 make no view; the resource report is first to ask in 268 of the rest (the status doc has the list).

- B4, styles in a byte composite and its merges (`style_walk.blood`, `style_knockout.blood`): the package, the effects below and inside, B0 and T0, clip bases, the unit
  pass, knockouts and captures, one member loop for every clip unit. `BandBackdrop`, `Shape::of_layer` and the rectangles are shared with the typed path.
  - Still Rust: the style's numbers, planes, inks and cache (B6, B7), a styled adjustment's shape and frame (B7), buffers, budget, groups (B5).
  - Tested: `blood_styled_stacks.rs` in `suite_blood_14` (the replaced Rust by number, checkpoint, cancel and budget; 65 planted faults, of
    which two cannot show), `block_faults.rs`; 220,000 random documents, f32 and merges, and nine suites, as the original Rust's. 24 MP peaks level. Not
    tried: a clip base too large for a shape (over `MAX_PIXELS`).
  - Core Rust 1,378 lines of code less and 797 more, Blood 973 more and 157 less.
