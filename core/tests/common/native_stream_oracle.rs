//! The native file's reader as it was before Phase 4.6 (`core/src/native_stream.rs`), for the tables it was handed to
//! (`native_sources_oracle.rs`): a file that is no regular one is not looked for, and the positional reads are counted.

use std::cell::{Cell, RefCell};
use std::fs::File;
use std::os::unix::fs::FileExt;

use doctored_core::blood::probe_codecs::admit;

const BOOKKEEPING_BYTES: u64 = 1024 * 1024;
const MAX_NATIVE_BYTES: u64 = doctored_core::blood::probe_native::MAX_NATIVE_BYTES;

/// The fixed transient the streamed reader and writer hold beside the
/// document, charged on both sides of the typed plan. Reader: the 1 MiB
/// numeric read-ahead plus one payload's 1 MiB section buffer (a PNG
/// decoder's `BufReader`, a float row block, a plane block). Writer: the
/// 1 MiB `BufWriter` plus the IDAT window (under 256 KiB). Both sum to at
/// most 2.25 MiB; 4 MiB leaves the rest for the allocator's rounding of
/// those buffers and the decoder's own small state, which the reader's
/// measurement (`precision_native_plan`'s `# Streamed reader and writer
///`) covers.
pub const NATIVE_STREAM_WINDOW_BYTES: u64 = 4 * 1024 * 1024;

/// The numeric read-ahead and a payload reader's section buffer: one MiB
/// each, so a header of many small fields costs one `pread` per MiB rather
/// than one per field.
const READ_AHEAD_BYTES: usize = 1024 * 1024;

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

/// An open native file: its handle, the length seen at open, and the arena
/// that holds every small take until the file is dropped.
pub struct NativeFile {
    file: File,
    length: u64,
    path: String,
    arena: RefCell<Vec<Box<[u8]>>>,
    arena_bytes: Cell<u64>,
    limit: u64,
    other_retained: u64,
    words: &'static Words,
    /// The positional reads made.
    pub reads: Cell<u64>,
}

impl NativeFile {
    /// Opens `path` for streamed reading: a regular file, at most
    /// `precision_native::MAX_NATIVE_BYTES` long, and the reader's fixed
    /// window admitted against `limit` beside `other_retained`.
    pub fn open(path: &str, limit: u64, other_retained: u64) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| format!("failed to read {path}: {e}"))?;
        let length = file
            .metadata()
            .map_err(|e| format!("failed to inspect {path}: {e}"))?
            .len();
        if length > MAX_NATIVE_BYTES {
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
    pub fn open_byte(path: &str) -> Result<Self, String> {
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

    /// The length seen at open.
    pub fn len(&self) -> u64 {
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

/// Bounds-checked little-endian reader over a typed or byte DRDC body.
pub struct Reader<'a> {
    source: Source<'a>,
    pos: u64,
    taken: u64,
}

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self {
            source: Source::Slice(bytes),
            pos: 0,
            taken: 0,
        }
    }

    pub fn over_file(file: &'a NativeFile) -> Self {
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

    pub fn remaining(&self) -> usize {
        (self.len() - self.pos) as usize
    }

    /// The end of a field of `n` bytes at the cursor, if the input holds it.
    fn end(&self, n: u64) -> Result<u64, String> {
        self.pos
            .checked_add(n)
            .filter(|&e| e <= self.len())
            .ok_or_else(|| END.to_string())
    }

    pub fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self.end(n as u64)?;
        let slice = match &mut self.source {
            Source::Slice(bytes) => &bytes[self.pos as usize..end as usize],
            Source::File { .. } if n == 0 => &[],
            Source::File { file, ahead } => {
                let file: &'a NativeFile = file;
                file.take(self.pos, n, ahead)?
            }
        };
        self.pos = end;
        self.taken += n as u64;
        Ok(slice)
    }

    /// Records the next `n` bytes as a span without reading them.
    pub fn take_payload(&mut self, n: u64) -> Result<Payload<'a>, String> {
        let end = self.end(n)?;
        let payload = match &self.source {
            Source::Slice(bytes) => Payload::Bytes(&bytes[self.pos as usize..end as usize]),
            Source::File { file, .. } => Payload::File {
                file,
                offset: self.pos,
                len: n,
            },
        };
        self.pos = end;
        Ok(payload)
    }

    /// The bytes `take` returned plus the fixed window (module doc).
    pub fn held_bytes(&self) -> u64 {
        self.taken + NATIVE_STREAM_WINDOW_BYTES
    }

    /// A fixed-width field, not counted in [`Self::held_bytes`].
    fn fixed<const N: usize>(&mut self) -> Result<[u8; N], String> {
        let end = self.end(N as u64)?;
        let mut out = [0_u8; N];
        match &mut self.source {
            Source::Slice(bytes) => out.copy_from_slice(&bytes[self.pos as usize..end as usize]),
            Source::File { file, ahead } => out.copy_from_slice(ahead.bytes(file, self.pos, N)?),
        }
        self.pos = end;
        Ok(out)
    }

    pub fn u8(&mut self) -> Result<u8, String> {
        Ok(self.fixed::<1>()?[0])
    }

    pub fn u16(&mut self) -> Result<u16, String> {
        Ok(u16::from_le_bytes(self.fixed()?))
    }

    pub fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.fixed()?))
    }

    pub fn i32(&mut self) -> Result<i32, String> {
        Ok(i32::from_le_bytes(self.fixed()?))
    }

    pub fn f32(&mut self) -> Result<f32, String> {
        Ok(f32::from_le_bytes(self.fixed()?))
    }

    pub fn u64(&mut self) -> Result<u64, String> {
        Ok(u64::from_le_bytes(self.fixed()?))
    }

    /// The version-8 guide block's currency: a guide position and each ruler
    /// origin component are geometric quantities that must survive an Image
    /// Size round trip, so they are stored at f64 precision.
    pub fn f64(&mut self) -> Result<f64, String> {
        Ok(f64::from_le_bytes(self.fixed()?))
    }
}

/// A span: a pixel payload borrowed from a slice, or its offset and length
/// in an open file, read only when it decodes.
#[derive(Clone, Copy)]
pub enum Payload<'a> {
    Bytes(&'a [u8]),
    File {
        file: &'a NativeFile,
        offset: u64,
        len: u64,
    },
}

impl<'a> Payload<'a> {
    pub fn len(&self) -> u64 {
        match self {
            Payload::Bytes(bytes) => bytes.len() as u64,
            Payload::File { len, .. } => *len,
        }
    }

    /// The first `min(n, len)` bytes.
    pub fn head(&self, n: usize) -> Result<Vec<u8>, String> {
        let n = (n as u64).min(self.len()) as usize;
        let mut out = vec![0_u8; n];
        self.read_at(0, &mut out)?;
        Ok(out)
    }

    /// Fills `buf` from `offset` within the payload, exactly.
    pub fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), String> {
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
}
