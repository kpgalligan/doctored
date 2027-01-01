//! The codec crate's one caller in the core's Rust: safe forms of the `doctored-codecs` calls (`../codecs`, whose head
//! has the contract; decisions in `designs/blood-port-codecs.md`). `blood/codecs.blood` is the same for the Blood half.
//! Nothing here knows a format's rules or words: each caller makes its own sentence of an answer.
//!
//! A library's panic comes back as a panic, so the FFI answers it "internal error" as it always did; and one of a
//! caller's writer, caught before it could unwind through C frames, goes on from where the codec returned.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::io::{ErrorKind, Seek, SeekFrom, Write};
use std::marker::PhantomData;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};

use doctored_codecs as c;
use doctored_codecs::{DrcBytes, DrcFailure, DrcSink};

pub(crate) use doctored_codecs::{CMYK, RAW, YCCK, ZLIB};

/// A call's status; a library's panic is one here too.
fn status(answer: u32) -> u32 {
    assert!(answer != c::PANICKED, "a codec library panicked");
    answer
}

/// The library's buffer as the `Vec` it is, so that it is never copied: both crates are one Rust program, with one
/// allocator ([`DrcBytes`]). One that Blood was handed (`Handed` of `blood/codecs.blood`) and passes on is taken here too.
pub(crate) fn taken(bytes: DrcBytes) -> Vec<u8> {
    if bytes.data == 0 {
        return Vec::new();
    }
    // SAFETY: the crate let go of this `Vec` into these three, and nothing else has them.
    unsafe { Vec::from_raw_parts(bytes.data as *mut u8, bytes.len, bytes.room) }
}

fn text(bytes: DrcBytes) -> String {
    String::from_utf8(taken(bytes))
        .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

/// A call that is done or refuses with the library's text.
fn settled(call: impl FnOnce(&mut DrcBytes) -> u32) -> Result<(), String> {
    let mut error = DrcBytes::default();
    match status(call(&mut error)) {
        c::DONE => Ok(()),
        _ => Err(text(error)),
    }
}

// ---- deflate and CRC-32 -----------------------------------------------------

/// `bytes` deflated at `level` into one stream, [`ZLIB`]'s or [`RAW`].
pub fn deflate(bytes: &[u8], level: u8, framing: u32) -> Vec<u8> {
    let mut out = DrcBytes::default();
    // SAFETY: a live slice, and a value to fill.
    status(unsafe { c::drc_deflate(bytes.as_ptr(), bytes.len(), level, framing, &mut out) });
    taken(out)
}

/// The CRC-32 of PNG and ZIP over `bytes`, going on from `crc`, 0 at the start.
pub fn crc32(crc: u32, bytes: &[u8]) -> u32 {
    // SAFETY: a live slice.
    unsafe { c::drc_crc32(crc, bytes.as_ptr(), bytes.len()) }
}

// ---- a PNG's two streams ----------------------------------------------------

/// Why [`Fast::new`] made none.
pub(crate) enum NoStream {
    Room,
    Refused(String),
}

/// fdeflate's fast stream, its output held until [`Fast::clear`].
pub(crate) struct Fast(*mut c::DrcFast);

impl Fast {
    /// With `room` bytes set aside for the output.
    pub(crate) fn new(room: usize) -> Result<Self, NoStream> {
        let (mut stream, mut error) = (std::ptr::null_mut(), DrcBytes::default());
        // SAFETY: two values to fill.
        match status(unsafe { c::drc_fast_new(room, &mut stream, &mut error) }) {
            c::DONE => Ok(Self(stream)),
            c::NO_ROOM => Err(NoStream::Room),
            _ => Err(NoStream::Refused(text(error))),
        }
    }

    pub(crate) fn write(&mut self, data: &[u8]) -> Result<(), String> {
        // SAFETY: this value's handle, a live slice and a value to fill.
        settled(|e| unsafe { c::drc_fast_write(self.0, data.as_ptr(), data.len(), e) })
    }

    /// Ends the stream; the rest of it is pending.
    pub(crate) fn finish(&mut self) -> Result<(), String> {
        // SAFETY: as `write`'s.
        settled(|e| unsafe { c::drc_fast_finish(self.0, e) })
    }

    pub(crate) fn pending(&self) -> &[u8] {
        let (mut data, mut len) = (std::ptr::null(), 0);
        // SAFETY: the bytes are the handle's until its next call, which takes `&mut self`.
        unsafe {
            c::drc_fast_pending(self.0, &mut data, &mut len);
            if len == 0 {
                return &[];
            }
            std::slice::from_raw_parts(data, len)
        }
    }

    pub(crate) fn clear(&mut self) {
        // SAFETY: this value's handle.
        unsafe { c::drc_fast_clear(self.0) };
    }
}

impl Drop for Fast {
    fn drop(&mut self) {
        // SAFETY: made by `new`, freed once.
        unsafe { c::drc_fast_free(self.0) };
    }
}

/// fdeflate's stored-only stream into a writer lent as a [`Lent`].
pub(crate) struct Stored<'w, 's, W> {
    stream: *mut c::DrcStored,
    to: &'w Lent<'s, W>,
}

impl<'w, 's, W: Write + Seek> Stored<'w, 's, W> {
    pub(crate) fn new(to: &'w Lent<'s, W>) -> Result<Self, String> {
        let (sink, mut stream) = (to.seeking(), std::ptr::null_mut());
        // SAFETY: the sink's context is `to`, borrowed as long as this value.
        to.settled(|e| unsafe { c::drc_stored_new(&sink, &mut stream, e) })?;
        Ok(Self { stream, to })
    }

    pub(crate) fn write(&mut self, data: &[u8]) -> Result<(), String> {
        let stream = self.stream;
        // SAFETY: this value's handle, a live slice and a value to fill.
        self.to
            .settled(|e| unsafe { c::drc_stored_write(stream, data.as_ptr(), data.len(), e) })
    }

    pub(crate) fn finish(self) -> Result<(), String> {
        let stream = self.stream;
        // SAFETY: as `write`'s.
        self.to
            .settled(|e| unsafe { c::drc_stored_finish(stream, e) })
    }
}

impl<W> Drop for Stored<'_, '_, W> {
    fn drop(&mut self) {
        // SAFETY: made by `new`, freed once.
        unsafe { c::drc_stored_free(self.stream) };
    }
}

/// The length of the stored-only stream of `raw` bytes as the library counts it: one block short of what it writes when the blocks
/// are all full, so a number to compare with, never a length to write (`precision_png::stored_zlib_bytes`).
pub fn stored_size(raw: usize) -> usize {
    c::drc_stored_size(raw)
}

// ---- GIF, JPEG, JPEG XL -----------------------------------------------------

/// One frame of palette `indices` as a GIF into `to`, which is not flushed.
pub(crate) fn gif_encode<W: Write>(
    (width, height): (u16, u16),
    palette: &[u8],
    transparent: Option<u8>,
    indices: &[u8],
    to: &mut W,
) -> Result<(), String> {
    let lent = Lent::new(to);
    let sink = lent.forward();
    let clear = transparent.map_or(-1, i32::from);
    // SAFETY: live slices, a sink whose context outlives the call and a value to fill.
    lent.settled(|e| unsafe {
        let (colours, count) = (palette.as_ptr(), palette.len());
        let (data, len) = (indices.as_ptr(), indices.len());
        c::drc_gif_encode(width, height, colours, count, clear, data, len, &sink, e)
    })
}

/// A GIF's first frame.
pub(crate) struct Gif<'a> {
    held: *mut c::DrcGif,
    frame: c::DrcFrame,
    file: PhantomData<&'a [u8]>,
}

impl<'a> Gif<'a> {
    /// `limit` is the most bytes of samples the decoder may hold.
    pub(crate) fn open(bytes: &'a [u8], limit: u64) -> Result<Self, String> {
        let (mut frame, mut held) = (c::DrcFrame::default(), std::ptr::null_mut());
        // SAFETY: a slice that outlives the handle, and values to fill.
        settled(|e| unsafe {
            c::drc_gif_open(bytes.as_ptr(), bytes.len(), limit, &mut frame, &mut held, e)
        })?;
        let file = PhantomData;
        Ok(Self { held, frame, file })
    }

    /// Its width, its height and its indices; `None` for a file that holds no frame.
    pub(crate) fn frame(&self) -> Option<(u16, u16, &[u8])> {
        let c::DrcFrame { data, len, .. } = self.frame;
        let indices = if len == 0 {
            &[]
        } else {
            // SAFETY: the handle's own buffer, which no call changes.
            unsafe { std::slice::from_raw_parts(data as *const u8, len) }
        };
        (self.frame.found != 0).then_some((self.frame.width, self.frame.height, indices))
    }
}

impl Drop for Gif<'_> {
    fn drop(&mut self) {
        // SAFETY: made by `open`, freed once.
        unsafe { c::drc_gif_free(self.held) };
    }
}

/// A JPEG whose header is read.
pub(crate) struct Jpeg<'a> {
    held: *mut c::DrcJpeg,
    pub(crate) info: c::DrcJpegInfo,
    file: PhantomData<&'a [u8]>,
}

impl<'a> Jpeg<'a> {
    pub(crate) fn open(bytes: &'a [u8]) -> Result<Self, String> {
        let (mut info, mut held) = (c::DrcJpegInfo::default(), std::ptr::null_mut());
        // SAFETY: as `Gif::open`'s.
        settled(|e| unsafe {
            c::drc_jpeg_open(bytes.as_ptr(), bytes.len(), &mut info, &mut held, e)
        })?;
        let file = PhantomData;
        Ok(Self { held, info, file })
    }

    /// The samples as the file holds them, converted to nothing; `info` is then the decoded picture's.
    pub(crate) fn samples(&mut self) -> Result<Vec<u8>, String> {
        let mut out = DrcBytes::default();
        // SAFETY: this value's handle, and values to fill.
        settled(|e| unsafe { c::drc_jpeg_samples(self.held, &mut self.info, &mut out, e) })?;
        Ok(taken(out))
    }
}

impl Drop for Jpeg<'_> {
    fn drop(&mut self) {
        // SAFETY: made by `open`, freed once.
        unsafe { c::drc_jpeg_free(self.held) };
    }
}

/// `samples` of `channels` bytes a pixel as a lossless JPEG XL codestream.
pub fn jxl_encode(
    samples: &[u8],
    width: u32,
    height: u32,
    channels: u32,
) -> Result<Vec<u8>, String> {
    let (data, len) = (samples.as_ptr(), samples.len());
    let (w, h) = (width as usize, height as usize);
    let mut out = DrcBytes::default();
    // SAFETY: a live slice, and values to fill.
    settled(|e| unsafe { c::drc_jxl_encode(data, len, w, h, channels, &mut out, e) })?;
    Ok(taken(out))
}

// ---- a writer lent to a codec -----------------------------------------------

/// A writer while a codec has it: the context of its [`DrcSink`], looked at only through the cells, since the codec calls
/// back while this value is borrowed. Its first panic is kept, and answered as a failed call until [`Lent::settled`] lets
/// it go on.
pub(crate) struct Lent<'s, W> {
    to: RefCell<&'s mut W>,
    panic: Cell<Option<Box<dyn Any + Send>>>,
    panicked: Cell<bool>,
}

impl<'s, W: Write> Lent<'s, W> {
    pub(crate) fn new(to: &'s mut W) -> Self {
        Self {
            to: RefCell::new(to),
            panic: Cell::new(None),
            panicked: Cell::new(false),
        }
    }

    /// For a codec that only writes forward.
    fn forward(&self) -> DrcSink {
        DrcSink {
            context: std::ptr::from_ref(self).cast_mut().cast(),
            write: write::<W>,
            flush: flush::<W>,
            seek: no_seek,
        }
    }

    /// [`settled`], after which a panic of the writer's goes on.
    fn settled(&self, call: impl FnOnce(&mut DrcBytes) -> u32) -> Result<(), String> {
        let mut error = DrcBytes::default();
        let answer = call(&mut error);
        if let Some(panic) = self.panic.take() {
            drop(taken(error));
            resume_unwind(panic);
        }
        settled(|e| {
            *e = error;
            answer
        })
    }

    /// One of the codec's calls of the writer, its failure told.
    fn called<T>(
        &self,
        failure: &mut DrcFailure,
        call: impl FnOnce(&mut W) -> std::io::Result<T>,
    ) -> Option<T> {
        if self.panicked.get() {
            return None;
        }
        match catch_unwind(AssertUnwindSafe(|| call(&mut **self.to.borrow_mut()))) {
            Ok(Ok(value)) => Some(value),
            Ok(Err(e)) => {
                failure.kind = match e.kind() {
                    ErrorKind::Interrupted => c::INTERRUPTED,
                    ErrorKind::UnexpectedEof => c::END_OF_FILE,
                    _ => 0,
                };
                let why = e.to_string();
                // SAFETY: a live text, copied into a value to fill.
                unsafe { c::drc_bytes_put(why.as_ptr(), why.len(), &mut failure.text) };
                None
            }
            Err(panic) => {
                self.panic.set(Some(panic));
                self.panicked.set(true);
                None
            }
        }
    }
}

impl<W: Write + Seek> Lent<'_, W> {
    fn seeking(&self) -> DrcSink {
        DrcSink {
            seek: seek::<W>,
            ..self.forward()
        }
    }
}

const FAILED: u32 = c::REFUSED;

// SAFETY of the four: a codec calls them with the context and the values of its own frame that `DrcSink` names, while the
// `Lent` is borrowed for the codec's call.
unsafe extern "C" fn write<W: Write>(
    context: *mut c_void,
    data: *const u8,
    len: usize,
    taken: *mut usize,
    failure: *mut DrcFailure,
) -> u32 {
    let (lent, failure) = unsafe { (&*context.cast::<Lent<'_, W>>(), &mut *failure) };
    let data = if len == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(data, len) }
    };
    lent.called(failure, |to| to.write(data))
        .map_or(FAILED, |count| {
            unsafe { taken.write(count) };
            c::DONE
        })
}

unsafe extern "C" fn flush<W: Write>(context: *mut c_void, failure: *mut DrcFailure) -> u32 {
    let (lent, failure) = unsafe { (&*context.cast::<Lent<'_, W>>(), &mut *failure) };
    lent.called(failure, W::flush).map_or(FAILED, |()| c::DONE)
}

unsafe extern "C" fn seek<W: Write + Seek>(
    context: *mut c_void,
    from: u32,
    by: i64,
    at: *mut u64,
    failure: *mut DrcFailure,
) -> u32 {
    let (lent, failure) = unsafe { (&*context.cast::<Lent<'_, W>>(), &mut *failure) };
    let to = match from {
        c::FROM_START => SeekFrom::Start(by as u64),
        c::FROM_END => SeekFrom::End(by),
        _ => SeekFrom::Current(by),
    };
    lent.called(failure, |w| w.seek(to)).map_or(FAILED, |now| {
        unsafe { at.write(now) };
        c::DONE
    })
}

unsafe extern "C" fn no_seek(
    _: *mut c_void,
    _: u32,
    _: i64,
    _: *mut u64,
    _: *mut DrcFailure,
) -> u32 {
    FAILED
}
