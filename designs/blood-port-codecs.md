# The codec crate (Phase 4b, done)

Every third-party codec sits in one Rust crate, `codecs/` (`doctored-codecs`), behind a small C interface, so that Blood can call the
codecs itself and Phases 5 to 7 can remove the Rust around them. `codecs/src/lib.rs` has the contract a caller reads.
`core/Cargo.toml` names none of the libraries outside `[dev-dependencies]`, where the tests' oracles and fixtures keep them, and no library
type is used outside the crate. `serde`, `serde_json`, `tiny_http` and `libc` are not codecs and stay. `scripts/check_layers.py` (`make lint`)
holds the core to both. What each batch shipped and how it was tested: `blood-port-shipped.md`, 4b-1 to 4b-7.

| Files of `codecs/src` | What | Library |
|---|---|---|
| `flate`, `png_stream` | inflate, deflate, CRC-32; the PNG writers' two streams | `miniz_oxide`, `fdeflate`, `crc32fast` |
| `png` | a PNG's own samples by rows or whole, and written at any depth | `png` |
| `picture`, `picture_write` | a file of any format the flat open reads: sniffed, its samples decoded, turned, converted; PNG, JPEG, BMP, GIF, WebP written | `image` |
| `resample` | a resize of bytes by each filter, a Gaussian blur of bytes or floats | `image` |
| `tiff`, `tiff_write` | a TIFF's directories and samples, both ways | `tiff` |
| `exr`, `radiance` | OpenEXR and Radiance RGBE, both ways | `exr`, `image` |
| `gif`, `jpeg`, `jxl` | an Indexed GIF's planes, a CMYK JPEG's, a JPEG XL written | `gif`, `zune-jpeg`, `zune-jpegxl` |
| `bytes`, `sink`, `source` | a buffer handed over, a caller's writer, a caller's reader | |

## Decisions in force

- **Place and build.** A path dependency of the core and a member of its workspace: one `core/Cargo.lock`, one target folder, and the
  core's clippy covers it. Its `drc_*` functions are in `libdoctored_core.a` like everything else, so the app's link line does not change.
  Each codec has the version and features it had. The tests' dependencies name the same features: cargo builds one `image` for both, so
  a feature named only there would make the tests open a format the app does not.
- **What crosses** is buffers, numbers and handles. The crate knows no document, no file's rules and no sentence of Doctored's. A
  function is a library's ability (inflate into this buffer, read this JPEG's planes), not a caller's need. A library's arithmetic (a
  resize, a blur, a conversion) is its own and is not ported.
- **Buffers.** What is read, and what has a known length, is lent by the caller. What has an unknown length is handed over once as
  `DrcBytes`, the library's own buffer, and given back with `drc_bytes_free`. The Rust core, which shares the crate's allocator, takes it for
  the `Vec` it is (`core/src/codecs.rs`, `taken`), so nothing is held twice. When Blood owns the callers, it frees them instead.
- **A handle** keeps a decoder or a stream between calls. A file it reads stays lent until it is freed. One that Blood opens is made empty by
  Rust, which frees it after a trap too; the call that reads is Blood's.
- **Statuses.** 0 is a library's panic, caught in the crate; 1 done; 3 refused; 4 no room; 5 more output. 0 is turned back into a panic
  (Rust) or a trap (Blood), so the FFI answers "internal error" as before. 2 stays free, since a cancel is not the crate's to report.
- **Errors.** A library's text comes back unchanged and the caller puts its own words around it. Where a caller tells errors apart by
  kind (a limit, an I/O error), the kind is a status or a call of its own, never a search in the text.
- **A caller's writer or reader** is a struct of C calls with a context (`DrcSink`, `DrcSource`). It may move less than it was
  offered, and how much it moves is the library's business as before. A whole file is lent as a slice and read without a call.
  `codecs::Lent` is either of them while a codec has it. Its failure reaches the library as an `io::Error` with its text and the two kinds the
  libraries act on. A panic in it is kept and goes on once the codec has returned, and it is asked for nothing more.
- **A caller's pixels** (`DrcRuns`) cross a run of a row at a time, into the one row the codec holds anyway, so that no plane is lent. A
  refused or panicking run ends the codec's call.
- **Samples a handle holds** are read and overwritten in batches (`drc_picture_get8`, `_put8` and the 16-bit two), so that Blood works on them without
  an address.
- **Cancel** is the writer's or the reader's: `cancel_io::Polled` is lent as it was, so the polls and their count do not change.
  The codecs take no job of their own.
- **Limits** are arguments, in the library's own units. The flat open's decode is given none (`NO_LIMIT` in `blood/dr_image.blood`), since one would
  replace the limits the file was opened under; the kernel itself refuses, before the decode, a picture whose stated bytes are over the working limit.
- **Callers.** Rust calls the crate only through `core/src/codecs.rs` and its three siblings (`codecs_png.rs`, `codecs_picture.rs`,
  `codecs_float.rs`), Blood only through the service in `blood/codecs.blood`. Blood's tests are not linked with the crate, so a kernel that calls
  it is tested from `core/tests`.
- **The core's pixel buffers** are its own type (`core/src/pixels.rs`), not the crate's: a codec takes slices and hands over a
  `Vec<u8>`, which `from_raw` adopts.

## What to watch

- OpenEXR makes a pool of threads for each file, one a core, and keeps at most two blocks more than that waiting: the faster the rows come, the
  fuller that is (15 MB more for 24 MP of halves). Where several blocks of a spoilt file are broken, which one it tells of, and which of two blocks
  for the same rows stays, changes from run to run, as it did. A spoilt file can have it hand over a run past the picture, so who stores one clips it.
- The flat open's picture comes in the file's own kind of samples, and is made straight and turned as those; the gray path reads them before they
  are RGBA8. The conversion is a second call, so the decoder and its copy of the file are gone before the second picture is made.
- A JPEG decoder reads its file with `read_to_end`. A lent file answers it in one piece; a caller's reader grows the buffer as a reader of unknown
  length does. The flat open's is read through `Polled`, whose checkpoints depend on that growth, so it stays a reader.
- A decoder that looks into its reader's buffer (`BufRead`) asks for it with `fill` and `consume`, never through a second buffer: how much
  one `fill` lends is the reader's choice, which the polls follow. What the TIFF library's LZW makes of a stream with no end code depends on it too.
- `tiff`'s typed tag and sample values cross as a type code and numbers, a written field's values as bytes.
- An encoder that is dropped after a failure may write still: a TIFF's the directory it was at, a GIF's its last byte. The handle is freed
  where the encoder was dropped.
- A decoder that was on the stack is in a handle on the heap: `zune-jpeg`'s is 29 KB, `tiff`'s 520 bytes, `png`'s about 1 KB, what writes a TIFF
  368 bytes with a picture open, an OpenEXR file's headers 4.3 KB, Radiance's 112 bytes. No plan counts it.
- A buffer to decode into is laid out by one call and lent to the next, so a limit refuses before the caller allocates, in the library's words
  and order. The TIFF library refuses a depth or a sample format where it makes that buffer, so the crate has those two refusals.
- Blood walks a TIFF's tags through the handle itself (`codecs.tiff_count`, inside `codecs::Tiff::walked`, after which a panic of the reader's
  goes on). Where an overlay is laid over the file or a large buffer is filled, the call is still Rust's: the overlay's reader and the buffer
  are.
