//! Typed TIFF encoding with document density and standard capture tags.
//! Byte and high-depth writers share the same metadata/tag implementation.
//! All layout/offset generation belongs to the codec crate's TIFF writer, including child
//! EXIF directories; metadata_tiff owns the shared relocation algorithm.
//!
//! The typed encoder owns layout and marks RGBA8 as straight alpha. A CMYK
//! document's save (#1, `cmyk_io`) writes four-sample CMYK8/CMYK16 through
//! the same tags with no ExtraSamples: its fourth sample is K, not alpha.
//! A Grayscale document's export (#1 phase 1b, `gray_encode`) writes one
//! BlackIsZero sample, or two with the second tagged straight alpha.
//! A Lab Color document's save (#1 phase 1b, `lab_save`) writes three
//! CIELab samples, or four with the fourth tagged straight alpha.
//! An Indexed Color document's export (#1 Indexed phase 1b,
//! `indexed_encode`) writes one 8-bit RGB Palette sample with its ColorMap,
//! or two with the second tagged straight alpha.
//! A Bitmap document's export (#1 Bitmap phase 1c, `bitmap_export`)
//! writes its packed 1-bit plane BlackIsZero ([`encode_bilevel`]); every
//! writer here shares the sidecar's tags.
//! An RGB or CMYK file whose sidecar carries spot channels (#1 1c-2a,
//! `tiff_spot`) writes them as trailing extra samples ([`encode_with_spots`]),
//! with their resources after the 8BIM run in tag 34377.
//!
//! The files, their tags, layouts, strips and sentences are Blood's (`blood/tiff_encode.blood`). Here each writer says what its samples are
//! and lends them; the spot planes, each a buffer of its own, are laid into a strip when it asks.

use std::io::{Seek, Write};

use crate::blood;
use crate::blood_host::{refusable, Hosted, TileRows};
use crate::codecs::{bytes_of, tiff_written, Number};
use crate::metadata_write::EncodeSidecar;
use crate::pixels::RgbaImage;

/// A flat TIFF's spot channels as the encoder writes them (#1 1c-2a,
/// `tiff_spot`): the 8BIM resources describing them (after the inherited
/// run in tag 34377), the ExtraSamples of every sample after the colour
/// samples (the transparency's first when the file keeps one), and each
/// spot plane's STORED samples at the file's depth, row-major, canvas-sized.
pub(crate) struct TiffSpotPlanes {
    pub resources: Vec<u8>,
    pub extra_samples: Vec<u16>,
    pub planes: Vec<Vec<u16>>,
}

/// The most bytes one strip of a spot-channel file holds, so the
/// interleaved copy is bounded rather than a second image.
pub(crate) const SPOT_STRIP_BYTES: u64 = 8 << 20;

/// What a file's samples are, by the code `form_of` of `blood/tiff_encode.blood` has for it.
#[derive(Clone, Copy)]
enum Kind {
    Rgba,
    Cmyk,
    Gray,
    Lab,
    Palette,
}

/// A sample an integer file holds, and its type's code.
trait Sample: Number {
    const CODE: u32;
}
impl Sample for u8 {
    const CODE: u32 = doctored_codecs::U8;
}
impl Sample for u16 {
    const CODE: u32 = doctored_codecs::U16;
}

/// A sidecar as it crosses: its packets, empty for none, but for the two that `present` tells from an empty one.
pub(crate) struct Packets<'a> {
    pub icc: &'a [u8],
    pub exif: &'a [u8],
    pub xmp: &'a [u8],
    pub iptc: &'a [u8],
    pub paths: &'a [u8],
    pub resources: &'a [u8],
    pub dpi: [f32; 2],
    pub present: u32,
}

impl<'a> Packets<'a> {
    pub(crate) fn of(side: &'a EncodeSidecar<'_>) -> Self {
        let dpi = side.dpi.unwrap_or_default();
        Self {
            icc: side.icc.unwrap_or_default(),
            exif: side.exif.as_deref().unwrap_or_default(),
            xmp: side.xmp.as_deref().unwrap_or_default(),
            iptc: side.iptc.as_deref().unwrap_or_default(),
            paths: &side.paths,
            resources: side.spots.as_ref().map_or(&[], |spots| &spots.resources),
            dpi: [dpi.x, dpi.y],
            present: u32::from(side.icc.is_some()) | u32::from(side.xmp.is_some()) << 1,
        }
    }
}

pub(crate) fn encode<W: Write + Seek>(
    pixels: &RgbaImage,
    writer: &mut W,
    side: &EncodeSidecar<'_>,
) -> Result<(), String> {
    if let Some(spots) = &side.spots {
        return encode_with_spots(pixels.as_raw(), 3, pixels.dimensions(), writer, side, spots);
    }
    encode_samples(
        pixels.as_raw(),
        Kind::Rgba,
        true,
        pixels.dimensions(),
        writer,
        side,
    )
}

pub(crate) fn encode_rgba16<W: Write + Seek>(
    samples: &[u16],
    dimensions: (u32, u32),
    writer: &mut W,
    side: &EncodeSidecar<'_>,
) -> Result<(), String> {
    if let Some(spots) = &side.spots {
        return encode_with_spots(samples, 3, dimensions, writer, side, spots);
    }
    encode_samples(samples, Kind::Rgba, true, dimensions, writer, side)
}

/// Interleaved 8-bit CMYK ink (0 = none), four samples a pixel.
pub(crate) fn encode_cmyk8<W: Write + Seek>(
    samples: &[u8],
    dimensions: (u32, u32),
    writer: &mut W,
    side: &EncodeSidecar<'_>,
) -> Result<(), String> {
    if let Some(spots) = &side.spots {
        return encode_with_spots(samples, 4, dimensions, writer, side, spots);
    }
    encode_samples(samples, Kind::Cmyk, false, dimensions, writer, side)
}

/// Interleaved 16-bit CMYK ink (0 = none), four samples a pixel.
pub(crate) fn encode_cmyk16<W: Write + Seek>(
    samples: &[u16],
    dimensions: (u32, u32),
    writer: &mut W,
    side: &EncodeSidecar<'_>,
) -> Result<(), String> {
    if let Some(spots) = &side.spots {
        return encode_with_spots(samples, 4, dimensions, writer, side, spots);
    }
    encode_samples(samples, Kind::Cmyk, false, dimensions, writer, side)
}

/// An RGB (`colour` 3) or CMYK (4) file of
/// four-sample `samples` with `spots` as trailing extra samples (module
/// doc), in strips of at most [`SPOT_STRIP_BYTES`].
fn encode_with_spots<W: Write + Seek, S: Sample>(
    samples: &[S],
    colour: usize,
    (width, height): (u32, u32),
    writer: &mut W,
    side: &EncodeSidecar<'_>,
    spots: &TiffSpotPlanes,
) -> Result<(), String> {
    let (bytes, with) = (size_of::<S>(), Packets::of(side));
    let held: Vec<usize> = spots.planes.iter().map(Vec::len).collect();
    let extras = spots.extra_samples.as_slice();
    // What `spot_layout` has checked before it asks for a strip: every sample after the colour ones is a plane's, but for an alpha.
    let (count, alpha) = (colour + extras.len(), extras.len() > held.len());
    let strip = |y: u32, out: &mut [u8]| {
        let start = y as usize * width as usize;
        let rows = start..start + out.len() / (count * bytes);
        let input = bytes_of(&samples[rows.start * 4..rows.end * 4]);
        blood::tiff_spot_samples(input, colour, alpha, count, bytes, out);
        for (i, plane) in spots.planes.iter().enumerate() {
            let at = count - held.len() + i;
            blood::tiff_spot_plane(&plane[rows.clone()], at, count, bytes, out);
        }
        Ok(())
    };
    let strips: Hosted<'_, TileRows<'_>> = Hosted::new(&strip);
    let written = tiff_written(writer, false, |tiff| {
        refusable(|refusal| {
            blood::tiff_encode_spots(
                &[width, height],
                samples.len(),
                colour,
                bytes,
                extras,
                &held,
                SPOT_STRIP_BYTES,
                strips.context(),
                with.icc,
                with.exif,
                with.xmp,
                with.iptc,
                with.paths,
                with.resources,
                &with.dpi,
                with.present,
                tiff,
                refusal,
            )
        })
    });
    // A panic in `strip` goes on here.
    strips.failed();
    written.map(drop)
}

/// Interleaved 8-bit gray (0 = black), one sample a pixel, or two with
/// `alpha` (the second straight alpha).
pub(crate) fn encode_gray8<W: Write + Seek>(
    samples: &[u8],
    alpha: bool,
    dimensions: (u32, u32),
    writer: &mut W,
    side: &EncodeSidecar<'_>,
) -> Result<(), String> {
    encode_samples(samples, Kind::Gray, alpha, dimensions, writer, side)
}

/// [`encode_gray8`] at 16 bits.
pub(crate) fn encode_gray16<W: Write + Seek>(
    samples: &[u16],
    alpha: bool,
    dimensions: (u32, u32),
    writer: &mut W,
    side: &EncodeSidecar<'_>,
) -> Result<(), String> {
    encode_samples(samples, Kind::Gray, alpha, dimensions, writer, side)
}

/// Interleaved 8-bit TIFF 6.0 CIELab samples (`lab_encode::tiff_samples8`), three a
/// pixel, or four with `alpha` (the fourth straight alpha), unsigned on
/// every sample as `lab_encode` lays a\*/b\*'s signed bits into them.
pub(crate) fn encode_cielab8<W: Write + Seek>(
    samples: &[u8],
    alpha: bool,
    dimensions: (u32, u32),
    writer: &mut W,
    side: &EncodeSidecar<'_>,
) -> Result<(), String> {
    encode_samples(samples, Kind::Lab, alpha, dimensions, writer, side)
}

/// [`encode_cielab8`] at 16 bits (`lab_encode::tiff_samples16`).
pub(crate) fn encode_cielab16<W: Write + Seek>(
    samples: &[u16],
    alpha: bool,
    dimensions: (u32, u32),
    writer: &mut W,
    side: &EncodeSidecar<'_>,
) -> Result<(), String> {
    encode_samples(samples, Kind::Lab, alpha, dimensions, writer, side)
}

/// Interleaved 8-bit palette indices, one sample a pixel, or two with
/// `alpha` (the second straight alpha), and the ColorMap (320): 3 × 256
/// SHORTs, every red, then every green, then every blue.
pub(crate) fn encode_palette8<W: Write + Seek>(
    samples: &[u8],
    alpha: bool,
    color_map: &[u16],
    dimensions: (u32, u32),
    writer: &mut W,
    side: &EncodeSidecar<'_>,
) -> Result<(), String> {
    encode_file(
        samples,
        Kind::Palette,
        alpha,
        color_map,
        dimensions,
        writer,
        side,
    )
}

fn encode_samples<W: Write + Seek, S: Sample>(
    samples: &[S],
    kind: Kind,
    alpha: bool,
    dimensions: (u32, u32),
    writer: &mut W,
    side: &EncodeSidecar<'_>,
) -> Result<(), String> {
    encode_file(samples, kind, alpha, &[], dimensions, writer, side)
}

fn encode_file<W: Write + Seek, S: Sample>(
    samples: &[S],
    kind: Kind,
    alpha: bool,
    color_map: &[u16],
    (width, height): (u32, u32),
    writer: &mut W,
    side: &EncodeSidecar<'_>,
) -> Result<(), String> {
    let with = Packets::of(side);
    tiff_written(writer, false, |tiff| {
        refusable(|refusal| {
            blood::tiff_encode(
                &[width, height],
                kind as u32,
                alpha,
                S::CODE,
                bytes_of(samples),
                color_map,
                with.icc,
                with.exif,
                with.xmp,
                with.iptc,
                with.paths,
                with.resources,
                &with.dpi,
                with.present,
                tiff,
                refusal,
            )
        })
    })
    .map(drop)
}

/// A Bitmap document's kept TIFF (#1 Bitmap phase 1c, `bitmap_export`):
/// the packed plane (`bitmap_method`: `ceil(w/8)` bytes a row, MSB first, 1
/// white) as BitsPerSample 1, Photometric 1 (BlackIsZero, so a set bit is
/// white and the rows are written as they stand), one uncompressed strip,
/// with the sidecar's tags.
pub(crate) fn encode_bilevel<W: Write + Seek>(
    packed: &[u8],
    (width, height): (u32, u32),
    writer: &mut W,
    side: &EncodeSidecar<'_>,
) -> Result<(), String> {
    let with = Packets::of(side);
    tiff_written(writer, false, |tiff| {
        refusable(|refusal| {
            blood::tiff_encode_bilevel(
                &[width, height],
                packed,
                with.icc,
                with.exif,
                with.xmp,
                with.iptc,
                with.paths,
                with.resources,
                &with.dpi,
                with.present,
                tiff,
                refusal,
            )
        })
    })
    .map(drop)
}
