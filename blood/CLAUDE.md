# blood/CLAUDE.md — the Blood half of the core

Applies to everything under `blood/`, the Blood package `doctored`. `core/build.rs` builds it as a
static archive inside `libdoctored_core.a`, so the app's link line does not change. The plan, the
phases and the open items are in `designs/blood-port-status.md`. `make blood-test` checks, lints and
tests it (the VM, or native code for a test that calls an extern service; then release code);
`make gate` runs that as `blood-tests`. The compiler is the version `package.blood` pins, from
`$BLOOD`, `~/.blood/bin/blood` or `PATH`.

## Rules

- **Pixels match the Rust kernel bit for bit.** The replaced Rust moves to
  `core/tests/common/<module>_oracle.rs` (`<module>_replaced_oracle.rs` where an independent oracle
  already has that name; never write over one) and a core test compares the two over every input it can
  enumerate. A difference stops the work until the owner decides; no tolerance is added. Decided:
  any NaN equals any other NaN; and where the input pixel already holds a NaN, a NaN may differ from a number
  when only the NaN's bit pattern decided it. Nothing else is covered: every number, zeros' signs
  included, matches, and a new case is reported to the owner.
- **One live implementation.** The Rust module becomes a thin adapter over the Blood export.
- **The boundary is `core/src/blood.rs`, with the readers a kernel calls back in `core/src/blood_host.rs`.** Exports are `drb_<name>`, take slices and numbers,
  and answer a nonzero status (1 done, 2 cancelled, more where a kernel has its own refusals); a
  result goes out through a `mut` argument. Rust declares one as a line of the `exports!` table. A
  trap answers 0, which `blood::status` turns into a panic, so the FFI answers "internal error" as
  for a Rust panic. `boundary.blood` holds the probes and the canaries for known compiler faults;
  the app never calls one.
- **A kernel borrows its large buffers from the caller.** A trap never frees what the Blood call
  owned (anomalyco/blood issue 950). Working memory the Rust kernel allocated (`poisson`'s grids) is
  allocated in Blood the same way. What Rust freed part-way is freed at the same point: such a kernel is
  two exports, so its adapter drops the first's buffers before it makes the second's (`sampling_presence`;
  `core/tests/guided_pass_memory.rs`). Pixels are `[[f32; 4]]` and the like (`pixels.blood`, with the
  owned `Image`); a struct both sides hold is `@repr(C)` here and `#[repr(C)]` there.
- **Blocks.** What a document keeps lives in counted blocks (`block.blood`, `core/src/block.rs`), and no kernel owns one.
  - `block.blood` is the one file that reaches memory by its address; `check_layers.py` refuses `std.Unsafe`, `std.ffi` and the system's
    copies in any other. A new kind of block, or a new way to read one, goes there, and its type keeps its number `priv`: an export takes the
    type itself (`plane: doctored.block.Plane`), so no number becomes a handle.
  - An export that makes blocks takes the call's `Nursery` first. What it makes is the nursery's, so nothing is freed by hand, on any path. It
    answers the new block's `address()`, which the adapter turns into a handle with `Nursery::take` before the nursery goes.
  - Make the outer block first and `give` it each child as it is done; then no list of handles is kept in Blood. A handle is never stored
    anywhere else, and none outlives the call. Every `give` is `hold` in `block.blood`, once it has asked the child its kind.
  - What a Rust object keeps in one piece is a `Picture`: a foreign block that says where its samples are, how many bytes and of what
    size (`Block::lending`), which every read asks. Blood reads it in place and never owns or writes it.
  - A kernel that takes a slice runs over a tile or a picture where it lies through its own export, bound again in `Blocks`
    (`Tile.flat_scan8`): an address and a length are what it takes. Assert the answer, since a trap inside is a 0.
  - A place in a block's body that changes after the call is atomic, last in the body and Rust's alone (`raster::Once`); no copy here reaches it.
  - Only a `NewTile` or a `NewPlane`, made by this call, can be written. What a caller holds is read-only.
  - Never turn a slice Blood owns into an address: its buffer is freed after its last use. The copies take the slice.
  - An operation that changes what is in a stack settles it in numbers first (`document_stack.Place`) and asks `doc_group.blood`'s rules about those;
    blocks are made only of a result that is well formed. An entry that stays as it was is the same block in both documents.
  - A rule of the stack that Rust's own readers ask too is one function, which reads an entry through a closure and so no further than it must:
    an operation passes its `Place`s, an export asks the host (`Entries`, Rust's side `doc_group::told`).
  - What of a new entry is Rust's to make comes from the host, held by the nursery (`Nursery.blank`), and its id from `Identities.mint`, one at a time where
    the Rust drew it: before the last check, so a malformed stack uses ids up as it did.
  - A list of the document's keeps the room the Rust's growth left (`grown`). A loop of operations in Rust starts from the document itself, never from a clone,
    which has no block yet.
  - What the Rust dropped part-way through a call, the kernel gives back with `discard` at the same point.
  - A byte document has two forms, its block (`document.blood`) and the Rust struct as a view of it (`core/src/doc_block.rs`). Rust reads through
    `Deref`, writes through `DerefMut`, which drops the block, and makes one of a `DocumentView { .. }.into()`. A new field of a document, a layer or a
    channel goes into its record or its places, `doc_block_seal`, `doc_block_view`, and `blood_document.rs`'s odd values.
  - An operation on a document runs in `DrDocument::made`, and makes what the Rust's clone would be: every layer shared but the one changed
    (`with_layer`), the lists and names without room. What spare room it does leave it records as a `Room`. It asks first whether anything changes, and
    answers `NOTHING`. One that changes a style or a description keeps the layer's `RENDERS` and its knockout's flags right
    (`composite_walk::knockout`).
  - An edit of a list, a number or a name settles the new record (`bare`, `record_at`) and then makes the document (`like`, `with_lists`, `with_record`).
    Each keeps its own "nothing changed": two of the Rust's setters had none (`clipped`, `mask_enabled`) and answer a copy still.
  - What a rule asks of a Rust object is told once, when its block is made, as a record beside it (`core/src/doc_bindings.rs`'s `Told`; `Layer.source` and the
    like read it): a raster or a profile in it is the address it is known by, for comparing alone, never a handle. What takes the object
    itself (a table of sources, a description's kind) is asked of the host for the one layer.
  - What every edit ends with is `document_checks.blood`: `doc_op` asks `native_edit_fits`, then `detaching_invalid_sources`, both block to block. An operation
    that calls back into Rust half-way (a bake around a vector mask) answers a status of its own (`VECTOR`), and the adapter runs it again on what Rust made.
  - **A getter reads the block** (`core/src/doc_block_read.rs`: `record`, `entry`, `channel`, `parts`), never `.layers` of the document: one such read makes the
    whole view. What takes more than a field is a rule of `document_read.blood`. Code that edits a `DocumentView` in place reads its fields, since each
    question to the block after a write seals the document again.
  - `RUSTFLAGS="--cfg two_forms"` builds a core where every document that is read has been through its block since it was last written to: run any suite so.
  - A test of a new operation puts it in `block_faults.rs`'s list: a trap at each step, each block and allocation refused, a cancel at each
    checkpoint. Every test binary fails if a block is left at its end, so a test frees what it is handed.
- **A walk that finds midway which buffers it needs** (`style_walk.blood`): it tells its host what it knows (`Walk.run_of`'s flags), the host dresses what is Rust's
  and asks Blood how large each buffer is (`style_rooms`), and lends them all to one export that does the whole. So no rule of what is needed is written twice, and a trap
  frees them. A zeroed buffer at its most costs nothing until it is written (`Kept::room`); one that several strips use is cleared between them. What the budget
  charges midway is charged midway, by the walk (`Stack.charge`).
  - Where its accumulator lies and what its knockouts show are the walk's, handed to the host with each question, so one host serves a canvas and its strips.
  - Planes a Rust struct keeps as `Vec`s are lent as pictures of the borrowed slices, for the call (`composite_style::Effects`); a kernel that takes slices runs over them
    through `block.blood` (`laid`, `clipped`).
  - Two hosts in one call have a context each, and `Hosted::failed` of each is asked before the walk's own answer.
  - A `mut` parameter can't be handed back as a view: one function fills it, another builds the struct from it (`Styled.keep_footprint`, `footprint`).
- **A kernel reads through a closure** parameter, `read: (u64, mut [[f32; 4]]) -> () fails E`: a row's run
  from an index, or for scattered samples `([u64], mut …)`, a pixel's worth at once; never one sample.
  A Blood caller passes a closure over its slice, the export one that asks the host (`source.blood`). The
  Rust side wraps its closure in `blood_host::Hosted` and settles the answer with it, so its error or
  panic comes back as it was. Rust's threads stay Rust's: a kernel takes one band or tile.
- **The byte compositor is one walk** (`composite_walk.blood`), its host `core/src/composite_walk.rs`. A buffer needed midway is made by the host, which
  starts a walk of its own onto it, so it is charged and freed where it was. An export over samples takes a run of them (`[f32]`, three a colour), and
  the one-colour form is a run of one. A byte document's transfer is two tables, lent (`Transfer`).
- **Hoist a choice, not a statement**: a blend's kind is matched once a run. `round` is a dozen instructions: `float.rounded32` rounds and converts a code. A closure
  called at several places can't be inlined, and costs a call each.
- **A document's transfer stays in Rust** and is asked for a row or a batch at a time: `source.recolour` (`blood_host`'s
  `Recolour`) takes straight samples through it in place, each alpha kept. What two closures of one call
  share is a `std.cell.Cell`; a `mut` capture in both is refused.
- **A plane read more than once from its start** is a stream, `next: (bool, mut [[f32; 4]]) -> u64 fails E`
  (`source.pass`, `blood_host::streamed`), and a stack's frames are rows, `read(frame, y, mut row)`
  (`source.frame_row`, `blood_host::Frames`).
- **No struct holds a slice to write**, so state kept for each cell is one `@repr(C)` struct a cell, lent as one
  slice (`graph_cut.Node`).
- **A local that one closure changes cannot be read by the function's next closure** ("LenderKilled"): copy it into a new
  `let`, or give the second call a function of its own (`focus_stack.contend`). A closure's type can name no
  failure but `fails E`.
- **Buffers of a whole plane, a ring or a window are lent** where Rust had a message for a failed allocation;
  a kernel allocates its own rows, and what Rust took with `vec!`.
- **A filter of several stages keeps its order in Rust**, with its plan: each stage is an export that borrows
  its working memory for itself, so nothing is held longer than the plan charges. What a stage reads (a
  dehazed picture, a denoised base) is a Blood function over the reader (`hazed_run`, `base_run`); a Rust
  closure handed to a kernel only fetches pixels. Several box sums share one lent buffer
  (`sampling_box.BoxStream`).
- **Generic samples**: a function over stored samples is generic over a trait of plain conversions
  (`sampling.Unorm`: u8, u16; `gaussian_plane.Scalar`: u8, f32), a pixel is a slice of its planes
  with alpha last, and an f32 layer has an `extended` twin. An export names its type (`_u8`). Traits
  are pure and there are no const generics; a generic function that hands one slice to a closure and
  another back to its caller may be refused as a borrow, and is then written once for each type.
- **A closure over generic pixels is refused** ("LenderKilled", "view_escapes": `T` could be a view), so a kernel for
  bytes and u16 codes has its reader answer what it compares, in one type (`selection_similar.keyed8`, `keyed16`).
- **A walk that jumps asks for its places together**, a pixel's neighbours or a run's: what is asked of one place must
  not depend on another's answer (`selection_region.flood`, `selection_quick.grow`).
- **A struct of slices over an owner's `Vec`s** comes from a function that takes the slices
  (`patchmatch.masks(…) -> Plane from { hole, data, eligibility }`), never from the owner itself. What changes while the rest of a
  list of owners is read is taken out of its place first (`std.mem.take`, whose `T` needs `Storable`) and put back.
- **Two generic slices, one read and one written, count as one borrowing the other** ("live_view"), since `T` could be a
  view: hand values out through a closure in a concrete type, and store what a `T`-making function answers (`inpaint_em`'s
  `vote_into`).
- **A map a walk reads through is an export for each kind** (`puppet_render`'s `render_pose`, `render_projection`): the walk
  runs whole in Blood, and Rust's trait gives the call, not a point.
- **A walk whose pixel reads a list of parts, each with a buffer of its own**, is turned inside out: Rust walks batches of the
  run the kernel polled at, and each part is one pass over the batch in the list's order, so every pixel still takes its
  parts in that order (`cmyk_artwork_render`, a record's row in `cmyk_style_row`).
- **Memory whose size a kernel finds midway** is Rust's to allocate where that may fail: the kernel is two exports, and what
  the first leaves the second is lent to both (`puppet_arap`).
- **A binary64 answer an f32 or a byte hides** is tested where rounding is all that is left: an opaque ramp
  through 0 (`core/tests/common/kernel_parity.rs`), or an export of the sums.
- **A step that compares bits can turn a NaN's payload into a number** (`DisplayEncoding::decode_changed`): of two
  NaNs in one pixel, which an operation answers is the compiler's choice, and Rust's own builds differ, so
  such a test gives every NaN of its input one payload, and says so.
- **An oracle can be folded where the core was not.** A test's loop over a constant list lets rustc see an exponent the
  core learns as it runs, and `powf(0.5)` becomes a square root, one ulp from `pow` (Dot Gain 25 %). Read the core's own
  machine code (`cargo rustc --release --lib -- --emit=asm`) before deciding which side is wrong, and `black_box` the number.
- **A curve of the document's inside a kernel's formula** is a closure over a batch (`display_encoding`: `source.encoded`,
  `source.decoded`); a Rust closure run once in the middle of one cuts the kernel into the halves before and after it.
- **A parser reads through `read(offset, length)`**, exactly that many bytes or `None`, and allocates for a length the file
  states only once the file is known to hold it (`source.find_span`). Each sum says why it cannot wrap, or is checked as the Rust
  was; where the Rust's wrapped in release and a later check refused, it is `wrapping_sub` (`tiff_layers.scan`). A malformed file is
  tested against the oracle whole: cut at every length, spoilt, and at each limit from both sides (`common/tiff_inputs.rs`).
- **A file read from a stream** has its walk ask for one run after another, each from where the last ended, so the host need not seek
  (`indexed_io.gif_facts`); over a file in memory the same walk takes `source.held_span`.
- **A format module refuses with its sentence** (`refusal.blood`): `fail Refused { why }`, and `given(option, "…")?` for Rust's
  `ok_or("…")?`. The export takes `refusal: u64` last and answers `refusal.told(refusal, why)`; `blood_host::refusable` turns that
  into the `Err`. A signature inside a sentence is `refusal.signature`: `std`'s `trim_end` trims ASCII alone. No refusal is a code
  that both languages list. A text or a whole file a kernel makes goes out through `refusal.handed` or `bytes_handed`
  (`blood_host::Lists::text`, `bytes`).
- **A parsed file crosses as records over lent lists** (`icc_lut`'s `Facts` and `Held`): a first pass (`icc_lut_parse`) checks
  everything, takes the budgets and answers the records, each list's length and where in the file its samples are; Rust allocates,
  with its own sentence when it cannot; a second pass reads the samples and refuses nothing. A record names its part of the next list
  by the first one and a count, and one export then takes the whole model. The Rust type owns the lists and keeps its methods.
- **A packet that lies in the file crosses as where it lies** (`metadata.Record`), so the host copies it once; one a walk made goes
  out through a context of its own (`Lists::taken_by`). Sentences that are no refusal go out with `refusal.texts_handed`
  (`Lists::texts`), or one at a time where a file may earn a million (`psd_paths.say`, `Lists::each_text`), and pieces of a large file one at a time (`metadata_xmp_split`), so no second copy of the whole is held.
- **A crate's call in the middle of a walk** is made from Blood, through the handle Rust lends the walk (`tiff_float.numbers`, `open_profile.first_over`,
  inside `codecs::Tiff::walked`; a PNG's rows, `png_rows8_read.next_row`, inside `Png::walked`), each tag where the Rust read it, since a polled file counts its reads. What only Rust knows in
  between is a span of the host's (`precision_codec.stated`). The crate's text is a `codecs.Unread`.
- **A file a library lays out is written by one Blood walk** (`tiff_encode.write_image`, inside `codecs::tiff_written`, which owns the handle:
  freed after a refusal, it ends the open directory as the library's own drop does). Buffers of the host's that a strip is
  gathered from are laid into it by a closure of the host's, asked for a strip (`write_spots`).
- **A stream Rust writes asks what comes next** (`metadata_write.Step`): Blood looks at the bytes held back and answers a step, Rust
  makes it, and state changes only once the write has succeeded, so what follows a failed write is as it was.
- **A native table is read by a `native_stream.Reader`** (`native_sources.parse`), handed on by `Reader::lend` of the Rust reader and handed
  back past the table: numbers, takes and payload heads are asked of the host one by one, in the Rust's order, so the file's reads
  and its working limit answer as they did. A take is known by its place, a payload by its span, and neither crosses unless a check
  needs its bytes. A count is checked against its cap before anything is made for it; caps are `drdc_capacity`'s. Where a crate or
  `serde_json` answers in mid-record (a PNG's size, a comp's JSON), the parse is an export before it and one after (`drdc_read.layer_start`
  and `layer_rest`, `comps_native.opened` and `check_comp`).
- **What a document keeps has the room and the size the Rust's had**, since its retained bytes, plans and admissions count them, and a
  comparison with the batch before hides a slip: compare with the core before Blood. A list made for a stated count is made so still; one
  that grew by pushes is pushed again (`indexed_palette::grown`). A sentence it keeps is told in its pieces (`psd_paths.say_of`), which
  `blood_host::worded` lays down as `format!` does, or stays `format!`'s (`Repairs::warnings`). A value whose struct was laid out
  again to cross is counted at the size it had (`resources::Counted`).
- **A search through a list for every entry of it** has no way out of its loop (`comps_native.is_listed`), so that it is compared several
  at a time: with an early return, or `std.slice.any`, it took ten times as long as Rust's.
- **A native record is laid out as `native_stream.Fields`** and put field by field by the writer's own `append` (`put_fields`), so
  what a cancel or a full disk leaves is what it always left. A text or a payload is not copied: `own` says where the writer's next buffer
  goes, `announced` the same as one payload, `slot` after its length. Rust walks the document and asks for one record at a time.
  Pieces a plane stands between share one `@repr(C)` record of the numbers (`drdc.LayerRecord`), and `native_stream::gather` lays a
  record into the writer's scratch. A table's size, `encode` and `parse` are one module, `blood/<name>_native.blood`; the order of a
  file's conditional words is `drdc.WORDS`, and the typed file's `precision_native_write.WORDS`, whose runs end where a table is made
  that may refuse; the reader follows the same list, so a word that is only read stands in it too.
- **A tree a file holds crosses flat** (`precision_native_read.Pending`): one `@repr(C)` record each in the order its tables number
  them, lent by Rust for as many as the header declares, with a list of the order the file has them in. What a later table gives a
  record is written into it there (`precision_native_attach`), and what only Rust can find of one (a style's pad) is told as numbers.
- **A text the host holds is asked whether it is UTF-8** (`Reader.is_text`), not copied to look.
- **A PSD descriptor is a tree in Blood** (`psd_descriptor`): a kernel takes the body's bytes, `read(body)?`, asks `d.long(key)?`,
  `d.object(key)?` and the rest, and builds one with `entry(key, item)`, `object(class, items)` and, for an id, `id(b"…")`, for `write`.
  A key or a class is compared with `key.is(b"…")`, never lent: four bytes lie in the tree itself. No tree crosses: what a codec read, or
  writes one of, goes flat in a `Told`, bytes and u64 words in an order both know, an f64 as its bits (`Hear` in Rust).
- **A parsed style crosses as its settings** (`psd_style_settings`): an object of the style JSON's own keys, each number raw, told flat. Rust
  makes the JSON of it, which its parser clamps, quantizes and refuses as every style's. What only a document can finish crosses as
  what it is made of: a colour as the file's numbers, a pattern as its place in the file's table. A refusal Rust met after that parse is
  told beside the settings, not refused. A style to write is told field by field and heard as a record (`psd_style_records`), its
  colours already the document's. A list a lenient reader fills is told as an effect's type and a reason, in its order.
- **An op's `params` are read where the host has them** (`json_value.Held`): a kernel asks `params.number(key, default)?`, `flag`,
  `nested`, `list` and `item(i)`, each a call for that one value, so a large object is never held twice; `None` is a malformed layer,
  answered as 3. What a kernel builds is a tree (`Params`), told flat. No number is written as text in Blood: an f64 goes as its bits,
  a whole one apart, since JSON shows which it was. A colour that only a profile can finish goes as `Authored`. The parser that
  has the last word on a range stays Rust's, so tests hold the params themselves to the oracle's: a CMYK photo filter's parser alone
  takes half a millisecond.
- **A file's tree is freed before its answer is handed over**: the export returns what is told from a function that took the tree, and a
  library is read a style at a time. A list of a known count is given `with_capacity`, bounded by what is left of the file (`psd_descriptor.room`).
- **The smallest buffer is 24 bytes, 32 with the allocator's rounding**, where Rust's `Vec` of four takes 16: of what a file may hold by the
  million, keep short bytes in the value (`psd_descriptor.Id`) and short text in a `str` that was given no capacity (`icc.utf16_lossy`).
- **A float in a sentence is written by Rust**, from the number Blood tells: `"$v"` has the form of `{:?}`, not `{}`, and where two shortest
  texts are as near (1358116269111633.25) it picks the other one.
- **A nested pattern that hands out a view escapes** (`.Some(.Object(v)) => .Some(v)`): find the place, then ask the item there for its
  view in a function of its own (`Descriptor.object`).
- **A container answers places** (`psd_container`): its header as one `Head`, each section and block as a start and an end, which Rust
  cuts out of the file it holds. A text the Rust side keeps as `&'static str` is known by its place in Blood's list, which Rust asks for
  once (`psd_raster_masks::loss`).
- **Names out of a file key a sorted list, not a `Map`** (`xmp_rdf.Names`): `std.Map` hashes without a seed, so a crafted file's could
  all meet in one slot, and `std.SecureMap` needs the system's random numbers. Names kept as a walk goes lie on shelves (`psd_paths.Seen`):
  one list moves half of itself for each, and a crafted file has a million.
- **A name may be most of a file**: move it on (`std.mem.take`, `refusal.trimmed_of`, `std.text.into_bytes`) where Rust moved it, since
  `std.bytes.of_str` and `clone` copy, and count a list of millions before it is made.
- **Sums over the host's records that a kernel needs midway** are asked for: what to add up goes out as lists, and a `Values` context
  answers (`psd_comp_limits.weights`), so the file is parsed once.
- **A walk of a document tells what it finds** as one `@repr(C)` record an entry over one buffer of texts, each text a start and an end
  in it (`psd_export_preflight::Entries`), so no name is held twice and Blood goes over the whole without asking.
- **A result whose length is found only by making it** is counted first, then made in place (`psd_export_encode.count_rows`, `pack_rows`):
  nothing is made at its worst case, and nothing is copied out.
- **A block whose fields keep their places in either byte order** is turned where it lies (`tiff_layers_order`): the host lends one copy, and
  what changes length is told, for the host to splice.
- **A file the host appends to midway** (a strip a row at a time, the records) crosses as one `Fields` for each stretch between, all from
  one plan (`tiff_layers_write.layout`), so every offset and refusal comes before the first byte.
- **A crate the port replaces** stays a dev-dependency, its parity test's oracle as it is (`psd_layer_records`): only what the core used
  of it is ported, with its license notice at the head of the file and in the app's acknowledgements. Where it panicked and a caller
  caught that, the port refuses with the caller's sentence, at the same point.
- **A constant a script reads out of a source file** (`scripts/*-admission/measure.py`) takes the script's path and pattern with it
  when it moves: grep `scripts/` for the file's name.
- **A module that owns files keeps every file call, flush and their order in Rust** (`tile_pool`): Blood has the layout and the sums. Its
  test runs the live module and the oracle over a folder each and compares the files.
- **What a sentence quotes may be as long as the file** (a `.cube`'s field): the kernel answers its place and why, and Rust words it, since a
  sentence made in Blood is held three times on its way out; a profile's name is put in by the host where the sentence has `{name}` (`Lists::naming`). Of a list the file may not have that long, only the count is kept
  (`cube_file.MAX_ENTRIES`).
- **`std.num.parse_f64_bytes` is Rust's `parse::<f64>()`** (60 million spellings, halfway cases among them); **`std.text.lower` is not Rust's
  `to_lowercase`** (`İ`, a last `Σ`), so a set of names is the host's, asked as a file whose spans are found while new (`zip_store.asked`).
- **A kernel that gains a caller may stop being inlined in the old ones**, which then slow by a tenth: time those too, and give the small body
  `@inline(always)` (`composite_layer.over_run`, `style_composite.mix_premultiplied`).
- **A tree Rust resolved crosses as flat lists of records**, each node naming its children's range and its mask's and style's places
  (`composite_region`); what varies by the pixel is asked by the run, under the node's place.
- **Two flags of one export** are bits of a `u32` (`tiff_view`'s form): the linter refuses two `bool` parameters, `mut` ones too.
- The port's tests are mounted in `core/tests/suite_blood.rs` (batches 3e to 3k-2), `suite_blood_2.rs` (3l to 4.3),
  `suite_blood_3.rs` (4.4 on), `suite_blood_4.rs` (the PSD batches, 4.9 to 4.12), `suite_blood_5.rs` (the native file's reader, the
  typed file's writer), `suite_blood_6.rs` (4.13), `suite_blood_7.rs` (4.19, the typed file's reader), `suite_blood_8.rs` (4.14,
  4.15), `suite_blood_9.rs` (4.17a), `suite_blood_10.rs` (4.16, 4.17b, 4.17c), `suite_blood_11.rs`, `suite_blood_13.rs` and `suite_blood_14.rs` (Phase 5) and
  `suite_blood_12.rs` (Phase 4b). A suite's limit is 600 s. Another program that flushes the disk
  holds up every write, so a test with thousands of files shares them among threads, each rewriting one of its own (`Openers`).
- **Cancellation** is the host's: a kernel checks its `doctored.job.JobContext` at the points the
  Rust kernel polled, and answers 2 when told to stop. The core tests compare the poll counts.
- **A third-party codec** is called through `codecs.blood`, the crate `codecs/`'s `drc_*` calls (`designs/blood-port-codecs.md`), by a kernel
  itself: `known` turns the crate's 0, a library's panic, into a trap, and a buffer it hands over (`Handed`) is freed with `bytes_free` or goes
  out through a `mut` argument to the host (`metadata_scan`, `iccp_profile`, `flat_rgba8`). Samples a handle keeps are read and overwritten in batches
  (`dr_image.straighten`). Neither the interpreter nor `blood test` is linked with it.
- **Halves** are `std.f16`'s, the `half` crate's for every value there is, a NaN's bits too (`tiff_float.export_halves`, by runs).
- **Floats as Rust has them** (`float.blood`): `rem_euclid32`, `total_order32`, and a float `sum()`
  starts from −0.
- **Powers, exponentials and trigonometry are the system's** (`libm.blood`), the functions Rust
  calls: Blood's `std` rounds some results the other way. rustc turns `2f64.powf(y)` into `exp2(y)`,
  `4f64.powf(y)` into `exp2(2y)`,
  and `sin_cos`, or a `sin` beside a `cos` of the same value, into one call (`Libm.sin_cos`, in f32
  `sin_cosf`) whose sine is not always `sin`'s.
- **A function as an argument crosses as a code** Blood looks up (`blend_exports.blood`'s `kind_from`),
  never as a pointer, so a kernel runs whole on one side. A caller's closure that reads pixels stays in
  Rust, and what it reads crosses a row at a time (`retouch_brush`). Port what a kernel calls before it.
- **A document's reader stays in Rust.** A kernel that reads layers through a closure is cut at its reads:
  Blood says where to read, Rust fills a buffer (an absent sample as NaN where the kernel then refuses it
  the same way), Blood goes on (`align_distortion_match`).
- **A number an answer hides gets an export for its test.** A search settles before its objective's last
  bits do, and a distance that is only compared never shows them, so the test reads them directly
  (`drb_vignette_objective`, `drb_feature_distance`, `drb_focus_area_numbers`), as it reads a search's whole state where
  the order of its visits decides a tie (`graph_cut`'s nodes).
- **A plain choice** (a bevel's style, a gradient's) crosses as its place in the Rust enum, `style as u32`, and Blood reads it
  back with the enum's `from_code` (`style_model.blood`): the two declarations keep one order, and a test runs every value.
  A document's optional number whose NaN already reads as none crosses as NaN (`style_contour`'s Range).
- **A module's `//!` doc stays with the Rust module** while that exists; item docs and the comments in
  the code move to Blood. A Rust module only Blood would call is removed, its doc moving too, with
  its lines in `core/MODULES.md` and `KERNEL_MODULES`.
- **Memory a kernel fills as it goes** (an edge map's tiles) is allocated by Rust at its most, zeroed and so untouched,
  and lent with a count of what is used; Rust marks it lent, so a trap drops what it held (`edge_map.rs`).
- **`sort_unstable_by` leaves equal keys in an order of its own.** Where that order shows (in a charge, a checkpoint count),
  Rust sorts for the kernel (`Source.sort_extents`); elsewhere any sort will do, and the test puts equal keys in one order
  before it compares.
- **A result whose length the caller cannot know** goes out through `source.lists` (`blood_host::Lists`): bytes, counts,
  numbers and points. A plane Rust failed to allocate is lent empty, and the kernel refuses when it comes to it.
- **A slice cut inside a struct literal "escapes"**: cut it at the call, and build the struct from the whole parameter
  (`path_geometry.contour`).
- **`select_nth_unstable` leaves its two sides in an order of its own.** A Hoare selection stands for it only where
  the sides are split again to the end by keys no two of which are equal (`matting_samples`), or are never read.
- **Constants**: an f32 literal takes its `f32` suffix (an annotated one can round wrong, issue 535)
  and an f16 constant is written as raw bits. A comparison that can meet a signaling NaN is not
  joined to another with `||` (issue 1770). The smaller or larger of two floats is
  `doctored.float.min32` and its siblings, never `std`'s.
- **A `mut` slice parameter handed whole to a closure is only readable after it.** Take its length, hand on
  `mut row[0..n]`, then go on writing. A trait has no supertraits: a bound names each.
- **Port, do not rewrite.** A module keeps the Rust's structure, names, order of operations and
  comments wherever Blood can express them; only what the language lacks (`dyn`, stored closures,
  type aliases) changes shape. There is no speed limit on this branch: a slower port is noted in the
  status doc, not tuned. (`brush_overlay` was tuned before this rule and stays as it is.)
- A compiler upgrade is a batch of its own: change the pin, run the canaries, then `make gate`.
