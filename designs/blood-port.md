# Blood port: the settled record (ADR)

- **Status:** Accepted for the experiment on the branch `blood-port`: the record of Phase 3 and of Phase 4's first six batches, condensed
  from the shipped companion each time it reached its cap. The port is open: [blood-port-status.md](blood-port-status.md) keeps
  the decisions of the whole port, the phases and what is open upstream, and
  [blood-port-shipped.md](blood-port-shipped.md) the batches shipped since.
- **Originals:** [archive/blood-port-shipped.md](../archive/blood-port-shipped.md) (3a to 3o),
  [archive/2027-01/blood-port-shipped.md](../archive/2027-01/blood-port-shipped.md) (3p and 3q) and
  [archive/2027-01/blood-4.1-to-4.19/blood-port-shipped.md](../archive/2027-01/blood-4.1-to-4.19/blood-port-shipped.md) (4.1 to 4.6): each batch's
  modules, its drives with their results, and every time.
- **Rules for a port, and the language's traps:** `blood/CLAUDE.md`.

## Phase 3

222 kernel modules (`KERNEL_MODULES`), a family a batch, each batch gated, committed and pushed on its own.

| Batch | What runs in Blood |
|---|---|
| 3a | compositing: the float, Lab, Fill, Fade, CMYK and spot blends |
| 3b | the adjustments' pixel math |
| 3c | the brush, the retouch brushes, Smudge, the random draws |
| 3d | lens model, puppet mesh, vignette and distortion fits, feature matching |
| 3e | sampling: Gaussians, box, rank, disc, motion, radial, the resample walks |
| 3f | detail: denoise, Surface Blur, Dehaze, Presence, Smart Sharpen, the Develop Filter, RAW local tone and range |
| 3g | the byte filters, Depth Blur, Clouds, Liquify, Select and Mask's edge |
| 3h | HDR Toning, Merge to HDR, stacks, Focus Area, the graph cut, seams, gradient fields |
| 3i, 3i-2 | matting, masks; Quick Selection, the Background Eraser, Sky Replacement, Lab's kernels |
| 3j | Puppet Warp, Perspective Warp and Crop, Trim |
| 3k, 3k-2 | fill and heal, PatchMatch; the edge tracer, Art History, the neural planes |
| 3l | paths, outlines, artwork coverage |
| 3m, 3n | the style planes; the ten style effects, CMYK style rows, artwork and adjustments |
| 3o | Bitmap, Gray, Indexed, Duotone, the display encoding, patterns |
| 3p | image files: PNG rows and headers, the TIFF directory, layers, pages and spot samples, Radiance, Bitmap files, JPEG XL's planes |
| 3q | the PSD framing, comp, path and spot records, File Info, SHA-256, the tile pool's layout and codec |

What a kernel calls outside its batch came with it, still one implementation behind its own Rust module.

## Decisions in force

What stays Rust in a ported module, and why:

- **Text and policy:** requests, JSON, names, refusals' sentences, defaults, caps, plans, budgets and reservations. A choice
  crosses as its place in the Rust enum; a refusal crosses as a status and its numbers.
- **Memory that may fail to allocate:** a plane, a ring, a window or a factor is allocated in Rust, which has the message, and
  lent. A kernel that finds a size midway is two exports with Rust's allocation between them.
- **The order of a filter's stages** where each borrows its memory for itself: Presence, Smart Sharpen, Local Adaptation, Focus
  Area, Depth Blur, Perspective Warp, the bevels, the sky, the tiles of soft matting, Art History's strokes. Nothing is held
  longer than the plan charges.
- **What reads a document:** a layer's rows, a stack's gathering from tiles, a profile's curves, encoder and way to XYZ, a
  placed picture. Blood asks for a row, a run or a batch (`blood/source.blood`, `blood_host`), never for one sample.
- **What runs in the middle of a formula and is a document's:** Dodge and Burn's master (A), the Gray curve of a duotone's mix, a
  conversion's ink, an adjustment's kernel in a Lab document. The kernel is the halves before and after it.
- **Third-party code:** the `image` crate's turns, crops, resizes and blur; the PNG codec of a stored picture; the gray
  encoders; OpenEXR, JPEG XL, the PNG compressors, deflate and the `tiff` decoder, with the row loops around them.
- **Files:** streams, sinks, tiles, and the tile pool's files, flushes, order, maps and memo. A parser reads through
  `read(offset, length)`, over a file or bytes in memory (`blood/CLAUDE.md`).
- **`ByteOrder`'s reads of one number** are in both languages, as `from_be_bytes` is.
- **Codes and units a later batch relies on:** a prepared Indexed pixel is four bytes, its last 0 where clear; a stack's member
  rows are one buffer; a gradient's stops cross as at most four channels each; a contour as `ContourRecord`; a shape as
  `path_geometry::Records`; a soft effect as `style_matte.Soft`; results of unknown length through `blood_host::Lists`.
- **One walk, one crossing.** An inverse map Blood knows is a walk of its own (`render_pose`, `render_projection`), and a row
  of an Indexed or Bitmap image, a run of float samples or an extended-range display crosses once.
- **A matte or a band of a coverage that is not `w × h` is refused**, not a trap (3n's fix of 3m).

After 3q, the admission drives found one port that held more than Rust: Presence held a guided pass's rings beside its result, 61.5 MB at
24 megapixels. The pass is two exports now and frees them first.

No kernel from 3e on ran on more than one thread, so none is split. No difference from Rust is excused beyond the two in the
status doc's decisions.

## Phase 4, batches 4.1 to 4.6

Blood went from 0.0.26 to 0.0.28 first, its pin alone: every parity test and canary answered as before, so every workaround stays.

| Batch | What runs in Blood |
|---|---|
| 4.1 | ICC transforms: `icc_transform`, `icc_lut` with its parser, `icc_intent`, `icc_black_point` |
| 4.2 | ICC profiles: `icc`, `icc_builtin`, `icc_lookup`, `icc_encode_refusal`, `icc_precision`, a PNG's declared profile |
| 4.3 | reading XMP and metadata: `xmp_rdf`, `metadata` with its `_xmp`, `_xmp_extended`, `_xmp_split`, `_tiff`, File Info's reading, `md5` |
| 4.4 | writing them: `metadata_write`, `tiff_encode`, `tiff_float`, the rest of File Info |
| 4.5 | `precision_png`, `precision_png_rows`, `precision_codec`, `precision_clipboard_codec`, `gray_io`, `gray16_import`, `pixel_orientation` |
| 4.6 | the native file's `native_magic`, `native_stream`'s reader, `native_sources` whole, `native_source_resources`, `drdc_capacity` |

What stays Rust in them, and why, beside the decisions above:

- **ICC:** the types, their memory and what is built once; a description and a look's params as JSON, a look file's reads, `rebake_meta`;
  which profile is asked for which refusal. `ColorPipeline` holds its fast path's two transforms, each colour through them one call.
- **Metadata:** the sidecar with the order of its blocks, the injector's stream and its writes; a deflated packet's inflate; the `tiff` crate's
  encoder and tree, the `image` crate's `Orientation`; File Info's JSON.
- **Codecs:** every call of a crate's decoder or encoder and the refusals of its answers; files, sinks, tiles, admissions; a Gray profile's
  check; the IDAT window's buffer and CRC; the clipboard's editable section. `extended_pixel` is in both languages.
  `precision_io`, `gray_raster` and `gray_encode` are Rust alone: a choice of reader, tiles, a crate's calls.
- **The native file:** files, their read-ahead, the arena of takes, the sinks and `append`; descriptors' JSON, a RAW local's check, which
  allocations are one, and the walks over documents, so `drdc_planes` and `native_sources_precision` whole.

What later code relies on:

- `refusal.trimmed` is Rust's `trim`, `icc.is_control` its `is_control`, `icc.utf16_lossy` its `from_utf16_lossy` over big-endian bytes,
  `std.text.fmt_f64_fixed_ties_even` its `{:.N}`, and an integer's `to_u32()` keeps the low bits as `as` does.
- `metadata.crc32`, `metadata_write.jpeg_segment`, `png_chunk` and `resources` (the one walk of an 8BIM run), `md5.md5`,
  `precision_image.pixel_count`, `tiff_float`'s halves, `native_sources.parse`, and `tiff_float::asked` for a header's tags are there for any module;
  for a test, `common/writing_sink.rs` is a file in memory that fails at any call.
- Two walks are quadratic in Rust and stay so: an XML element that is never closed, and a wrapper's declarations copied for each Description.
- Five sentences no input reaches are gone with the sums they guarded, which caps before them keep small.

No difference from Rust is excused, and no input was left out. Each is tested in `suite_blood_2` and `suite_blood_3` over every fixture, files cut at
every length, each limit from both sides, hundreds of thousands of spoilings, and what is written before a cancel or a failing sink;
whole opens and saves matched a build of the commit before. The drives that failed did so where the all-Rust app does, the typed
clipboard's g23 as [#508](https://github.com/kpgalligan/doctored/issues/508) says; Lensfun, camera RAW, 8C, 8G,
HDR photo and CMYK files did not run, their fixtures being absent.

Time against Rust: whole opens, saves and reopens 0.7 to 1.2; a profile parsed 0.4 to 1.25, a pipeline prepared 1.1, one colour through it
1.6 to 4.8 (31 to 90 ns), an 8-bit matrix transform 2.7; an RDF scan 0.3, a packet's rewrite 0.8, CRC-32 3.4, a chunk 3 to 4; the clipboard's
stream 3.0 written and 3.6 read. Peak memory is Rust's or less, but for a split of 16 MB packets, 80 MB for 74.

## What later phases take

- **Phase 7, two sorts.** `sort_unstable_by` leaves equal keys in an order of its own, and an outline's clusters, their charge
  and their checkpoints follow it, so Blood asks Rust for two sorts: an outline's edges by top (`Source.sort_tops`) and a row's
  loops by left end (`Source.sort_extents`).
- **Phase 5, the per-pixel crossings.** These are called once a pixel from loops in document modules (`doc.rs`,
  `precision_render.rs`, `style_composite.rs`, a filter's own walk) and keep that cost, 5 ns each and up, until those loops move:
  compositing, Levels and the other adjustments' pixel, a Color Lookup's since 4.17b; a filter's combine step, 16- and 32-bit noise, an exact bilinear sample; a vignette's
  stops, `radial_map`, a RAW local's range and guide; a gradient stop's colour, a map's ramp, a PQ sample; an unpremultiplied
  pixel, a band's coverage, a ramp; a nearest byte, a stored Lab code, the ICC Lab pair, a Lab adjustment's form; a model's
  fill; a component window's index; Blend If's weight, a style gradient's place and colour; where a contribution lands, a
  typed alpha's check, an ink adjusted alone; E, D, Dodge, and a Gray working space's curve.
- **Phase 5, three walks** of `lens_model`, `puppet_mesh` and the align fits that read a document through a closure.

## Verification

Each kernel is held to the Rust it replaced, kept as `core/tests/common/<module>_oracle.rs`, in `suite_blood` (3e to 3k-2),
`suite_blood_2` (3l to 4.3), `suite_blood_3` (4.4 on), `suite_style_adjust` and `suite_regional` (before): values bit for bit, refusals, checkpoints,
reports and cancels, with the binary64 numbers an answer hides. Each batch passed `make gate` and its drives on the
Release app; a drive that failed did so at a check the all-Rust app fails too. Never driven, their fixtures being absent, so
covered by the parity tests and the Rust suite alone: the Develop Filter, Depth Blur, Lensfun, RAW local tone and RAW Presence,
the PQ and HLG transfers, Quick Selection, Sky Replacement, the model selection and Remove's Model, the experimental matting
solvers, Colorize and the neural filters.

## Time against Rust

On an M-series Mac, best of several, 1.5 megapixels unless a row says otherwise; 1.0 is Rust's time.

| Kernels | Blood / Rust |
|---|---|
| Presence, Quick Selection, a stack's median and entropy, the Bayesian matte, Art History's strokes, the nearest palette entry; a tile's samples read, a byte search | 0.1 to 0.7 |
| Gaussians, denoise, Lens Correction, the Develop Filter, HDR merge, the graph cut, seams, a path's flattening and trace, diffusions; SHA-256, the spot polarity, PackBits' check | 0.7 to 1.1 |
| a stroke, Smudge, registration, the fits, Puppet and Perspective renders, Depth Blur, Clouds, shadows and glows | 1.05 to 1.3 |
| bevels, the layer scan, a tile's samples laid, the row table, Focus Area, PatchMatch fills, a quadtone's table, Grow and the wand, a shape's coverage | 1.3 to 2.0 |
| the median, motion and radial blurs and transforms, a glow's ramp, Posterize, a TIFF's directory, File Info's keywords, a pattern halved | 1.9 to 2.8 |
| style noise, a mapped blur, Trim, a mask's multiresolution blur, the separable resize, Hue Rotate, Sepia, Size Ratio; a path's records read, an 8-bit PNG | 3 to 5.4 |
| a PNG's row filters alone | 15 |
| one call a pixel (the crossings above) | 2 to 17 |
