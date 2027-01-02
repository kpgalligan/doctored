//! The codec crate's one caller in the core's Rust: safe forms of the `doctored-codecs` calls (`../codecs`, whose head
//! has the contract; decisions in `designs/blood-port-codecs.md`), PNG's in `codecs_png.rs`, the picture files', the
//! resize's and the blur's in `codecs_picture.rs`, the float formats' in `codecs_float.rs`. `blood/codecs.blood` is the same for the Blood half.
//! Nothing here knows a format's rules or words: each caller makes its own sentence of an answer.
//!
//! A library's panic comes back as a panic, so the FFI answers it "internal error" as it always did; and one of a
//! caller's writer or reader, caught before it could unwind through C frames, goes on from where the codec returned.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::io::{BufRead, ErrorKind, Read, Seek, SeekFrom, Write};
use std::marker::PhantomData;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::rc::Rc;

use doctored_codecs as c;
use doctored_codecs::{DrcBytes, DrcFailure, DrcSink, DrcSource};

pub(crate) use doctored_codecs::{
    DrcTiffColour as TiffColour, DrcTiffLimits as TiffLimits, BANDS, CMYK, CMYK_ALPHA, GRAY,
    GRAY_ALPHA, PALETTE, RAW, RGB, RGB_ALPHA, YCCK, ZLIB,
};

/// A number a file holds, any bits of which are one.
pub(crate) trait Number: Copy {}
impl Number for u8 {}
impl Number for u16 {}
impl Number for f32 {}

/// Samples as a codec takes them, in the machine's byte order.
pub(crate) fn bytes_of<T: Number>(samples: &[T]) -> &[u8] {
    // SAFETY: numbers with no byte between them that is not written.
    unsafe { std::slice::from_raw_parts(samples.as_ptr().cast(), size_of_val(samples)) }
}

/// Room for samples a codec decodes, in the same order.
pub(crate) fn bytes_of_mut<T: Number>(samples: &mut [T]) -> &mut [u8] {
    // SAFETY: as `bytes_of`'s, and any bytes are numbers.
    unsafe { std::slice::from_raw_parts_mut(samples.as_mut_ptr().cast(), size_of_val(samples)) }
}

/// A call's status; a library's panic is one here too.
pub(crate) fn status(answer: u32) -> u32 {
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
pub(crate) struct Stored<'w, W> {
    stream: *mut c::DrcStored,
    to: &'w Lent<W>,
}

impl<'w, W: Write + Seek> Stored<'w, W> {
    pub(crate) fn new(to: &'w Lent<W>) -> Result<Self, String> {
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

impl<W> Drop for Stored<'_, W> {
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

// ---- TIFF, read --------------------------------------------------------------

/// A decoded picture's samples, or a strip's: halves as their 16 bits, and a type none of the formats here takes by no
/// more than that it was decoded.
pub(crate) enum Samples {
    U8(Vec<u8>),
    U16(Vec<u16>),
    F16(Vec<u16>),
    F32(Vec<f32>),
    Other,
}

/// A TIFF whose first directory is read, of bytes lent or through a reader of its own.
pub(crate) struct Tiff<'a> {
    held: *mut c::DrcTiff,
    from: Kept<'a>,
}

impl<'a> Tiff<'a> {
    pub(crate) fn open(bytes: &'a [u8]) -> Result<Self, String> {
        let mut held = std::ptr::null_mut();
        // SAFETY: a slice that outlives the handle, and values to fill.
        settled(|e| unsafe { c::drc_tiff_open(bytes.as_ptr(), bytes.len(), &mut held, e) })?;
        let from = Kept::file(bytes);
        Ok(Self { held, from })
    }

    /// Through `reader`, from where it is, which is the file's start.
    pub(crate) fn read(reader: impl Read + Seek + 'a) -> Result<Self, String> {
        let lent = Rc::new(Lent::new(reader));
        let (source, mut held) = (lent.source(), std::ptr::null_mut());
        let from = Kept::reader(lent);
        // SAFETY: the source's context is what `from` holds, which the handle's owner keeps as long.
        from.settled(|e| unsafe { c::drc_tiff_open_from(&source, &mut held, e) })?;
        Ok(Self { held, from })
    }

    /// A walk of Blood's that asks the handle itself, after which a panic of the reader's goes on.
    pub(crate) fn walked<T>(&mut self, walk: impl FnOnce(u64) -> T) -> T {
        self.from.walked(|| walk(self.held as u64))
    }

    fn settled(
        &mut self,
        call: impl FnOnce(*mut c::DrcTiff, &mut DrcBytes) -> u32,
    ) -> Result<(), String> {
        self.from.settled(|e| call(self.held, e))
    }

    pub(crate) fn limit(&mut self, limits: TiffLimits) {
        // SAFETY: this value's handle.
        unsafe { c::drc_tiff_limit(self.held, &limits) };
    }

    pub(crate) fn dimensions(&mut self) -> Result<(u32, u32), String> {
        let mut info = c::DrcTiffInfo::default();
        // SAFETY: as every call's below: this value's handle, live slices and values to fill.
        self.settled(|t, e| unsafe { c::drc_tiff_info(t, &mut info, e) })?;
        Ok((info.width, info.height))
    }

    pub(crate) fn colour(&mut self) -> Result<TiffColour, String> {
        let (mut colour, name) = (TiffColour::default(), std::ptr::null_mut());
        self.settled(|t, e| unsafe { c::drc_tiff_colour(t, &mut colour, name, e) })?;
        Ok(colour)
    }

    /// A tag's 16-bit numbers, all of its list or its one; none for an absent tag.
    pub(crate) fn numbers(&mut self, tag: u16, all: bool) -> Result<Vec<u64>, String> {
        let mut count = 0;
        self.settled(|t, e| unsafe { c::drc_tiff_numbers(t, tag, 16, all.into(), &mut count, e) })?;
        let mut out = vec![0; count as usize];
        // SAFETY: as above.
        status(unsafe { c::drc_tiff_kept(self.held, 0, out.as_mut_ptr(), out.len()) });
        Ok(out)
    }

    /// A tag's field type and how many values it has.
    pub(crate) fn entry(&mut self, tag: u16) -> Option<(u16, u64)> {
        let (mut kind, mut count) = (0, 0);
        // SAFETY: as above.
        status(unsafe { c::drc_tiff_entry(self.held, tag, &mut kind, &mut count) });
        (kind != 0).then_some((kind, count))
    }

    /// The first bytes of a tag as the file has them, and how many it had for `into`.
    pub(crate) fn bytes(&mut self, tag: u16, into: &mut [u8]) -> Result<usize, String> {
        let mut read = 0;
        self.settled(|t, e| unsafe {
            c::drc_tiff_bytes(t, tag, 0, into.as_mut_ptr(), into.len(), &mut read, e)
        })?;
        Ok(read)
    }

    /// A tag's list of bytes; an absent tag is refused.
    pub(crate) fn octets(&mut self, tag: u16) -> Result<Vec<u8>, String> {
        let mut out = DrcBytes::default();
        self.settled(|t, e| unsafe { c::drc_tiff_octets(t, tag, &mut out, e) })?;
        Ok(taken(out))
    }

    /// The image's samples, of a planar one its first plane's.
    pub(crate) fn image(&mut self) -> Result<Samples, String> {
        self.planes(false).map(|(samples, _)| samples)
    }

    /// The samples of all the planes, one plane after another, and whether they are all: the limit may leave only the first.
    pub(crate) fn all_planes(&mut self) -> Result<(Samples, bool), String> {
        self.planes(true)
    }

    fn planes(&mut self, all: bool) -> Result<(Samples, bool), String> {
        let mut layout = c::DrcTiffLayout::default();
        self.settled(|t, e| unsafe { c::drc_tiff_image_layout(t, all.into(), &mut layout, e) })?;
        let samples = self.decoded(&layout, |t, into, len, e| unsafe {
            c::drc_tiff_image(t, into, len, e)
        })?;
        Ok((samples, layout.len >= layout.complete))
    }

    /// How many strips or tiles the image has.
    pub(crate) fn chunks(&mut self) -> Result<u32, String> {
        let mut count = 0;
        self.settled(|t, e| unsafe { c::drc_tiff_chunks(t, &mut count, e) })?;
        Ok(count)
    }

    pub(crate) fn chunk(&mut self, chunk: u32) -> Result<Samples, String> {
        let mut layout = c::DrcTiffLayout::default();
        self.settled(|t, e| unsafe { c::drc_tiff_chunk_layout(t, chunk, &mut layout, e) })?;
        self.decoded(&layout, |t, into, len, e| unsafe {
            c::drc_tiff_chunk(t, chunk, into, len, e)
        })
    }

    fn decoded(
        &mut self,
        layout: &c::DrcTiffLayout,
        decode: impl FnOnce(*mut c::DrcTiff, *mut u8, usize, &mut DrcBytes) -> u32,
    ) -> Result<Samples, String> {
        let len = layout.len;
        // What is read into a buffer of `T`, whose every bit pattern is a value.
        macro_rules! of {
            ($kind:path, $zero:expr) => {{
                let mut out = vec![$zero; len / size_of_val(&$zero)];
                self.settled(|t, e| decode(t, out.as_mut_ptr().cast(), len, e))?;
                $kind(out)
            }};
        }
        Ok(match layout.kind {
            c::U8 => of!(Samples::U8, 0u8),
            c::U16 => of!(Samples::U16, 0u16),
            c::F16 => of!(Samples::F16, 0u16),
            c::F32 => of!(Samples::F32, 0f32),
            _ => {
                let mut out = vec![0u8; len];
                self.settled(|t, e| decode(t, out.as_mut_ptr(), len, e))?;
                Samples::Other
            }
        })
    }
}

impl Drop for Tiff<'_> {
    fn drop(&mut self) {
        // SAFETY: made by `open` or `read`, freed once, and before its reader.
        unsafe { c::drc_tiff_free(self.held) };
    }
}

// ---- TIFF, written -----------------------------------------------------------

/// Hands `walk` a TIFF to be written into `to`, its header not written yet: the walk is Blood's (`tiff_*` of `blood/codecs.blood`), as is
/// every word of its answer. A directory it leaves open is ended after it, as far as `to` lets it. With `deflate` a picture's
/// samples are compressed.
pub(crate) fn tiff_written<T>(
    to: &mut (impl Write + Seek),
    deflate: bool,
    walk: impl FnOnce(u64) -> T,
) -> T {
    let lent = Lent::new(to);
    // SAFETY: a sink whose context is freed after the handle.
    let writer = unsafe { c::drc_tiff_write_new(&lent.seeking(), if deflate { 8 } else { 1 }) };
    let writer = TiffWriter(writer);
    let answer = walk(writer.0 as u64);
    if let Some(panic) = lent.panic() {
        resume_unwind(panic);
    }
    answer
}

struct TiffWriter(*mut c::DrcTiffWriter);

impl Drop for TiffWriter {
    fn drop(&mut self) {
        // SAFETY: made by `tiff_written`, freed once, and before its sink's context.
        unsafe { c::drc_tiff_write_free(self.0) };
    }
}

// ---- a writer or a reader lent to a codec -------------------------------------

/// Lends `walk`, which is Blood's, the writer `to` for a codec that only writes forward, as the address of a `DrcSink`. Its panic goes on
/// after it.
pub(crate) fn written<T>(to: &mut impl Write, walk: impl FnOnce(u64) -> T) -> T {
    let lent = Lent::new(to);
    let sink = lent.forward();
    let answer = walk(std::ptr::from_ref(&sink) as u64);
    going_on(lent.panic(), answer)
}

/// `answer`, unless there is a panic of the caller's that goes on.
pub(crate) fn going_on<T>(panic: Option<Box<dyn Any + Send>>, answer: T) -> T {
    if let Some(panic) = panic {
        resume_unwind(panic);
    }
    answer
}

/// A writer or a reader while a codec has it, its own or borrowed: the context of its [`DrcSink`] or [`DrcSource`], looked
/// at only through the cells, since the codec calls back while this value is borrowed. Its first panic is kept, and answered
/// as a failed call until [`Lent::settled`] lets it go on.
pub(crate) struct Lent<T> {
    to: RefCell<T>,
    panic: Cell<Option<Box<dyn Any + Send>>>,
    panicked: Cell<bool>,
}

/// What a handle reads, kept by the handle's owner for as long: bytes lent, or a reader of its own.
pub(crate) struct Kept<'a> {
    /// Counted, not boxed: a box's owner says nobody else points into it, and the handle does.
    from: Option<Rc<dyn Panics + 'a>>,
    file: PhantomData<&'a [u8]>,
}

impl<'a> Kept<'a> {
    pub(crate) fn file(_: &'a [u8]) -> Self {
        Self {
            from: None,
            file: PhantomData,
        }
    }

    fn reader(from: Rc<dyn Panics + 'a>) -> Self {
        Self {
            from: Some(from),
            file: PhantomData,
        }
    }

    /// `reader` as a decoder that looks into its buffer has it.
    pub(crate) fn buffered(reader: impl BufRead + Seek + 'a) -> (Self, DrcSource) {
        let lent = Rc::new(Lent::new(reader));
        let source = lent.buffered();
        (Self::reader(lent), source)
    }

    fn panic(&self) -> Option<Box<dyn Any + Send>> {
        self.from.as_ref().and_then(|from| from.panic())
    }

    /// [`settled`], after which a panic of the reader's goes on.
    pub(crate) fn settled(&self, call: impl FnOnce(&mut DrcBytes) -> u32) -> Result<(), String> {
        settled_after(|| self.panic(), call)
    }

    /// A walk of Blood's that asks the handle itself, after which a panic of the reader's goes on.
    pub(crate) fn walked<T>(&self, walk: impl FnOnce() -> T) -> T {
        let answer = walk();
        going_on(self.panic(), answer)
    }
}

/// What a handle's owner asks of the reader it keeps.
trait Panics {
    /// The panic kept, to go on.
    fn panic(&self) -> Option<Box<dyn Any + Send>>;
}

impl<T> Panics for Lent<T> {
    fn panic(&self) -> Option<Box<dyn Any + Send>> {
        Lent::panic(self)
    }
}

/// [`settled`], unless `panic` has one of the caller's that goes on.
fn settled_after(
    panic: impl FnOnce() -> Option<Box<dyn Any + Send>>,
    call: impl FnOnce(&mut DrcBytes) -> u32,
) -> Result<(), String> {
    let mut error = DrcBytes::default();
    let answer = call(&mut error);
    if let Some(panic) = panic() {
        drop(taken(error));
        resume_unwind(panic);
    }
    settled(|e| {
        *e = error;
        answer
    })
}

impl<T> Lent<T> {
    pub(crate) fn new(to: T) -> Self {
        Self {
            to: RefCell::new(to),
            panic: Cell::new(None),
            panicked: Cell::new(false),
        }
    }

    /// The writer's or the reader's panic, to go on once the codec has returned.
    pub(crate) fn panic(&self) -> Option<Box<dyn Any + Send>> {
        self.panic.take()
    }

    fn context(&self) -> *mut c_void {
        std::ptr::from_ref(self).cast_mut().cast()
    }

    /// [`settled`], after which a panic of the writer's or the reader's goes on.
    pub(crate) fn settled(&self, call: impl FnOnce(&mut DrcBytes) -> u32) -> Result<(), String> {
        settled_after(|| self.panic(), call)
    }

    /// One of the codec's calls of the writer or the reader, its failure told.
    fn called<V>(
        &self,
        failure: &mut DrcFailure,
        call: impl FnOnce(&mut T) -> std::io::Result<V>,
    ) -> Option<V> {
        if self.panicked.get() {
            return None;
        }
        match catch_unwind(AssertUnwindSafe(|| call(&mut self.to.borrow_mut()))) {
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

impl<W: Write> Lent<W> {
    /// For a codec that only writes forward.
    pub(crate) fn forward(&self) -> DrcSink {
        DrcSink {
            context: self.context(),
            write: write::<W>,
            flush: flush::<W>,
            seek: no_seek,
        }
    }
}

impl<W: Write + Seek> Lent<W> {
    /// For one that goes back as well.
    pub(crate) fn seeking(&self) -> DrcSink {
        DrcSink {
            seek: seek::<W>,
            ..self.forward()
        }
    }
}

impl<R: Read + Seek> Lent<R> {
    fn source(&self) -> DrcSource {
        DrcSource {
            context: self.context(),
            read: read::<R>,
            seek: seek::<R>,
            fill: no_fill,
            consume: no_consume,
        }
    }
}

impl<R: BufRead + Seek> Lent<R> {
    /// For a codec that looks into the reader's buffer.
    fn buffered(&self) -> DrcSource {
        DrcSource {
            fill: fill::<R>,
            consume: consume::<R>,
            ..self.source()
        }
    }
}

const FAILED: u32 = c::REFUSED;

// SAFETY of the nine: a codec calls them with the context and the values of its own frame that `DrcSink` and `DrcSource` name, while the
// `Lent` is borrowed for the codec's call.
unsafe extern "C" fn write<W: Write>(
    context: *mut c_void,
    data: *const u8,
    len: usize,
    taken: *mut usize,
    failure: *mut DrcFailure,
) -> u32 {
    let (lent, failure) = unsafe { (&*context.cast::<Lent<W>>(), &mut *failure) };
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
    let (lent, failure) = unsafe { (&*context.cast::<Lent<W>>(), &mut *failure) };
    lent.called(failure, W::flush).map_or(FAILED, |()| c::DONE)
}

unsafe extern "C" fn read<R: Read>(
    context: *mut c_void,
    into: *mut u8,
    len: usize,
    read: *mut usize,
    failure: *mut DrcFailure,
) -> u32 {
    let (lent, failure) = unsafe { (&*context.cast::<Lent<R>>(), &mut *failure) };
    let into = if len == 0 {
        &mut []
    } else {
        unsafe { std::slice::from_raw_parts_mut(into, len) }
    };
    lent.called(failure, |from| from.read(into))
        .map_or(FAILED, |count| {
            unsafe { read.write(count) };
            c::DONE
        })
}

unsafe extern "C" fn seek<W: Seek>(
    context: *mut c_void,
    from: u32,
    by: i64,
    at: *mut u64,
    failure: *mut DrcFailure,
) -> u32 {
    let (lent, failure) = unsafe { (&*context.cast::<Lent<W>>(), &mut *failure) };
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

unsafe extern "C" fn fill<R: BufRead>(
    context: *mut c_void,
    data: *mut *const u8,
    len: *mut usize,
    failure: *mut DrcFailure,
) -> u32 {
    let (lent, failure) = unsafe { (&*context.cast::<Lent<R>>(), &mut *failure) };
    // The bytes stay the reader's, which nothing touches before the codec's next call.
    lent.called(failure, |from| {
        from.fill_buf().map(|held| (held.as_ptr(), held.len()))
    })
    .map_or(FAILED, |(at, count)| {
        unsafe {
            data.write(at);
            len.write(count);
        }
        c::DONE
    })
}

unsafe extern "C" fn consume<R: BufRead>(context: *mut c_void, count: usize) {
    let lent = unsafe { &*context.cast::<Lent<R>>() };
    // It cannot fail, so a failure here is only a panic, which `called` keeps.
    lent.called(&mut DrcFailure::default(), |from| {
        from.consume(count);
        Ok(())
    });
}

unsafe extern "C" fn no_fill(
    _: *mut c_void,
    _: *mut *const u8,
    _: *mut usize,
    _: *mut DrcFailure,
) -> u32 {
    FAILED
}

unsafe extern "C" fn no_consume(_: *mut c_void, _: usize) {}
