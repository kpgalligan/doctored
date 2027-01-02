//! A TIFF written: its directories' fields by number and type, data wherever the caller wants it, and a picture's samples in
//! strips of about a megabyte. Classic, in the machine's byte order. The `tiff` crate lays it out.

use std::marker::PhantomData;

use ::tiff::encoder::colortype::ColorType;
use ::tiff::encoder::{
    Compression, DirectoryEncoder, ImageEncoder, TiffEncoder, TiffKindStandard, TiffValue,
};
use ::tiff::tags::{PhotometricInterpretation, SampleFormat, Tag, Type};
use ::tiff::{Directory, TiffResult};

use crate::{freed, guarded, handle, lent, refused, DrcBytes, DrcSink, DONE, F16, F32, U16, U8};

type Encoder = TiffEncoder<DrcSink>;
type Fields<'a> = DirectoryEncoder<'a, DrcSink, TiffKindStandard>;

/// A TIFF being written. Freed part-way, it ends the directory it is at as far as its writer lets it, which is what the
/// library does with one that is dropped.
pub struct DrcTiffWriter {
    /// Before `encoder`, which it borrows.
    at: Option<At>,
    /// None before the header. Its own box, which nothing touches while `at` borrows it.
    encoder: *mut Encoder,
    sink: DrcSink,
    compression: Compression,
}

/// The directory that is open.
enum At {
    Directory(Fields<'static>),
    Picture(Box<dyn Picture>),
}

/// A picture of any of the colour types.
trait Picture {
    fn fields(&mut self) -> &mut Fields<'static>;
    /// Every strip, and then the directory.
    fn samples(self: Box<Self>, data: &[u8]) -> TiffResult<()>;
}

impl<C: ColorType> Picture for ImageEncoder<'static, DrcSink, C, TiffKindStandard>
where
    C::Inner: Sample,
    [C::Inner]: TiffValue,
{
    fn fields(&mut self) -> &mut Fields<'static> {
        self.encoder()
    }

    fn samples(self: Box<Self>, data: &[u8]) -> TiffResult<()> {
        // SAFETY: a `Sample` has no bit pattern that is not a value.
        let (before, samples, after) = unsafe { data.align_to() };
        assert!(
            before.is_empty() && after.is_empty(),
            "samples that do not lie as such"
        );
        (*self).write_data(samples)
    }
}

/// A number any bits are one of.
trait Sample {}
impl Sample for u8 {}
impl Sample for u16 {}
impl Sample for f32 {}

/// `N` samples a pixel of `BITS` bits in a `T`, and the numbers of their photometric interpretation and sample format.
struct Of<T, const PHOTOMETRIC: u16, const FORMAT: u16, const BITS: u16, const N: usize>(
    PhantomData<T>,
);

impl<T, const PHOTOMETRIC: u16, const FORMAT: u16, const BITS: u16, const N: usize> ColorType
    for Of<T, PHOTOMETRIC, FORMAT, BITS, N>
where
    T: TiffValue,
{
    type Inner = T;
    const TIFF_VALUE: PhotometricInterpretation = match PHOTOMETRIC {
        1 => PhotometricInterpretation::BlackIsZero,
        2 => PhotometricInterpretation::RGB,
        3 => PhotometricInterpretation::RGBPalette,
        5 => PhotometricInterpretation::CMYK,
        8 => PhotometricInterpretation::CIELab,
        _ => panic!("no photometric interpretation of these"),
    };
    const BITS_PER_SAMPLE: &'static [u16] = &[BITS; N];
    const SAMPLE_FORMAT: &'static [SampleFormat] = &[if FORMAT == 3 {
        SampleFormat::IEEEFP
    } else {
        SampleFormat::Uint
    }; N];

    /// No writer here asks for a predictor.
    fn horizontal_predict(_: &[T], _: &mut Vec<T>) {
        unreachable!()
    }
}

impl DrcTiffWriter {
    /// The encoder, with no directory open.
    fn encoder(&mut self) -> &'static mut Encoder {
        assert!(self.at.is_none(), "a TIFF's directory is still open");
        // SAFETY: made by `drc_tiff_write_header` and freed by `Drop`, after `at`, which is all that keeps what this lends.
        unsafe { self.encoder.as_mut() }.expect("a TIFF's header is written first")
    }

    fn fields(&mut self) -> &mut Fields<'static> {
        match self.at.as_mut().expect("a TIFF's open directory") {
            At::Directory(fields) => fields,
            At::Picture(picture) => picture.fields(),
        }
    }
}

impl Drop for DrcTiffWriter {
    fn drop(&mut self) {
        self.at = None;
        if !self.encoder.is_null() {
            // SAFETY: a box's, and nothing borrows it any more.
            drop(unsafe { Box::from_raw(self.encoder) });
        }
    }
}

/// A call that is done or refuses with the library's text.
///
/// # Safety
/// `writer` is a handle that is not freed, and `error` as [`refused`]'s.
unsafe fn told(
    writer: *mut DrcTiffWriter,
    error: *mut DrcBytes,
    call: impl FnOnce(&mut DrcTiffWriter) -> TiffResult<()>,
) -> u32 {
    guarded(|| match call(unsafe { &mut *writer }) {
        Ok(()) => DONE,
        Err(e) => unsafe { refused(error, e) },
    })
}

/// A TIFF into `sink`, which has to seek and whose context has to outlast the handle. Nothing is written yet. `compression` is
/// the number a TIFF has for it: 1 for none, 8 for Deflate at the library's own level. Only a picture's samples are compressed.
#[no_mangle]
pub unsafe extern "C" fn drc_tiff_write_new(
    sink: *const DrcSink,
    compression: u32,
) -> *mut DrcTiffWriter {
    handle(DrcTiffWriter {
        at: None,
        encoder: std::ptr::null_mut(),
        sink: unsafe { *sink },
        compression: match compression {
            8 => Compression::Deflate(Default::default()),
            _ => Compression::Uncompressed,
        },
    })
}

#[no_mangle]
pub unsafe extern "C" fn drc_tiff_write_free(writer: *mut DrcTiffWriter) {
    unsafe { freed(writer) };
}

/// Writes the header, which comes before everything else.
#[no_mangle]
pub unsafe extern "C" fn drc_tiff_write_header(
    writer: *mut DrcTiffWriter,
    error: *mut DrcBytes,
) -> u32 {
    unsafe {
        told(writer, error, |writer| {
            assert!(writer.encoder.is_null(), "a TIFF has one header");
            let encoder = TiffEncoder::new(writer.sink)?.with_compression(writer.compression);
            writer.encoder = handle(encoder);
            Ok(())
        })
    }
}

/// Opens a directory: with `image` not 0 the file's next image, or one that only a field points at.
#[no_mangle]
pub unsafe extern "C" fn drc_tiff_write_directory(
    writer: *mut DrcTiffWriter,
    image: u32,
    error: *mut DrcBytes,
) -> u32 {
    unsafe {
        told(writer, error, |writer| {
            let encoder = writer.encoder();
            writer.at = Some(At::Directory(if image != 0 {
                encoder.image_directory()?
            } else {
                encoder.extra_directory()?
            }));
            Ok(())
        })
    }
}

/// Opens the file's next image as a directory with the fields that lay out a picture: `photometric` is the number a TIFF has for its
/// photometric interpretation, `sample` its samples' type ([`U8`] and its like) and `samples` how many a pixel has. A resolution of none
/// is among the fields; what is put in the directory afterwards goes over them.
#[no_mangle]
pub unsafe extern "C" fn drc_tiff_write_picture(
    writer: *mut DrcTiffWriter,
    width: u32,
    height: u32,
    photometric: u32,
    sample: u32,
    samples: u32,
    error: *mut DrcBytes,
) -> u32 {
    unsafe {
        told(writer, error, |writer| {
            let encoder = writer.encoder();
            macro_rules! kinds {
                ($(($photometric:literal, $sample:ident, $count:literal): $inner:ty, $format:literal, $bits:literal;)*) => {
                    match (photometric, sample, samples) {
                        $(($photometric, $sample, $count) => {
                            type C = Of<$inner, $photometric, $format, $bits, $count>;
                            Box::new(encoder.new_image::<C>(width, height)?)
                        })*
                        _ => panic!("a TIFF with pixels of no kind known here"),
                    }
                };
            }
            let picture: Box<dyn Picture> = kinds! {
                (1, U8, 1): u8, 1, 8;
                (1, U8, 2): u8, 1, 8;
                (2, U8, 4): u8, 1, 8;
                (3, U8, 1): u8, 1, 8;
                (3, U8, 2): u8, 1, 8;
                (5, U8, 4): u8, 1, 8;
                (8, U8, 3): u8, 1, 8;
                (8, U8, 4): u8, 1, 8;
                (1, U16, 1): u16, 1, 16;
                (1, U16, 2): u16, 1, 16;
                (2, U16, 4): u16, 1, 16;
                (5, U16, 4): u16, 1, 16;
                (8, U16, 3): u16, 1, 16;
                (8, U16, 4): u16, 1, 16;
                (1, F16, 1): u16, 3, 16;
                (1, F16, 2): u16, 3, 16;
                (2, F16, 3): u16, 3, 16;
                (2, F16, 4): u16, 3, 16;
                (1, F32, 1): f32, 3, 32;
                (1, F32, 2): f32, 3, 32;
                (2, F32, 3): f32, 3, 32;
                (2, F32, 4): f32, 3, 32;
            };
            writer.at = Some(At::Picture(picture));
            Ok(())
        })
    }
}

/// A field to put in a directory: its tag, its type by number and how many bytes its values are.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DrcTiffField {
    pub tag: u16,
    pub kind: u16,
    pub len: usize,
}

/// Writes the values of `count` fields, which lie in `values` one after another in the machine's byte order, those of up to 4
/// bytes only with the directory; then puts the fields in the open directory, over what it has of the same tags. None is put in it when a
/// write fails.
#[no_mangle]
pub unsafe extern "C" fn drc_tiff_write_fields(
    writer: *mut DrcTiffWriter,
    fields: *const DrcTiffField,
    count: usize,
    values: *const u8,
    len: usize,
    error: *mut DrcBytes,
) -> u32 {
    unsafe {
        told(writer, error, |writer| {
            let fields = match count {
                0 => &[],
                _ => std::slice::from_raw_parts(fields, count),
            };
            let (open, mut values) = (writer.fields(), lent(values, len));
            let mut directory = Directory::empty();
            for field in fields {
                let value;
                (value, values) = values.split_at(field.len);
                let kind = Type::from_u16(field.kind).expect("a TIFF's field type");
                let entry = open.write_entry_bytes(kind, value)?;
                directory.extend([(Tag::from_u16_exhaustive(field.tag), entry)]);
            }
            open.extend_from(&directory);
            Ok(())
        })
    }
}

/// Writes data that no field holds while a directory is open, and says in `at` where it is. It refuses, in the library's words, what
/// lies past the offsets of a classic TIFF or is longer than they reach, once it is written.
#[no_mangle]
pub unsafe extern "C" fn drc_tiff_write_data(
    writer: *mut DrcTiffWriter,
    data: *const u8,
    len: usize,
    at: *mut u32,
    error: *mut DrcBytes,
) -> u32 {
    unsafe {
        told(writer, error, |writer| {
            at.write(writer.fields().write_data(lent(data, len))?.try_into()?);
            u32::try_from(len)?;
            Ok(())
        })
    }
}

/// Writes the open picture's samples, in the machine's byte order and lying as their type does, and ends its directory.
#[no_mangle]
pub unsafe extern "C" fn drc_tiff_write_samples(
    writer: *mut DrcTiffWriter,
    data: *const u8,
    len: usize,
    error: *mut DrcBytes,
) -> u32 {
    unsafe {
        told(writer, error, |writer| match writer.at.take() {
            Some(At::Picture(picture)) => picture.samples(lent(data, len)),
            _ => panic!("samples of no open picture"),
        })
    }
}

/// Writes the open directory out and says in `at` where it is.
#[no_mangle]
pub unsafe extern "C" fn drc_tiff_write_end(
    writer: *mut DrcTiffWriter,
    at: *mut u32,
    error: *mut DrcBytes,
) -> u32 {
    unsafe {
        told(writer, error, |writer| match writer.at.take() {
            Some(At::Directory(fields)) => {
                at.write(fields.finish_with_offsets()?.offset);
                Ok(())
            }
            _ => panic!("no open directory to end"),
        })
    }
}
