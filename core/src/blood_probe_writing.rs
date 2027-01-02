//! What writes the metadata packets and the TIFF files, for `core/tests/blood_{metadata_write,tiff_write}.rs`: each through its own
//! adapter under plain types.

use std::io::{Seek, Write};

use crate::metadata::Resolution;
use crate::metadata_write::{self as write, EncodeSidecar, MetadataInjector};
use crate::pixels::RgbaImage;
use crate::tiff_encode::{self as tiff, TiffSpotPlanes};
use crate::tiff_float::{self as float, FloatSampleType, FloatTiff};

/// A sink an encoder may seek in.
pub trait Stream: Write + Seek {}
impl<T: Write + Seek> Stream for T {}

/// A flat TIFF's spot channels: their resources, the meaning of each sample after the colour ones, and their stored samples.
#[derive(Clone, Debug, Default)]
pub struct Spots {
    pub resources: Vec<u8>,
    pub extra_samples: Vec<u16>,
    pub planes: Vec<Vec<u16>>,
}

/// What an encoder is asked to attach.
#[derive(Clone, Debug, Default)]
pub struct Side {
    pub icc: Option<Vec<u8>>,
    pub exif: Option<Vec<u8>>,
    pub xmp: Option<Vec<u8>>,
    pub jpeg_xmp: Vec<Vec<u8>>,
    pub iptc: Option<Vec<u8>>,
    pub dpi: Option<Resolution>,
    pub spots: Option<Spots>,
    pub paths: Vec<u8>,
}

impl Side {
    pub(crate) fn sidecar(&self) -> EncodeSidecar<'_> {
        let spots = self.spots.clone();
        EncodeSidecar {
            icc: self.icc.as_deref(),
            exif: self.exif.clone(),
            xmp: self.xmp.clone(),
            jpeg_xmp: self.jpeg_xmp.clone(),
            iptc: self.iptc.clone(),
            dpi: self.dpi,
            spots: spots.map(|s| TiffSpotPlanes {
                resources: s.resources,
                extra_samples: s.extra_samples,
                planes: s.planes,
            }),
            paths: self.paths.clone(),
        }
    }

    pub fn jpeg_segments(&self) -> Vec<Vec<u8>> {
        self.sidecar().jpeg_segments()
    }

    pub fn png_chunks(&self) -> Vec<Vec<u8>> {
        self.sidecar().png_chunks()
    }
}

/// The packet as it is written, and whether it states the resolution.
pub fn exif_normalized(
    blob: &[u8],
    size: (u32, u32),
    dpi: Resolution,
    srgb: bool,
) -> Option<(Vec<u8>, bool)> {
    let made = write::exif_normalized(blob, size.0, size.1, dpi, srgb)?;
    Some((made.bytes, made.states_resolution))
}

pub fn iptc_filtered(blob: &[u8]) -> Option<Vec<u8>> {
    write::iptc_filtered(blob)
}

/// The run without its path resources.
pub fn without_paths(blob: &[u8]) -> Option<Vec<u8>> {
    crate::tiff_paths::other_resources(blob)
}

pub fn jpeg_app13_iptc(run: &[u8]) -> Vec<Vec<u8>> {
    write::jpeg_app13_iptc(run)
}

pub fn png_phys(dpi: Resolution) -> Vec<u8> {
    write::png_phys(dpi)
}

pub fn png_itxt_xmp(xmp: &[u8]) -> Vec<u8> {
    write::png_itxt_xmp(xmp)
}

/// Where the injector puts its extra blocks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Splice {
    Nowhere,
    Jpeg,
    Png,
}

/// Runs `encoder` over an injector of `extra` around `sink`, and finishes the splice.
pub fn injected(
    splice: Splice,
    extra: Vec<Vec<u8>>,
    sink: &mut dyn Stream,
    encoder: &mut dyn FnMut(&mut dyn Stream),
) -> Result<(), String> {
    let mut injector = match splice {
        Splice::Nowhere => MetadataInjector::passthrough(sink),
        Splice::Jpeg => MetadataInjector::jpeg(sink, extra),
        Splice::Png => MetadataInjector::png(sink, extra),
    };
    encoder(&mut injector);
    injector.finish().map(|_| ())
}

/// A file's interleaved samples, with whether the last of each pixel is alpha where that is a choice, and a palette's ColorMap.
#[derive(Clone, Debug)]
pub enum Samples {
    Rgba8(Vec<u8>),
    Rgba16(Vec<u16>),
    Cmyk8(Vec<u8>),
    Cmyk16(Vec<u16>),
    Gray8(Vec<u8>, bool),
    Gray16(Vec<u16>, bool),
    Lab8(Vec<u8>, bool),
    Lab16(Vec<u16>, bool),
    Palette8(Vec<u8>, bool, Vec<u16>),
    Bilevel(Vec<u8>),
}

/// Writes a TIFF of `samples`.
pub fn tiff(
    samples: &Samples,
    size: (u32, u32),
    mut sink: &mut dyn Stream,
    side: &Side,
) -> Result<(), String> {
    let (out, side) = (&mut sink, &side.sidecar());
    match samples {
        Samples::Rgba8(s) => {
            let image = RgbaImage::from_raw(size.0, size.1, s.clone()).ok_or("not an image")?;
            tiff::encode(&image, out, side)
        }
        Samples::Rgba16(s) => tiff::encode_rgba16(s, size, out, side),
        Samples::Cmyk8(s) => tiff::encode_cmyk8(s, size, out, side),
        Samples::Cmyk16(s) => tiff::encode_cmyk16(s, size, out, side),
        Samples::Gray8(s, alpha) => tiff::encode_gray8(s, *alpha, size, out, side),
        Samples::Gray16(s, alpha) => tiff::encode_gray16(s, *alpha, size, out, side),
        Samples::Lab8(s, alpha) => tiff::encode_cielab8(s, *alpha, size, out, side),
        Samples::Lab16(s, alpha) => tiff::encode_cielab16(s, *alpha, size, out, side),
        Samples::Palette8(s, alpha, map) => tiff::encode_palette8(s, *alpha, map, size, out, side),
        Samples::Bilevel(s) => tiff::encode_bilevel(s, size, out, side),
    }
}

/// An opaque gray TIFF and a Bitmap's, of samples too many to copy.
pub fn gray8(s: &[u8], size: (u32, u32), to: &mut impl Stream, side: &Side) -> Result<(), String> {
    tiff::encode_gray8(s, false, size, to, &side.sidecar())
}

pub fn bilevel(
    s: &[u8],
    size: (u32, u32),
    to: &mut impl Stream,
    side: &Side,
) -> Result<(), String> {
    tiff::encode_bilevel(s, size, to, &side.sidecar())
}

/// Writes a float TIFF.
pub fn float_tiff(
    image: &FloatTiff,
    deflate: bool,
    samples: FloatSampleType,
    mut sink: &mut dyn Stream,
    side: &Side,
) -> Result<(), String> {
    float::encode(image, &mut sink, deflate, samples, &side.sidecar())
}
