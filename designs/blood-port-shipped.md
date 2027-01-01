# Blood port: shipped runs

The settled record of the batches since Phase 3; [blood-port-status.md](blood-port-status.md) has the plan, the decisions in force and what is open,
and [blood-port.md](blood-port.md) the record of Phase 3. Rules: `blood/CLAUDE.md`.

- Blood 0.0.28 (from 0.0.26): only the pin in `blood/package.blood` and `mcp-proxy/package.blood` changed; no source did. All
  496 parity tests agree, and every canary in `blood_boundary.rs` answers as it did, so every workaround stays. 75 timed kernels
  keep their times (0.92 to 1.07 of 0.0.26's), but for the byte search, which takes a sixth.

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

- 4.5, PNG, gray and precision codecs: `precision_png`, `precision_png_rows`, `precision_codec`, `precision_clipboard_codec`, `gray_io`,
  `gray16_import`; with them what they call: `precision_image`'s `pixel_count`, `pixel_orientation`, a stored tone map's check, and
  `unpremultiply` over a whole image. No kernel module among them, so the counts stay.
  - Nothing to move in `precision_io` (which reader a file goes to), `gray_raster` (tiles and their identity, Phase 5) and what
    `gray_encode` had left (calls to encoders).
  - Still Rust in the others: every call of a crate's decoder or encoder and the refusals of its answers, files, sinks, tiles and
    admissions; a Gray profile's check and the sentences that name a profile; the IDAT window's buffer and its CRC; the clipboard's
    editable section, `serde_json`'s to read, and its description. `extended_pixel` is in both languages, the walks over tiles being Rust.
  - For later batches: `precision_image.pixel_count` and `pixel_orientation` are there for any reader; `tiff_float::asked` and `numbers`
    take a header's tags to a kernel for any module. `lab_tiff_read`, `indexed_io`, `bitmap_io`, `float_io` and `host_pixels` cross once a
    pixel for the orientation until they are ported.
  - Batch 4.17 takes the other clipboard streams, RZCB v4 (`cmyk_clipboard_codec`), v5 (`gray_clipboard`) and v6 (`lab_clipboard`), of which
    v4 and v6 still read through the Rust `Reader`, with the colour modes' own file code.
  - No difference from Rust is excused, and no input was left out.
  - Tested: `core/tests/blood_{png16,precision_codec,gray_files,clipboard}.rs` in `suite_blood_3`: 200,000 PNG headers and every byte of
    one, 240,000 chunk runs, 84,000 PNGs and TIFFs at 16 bits and 54,000 gray PNGs, TIFFs and JPEGs, valid and spoilt, 300,000 JPEG
    segment runs and 350,000 clipboard streams of the three versions; cut at every length, 70 of the 16-bit files, 90 of the gray ones, 20
    native payloads, 300 of the chunk runs and 40 clipboard streams; every checkpoint of twelve reads, stopped; native payloads and saved files
    written whole, before a cancel and, for a part of them, before a sink fails at each of its calls; every gray code
    through 60 curves; each limit from both sides (the pixel limit, 1 GiB encoded, 16 MiB of a packet, a profile and a section, a 32 MiB
    PNG head, an open's and a save's bytes). Whole opens, saves, reopens and copies of 3,500 files, with their checkpoints, the same as a build
    of the commit before. `make gate`; and on the Release app the 11A export, production, export depth, 11E, 12H, 9D, TIFF pages,
    layered TIFF note, spot channel, save interruption, both recovery, history, mode loss, untagged CMYK, CMYK paste, duplicate, batch, action
    files, HDR merge, LUT document colours, 16-bit, float gaps, frequency separation, masks and fills, stamp and flatten, paths, Indexed,
    Bitmap, Grayscale and Lab drives (Lab without its fixture checks). 11F (F36; its other gates but F46 pass), 11D (D6), v1 formats and
    Duotone (the Bitmap sentence) fail at the checks the all-Rust app is known to fail, and the typed
    clipboard's g23 as [#508](https://github.com/kpgalligan/doctored/issues/508) says, its other gates passing.
  - Time against Rust, best of 9 at 1.5 megapixels: opens 0.74 to 0.97, saves 1.0, a native save 0.9 and its reopen 1.2 (3.5 ms), a header
    1.0, the clipboard's stream written 3.0 and read 3.6 (2 and 3 ms), its samples having been copied whole.
  - Peak memory at 24 megapixels: as Rust's in every open, save, reopen and clipboard case.

- 4.6, the native file's streams and sources: `native_magic`, `native_stream`'s reader, `native_sources` with its `_assets`, `_byte` and
  `_raw`, `native_source_resources`, `drdc_capacity`; with them what they call: the rules of a source's identity and link
  (`source_asset`), a map's canvas box (`source_transform`, over `doc_transform` and `doc_perspective`) and the pool's cap of
  `source_attachment`. No kernel module among them, so the counts stay.
  - Nothing to move in `drdc_planes` (planes offered to the sink as tiles, or handed to the PNG encoder and the sink) and
    `native_sources_precision` (a document's walk).
  - Still Rust in the others: files, their read-ahead and the arena of takes, the sinks and `append`, whose bound is checked against
    the sink's own place as it is reached; the crates' decoders and the refusals of their answers; the descriptors' JSON and a RAW
    local's check; which allocations are one; the payloads' copies; the walks over documents. The reader's cursor and the versions'
    and caps' numbers are in both languages until 4.7 and 4.8 take the writers and readers that use them.
  - For 4.7 and 4.8: `blood/CLAUDE.md`, "A native table is read by" and "A native record is laid out as". `Reader::lend` runs a kernel
    that reads on; `native_sources.parse` can be called from Blood as it is. `refusal.checked` is the export of one check.
  - No difference from Rust is excused, and no input was left out. Five sentences no input reaches are gone: the 32- or 64-bit
    overflow of a slot's length, a float master's bytes, and the totals of profiles, originals and resources, which the caps before them
    keep away.
  - Tested: `core/tests/blood_native_{sources,sizes}.rs` in `suite_blood_3`. Source tables of all ten versions: 60,000 and 540,000
    spoilt, what each says, what is left of the reader and every refusal. Cut at EVERY length: 600 tables in memory, one in twenty of those
    below as a file that shrinks once open (by both readers), and 1,500 of the removed `SOCT` and `SOSM` tables. Every byte of ten tables set to six values. Only
    sampled: 1,200 tables as files, with the count of positional reads, one in ten under every limit its takes meet; tables longer than the
    read-ahead, shrunk at five places. 9,000 tables written, with their sizes and read back: one in fifteen stopped at every checkpoint and
    refused at every call of its sink, and small ones under every bound. Each cap from both sides (1,024 masters and bindings, 16 MiB
    and 64 MiB of profile, 1 GiB of PNG, 256 MiB, 512 MiB and 1 GiB of payload, 64 KiB, 16 KiB, 128 bytes, 16 references, the formats'
    pixels), 600,000 maps, 400,000 masters' sizes.
    Whole `.doctored` files: everything nine suites write and read at every depth and mode (4,037 writes, 21,151 reads), with the sinks' calls,
    the plans and the refusals, and of 3,121 whole writes 387,000 stopped ones, by a cancel or a full disk at each of the first 60 calls and
    at 40 more: all the same as a build of the commit before. `make gate`; and on the
    Release app the retained-source (8D, 8E), placement, geometry (12F-1, 12F-2, 12F-3), perspective and puppet warp, RAW locals, recovery
    (5, estimate, yield), 6, 6C, history, save interruption, rename, mode loss, duplicate, batch, action files, 9D, 11E, 16-bit, float
    gaps, layer comp, stamp, paths, TIFF pages, spot channel, CMYK structure, Indexed, Bitmap, Grayscale and Lab drives (Lab without its
    fixture checks). 11F (F36, F46; its other gates pass), Duotone (the Bitmap sentence) and 12F-1b (e3, e7) fail at the checks the all-Rust app is known
    to fail. The 8C, 8G, HDR photo and camera RAW drives did not run: their fixtures are absent.
  - Time against Rust, best of 9, with 300 linked masters: a 16-bit save in memory 1.07 (1.7 ms) and its parse 1.02, opens 1.01, an 8-bit save
    1.0, a save plan 1.03, one of a single master 1.07 (1.2 µs).
  - Peak memory at 24 megapixels with a 24-megapixel master, and at 16 bits a 200 MB camera original: as Rust's in the opens and saves.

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

- 4.17a, the colour modes' files and clipboards: `indexed_{io,tiff,encode,act,export}`, `bitmap_io`, `lab_tiff_read`, `cmyk_{tiff_read,source,jpeg,io}`,
  `duotone_{ado,files}`, `float_io`, `host_pixels`, RZCB v4 to v6, over `flat_open`. The counts stay.
  - Still Rust: documents, profiles, pastes across modes, codecs and the refusals of their answers, JSON, the sentences a document keeps.
  - Tested: `core/tests/blood_{indexed_files,mode_files,float_host,mode_clipboards}.rs` in the new `suite_blood_9`. Whole files, as the commit
    before: 18,000 generated, 42,000 fixtures and spoilings, 27,000 host buffers, 60 documents in every mode. No difference is excused. DRIVES
  - Peak memory: as Rust's or less. 4.19's large Lab open, not measured then: level.
