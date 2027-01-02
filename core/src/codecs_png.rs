//! `codecs.rs` for a PNG, as its file holds it ([`Png`], [`png_encode`]) or as the `image` crate hands it over ([`Picture`],
//! which a gray JPEG is read by too, and [`png_write`]).

use std::io::{BufRead, Seek, Write};

use doctored_codecs as c;
use doctored_codecs::{DrcBytes, DrcLent, DrcSource};

use crate::codecs::{status, taken, Kept, Lent};
use crate::metadata_write::EncodeSidecar;

pub(crate) use doctored_codecs::{
    DrcPictureInfo as PictureInfo, DrcPictureLimits as PictureLimits, DrcPngFrame as PngFrame,
    DrcPngInfo as PngInfo, JPEG, PNG, U16, U8,
};

/// A PNG whose header is read, its samples to be decoded as the file holds them.
pub(crate) struct Png<'a> {
    held: *mut c::DrcPng,
    from: Kept<'a>,
}

impl<'a> Png<'a> {
    /// `limit` is the most bytes the decoder may hold.
    pub(crate) fn open(bytes: &'a [u8], limit: usize) -> Result<Self, String> {
        Self::new(Kept::file(bytes), bytes, std::ptr::null(), limit)
    }

    /// Through `reader`, from where it is, which is the file's start.
    pub(crate) fn read(reader: impl BufRead + Seek + 'a, limit: usize) -> Result<Self, String> {
        let (from, source) = Kept::buffered(reader);
        Self::new(from, &[], &source, limit)
    }

    fn new(
        from: Kept<'a>,
        bytes: &[u8],
        source: *const DrcSource,
        limit: usize,
    ) -> Result<Self, String> {
        let (data, len, mut held) = (bytes.as_ptr(), bytes.len(), std::ptr::null_mut());
        // SAFETY: what the handle reads is in `from` or lent for `'a`, and outlives it; values to fill.
        from.settled(|e| unsafe { c::drc_png_open(data, len, source, limit, &mut held, e) })?;
        Ok(Self { held, from })
    }

    pub(crate) fn info(&self) -> PngInfo {
        let mut info = PngInfo::default();
        // SAFETY: this value's handle, and a value to fill.
        status(unsafe { c::drc_png_info(self.held, &mut info) });
        info
    }

    /// A walk of Blood's over the handle itself, after which a panic of the reader's goes on.
    pub(crate) fn walked<T>(&mut self, walk: impl FnOnce(u64) -> T) -> T {
        self.from.walked(|| walk(self.held as u64))
    }

    /// The whole picture into `into`, which has room for its `bytes`.
    pub(crate) fn frame(&mut self, into: &mut [u8]) -> Result<PngFrame, String> {
        let mut frame = PngFrame::default();
        // SAFETY: this value's handle, a live slice and values to fill.
        self.from.settled(|e| unsafe {
            c::drc_png_frame(self.held, into.as_mut_ptr(), into.len(), &mut frame, e)
        })?;
        Ok(frame)
    }
}

impl Drop for Png<'_> {
    fn drop(&mut self) {
        // SAFETY: made by `new`, freed once, and before its reader.
        unsafe { c::drc_png_free(self.held) };
    }
}

/// What a PNG to write is, and what goes into the chunks the encoder makes: no chunk for a `None`.
#[derive(Clone, Copy)]
pub(crate) struct PngForm<'a> {
    pub size: (u32, u32),
    /// `GRAY` and its like, and the bits of a sample.
    pub kind: u32,
    pub bits: u32,
    pub palette: Option<&'a [u8]>,
    pub alphas: Option<&'a [u8]>,
    pub icc: Option<&'a [u8]>,
    pub exif: Option<&'a [u8]>,
}

impl<'a> PngForm<'a> {
    /// With none of the chunks.
    pub(crate) fn of(size: (u32, u32), kind: u32, bits: u32) -> Self {
        Self {
            size,
            kind,
            bits,
            palette: None,
            alphas: None,
            icc: None,
            exif: None,
        }
    }

    /// With the profile and the EXIF packet of a file to write.
    pub(crate) fn with(self, side: &'a EncodeSidecar<'_>) -> Self {
        Self {
            icc: side.icc,
            exif: side.exif.as_deref(),
            ..self
        }
    }

    fn lent(&self) -> c::DrcPngForm {
        let of = |bytes: Option<&[u8]>| DrcLent {
            data: bytes.map_or(std::ptr::null(), <[u8]>::as_ptr),
            len: bytes.map_or(0, <[u8]>::len),
        };
        c::DrcPngForm {
            width: self.size.0,
            height: self.size.1,
            kind: self.kind,
            bits: self.bits,
            palette: of(self.palette),
            alphas: of(self.alphas),
            icc: of(self.icc),
            exif: of(self.exif),
        }
    }
}

/// Whole rows of samples as the file is to hold them, as a PNG into `to`, which is flushed.
pub(crate) fn png_encode(
    form: &PngForm<'_>,
    data: &[u8],
    to: &mut impl Write,
) -> Result<(), String> {
    let (form, lent) = (form.lent(), Lent::new(to));
    let sink = lent.forward();
    // SAFETY: live slices, a sink whose context outlives the call and a value to fill.
    lent.settled(|e| unsafe { c::drc_png_encode(&form, data.as_ptr(), data.len(), &sink, e) })
}

/// 8-bit samples or native-endian 16-bit ones as the PNG the `image` crate writes into `to`, which is not flushed: by its defaults, or
/// `stored`, neither compressed nor filtered. A form's palette and alphas are not for it.
pub(crate) fn png_write(
    form: &PngForm<'_>,
    stored: bool,
    data: &[u8],
    to: &mut impl Write,
) -> Result<(), String> {
    let (form, lent) = (form.lent(), Lent::new(to));
    let (sink, stored) = (lent.forward(), stored.into());
    // SAFETY: as `png_encode`'s.
    lent.settled(|e| unsafe {
        c::drc_png_write(&form, stored, data.as_ptr(), data.len(), &sink, e)
    })
}

/// A picture file whose header is read, its samples to be had at 8 or 16 bits, widened by the decoder where the file's are smaller
/// or a palette's.
pub(crate) struct Picture<'a> {
    held: *mut c::DrcPicture,
    from: Kept<'a>,
}

impl<'a> Picture<'a> {
    /// `format` is [`PNG`] or [`JPEG`], which has no limits.
    pub(crate) fn open(
        format: u32,
        bytes: &'a [u8],
        limits: PictureLimits,
    ) -> Result<Self, String> {
        Self::new(format, Kept::file(bytes), bytes, std::ptr::null(), limits)
    }

    /// A PNG through `reader`, from where it is, which is the file's start.
    pub(crate) fn read(
        reader: impl BufRead + Seek + 'a,
        limits: PictureLimits,
    ) -> Result<Self, String> {
        let (from, source) = Kept::buffered(reader);
        Self::new(PNG, from, &[], &source, limits)
    }

    fn new(
        format: u32,
        from: Kept<'a>,
        bytes: &[u8],
        source: *const DrcSource,
        limits: PictureLimits,
    ) -> Result<Self, String> {
        let (data, len, mut held) = (bytes.as_ptr(), bytes.len(), std::ptr::null_mut());
        // SAFETY: as `Png::new`'s.
        from.settled(|e| unsafe {
            c::drc_picture_open(format, data, len, source, &limits, &mut held, e)
        })?;
        Ok(Self { held, from })
    }

    pub(crate) fn info(&self) -> PictureInfo {
        let mut info = PictureInfo::default();
        // SAFETY: this value's handle, and a value to fill.
        unsafe { c::drc_picture_info(self.held, &mut info) };
        info
    }

    /// A walk of Blood's over the handle itself, as [`Png::walked`]'s.
    pub(crate) fn walked<T>(&mut self, walk: impl FnOnce(u64) -> T) -> T {
        self.from.walked(|| walk(self.held as u64))
    }

    /// The profile in the file.
    pub(crate) fn icc(&mut self) -> Result<Option<Vec<u8>>, String> {
        let mut out = DrcBytes::default();
        // SAFETY: this value's handle, and values to fill.
        self.from
            .settled(|e| unsafe { c::drc_picture_icc(self.held, &mut out, e) })?;
        Ok((out != DrcBytes::default()).then(|| taken(out)))
    }

    /// The EXIF orientation the file states, 1 when it states none.
    pub(crate) fn orientation(&mut self) -> Result<u8, String> {
        let mut out = 0;
        // SAFETY: as `icc`'s.
        self.from
            .settled(|e| unsafe { c::drc_picture_orientation(self.held, &mut out, e) })?;
        Ok(out as u8)
    }

    /// The samples into `into`, as long as its `bytes`, 16-bit ones native-endian. The decoder and its reader are gone after it.
    pub(crate) fn samples(self, into: &mut [u8]) -> Result<(), String> {
        // SAFETY: as `icc`'s, and a live slice.
        self.from.settled(|e| unsafe {
            c::drc_picture_samples(self.held, into.as_mut_ptr(), into.len(), e)
        })
    }

    /// The samples as straight RGBA8, in the buffer they were decoded into where they are that already.
    pub(crate) fn rgba8(self) -> Result<Vec<u8>, String> {
        self.decoded_as(c::RGB_ALPHA)
    }

    /// The same as gray bytes.
    pub(crate) fn gray8(self) -> Result<Vec<u8>, String> {
        self.decoded_as(c::GRAY)
    }

    fn decoded_as(mut self, kind: u32) -> Result<Vec<u8>, String> {
        // SAFETY: as `icc`'s.
        self.from
            .settled(|e| unsafe { c::drc_picture_decode(self.held, e) })?;
        // The file is read: its reader's buffer goes before the conversion's is made.
        self.from = Kept::file(&[]);
        let mut out = DrcBytes::default();
        // SAFETY: as above.
        status(unsafe { c::drc_picture_as(self.held, kind, &mut out) });
        Ok(taken(out))
    }
}

impl Drop for Picture<'_> {
    fn drop(&mut self) {
        // SAFETY: made by `new`, freed once, and before its reader.
        unsafe { c::drc_picture_free(self.held) };
    }
}
