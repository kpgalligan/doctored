//! `codecs.rs` for the `image` crate's pictures: a file of any format it reads ([`Picture`]), and the crate's resize of 8-bit
//! samples ([`resize`]) and blur ([`blur8`]; of floats, `codecs_float.rs`'s `blurred`). The files it writes are Blood's calls
//! (`codecs::written`, `blood/dr_image.blood`).

use std::io::{BufRead, Seek};

use doctored_codecs as c;
use doctored_codecs::{DrcBytes, DrcSource};

use crate::codecs::{status, taken, Kept};
use crate::pixels::{Buffer, FilterType};

pub(crate) use doctored_codecs::{
    DrcPictureInfo as PictureInfo, DrcPictureLimits as PictureLimits, BMP, GIF, JPEG, PNG, U16, U8,
    WEBP,
};

/// A picture file whose header is read, its samples to be had at 8 or 16 bits, widened by the decoder where the file's are smaller
/// or a palette's.
pub(crate) struct Picture<'a> {
    held: *mut c::DrcPicture,
    from: Kept<'a>,
    /// The bytes that its decoded picture and its decoder may take.
    limit: u64,
}

impl<'a> Picture<'a> {
    /// As a file of `format`.
    pub(crate) fn open(
        format: u32,
        bytes: &'a [u8],
        limits: PictureLimits,
    ) -> Result<Self, String> {
        let mut picture = Self::new(Kept::file(bytes), bytes, std::ptr::null());
        picture.opened(format, limits)?;
        Ok(picture)
    }

    /// A PNG through `reader`, from where it is, which is the file's start.
    pub(crate) fn read(
        reader: impl BufRead + Seek + 'a,
        limits: PictureLimits,
    ) -> Result<Self, String> {
        let mut picture = Self::closed(reader);
        picture.opened(PNG, limits)?;
        Ok(picture)
    }

    /// A file of any format through `reader`, from where it is, its header not read yet: that and its decode are Blood's calls, over
    /// [`Picture::walked`]. This value frees the handle after a trap too.
    pub(crate) fn closed(reader: impl BufRead + Seek + 'a) -> Self {
        let (from, source) = Kept::buffered(reader);
        Self::new(from, &[], &source)
    }

    fn new(from: Kept<'a>, bytes: &[u8], source: *const DrcSource) -> Self {
        // SAFETY: what the handle reads is in `from` or lent for `'a`, and outlives it.
        let held = unsafe { c::drc_picture_new(bytes.as_ptr(), bytes.len(), source) };
        Self {
            held,
            from,
            limit: u64::MAX,
        }
    }

    fn opened(&mut self, format: u32, limits: PictureLimits) -> Result<(), String> {
        self.limit = limits.bytes;
        // SAFETY: this value's handle, a live value and one to fill.
        self.from
            .settled(|e| unsafe { c::drc_picture_open(self.held, format, &limits, e) })
    }

    pub(crate) fn info(&self) -> PictureInfo {
        let mut info = PictureInfo::default();
        // SAFETY: this value's handle, and a value to fill.
        unsafe { c::drc_picture_info(self.held, &mut info) };
        info
    }

    /// A walk of Blood's over the handle itself, after which a panic of the reader's goes on.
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
            .settled(|e| unsafe { c::drc_picture_decode(self.held, self.limit, e) })?;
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

/// `source`'s samples, gray or RGBA, resized by the library where they lie.
pub(crate) fn resize<const N: usize>(
    source: &Buffer<u8, N>,
    w: u32,
    h: u32,
    filter: FilterType,
) -> Buffer<u8, N> {
    const { assert!(N == 1 || N == 4) };
    let kind = if N == 1 { c::GRAY } else { c::RGB_ALPHA };
    let filter = match filter {
        FilterType::Nearest => c::NEAREST,
        FilterType::Triangle => c::TRIANGLE,
        FilterType::CatmullRom => c::CATMULL_ROM,
        FilterType::Gaussian => c::GAUSSIAN,
        FilterType::Lanczos3 => c::LANCZOS3,
    };
    let ((from_w, from_h), data) = (source.dimensions(), source.as_raw());
    let (at, len, mut out) = (data.as_ptr(), data.len(), DrcBytes::default());
    // SAFETY: a live slice, and a value to fill.
    status(unsafe { c::drc_resize8(kind, at, len, from_w, from_h, w, h, filter, &mut out) });
    Buffer::from_raw(w, h, taken(out)).expect("a resized picture's samples")
}

/// RGBA8 rows of `width` pixels blurred by the library's Gaussian of `sigma`, each channel for itself.
pub(crate) fn blur8(rows: &[u8], (width, height): (u32, u32), sigma: f32) -> Vec<u8> {
    let mut out = DrcBytes::default();
    // SAFETY: as `resize`'s.
    status(unsafe { c::drc_blur8(rows.as_ptr(), rows.len(), width, height, sigma, &mut out) });
    taken(out)
}
