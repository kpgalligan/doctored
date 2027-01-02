//! The flat open's picture and the flat files written, through any reader and writer, a profile's sentences, and the resize and the blurs of the
//! codec crate, for `core/tests/blood_codec_picture.rs`: each through the core's own adapter under plain types.

use std::io::{BufRead, Seek, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};

use super::probe_writing::Side;
use crate::codecs_picture::{self, PictureLimits};
use crate::dr_image::{self, Format};
use crate::job_control::JobContext;
use crate::pixels::{FilterType, GrayImage, Orientation, RgbaImage};
use crate::precision_image::PrecisionImage;
use crate::{codecs_float, gray_encode, open_profile, selected_filter};

/// What a flat open does with the picture once it is decoded.
#[derive(Clone, Copy, Debug)]
pub struct Asked {
    /// The file is a TIFF, which is not sniffed.
    pub tiff: bool,
    pub associated: bool,
    /// The orientation by EXIF's number, or the file's own, 1 when it states none that is one.
    pub orientation: Option<u8>,
    /// The picture keeps its own samples beside the RGBA8 ones.
    pub keep: bool,
    /// The bytes the decoded picture and the RGBA8 one may take together.
    pub most: u64,
}

fn caught(run: impl FnOnce() -> String) -> String {
    catch_unwind(AssertUnwindSafe(run)).unwrap_or_else(|_| "panicked".into())
}

/// Each answer in turn of the flat open's picture that `reader` reads, under limits of a width, a height and bytes, and the RGBA8
/// samples, or a refusal's words.
pub fn flat_told<'a>(
    reader: impl BufRead + Seek + 'a,
    (width, height, bytes): (u32, u32, u64),
    asked: Asked,
) -> (Vec<String>, Vec<u8>) {
    let limits = PictureLimits {
        width,
        height,
        bytes,
    };
    let opened = catch_unwind(AssertUnwindSafe(|| {
        dr_image::opened(reader, asked.tiff, limits, "a file")
    }));
    let mut picture = match opened {
        Ok(Ok(picture)) => picture,
        Ok(Err(why)) => return (vec![why], Vec::new()),
        Err(_) => return (vec!["panicked".into()], Vec::new()),
    };
    let info = picture.info();
    let (w, h) = info.size();
    let mut out = vec![format!("{w} {h} {} {}", info.kind, info.sample)];
    let mut stated = 1;
    out.push(caught(|| match picture.orientation() {
        Ok(found) => {
            stated = found;
            found.to_string()
        }
        Err(why) => why,
    }));
    out.push(caught(|| {
        picture
            .icc()
            .map_or_else(|why| why, |icc| format!("{icc:?}"))
    }));
    let turn = Orientation::from_exif(asked.orientation.unwrap_or(stated));
    let turn = turn.unwrap_or(Orientation::NoTransforms);
    let mut samples = Vec::new();
    out.push(caught(|| {
        let size = dr_image::decoded(
            &mut picture,
            asked.associated,
            turn,
            asked.most,
            "a file",
            JobContext::NONE,
        );
        let made = size.and_then(|size| dr_image::rgba8(&mut picture, size, asked.keep));
        made.map_or_else(
            |why| why,
            |image| {
                let (w, h) = image.dimensions();
                samples = image.into_raw();
                format!("{w} {h} room {}", samples.capacity())
            },
        )
    }));
    (out, samples)
}

/// An RGBA8 picture as a file of a `DrFormat`.
pub fn written(
    format: i32,
    pixels: &RgbaImage,
    quality: u8,
    side: &Side,
    to: &mut (impl Write + Seek),
) -> Result<(), String> {
    let format = Format::from_c(format).ok_or("no such format")?;
    dr_image::encode_into(pixels, to, format, quality, &side.sidecar())
}

pub fn gray_jpeg(
    samples: &[u8],
    size: (u32, u32),
    quality: u8,
    side: &Side,
    to: &mut impl Write,
) -> Result<(), String> {
    gray_encode::gray_jpeg(samples, size, quality, &side.sidecar(), to)
}

pub fn resize(source: &RgbaImage, w: u32, h: u32, filter: FilterType) -> RgbaImage {
    codecs_picture::resize(source, w, h, filter)
}

pub fn resize_gray(source: &GrayImage, w: u32, h: u32, filter: FilterType) -> GrayImage {
    codecs_picture::resize(source, w, h, filter)
}

pub fn blur8(rows: &[u8], size: (u32, u32), sigma: f32) -> Vec<u8> {
    codecs_picture::blur8(rows, size, sigma)
}

pub fn blurred(
    size: (u32, u32),
    sigma: f32,
    from: impl Fn(usize, &mut [f32]) + Sync,
    to: impl FnMut(usize, &[[f32; 4]]),
) {
    codecs_float::blurred(size, sigma, from, to);
}

/// The typed sharpen's low plane, which the library blurs tile by tile.
pub fn sharpened_from(image: &PrecisionImage, sigma: f32) -> Result<Vec<[f32; 4]>, String> {
    selected_filter::legacy_blur(image, sigma, true, JobContext::NONE)
}

/// A profile as [`profile_decided`] has it: its kind by `Inspect`'s number, its name, its space's signature, its stated length, its
/// device and whether it has what its conversion needs.
pub type Profile<'a> = (u32, &'a str, &'a str, usize, u32, bool);

/// The action and its sentence for samples of a device, 1 gray, 2 CMYK, 0 neither.
pub fn profile_decided(
    (kind, name, space, length, device, able): Profile<'_>,
    from: u32,
) -> (u32, String) {
    open_profile::decided(kind, (name, space, length), (device, able), from)
}

pub fn converted_sentence(name: &str, kind: &str) -> String {
    open_profile::converted_sentence(name, kind)
}

pub fn untagged_cmyk_sentence(working: Option<&str>) -> String {
    open_profile::untagged_cmyk_sentence(working)
}
