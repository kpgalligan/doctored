# The codec crate (Phase 4b)

Every third-party codec sits in one Rust crate, `codecs/` (`doctored-codecs`), behind a small C interface, so that Blood can call the
codecs itself and Phases 5 to 7 can remove the Rust around them. `codecs/src/lib.rs` has the contract a caller reads. When the phase is
done, `core/Cargo.toml` names none of the libraries outside `[dev-dependencies]`, where the tests' oracles and fixtures keep them, and no
library type is used outside the crate. `serde`, `serde_json`, `tiny_http` and `libc` are not codecs and stay.

## Decisions in force

- **Place and build.** A path dependency of the core and a member of its workspace: one `core/Cargo.lock`, one target folder, and the
  core's clippy covers it. Its `drc_*` functions are in `libdoctored_core.a` like everything else, so the app's link line does not change.
  A codec moves with the version and features it had.
- **What crosses** is buffers, numbers and handles. The crate knows no document, no file's rules and no sentence of Doctored's. A
  function is a library's ability (inflate into this buffer, read this JPEG's planes), not a caller's need.
- **Buffers.** What is read, and what has a known length, is lent by the caller. What has an unknown length is handed over once as
  `DrcBytes`, the library's own buffer, and given back with `drc_bytes_free`. The Rust core, which shares the crate's allocator, takes it for
  the `Vec` it is (`core/src/codecs.rs`, `taken`), so nothing is held twice. When Blood owns the callers, it frees them instead.
- **A handle** keeps a decoder or a stream between calls. A file it reads stays lent until it is freed.
- **Statuses.** 0 is a library's panic, caught in the crate; 1 done; 3 refused; 4 no room; 5 more output. 0 is turned back into a panic
  (Rust) or a trap (Blood), so the FFI answers "internal error" as before. 2 stays free, since a cancel is not the crate's to report.
- **Errors.** A library's text comes back unchanged and the caller puts its own words around it. Where a caller tells errors apart by
  kind (a limit, an I/O error), the kind is a status of its own, never a search in the text.
- **A caller's writer or reader** is a struct of C calls with a context (`DrcSink`, `DrcSource`). It may move less than it was
  offered, and how much it moves is the library's business as before: what the TIFF library's LZW makes of a stream with no end code
  depends on it. A whole file is lent as a slice and read without a call. `codecs::Lent` is either of them while a codec has it.
  Its failure reaches the library as an `io::Error` with its text and the two kinds the libraries act on. A panic in it is kept and goes
  on once the codec has returned.
- **Cancel** is the writer's or the reader's: `cancel_io::Polled` is lent as it was, so the polls and their count do not change.
  The codecs take no job of their own.
- **Limits** are arguments, in the library's own units.
- **Callers.** Rust calls the crate only through `core/src/codecs.rs` and, for PNG and pictures, `codecs_png.rs`, Blood only through the service in `blood/codecs.blood`. Blood's tests are
  not linked with the crate, so a kernel that calls it is tested from `core/tests`.
- **The replaced `image` buffers** are the core's own type (`core/src/pixels.rs`), not the crate's: a codec takes slices and hands over a
  `Vec<u8>`, which `from_raw` adopts.

## Batches

| Batch | What | Files of `core/src` |
|---|---|---|
| 4b-1, shipped | the crate; `miniz_oxide`, `fdeflate`, `crc32fast`, `gif`, `zune-jpeg`, `zune-jpegxl` | `psd_zip`, `zip_store`, `tile_pool_codec`, `metadata`, `gray_io`, `png_rows8`, `precision_png`, `indexed_io`, `indexed_encode`, `cmyk_jpeg`, `jxl_encode` |
| 4b-2, shipped | `pixels.rs`: `Buffer<C, N>` over a `Vec<C>` with `image`'s method names and no `Deref`, `RgbaImage`, `GrayImage`, `Rgba`, `Luma`; turns, flips, crop and replace; our own `Orientation` and `FilterType`. `pixels_image.rs` is the one bridge to `image`'s buffers, resize and blur, and lends or hands over, never copies; each later batch takes its callers away and 4b-7 removes it. Tests cross by `tests/common/image_crate.rs`, which needs nothing of the core's | 150 files, mostly an import, and 444 test and example files |
| 4b-3, shipped | PNG both ways: by `png`, a file's own samples by rows or whole, and samples of any depth written (`png.rs`); by `image`, a picture at 8 or 16 bits or converted to RGBA8 or gray, and its encoder (`picture.rs`), whose decoder a gray JPEG takes too; `DrcSource` with what `BufRead` needs; the rows of full stored blocks, in Blood | `png_rows8_read`, `precision_png_rows`, `precision_codec`, `flat_png`, `gray_io`, `gray_encode`, `bitmap_codec`, `indexed_io`, `indexed_encode`, `drdc_read`, `native_sources_assets`, `gen_variations` |
| 4b-4, shipped | TIFF, reading: a handle with its limits, colour, tags by number (one, a list, the bytes of any type), the next image, and the image or a strip or tile into the caller's buffer; `DrcSource`; the colour kinds and sample types every picture codec shares (`codecs/src/lib.rs`) | `precision_codec`, `gray_io`, `cmyk_io`, `cmyk_source`, `cmyk_tiff_read`, `lab_tiff_read`, `indexed_tiff`, `bitmap_codec`, `tiff_float`, `tiff_spot_samples`, `open_profile`, `flat_open` |
| 4b-5, shipped | TIFF, writing (`tiff_write.rs`): a handle over the caller's sink, its directories' fields by number and type, data, a picture's strips; no compression or Deflate, classic only, as the core asks. The walks are Blood's: `tiff_encode.blood`, `tiff_float.blood`'s file, `metadata_tiff.blood`'s packet. The core names no `tiff` | `tiff_encode`, `tiff_float`, `metadata_tiff` |
| 4b-6 | OpenEXR, Radiance, half floats | `exr_float`, `radiance_hdr`, `tiff_float`, `develop_inspect`, `float_view` |
| 4b-7 | the flat open (sniffing, orientation, conversion to RGBA8) and save (JPEG, BMP, GIF, WebP), `image`'s resize and blur; `core/Cargo.toml` names no codec | `dr_image`, `open_profile`, `gray_encode` (JPEG), `sampling`, `thumbnail_reduce`, `doc_mask`, `doc_channel`, `selected_filter`, `blood_host` |

## What to watch

- OpenEXR reads and writes through a closure a pixel, called from `rayon`'s threads when it writes. A lent plane would be a second copy of a tiled
  document, so the closure becomes a call for a run of a row, safe from any thread.
- The flat open's picture comes in the file's own kind of samples, and the gray path reads them before they are RGBA8: the crate hands
  over the samples and their kind, and the conversion is a second call.
- `tiff`'s typed tag and sample values cross as a type code and numbers, a written field's values as bytes.
- A TIFF encoder that is dropped after a failure writes the directory it was at, so a writer that fails once shows what was in it: fields
  that were put together stay so, and the handle is freed where the encoder was dropped.
- A decoder that was on the stack is in a handle on the heap: `zune-jpeg`'s is 29 KB, `tiff`'s 520 bytes, `png`'s about 1 KB, and what writes a TIFF 368 bytes with a picture open. No plan counts it.
- A decoder that looks into its reader's buffer (`BufRead`) asks for it with `fill` and `consume`, never through a second buffer: how much
  one `fill` lends is the reader's choice, which the polls follow. A JPEG decoder reads its file with `read_to_end`, which a lent file answers in one piece; through a
  caller's reader it grows the buffer as a reader of unknown length does, so the flat open (4b-7) should lend its bytes.
- A conversion follows the decode as a call of its own (`drc_picture_decode`, then `drc_picture_as`), so that the reader's 1 MiB buffer is gone
  before the second picture is made.
- A buffer to decode into is laid out by one call and lent to the next, so a limit refuses before the caller allocates, in the library's words
  and order. The TIFF library refuses a depth or a sample format where it makes that buffer, so the crate has those two refusals.
- Blood walks a TIFF's tags through the handle itself (`codecs.tiff_count`, inside `codecs::Tiff::walked`, after which a panic of the reader's
  goes on). Where an overlay is laid over the file or a large buffer is filled, the call is still Rust's: the overlay's reader and the buffer
  are.
