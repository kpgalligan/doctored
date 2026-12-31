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

Finished with 3q. By family, each batch gated, committed and pushed on its own: all 222 kernel modules
(`KERNEL_MODULES` in `scripts/check_layers.py` at the start) are ported, 203 of them still a Rust adapter and nineteen
(`adjust_bw8`, `vibrance_law`, `feature_points`, `align_distortion_pair`, `sampling_dehaze`,
`stack_moments`, `matting_laplacian`, `matting_samples`, `puppet_cholesky`, `inpaint_exemplar`,
`patchmatch_nnf`, `edge_trace_corridor`, `edge_trace_cost`, `artwork_pair_sweep`, `path_fit`, `style_aa_band`,
`style_noise`, `style_texture` and, since 4.4, `file_info_legacy`) Blood alone.

What the adapters still compute in Rust is what [blood-port.md](blood-port.md), "Decisions in force", leaves there: plans and
buffer sizes, a request's sliders in the kernel's units, the walk of a document's own pixels up to the kernel's reads, and
what goes on around a third-party call.

## What Phases 4 to 7 inherit

`blood-port.md`, "What later phases take", has the per-pixel crossings and the walks of Phase 5 and the two sorts of Phase 7. Beside
them:

- **Phase 4, what waits for a format's own port.** `psd_comp_records`' chain and its lists, over `psd_descriptor`; the resource
  blocks, the name cut and `psd_export_cmyk::Depth` around the spot records.
- **Phase 4b, codecs still called by a kernel's adapter:** OpenEXR and Radiance (`exr_float`, `radiance_hdr`), JPEG XL
  (`jxl_encode`), the `tiff` decoder (`tiff_spot_samples`), the PNG and gray encoders, deflate (`tile_pool_codec`), and the
  `image` crate's blur below σ 4, its opaque resize and its reduced blur (`sampling`, `Source.resize8`).
- **Phase 5, the tile pool's files.** `tile_pool` keeps every file, flush, lock and map in Rust. Blood would need an exclusive create
  with a mode, a positioned read, an append, the barrier flush and a rename before they can move.
- **Phase 5, a style contribution's landing on the canvas** (`style_inside_layer`), one pixel at a time over the band's stored
  backdrop, and Generative Expand's `65535 − alpha` (`gen_fill`), called from `doc_gen_expand`'s loop.
- **Phase 5, who owns a document's memory:** a trap keeps what the call owned (below).

## Shipped runs

[blood-port.md](blood-port.md) is the settled record of 3a to 3o: what runs in Blood, what stays Rust and why, what later
phases take, and the times. Since:

- 3p, image files: `png_declared`, `png_rows8`, `png_rows8_read`, `flat_png`, `tiff_directory`, `tiff_layer_block`,
  `tiff_layers`, `tiff_pages`, `tiff_spot_samples`, `exr_float`, `radiance_hdr`, `bitmap_codec`, `jxl_encode`. With them, what
  they call: `tiff_view`'s header, directory and data range, `gray_io`'s chunk walk, `psd_spot_records`' polarity.
  - Still Rust in them: the codecs and what is asked of them (all of `exr_float` but its count of non-finite samples; all of
    `jxl_encode` but its alpha test and its three channels), the row loops around the PNG compressors, streams, sinks, tiles
    and files, the sentences, the ICC tags and names of a declared profile, a Radiance line's eight numbers as text, and a
    Gray profile's check, made after Blood has read the rest of a header. `ByteOrder`'s reads of one number stay in
    both languages, as `from_be_bytes` is.
  - None ran on more than one thread. No difference from Rust is excused.
  - For later batches: a parser takes `read(offset, length)`, over a file (`source.find_span`, `blood_host::reading`) or bytes in memory
    (`source.held_span`); `source.span` is a stored payload's read, which may refuse; `tiff_directory.u16_of`, `u32_of` and
    `u64_of` read a number in either order.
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

- 3q, files, the rest: `psd_framing`, `psd_comp_records`, `psd_path_records`, `psd_spot_records`, `file_info`, `file_info_legacy`,
  `sha256`, `tile_pool`, `tile_pool_codec`; what they call, `metadata_xmp`'s byte search and attribute value; and what the check of
  every kernel module found left: `pattern_tile`'s levels (its samplers moved with 3c) and the depth at Depth Blur's focal point.
  - Still Rust in them: the containers' limits; the descriptors; names and values as text, and the sentences; `psd_export_encode`'s
    resource blocks; the XMP scan, its removals and its writing; the stored form's choice around deflate; the pool's files, flushes,
    order, maps and memo, unchanged.
  - The spot polarity crosses a run at a time (`stored_run`, `stored_words`), and the pool's samples a tile at a time
    (`PoolSample::from_le` takes the payload). An RLE plane's rows are walked 1,024 at a time, so the import's plan holds.
  - None ran on more than one thread. No difference from Rust is excused.
  - Tested: `core/tests/blood_{psd_records,file_info,tile_pool,pattern_levels}.rs` in `suite_blood_2`: bodies cut at every length
    and spoilt, each limit from both sides, bytes written, and the pool's own files after appends, damage, reopening and
    collection; `make gate`; and on the Release app the history, both recovery, save interruption, spot channel, layer comp, path
    (combine, operations, v1, shape layers), pattern (overlay, define, fill layer), masks and fills, solid fill, brush dynamics,
    TIFF pages, layered TIFF note, 11A export, production, CMYK export and artwork, mode loss, Indexed, Bitmap, Grayscale and Lab
    drives (Lab without its fixture checks). PSD exchange (AUTHORED) and Duotone (the Bitmap sentence) each fail at a check the all-Rust
    app fails too. Depth Blur's drive skips without its fixtures, so its focal point is the parity test's to hold.
  - Time against Rust, best of 9: SHA-256 1.0 (64 MB in 0.13 s) and so a tile's key; reading a tile's samples 0.13, laying them 1.1
    (16-bit) and 1.7 (float); the shuffle 1.0 to 1.1, back 1.4; PackBits 1.3, its check 1.0, the row table 1.6; the polarity 0.9 to 1.0;
    a path's records written 1.0, read 3.1 (0.13 ms for 30,000 anchors); a byte search 0.4, 250 keywords 2.2 (25 µs); a 512² pattern's level 1.4, halved 2.5
    (1.5 ms), turned 1.7.

- After 3q, memory measured with the admission drives against the all-Rust app: Presence, and the Develop filter through it, held a
  guided pass's rings beside its result, 61.5 MB more at 24 MP; the pass is now two exports and frees them first. Gaussian Blur
  and Smart Sharpen hold what Rust holds.

- Blood 0.0.28 (from 0.0.26): only the pin in `blood/package.blood` and `mcp-proxy/package.blood` changed; no source did. All
  496 parity tests agree, and every canary in `blood_boundary.rs` answers as it did, so every workaround stays. 75 timed kernels
  keep their times (0.92 to 1.07 of 0.0.26's), but for the byte search, which takes a sixth.

- Phase 4 ports the formats' own code, in sixteen batches (ICC, metadata, PNG and gray, `.doctored`, the `psd` crate, PSD, TIFF), a
  document's own reads and writes staying Rust until Phase 5.

- 4.1, ICC transforms: `icc_transform`, `icc_lut` (its parser is `blood/icc_lut_parse.blood`), `icc_intent`, `icc_black_point`; of
  4.2's `icc`, what they read a profile with (`blood/icc.blood`): the header's check, the tag walk, the pixel classes, `XYZType` and
  the two curve tags.
  - Settled for the batches after it: how a refusal and a parsed file cross (`blood/CLAUDE.md`, "A format module refuses with its
    sentence" and "A parsed file crosses as records").
  - Still Rust in them: the types and the memory, and until 4.2 a profile's name, the choice between its two models, `icc_precision`
    and the refusals that name a profile.
  - No difference from Rust is excused, and no input was left out.
  - Tested: `core/tests/blood_icc_{files,colours}.rs` in `suite_blood_2`: every profile of the fixtures and of ColorSync, 300,000
    spoilt ones, each tag and each file cut at every length, 200,000 headers, each limit from both sides, and the numbers as bits
    both ways at every intent. `make gate`; and on the Release app the CMYK colour, plates, export and mode, Color Range, proof presets,
    LUT document colours, untagged CMYK, export depth, TIFF pages, mode loss, 8E, Indexed, Grayscale and Lab drives (Lab without its
    fixture checks). 11D (its decoders are not installed), 11F (F36, F46; its other gates pass) and PSD exchange (AUTHORED) fail
    where the all-Rust app does. The CMYK files and 10B drives did not run, their fixtures being absent or changed.
  - Time against Rust, best of 9: a CMYK profile parsed 0.4 (0.11 ms), a colour through its tables 1.7 either way (0.1 µs), a destination
    black 1.2; an 8-bit matrix transform 2.7 (29 ms at 1.5 megapixels); one colour through a pipeline 1.6 to 2.4, as bytes on the fast
    path 4.8 (31 ns); a pipeline prepared 3.2 (6.6 ms), which 4.2 won back.

- 4.2, ICC profiles: `icc`, `icc_builtin`, `icc_lookup`, `icc_encode_refusal`, `icc_precision`; with them what `png_declared` (3p) had
  left, its profiles and their names, since they are assembled from `icc_builtin`'s tags; and of 4.1's `icc_intent`, which conversions take
  the shipped path and the refusals that name a profile.
  - Still Rust in them: the types and the memory, what is built once, the description and a look's params as JSON, a look file's own
    reads, `rebake_meta` (a layer's JSON), which profile is asked for which refusal, and `exact_eq`, a comparison of the Rust types.
    `ColorPipeline` still holds its fast path's two transforms, each colour through them one call.
  - For later batches: a text or a file made in Blood goes out with `refusal.handed` or `bytes_handed` and comes in with
    `blood_host::Lists::text` or `bytes`; `refusal.trimmed` is Rust's `trim`, `icc.is_control` its `is_control`, `icc.utf16_lossy` its
    `from_utf16_lossy` over big-endian bytes, `std.text.fmt_f64_fixed_ties_even` its `{:.N}`, and `below` in `icc_precision` its
    `partition_point`. An integer's `to_u32()` keeps the low bits, as Rust's `as` does.
  - No difference from Rust is excused, and no input was left out.
  - Tested: `core/tests/blood_icc_{profiles,looks}.rs` in `suite_blood_2`: the twelve built-ins and the Lab twin byte for byte, 300,000
    spoilt profiles with their twins (one in 97 with its description), files cut at every length, 400,000 names of malformed UTF-16 and Latin-1, the
    16 MiB, 4 MiB and 33-node limits from both sides, 1,800 looks, an encoder's tables, index and colours as bits, and every refusal;
    in `blood_png_files.rs`, the profile of every `gAMA` a PNG may state. `make gate`; and on the Release app the CMYK mode, colour,
    export and adjustment, LUT document colours, proof presets, 12H conversion, 11E, 8E, 11A, 11B, export depth, float gaps, 16-bit,
    untagged CMYK, canvas size colour, 12C-2, locked re-render, mode loss, action files, Fade, masks and fills, Indexed, Grayscale and
    Lab drives (Lab without its fixture checks). 11F (F36; its other gates but F46 pass), 11D (D6), 9F, Duotone (the Bitmap sentence), gradient fill PSD and PSD exchange
    (AUTHORED) fail at the checks the all-Rust app is known to fail. The Camera RAW output drive did not run: its NEF is absent.
  - Time against Rust, best of 9: a pipeline prepared 1.13 (0.8 ms, where 4.1 left it at 3.2), the precision check 0.95, a profile parsed
    1.25 (5 µs), a link baked 1.35 (2 ms), an abstract 1.23 (8 ms); one colour 3.2 (0.09 µs), as the continuous encoder now
    crosses for each.

- 4.3, XMP and metadata reading: `xmp_rdf`, `metadata_xmp`, `metadata_xmp_extended`, `metadata_xmp_split`, `metadata_tiff`, `metadata`,
  `file_info`'s and `file_info_legacy`'s reading. With them what they call: `md5`, `metadata_write`'s JPEG segment, File Info's XMP
  edit and its one writer of the `dc:` properties (a credit goes through both), and of `tiff_view` the pointers, the resolution and the
  lens an EXIF block names. `png_declared`'s refusals are Blood's too. `xmp_rdf` and `metadata_xmp_extended` are Blood alone; no kernel
  module among them, so the count stays 222, 204 of them an adapter.
  - Still Rust in them: the types and the packets' memory; the inflating of a deflated PNG packet (`psd_zip`); the `tiff` crate's
    encoder, which lays a relocated EXIF packet out, and the tree it writes; the `image` crate's `Orientation`; File Info's JSON, limits
    and choice of packets.
  - No difference from Rust is excused, and no input was left out.
  - For later batches: `metadata.crc32`, `metadata_write.jpeg_segment` and `md5.md5` are there for the writers; a scan's warnings are
    `String`s now. Two walks are quadratic in Rust and stay so: an element that is never closed, searched for once an occurrence
    (`metadata_xmp.element_value`), and a wrapper's declarations copied for each Description (bounded by the blob cap).
  - Tested: `core/tests/blood_{xmp,metadata}.rs` in `suite_blood_2`: 360,000 packets and 300,000 runs of their pieces through every reader
    and rewriter, nesting to 200,000, 10⁵ bindings, splits of 12,000 large packets, 360,000 JPEGs with their chunks in any order and
    wrong in any number, 300,000 PNGs, 420,000 TIFFs, every tag in every directory, each file kind cut at every length, and each limit
    from both sides (4,096 chunks, 16 MiB of each packet, 1,000 entries, a segment, a chunk).
    `make gate`; and on the Release app the 11A export, production, export depth, CMYK export, TIFF pages, layered TIFF note, spot channel,
    mode loss, untagged CMYK, duplicate, batch, action files, HDR merge, lens, LUT document colours, 16-bit, paths, Indexed, Bitmap,
    Grayscale and Lab drives (Lab without its fixture checks), and the metadata probe with its RAW and HEIC opens. 11F (F36; its other
    gates but F46 pass), 11D (D6), v1 formats and Duotone (the Bitmap sentence) fail at the checks the all-Rust app is known to fail, and
    the Phase 3 drive at an Assign Profile answer that app gives too. The Lensfun drive did not run: its RAW files are absent.
  - Time against Rust, best of 9: a small JPEG's walk 0.8, a small TIFF's 1.9 (1.6 µs), a 4 MB merge 0.4, an RDF scan 0.2 to 0.3, an
    export's packet 0.03, a 1 MB split 0.9, MD5 1.2, CRC-32 3.4 (5 ms a MB), and so a PNG with a large packet 3.2.
  - Peak memory at 16 MB packets: as Rust's or below, but for a split, 80 MB where Rust's was 74.

- 4.4, metadata and TIFF writing: `metadata_write`, `tiff_encode`, `tiff_float`, and the rest of `file_info` and `file_info_legacy`: the
  limits, which packets an edit writes, and the older forms' writing and removal. `file_info_legacy` is Blood alone. The walk of an 8BIM
  run is one now, `metadata_write.resources`, for the export's filter, the TIFF paths' (`filtered_run`, which takes the ranges of ids to
  drop) and File Info's. `tiff_view` keeps no reads in Rust.
  - Still Rust in them: in `metadata_write` the sidecar with the order of its blocks and the injector's stream, its writes and what it
    says at its end; in `tiff_encode` the colour types, every tag and every write, which are the `tiff` crate's; in `tiff_float` what is
    asked of the crate's decoder and encoder, the refusals of its answers and the pixel limit's; File Info's JSON.
  - No difference from Rust is excused, and no input was left out.
  - For later batches: `metadata_write.png_chunk` makes a PNG's chunk, `tiff_float`'s `drb_halves_widened` and `drb_halves_of` turn halves
    to floats and back (`to_f16` gives the bits of Rust's `half` for every f32, a NaN's too), and `common/writing_sink.rs` is a file in
    memory that keeps every call made on it and fails at any of them.
  - Tested: `core/tests/blood_{metadata_write,tiff_write,tiff_float,file_info_write}.rs` in the new `suite_blood_3`, which took
    `blood_file_info.rs` over: 560,000 EXIF packets, 450,000 spoilt 8BIM runs, 60,000 streams spliced in pieces of any size, 18,000 JPEG,
    PNG and WebP files, 12,000 TIFFs of the ten colour types and 12,000 float ones, 300,000 float headers, 180,000 File Info edits, and
    files cut at every length; each limit from both sides (a segment, 16 MiB of each packet, a strip, 1,000 entries, a u32 of strip); what
    is written before a sink fails at each of its calls; and each file read back. `make gate`; whole saves of 1,500 documents to four formats,
    the same bytes as a build of the commit before; and on the Release app the 11A export,
    production, export depth, CMYK export, TIFF pages, layered TIFF note, spot channel, save interruption, mode loss, untagged CMYK,
    duplicate, batch, action files, HDR merge, lens, LUT document colours, 16-bit, float gaps, 11E, 12H, paths, Indexed, Bitmap, Grayscale
    and Lab drives (Lab without its fixture checks), and the metadata probe with its RAW and HEIC opens. 11F (F36; its other gates but F46
    pass), 11D (D6), v1 formats and Duotone (the Bitmap sentence) fail at the checks the all-Rust app is known to fail. The Lensfun and
    CMYK files drives did not run: their fixtures are absent.
  - Time against Rust, best of 9: an EXIF packet rewritten 0.8 (0.3 µs), an 8BIM run filtered 2.1 (76 µs for 4 MB) and split 2.7, a
    `pHYs` chunk 4.3 (0.09 µs), an XMP chunk 3.3 (its CRC-32), a stream's start spliced 1.9 (0.14 µs), a file with two spot channels 0.8 to
    0.9, a small TIFF 1.1, halves written 0.2 and read 0.5 at 1.5 megapixels, a float header 1.5 (1.4 µs), a File Info edit 1.4 to 1.6
    (7 µs), its limits 2.7.
  - Peak memory at packets of 15 MB each: as Rust's for a File Info edit and for each of the four formats.

## Open, upstream

Each checked again with Blood 0.0.28, and still there.

- A trap keeps the memory the call owned: [anomalyco/blood#950](https://github.com/anomalyco/blood/issues/950).
  Phase 5 needs an answer, since Blood would then own document pixels.
- Blood refuses `.len()` on a `view` slice field of a struct; `.len` works (`poisson.blood`).
- A release build's `max` or `min` against a constant answers NaN for a signaling NaN; the port calls
  `blood/float.blood`, and `blood_boundary.rs` has the canary.
- Two compiler faults with workarounds:
  [#535](https://github.com/anomalyco/blood/issues/535) and
  [#1770](https://github.com/anomalyco/blood/issues/1770).
- A static archive is refused for a package whose manifest names a library in `libs`
  ([#4051](https://github.com/anomalyco/blood/issues/4051)); `blood/package.blood` names none.
