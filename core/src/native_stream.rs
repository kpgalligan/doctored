//! The native (`.doctored`, legacy `.rz`) readers' and writers' I/O: a bounds-checked
//! [`Reader`] over either a caller's byte slice or an open file, and the
//! [`NativeSink`] a writer streams into (a `Vec<u8>` or a temporary file).
//! Both readers drive it over a file: the typed one (`open_native`, through
//! [`NativeFile::open`]) and, since 13C-2b, the 8-bit one (`DrDocument::open`,
//! through [`NativeFile::open_byte`]).
//!
//! **Reading a file.** Nothing maps or buffers the whole file. Every read is
//! a positional `pread` (`FileExt::read_at`) at an offset the reader already
//! checked against the length it saw at open, so a file truncated or grown
//! by another process can only make a read come back short, which is an
//! `Err` ("high-depth native file shrank during read", or "native file
//! shrank during read" for a byte file), never a panic and never a SIGBUS
//! (the reason this is a stream and not an `mmap`). Bytes appended after the
//! open are never read: the length is fixed at open.
//!
//! Two kinds of field come out of a file. A SPAN ([`Reader::take_payload`])
//! is a pixel payload — a raster PNG (8- or 16-bit), a float raster, a mask
//! or channel plane, an RSRC asset's PNG or f32 body, a skipped SOCT entry —
//! recorded as an offset and a length and read again only when it decodes
//! ([`Payload`]). Everything else is a SMALL TAKE ([`Reader::take`]): a
//! slot, a table, a WARP original, a RAW or RBIN blob. In file mode a take
//! is copied into an arena that lives as long as the [`NativeFile`], so it
//! can be borrowed exactly as a slice of a whole buffer was; each arena
//! allocation is admitted against the caller's working limit first (a byte
//! file has none: its limit is `u64::MAX`). The numeric getters read through
//! a 1 MiB read-ahead and are not counted.
//!
//! **What the reader holds** ([`Reader::held_bytes`]): the bytes `take`
//! returned plus [`NATIVE_STREAM_WINDOW_BYTES`], counted the same way over a
//! slice and over a file, so `parse_native` and `open_native` admit the same
//! figure. The typed plan's held term is `encoded_bound − streamed +
//! NATIVE_STREAM_WINDOW_BYTES` (`precision_native_plan`), which dominates it;
//! the 8-bit plan's is the same over its own bounds (`drdc_reopen_plan`).
//!
//! **Writing.** A writer appends through [`NativeSink`]: a `Vec<u8>` (the
//! in-memory twin) or a [`FileSink`], a 1 MiB `BufWriter` over the temporary
//! file `save_atomically` renames into place. Both can rewrite bytes already
//! put ([`NativeSink::patch`], [`NativeSink::truncate`]), which the 8-bit PNG
//! row encoder (`png_rows8`) needs for a length it knows only after the
//! stream; the tile pool's skeleton sink cannot, and that encoder measures
//! first there.
//!
//! **Blood's half** (`blood/native_stream.blood`): a table ported to Blood is read there by a `Reader` of its own, which goes on from
//! this one ([`Reader::lend`]) and asks here for each number, each take and each payload's head, so the file is read as it was. A
//! record ported to Blood is laid out there as fields, and [`put_fields`] puts them one by one. The cursor and its reads of one
//! number are in both languages while a parser is Rust.

use std::cell::{Cell, RefCell};
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Cursor, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::FileExt;

use crate::blood_host::{Hosted, Lists};
use crate::precision_image::{admit, BOOKKEEPING_BYTES};

/// The fixed transient the streamed reader and writer hold beside the
/// document, charged on both sides of the typed plan. Reader: the 1 MiB
/// numeric read-ahead plus one payload's 1 MiB section buffer (a PNG
/// decoder's `BufReader`, a float row block, a plane block). Writer: the
/// 1 MiB `BufWriter` plus the IDAT window (under 256 KiB). Both sum to at
/// most 2.25 MiB; 4 MiB leaves the rest for the allocator's rounding of
/// those buffers and the decoder's own small state, which the reader's
/// measurement (`precision_native_plan`'s `# Streamed reader and writer
///`) covers.
pub(crate) const NATIVE_STREAM_WINDOW_BYTES: u64 = 4 * 1024 * 1024;

/// The numeric read-ahead and a payload reader's section buffer: one MiB
/// each, so a header of many small fields costs one `pread` per MiB rather
/// than one per field.
const READ_AHEAD_BYTES: usize = 1024 * 1024;
const SECTION_BUFFER_BYTES: usize = 1024 * 1024;
/// The writer's `BufWriter`: large enough that a 64 KiB `append` chunk never
/// reaches the file as a write of its own.
const SINK_BUFFER_BYTES: usize = 1024 * 1024;

const END: &str = "unexpected end of file";

/// The two sentences a [`NativeFile`] answers in its reader's words: a read
/// that came back short, and an input buffer that could not be allocated.
struct Words {
    shrank: &'static str,
    allocation: &'static str,
}

/// The typed reader's (pinned by its tests).
const TYPED: Words = Words {
    shrank: "high-depth native file shrank during read",
    allocation: "could not allocate high-depth native input",
};

/// The 8-bit reader's.
const BYTE: Words = Words {
    shrank: "native file shrank during read",
    allocation: "could not allocate native input",
};

/// Where a typed writer's bytes go.
pub(crate) trait NativeSink {
    /// The bytes written so far.
    fn position(&self) -> u64;
    /// Appends `bytes`.
    fn put(&mut self, bytes: &[u8]) -> Result<(), String>;
    /// Makes room for `additional` more bytes; `false` when it cannot. A
    /// `Vec` reserves exactly, as the writers did before the sink (each
    /// caller keeps its own allocation-failure sentence); a file needs no
    /// room.
    fn reserve(&mut self, _additional: usize) -> bool {
        true
    }
    /// A raster payload offered whole before it is encoded (13C-1): `true`
    /// when the sink took it, and the writer then writes nothing for it.
    /// The tile pool's skeleton sink takes it as tile keys; a file or a
    /// `Vec` never does, so a save's bytes do not change.
    fn raster(&mut self, _raster: RasterRef<'_>) -> Result<bool, String> {
        Ok(false)
    }
    /// The next `len` bytes the writer puts are one payload (a mask or
    /// channel plane, a RAW payload, an embedded 8-bit source PNG): the
    /// skeleton sink keys them in chunks (13C-1). A no-op elsewhere.
    fn begin_blob(&mut self, _len: u64) -> Result<(), String> {
        Ok(())
    }
    /// Whether [`Self::patch`] and [`Self::truncate`] work: a file and a
    /// `Vec` rewrite, the skeleton sink (which keys bytes as they arrive)
    /// does not.
    fn rewrites(&self) -> bool {
        true
    }
    /// Overwrites `bytes.len()` bytes already put, from offset `at`.
    fn patch(&mut self, _at: u64, _bytes: &[u8]) -> Result<(), String> {
        Err("native sink cannot rewrite its bytes".into())
    }
    /// Cuts the output back to its first `at` bytes; the next put lands at
    /// `at`.
    fn truncate(&mut self, _at: u64) -> Result<(), String> {
        Err("native sink cannot rewrite its bytes".into())
    }
}

/// A tiled raster at one of the native writers' payload sites, each site
/// fixing its sample type and the encoder that writes it (`pool_skeleton`).
#[derive(Clone, Copy)]
pub(crate) enum RasterRef<'a> {
    /// A byte layer record's RGBA8 PNG (`drdc`).
    Rgba8Png(&'a crate::tile_store::TilePlane<[u8; 4]>),
    /// A typed record's or master's stored RGBA16 PNG
    /// (`precision_png::put_native_png`).
    Rgba16Png(&'a crate::tile_store::TilePlane<[u16; 4]>),
    /// A float record's or master's f32 samples (`float_native::put_samples`).
    Float(&'a crate::tile_store::TilePlane<[f32; 4]>),
    /// A CMYK record's CMYKA16 rows (`cmyk_native::put_payload`).
    Cmyk(&'a crate::tile_store::TilePlane<[u16; 5]>),
    /// A byte mask record's raw rows (`drdc::put_runs`).
    Gray8Raw(&'a crate::tile_store::TilePlane<u8>),
    /// A byte channel's PNG record (`drdc::put_channel_png`).
    Gray8Png(&'a crate::tile_store::TilePlane<u8>),
    /// A typed mask or channel plane's samples
    /// (`precision_native::put_plane_samples`).
    Gray16Raw(&'a crate::tile_store::TilePlane<u16>),
    /// An embedded 8-bit source's PNG record
    /// (`native_sources::put_source_png8`).
    Rgba8SourcePng(&'a crate::tile_store::TilePlane<[u8; 4]>),
}

impl NativeSink for Vec<u8> {
    fn position(&self) -> u64 {
        self.len() as u64
    }
    fn put(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.extend_from_slice(bytes);
        Ok(())
    }
    fn reserve(&mut self, additional: usize) -> bool {
        self.try_reserve_exact(additional).is_ok()
    }
    fn patch(&mut self, at: u64, bytes: &[u8]) -> Result<(), String> {
        let start = usize::try_from(at).map_err(|_| "native sink patch out of range")?;
        let slot = start
            .checked_add(bytes.len())
            .and_then(|end| self.get_mut(start..end))
            .ok_or("native sink patch out of range")?;
        slot.copy_from_slice(bytes);
        Ok(())
    }
    fn truncate(&mut self, at: u64) -> Result<(), String> {
        let at = usize::try_from(at)
            .ok()
            .filter(|&at| at <= self.len())
            .ok_or("native sink truncate out of range")?;
        Vec::truncate(self, at);
        Ok(())
    }
}

/// The ends in a record's [`Lists`] that are none (`Fields` in `blood/native_stream.blood`): here goes the writer's next buffer,
/// and the same announced as one payload.
const OWN: usize = usize::MAX;
const ANNOUNCED: usize = usize::MAX - 1;

/// What a layout hands over, or the sentence it refuses with. It is handed the context its fields go to and its refusal's.
pub(crate) fn laid(layout: impl FnOnce(u64, u64) -> i32) -> Result<Lists, String> {
    let refusals = Hosted::new(&());
    let made = Lists::taken(|fields| layout(fields, refusals.context()));
    match refusals.failed() {
        Some(why) => Err(why),
        None => made.map(|(_, lists)| lists),
    }
}

/// Puts the record that `layout` hands over, field by field, through the writer's own `put`; `own` are the writer's buffers the
/// record names, in its order.
pub(crate) fn put_fields(
    out: &mut dyn NativeSink,
    layout: impl FnOnce(u64, u64) -> i32,
    own: &[&[u8]],
    put: impl FnMut(&mut dyn NativeSink, &[u8]) -> Result<(), String>,
) -> Result<(), String> {
    put_each(out, &laid(layout)?, own, put)
}

fn put_each(
    out: &mut dyn NativeSink,
    fields: &Lists,
    own: &[&[u8]],
    mut put: impl FnMut(&mut dyn NativeSink, &[u8]) -> Result<(), String>,
) -> Result<(), String> {
    let (mut from, mut own) = (0, own.iter());
    let mut own = || *own.next().expect("a record names buffers it was given");
    for &end in &fields.counts {
        match end {
            OWN => put(out, own())?,
            ANNOUNCED => {
                let buffer = own();
                out.begin_blob(buffer.len() as u64)?;
                put(out, buffer)?;
            }
            _ => {
                put(out, &fields.bytes[from..end])?;
                from = end;
            }
        }
    }
    Ok(())
}

/// A record that is laid out already, into memory.
pub(crate) fn put_laid(out: &mut Vec<u8>, fields: &Lists, own: &[&[u8]]) -> Result<(), String> {
    put_each(out, fields, own, |out, bytes| out.put(bytes))
}

/// A run of samples, little-endian, into memory.
pub(crate) fn put_words(out: &mut Vec<u8>, run: &[u16]) {
    let start = out.len();
    out.resize(start + 2 * run.len(), 0);
    crate::blood::native_bytes16(run, &mut out[start..]);
}

/// [`put_fields`] into memory.
pub(crate) fn gather(
    out: &mut Vec<u8>,
    layout: impl FnOnce(u64, u64) -> i32,
    own: &[&[u8]],
) -> Result<(), String> {
    put_laid(out, &laid(layout)?, own)
}

/// The temporary file a typed save streams into.
pub(crate) struct FileSink {
    out: BufWriter<File>,
    written: u64,
    path: String,
}

impl FileSink {
    /// Creates `temporary`; errors name the destination `path`.
    pub(crate) fn create(temporary: &str, path: &str) -> Result<Self, String> {
        let file = File::create(temporary).map_err(|e| format!("failed to write {path}: {e}"))?;
        Ok(Self {
            out: BufWriter::with_capacity(SINK_BUFFER_BYTES, file),
            written: 0,
            path: path.to_string(),
        })
    }

    /// Flushes the buffer to the file.
    pub(crate) fn finish(self) -> Result<(), String> {
        let path = self.path;
        self.out
            .into_inner()
            .map_err(|e| format!("failed to write {path}: {}", e.error()))?;
        Ok(())
    }
}

impl NativeSink for FileSink {
    fn position(&self) -> u64 {
        self.written
    }
    fn put(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.out
            .write_all(bytes)
            .map_err(|e| format!("failed to write {}: {e}", self.path))?;
        self.written += bytes.len() as u64;
        Ok(())
    }
    /// Flushes the buffer, then writes `bytes` at `at` with a positional
    /// write, which leaves the file's cursor at its end.
    fn patch(&mut self, at: u64, bytes: &[u8]) -> Result<(), String> {
        if at
            .checked_add(bytes.len() as u64)
            .is_none_or(|end| end > self.written)
        {
            return Err("native sink patch out of range".into());
        }
        self.out
            .flush()
            .and_then(|()| self.out.get_ref().write_all_at(bytes, at))
            .map_err(|e| format!("failed to write {}: {e}", self.path))
    }
    /// Flushes the buffer, shortens the file to `at` and moves the cursor
    /// there.
    fn truncate(&mut self, at: u64) -> Result<(), String> {
        if at > self.written {
            return Err("native sink truncate out of range".into());
        }
        self.out
            .flush()
            .and_then(|()| self.out.get_ref().set_len(at))
            .and_then(|()| self.out.get_mut().seek(SeekFrom::Start(at)).map(|_| ()))
            .map_err(|e| format!("failed to write {}: {e}", self.path))?;
        self.written = at;
        Ok(())
    }
}

/// An open native file: its handle, the length seen at open, and the arena
/// that holds every small take until the file is dropped.
pub(crate) struct NativeFile {
    file: File,
    length: u64,
    path: String,
    arena: RefCell<Vec<Box<[u8]>>>,
    arena_bytes: Cell<u64>,
    limit: u64,
    other_retained: u64,
    words: &'static Words,
    /// The positional reads made, for the tests that count them.
    reads: Cell<u64>,
}

impl NativeFile {
    /// Opens `path` for streamed reading: a regular file, at most
    /// `precision_native::MAX_NATIVE_BYTES` long, and the reader's fixed
    /// window admitted against `limit` beside `other_retained`.
    pub(crate) fn open(path: &str, limit: u64, other_retained: u64) -> Result<Self, String> {
        crate::precision_codec::require_regular_input(path)?;
        let file = File::open(path).map_err(|e| format!("failed to read {path}: {e}"))?;
        let length = file
            .metadata()
            .map_err(|e| format!("failed to inspect {path}: {e}"))?
            .len();
        if length > crate::precision_native::MAX_NATIVE_BYTES {
            return Err("high-depth native file exceeds the encoded size limit".into());
        }
        admit(
            NATIVE_STREAM_WINDOW_BYTES,
            BOOKKEEPING_BYTES,
            other_retained,
            limit,
        )?;
        Ok(Self {
            file,
            length,
            path: path.to_string(),
            arena: RefCell::new(Vec::new()),
            arena_bytes: Cell::new(0),
            limit,
            other_retained,
            words: &TYPED,
            reads: Cell::new(0),
        })
    }

    /// Opens `path` for the 8-bit reader (13C-2b): an I/O failure is
    /// `failed to read {path}: …`, the sentence the whole-file read it
    /// replaces answered. No length cap and no working-limit admission, since
    /// the byte open takes no limit (its record caps bound what it decodes):
    /// the limit is `u64::MAX` with nothing else retained, so every arena
    /// take passes.
    pub(crate) fn open_byte(path: &str) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| format!("failed to read {path}: {e}"))?;
        let length = file
            .metadata()
            .map_err(|e| format!("failed to read {path}: {e}"))?
            .len();
        Ok(Self {
            file,
            length,
            path: path.to_string(),
            arena: RefCell::new(Vec::new()),
            arena_bytes: Cell::new(0),
            limit: u64::MAX,
            other_retained: 0,
            words: &BYTE,
            reads: Cell::new(0),
        })
    }

    /// The positional reads made so far.
    pub(crate) fn reads(&self) -> u64 {
        self.reads.get()
    }

    /// The length seen at open.
    pub(crate) fn len(&self) -> u64 {
        self.length
    }

    /// Fills `buf` from `offset`; a short read means the file shrank.
    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), String> {
        let mut done = 0;
        while done < buf.len() {
            self.reads.set(self.reads.get() + 1);
            match self.file.read_at(&mut buf[done..], offset + done as u64) {
                Ok(0) => return Err(self.words.shrank.into()),
                Ok(n) => done += n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(format!("failed to read {}: {e}", self.path)),
            }
        }
        Ok(())
    }

    /// Admits `n` more arena bytes, then reads `[offset, offset + n)` into a
    /// new arena box and lends it for the file's lifetime.
    fn take(&self, offset: u64, n: usize, ahead: &mut ReadAhead) -> Result<&[u8], String> {
        let total = self
            .arena_bytes
            .get()
            .checked_add(n as u64)
            .ok_or("high-depth native byte overflow")?;
        admit(
            total,
            NATIVE_STREAM_WINDOW_BYTES + BOOKKEEPING_BYTES,
            self.other_retained,
            self.limit,
        )?;
        let mut data = Vec::new();
        data.try_reserve_exact(n)
            .map_err(|_| self.words.allocation)?;
        data.resize(n, 0);
        if n <= READ_AHEAD_BYTES / 2 {
            data.copy_from_slice(ahead.bytes(self, offset, n)?);
        } else {
            self.read_exact_at(offset, &mut data)?;
        }
        // The pointer is taken from the box only after it is stored: moving a
        // `Box` by value retags it as unique, which would invalidate a pointer
        // taken before the move (Stacked Borrows; Miri flags it).
        let (pointer, length) = {
            let mut arena = self.arena.borrow_mut();
            arena.push(data.into_boxed_slice());
            let slot = arena.last().ok_or("high-depth native arena is empty")?;
            (slot.as_ptr(), slot.len())
        };
        self.arena_bytes.set(total);
        // SAFETY: the pointer comes from the box as stored in the arena, after
        // its last by-value move. The box's heap allocation never moves (a
        // later push that reallocates the `Vec` copies only the box pointers
        // and never retags them), and the arena only grows: no box is removed
        // or freed before `self` drops. The returned slice borrows `self`, so
        // it cannot outlive the arena, and nothing ever writes to an arena box
        // after this point.
        Ok(unsafe { std::slice::from_raw_parts(pointer, length) })
    }
}

/// The numeric getters' read-ahead over a file: one MiB from the last miss.
#[derive(Default)]
struct ReadAhead {
    bytes: Vec<u8>,
    at: u64,
}

impl ReadAhead {
    /// `[offset, offset + n)`, which the caller has checked lies inside the
    /// file, from the buffer, refilled from `offset` on a miss.
    fn bytes(&mut self, file: &NativeFile, offset: u64, n: usize) -> Result<&[u8], String> {
        let start = offset.wrapping_sub(self.at);
        if offset < self.at || start + n as u64 > self.bytes.len() as u64 {
            let want = (file.len() - offset).min(READ_AHEAD_BYTES as u64) as usize;
            if self.bytes.capacity() < READ_AHEAD_BYTES {
                self.bytes
                    .try_reserve_exact(READ_AHEAD_BYTES)
                    .map_err(|_| file.words.allocation)?;
            }
            self.bytes.resize(want, 0);
            // A failed fill leaves nothing valid behind.
            self.at = offset;
            if let Err(e) = file.read_exact_at(offset, &mut self.bytes) {
                self.bytes.clear();
                return Err(e);
            }
            return Ok(&self.bytes[..n]);
        }
        let start = start as usize;
        Ok(&self.bytes[start..start + n])
    }
}

enum Source<'a> {
    Slice(&'a [u8]),
    File {
        file: &'a NativeFile,
        ahead: ReadAhead,
    },
}

impl<'a> Source<'a> {
    /// The `n` bytes at `at`, which the input holds, lent for as long as it is there.
    fn take(&mut self, at: u64, n: usize) -> Result<&'a [u8], String> {
        match self {
            Source::Slice(bytes) => Ok(&bytes[at as usize..at as usize + n]),
            Source::File { .. } if n == 0 => Ok(&[]),
            Source::File { file, ahead } => {
                let file: &'a NativeFile = file;
                file.take(at, n, ahead)
            }
        }
    }

    /// A number's bytes at `at`, through the read-ahead.
    fn number(&mut self, at: u64, out: &mut [u8]) -> Result<(), String> {
        match self {
            Source::Slice(bytes) => out.copy_from_slice(&bytes[at as usize..][..out.len()]),
            Source::File { file, ahead } => {
                out.copy_from_slice(ahead.bytes(file, at, out.len())?);
            }
        }
        Ok(())
    }
}

/// What a kernel reads of a [`Reader`]'s input (`Source.native_read` and its two fellows in `blood/source.blood`), with its takes.
pub(crate) struct NativeReads<'r, 'a> {
    source: RefCell<&'r mut Source<'a>>,
    takes: RefCell<Vec<&'a [u8]>>,
}

impl NativeReads<'_, '_> {
    /// The bytes at `at`: a number's, or a payload's head, which no read-ahead is filled for.
    pub(crate) fn read(&self, at: u64, ahead: bool, out: &mut [u8]) -> Result<(), String> {
        let mut source = self.source.borrow_mut();
        match &**source {
            Source::File { file, .. } if !ahead => file.read_exact_at(at, out),
            _ => source.number(at, out),
        }
    }

    /// Takes the `n` bytes at `at`, and answers their place among the takes.
    pub(crate) fn take(&self, at: u64, n: usize) -> Result<usize, String> {
        let slice = self.source.borrow_mut().take(at, n)?;
        let mut takes = self.takes.borrow_mut();
        takes.push(slice);
        Ok(takes.len() - 1)
    }

    pub(crate) fn taken(&self, place: usize) -> &[u8] {
        self.takes.borrow()[place]
    }
}

/// Bounds-checked little-endian reader over a typed or byte DRDC body.
pub(crate) struct Reader<'a> {
    source: Source<'a>,
    pos: u64,
    taken: u64,
}

impl<'a> Reader<'a> {
    pub(crate) fn new(bytes: &'a [u8]) -> Self {
        Self {
            source: Source::Slice(bytes),
            pos: 0,
            taken: 0,
        }
    }

    pub(crate) fn over_file(file: &'a NativeFile) -> Self {
        Self {
            source: Source::File {
                file,
                ahead: ReadAhead::default(),
            },
            pos: 0,
            taken: 0,
        }
    }

    fn len(&self) -> u64 {
        match &self.source {
            Source::Slice(bytes) => bytes.len() as u64,
            Source::File { file, .. } => file.len(),
        }
    }

    /// Runs a kernel that reads on from here, and answers the takes it made, by place, and its `N` lists. The kernel is handed the
    /// context it reads through, its cursor (`resumed` in `blood/native_stream.blood`), the lists' contexts and the refusal's.
    pub(crate) fn lend<const N: usize>(
        &mut self,
        kernel: impl FnOnce(u64, &mut [u64; 3], [u64; N], u64) -> i32,
    ) -> Result<(Vec<&'a [u8]>, [Lists; N]), String> {
        let mut cursor = [self.len(), self.pos, self.taken];
        let reads = NativeReads {
            source: RefCell::new(&mut self.source),
            takes: RefCell::default(),
        };
        let (host, refusals) = (Hosted::new(&reads), Hosted::new(&()));
        let (context, refusal) = (host.context(), refusals.context());
        let made = Lists::taken_by(|lists| kernel(context, &mut cursor, lists, refusal));
        // The file's own failure, else the table's refusal.
        if let Some(why) = host.failed().or_else(|| refusals.failed()) {
            return Err(why);
        }
        let (_, lists) = made?;
        let takes = reads.takes.into_inner();
        [_, self.pos, self.taken] = cursor;
        Ok((takes, lists))
    }

    /// The `len` bytes at `at` as a span, which a kernel has found the input to hold.
    pub(crate) fn span(&self, at: u64, len: u64) -> Payload<'a> {
        match &self.source {
            Source::Slice(bytes) => Payload::Bytes(&bytes[at as usize..(at + len) as usize]),
            Source::File { file, .. } => Payload::File {
                file,
                offset: at,
                len,
            },
        }
    }

    pub(crate) fn remaining(&self) -> usize {
        (self.len() - self.pos) as usize
    }

    /// The end of a field of `n` bytes at the cursor, if the input holds it.
    fn end(&self, n: u64) -> Result<u64, String> {
        self.pos
            .checked_add(n)
            .filter(|&e| e <= self.len())
            .ok_or_else(|| END.to_string())
    }

    pub(crate) fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self.end(n as u64)?;
        let slice = self.source.take(self.pos, n)?;
        self.pos = end;
        self.taken += n as u64;
        Ok(slice)
    }

    /// Records the next `n` bytes as a span without reading them.
    pub(crate) fn take_payload(&mut self, n: u64) -> Result<Payload<'a>, String> {
        let end = self.end(n)?;
        let payload = self.span(self.pos, n);
        self.pos = end;
        Ok(payload)
    }

    /// The bytes `take` returned plus the fixed window (module doc).
    pub(crate) fn held_bytes(&self) -> u64 {
        self.taken + NATIVE_STREAM_WINDOW_BYTES
    }

    /// A fixed-width field, not counted in [`Self::held_bytes`].
    fn fixed<const N: usize>(&mut self) -> Result<[u8; N], String> {
        let end = self.end(N as u64)?;
        let mut out = [0_u8; N];
        self.source.number(self.pos, &mut out)?;
        self.pos = end;
        Ok(out)
    }

    pub(crate) fn u8(&mut self) -> Result<u8, String> {
        Ok(self.fixed::<1>()?[0])
    }

    pub(crate) fn u16(&mut self) -> Result<u16, String> {
        Ok(u16::from_le_bytes(self.fixed()?))
    }

    pub(crate) fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.fixed()?))
    }

    pub(crate) fn i32(&mut self) -> Result<i32, String> {
        Ok(i32::from_le_bytes(self.fixed()?))
    }

    pub(crate) fn f32(&mut self) -> Result<f32, String> {
        Ok(f32::from_le_bytes(self.fixed()?))
    }

    pub(crate) fn u64(&mut self) -> Result<u64, String> {
        Ok(u64::from_le_bytes(self.fixed()?))
    }

    /// The version-8 guide block's currency: a guide position and each ruler
    /// origin component are geometric quantities that must survive an Image
    /// Size round trip, so they are stored at f64 precision.
    pub(crate) fn f64(&mut self) -> Result<f64, String> {
        Ok(f64::from_le_bytes(self.fixed()?))
    }
}

/// A span: a pixel payload borrowed from a slice, or its offset and length
/// in an open file, read only when it decodes.
#[derive(Clone, Copy)]
pub(crate) enum Payload<'a> {
    Bytes(&'a [u8]),
    File {
        file: &'a NativeFile,
        offset: u64,
        len: u64,
    },
}

impl<'a> Payload<'a> {
    pub(crate) fn len(&self) -> u64 {
        match self {
            Payload::Bytes(bytes) => bytes.len() as u64,
            Payload::File { len, .. } => *len,
        }
    }

    /// The first `min(n, len)` bytes.
    pub(crate) fn head(&self, n: usize) -> Result<Vec<u8>, String> {
        let n = (n as u64).min(self.len()) as usize;
        let mut out = vec![0_u8; n];
        self.read_at(0, &mut out)?;
        Ok(out)
    }

    /// Fills `buf` from `offset` within the payload, exactly.
    pub(crate) fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), String> {
        let end = offset
            .checked_add(buf.len() as u64)
            .filter(|&e| e <= self.len())
            .ok_or(END)?;
        match self {
            Payload::Bytes(bytes) => {
                buf.copy_from_slice(&bytes[offset as usize..end as usize]);
                Ok(())
            }
            Payload::File {
                file,
                offset: start,
                ..
            } => file.read_exact_at(start + offset, buf),
        }
    }

    /// A buffered reader over the payload: a `Cursor` over a slice (the
    /// slice path's codec calls are unchanged), else a 1 MiB `BufReader`
    /// over the file section.
    pub(crate) fn reader(&self) -> PayloadReader<'a> {
        match *self {
            Payload::Bytes(bytes) => PayloadReader::Bytes(Cursor::new(bytes)),
            Payload::File { file, offset, len } => PayloadReader::File(BufReader::with_capacity(
                SECTION_BUFFER_BYTES,
                Section {
                    file,
                    start: offset,
                    len,
                    pos: 0,
                },
            )),
        }
    }
}

/// One span of a [`NativeFile`] as a `Read + Seek` stream. A short read
/// inside the span is an I/O error naming the shrink.
pub(crate) struct Section<'a> {
    file: &'a NativeFile,
    start: u64,
    len: u64,
    pos: u64,
}

impl Read for Section<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.pos >= self.len {
            return Ok(0);
        }
        let n = (self.len - self.pos).min(buf.len() as u64) as usize;
        self.file
            .read_exact_at(self.start + self.pos, &mut buf[..n])
            .map_err(std::io::Error::other)?;
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for Section<'_> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let target = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::End(delta) => self.len.checked_add_signed(delta),
            SeekFrom::Current(delta) => self.pos.checked_add_signed(delta),
        };
        self.pos = target.ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "seek before the start of a native payload",
            )
        })?;
        Ok(self.pos)
    }
}

/// A [`Payload`]'s reader: `Read + BufRead + Seek` either way.
pub(crate) enum PayloadReader<'a> {
    Bytes(Cursor<&'a [u8]>),
    File(BufReader<Section<'a>>),
}

impl Read for PayloadReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            PayloadReader::Bytes(r) => r.read(buf),
            PayloadReader::File(r) => r.read(buf),
        }
    }
}

impl BufRead for PayloadReader<'_> {
    fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
        match self {
            PayloadReader::Bytes(r) => r.fill_buf(),
            PayloadReader::File(r) => r.fill_buf(),
        }
    }
    fn consume(&mut self, amount: usize) {
        match self {
            PayloadReader::Bytes(r) => r.consume(amount),
            PayloadReader::File(r) => r.consume(amount),
        }
    }
}

impl Seek for PayloadReader<'_> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        match self {
            PayloadReader::Bytes(r) => r.seek(to),
            PayloadReader::File(r) => r.seek(to),
        }
    }
}
