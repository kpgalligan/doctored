//! What `core/src/dr_image.rs` and `gray_encode.rs` asked of the `image` crate themselves, before batch 4b-7 put it behind the codec crate: the
//! flat open's picture, each flat file written, and the blurs' reads. And the sentences of `open_profile.rs` as it worded them.

use std::io::{BufRead, Seek, Write};

use doctored_core::pixels::{Orientation, RgbaImage};
use image::codecs::bmp::BmpEncoder;
use image::codecs::gif::GifEncoder;
use image::codecs::jpeg::{JpegEncoder, PixelDensity, PixelDensityUnit};
use image::codecs::webp::WebPEncoder;
use image::{DynamicImage, ExtendedColorType, ImageDecoder, ImageEncoder, Limits};

pub fn theirs(orientation: Orientation) -> image::metadata::Orientation {
    image::metadata::Orientation::from_exif(orientation.to_exif()).unwrap()
}

pub fn flat_decoder<'a>(
    source: impl BufRead + Seek + 'a,
    tiff: bool,
    limits: Limits,
    path: &str,
) -> Result<impl ImageDecoder + 'a, String> {
    let mut reader = if tiff {
        image::ImageReader::with_format(source, image::ImageFormat::Tiff)
    } else {
        image::ImageReader::new(source)
            .with_guessed_format()
            .map_err(|e| format!("failed to read {path}: {e}"))?
    };
    reader.limits(limits);
    reader
        .into_decoder()
        .map_err(|e| format!("failed to decode {path}: {e}"))
}

/// The picture, refused first when it and the RGBA8 one made of it are over `most` bytes, by the crate's own count and words.
pub fn decoded(decoder: impl ImageDecoder, most: u64, path: &str) -> Result<DynamicImage, String> {
    let (width, height) = decoder.dimensions();
    let rgba8 = (u64::from(width) * u64::from(height)).saturating_mul(4);
    let mut limits = Limits::no_limits();
    limits.max_alloc = Some(most);
    limits
        .reserve(decoder.total_bytes().saturating_add(rgba8))
        .and_then(|()| DynamicImage::from_decoder(decoder))
        .map_err(|e| format!("failed to decode {path}: {e}"))
}

/// `round(v · max / a)`, at most `max`, and 0 where nothing shows.
fn straight(v: u64, a: u64, max: u64) -> u64 {
    (v * max + a / 2).checked_div(a).unwrap_or(0).min(max)
}

pub fn straightened(mut img: DynamicImage, associated: bool) -> DynamicImage {
    if associated {
        match &mut img {
            DynamicImage::ImageRgba8(buffer) => {
                for px in buffer.as_chunks_mut::<4>().0 {
                    let a = px[3].into();
                    (0..3).for_each(|c| px[c] = straight(px[c].into(), a, 255) as u8);
                }
            }
            DynamicImage::ImageRgba16(buffer) => {
                for px in buffer.as_chunks_mut::<4>().0 {
                    let a = px[3].into();
                    (0..3).for_each(|c| px[c] = straight(px[c].into(), a, 65535) as u16);
                }
            }
            _ => {}
        }
    }
    img
}

/// A document's print resolution as a JFIF header has it.
fn density(ppi: f32) -> u16 {
    f64::from(ppi).round().clamp(1.0, 65535.0) as u16
}

/// What is attached.
#[derive(Clone, Copy, Debug)]
pub struct Attached<'a> {
    pub icc: Option<&'a [u8]>,
    pub exif: Option<&'a [u8]>,
    pub dpi: Option<[f32; 2]>,
}

fn jpeg(
    writer: &mut impl Write,
    samples: &[u8],
    (w, h): (u32, u32),
    colour: ExtendedColorType,
    quality: u8,
    side: Attached<'_>,
) -> Result<(), String> {
    let err = |e: image::ImageError| format!("encoding failed: {e}");
    let unsupported = |e: image::error::UnsupportedError| format!("encoding failed: {e}");
    let mut enc = JpegEncoder::new_with_quality(writer, quality.clamp(1, 100));
    if let Some(icc) = side.icc {
        enc.set_icc_profile(icc.to_vec()).map_err(unsupported)?;
    }
    if let Some(exif) = side.exif {
        enc.set_exif_metadata(exif.to_vec()).map_err(unsupported)?;
    }
    if let Some([x, y]) = side.dpi {
        enc.set_pixel_density(PixelDensity {
            density: (density(x), density(y)),
            unit: PixelDensityUnit::Inches,
        });
    }
    enc.write_image(samples, w, h, colour).map_err(err)
}

pub fn gray_jpeg(
    samples: &[u8],
    size: (u32, u32),
    quality: u8,
    side: Attached<'_>,
    writer: &mut impl Write,
) -> Result<(), String> {
    jpeg(writer, samples, size, ExtendedColorType::L8, quality, side)
}

/// The `DrFormat`s 1, 3, 4 and 5.
pub fn encode_into(
    pixels: &RgbaImage,
    writer: &mut impl Write,
    format: i32,
    quality: u8,
    side: Attached<'_>,
) -> Result<(), String> {
    let (w, h) = pixels.dimensions();
    let raw = pixels.as_raw();
    let err = |e: image::ImageError| format!("encoding failed: {e}");
    let unsupported = |e: image::error::UnsupportedError| format!("encoding failed: {e}");
    match format {
        1 => {
            let mut rgb = image::RgbImage::new(w, h);
            for (out, p) in rgb.pixels_mut().zip(pixels.pixels()) {
                let alpha = f32::from(p[3]) / 255.0;
                let over = |s: u8| (f32::from(s) * alpha + 255.0 * (1.0 - alpha)).round() as u8;
                *out = image::Rgb([over(p[0]), over(p[1]), over(p[2])]);
            }
            let colour = ExtendedColorType::Rgb8;
            jpeg(writer, rgb.as_raw(), (w, h), colour, quality, side)
        }
        3 => BmpEncoder::new(writer)
            .write_image(raw, w, h, ExtendedColorType::Rgba8)
            .map_err(err),
        4 => {
            let mut encoder = GifEncoder::new_with_speed(writer, 10);
            encoder
                .encode(raw, w, h, ExtendedColorType::Rgba8)
                .map_err(err)
        }
        5 => {
            let mut enc = WebPEncoder::new_lossless(writer);
            if let Some(icc) = side.icc {
                enc.set_icc_profile(icc.to_vec()).map_err(unsupported)?;
            }
            if let Some(exif) = side.exif {
                enc.set_exif_metadata(exif.to_vec()).map_err(unsupported)?;
            }
            enc.write_image(raw, w, h, ExtendedColorType::Rgba8)
                .map_err(err)
        }
        other => panic!("no format {other} here"),
    }
}

/// `selected_filter::legacy_band`'s tiles over a whole plane, each with a halo about it.
pub fn blurred_in_tiles(
    pixels: &[[f32; 4]],
    (w, h): (u32, u32),
    sigma: f32,
    halo: u32,
) -> Vec<[f32; 4]> {
    let mut out = vec![[0.0; 4]; pixels.len()];
    for y in (0..h).step_by(128) {
        for x in (0..w).step_by(128) {
            let (left, top) = (x.saturating_sub(halo), y.saturating_sub(halo));
            let (right, bottom) = ((x + 128 + halo).min(w), (y + 128 + halo).min(h));
            let input = image::Rgba32FImage::from_fn(right - left, bottom - top, |px, py| {
                let p = pixels[((top + py) * w + left + px) as usize];
                image::Rgba([p[0] * p[3], p[1] * p[3], p[2] * p[3], p[3]])
            });
            let low = image::imageops::blur(&input, sigma);
            for py in y..(y + 128).min(h) {
                for px in x..(x + 128).min(w) {
                    let p = low.get_pixel(px - left, py - top).0;
                    out[(py * w + px) as usize] = if (p[3] * 65535.).round() > 0. {
                        [p[0] / p[3], p[1] / p[3], p[2] / p[3], p[3]]
                    } else {
                        [0.; 4]
                    };
                }
            }
        }
    }
    out
}

const READ_AS_SRGB: &str = "so it was ignored and the image's colour numbers were read as sRGB.";

pub fn converted_sentence(name: &str, kind: &str) -> String {
    format!(
        "The embedded colour profile “{name}” is a {kind} profile, so the image was converted \
         from it to sRGB as it was read."
    )
}

pub fn untagged_cmyk_sentence(working: Option<&str>) -> String {
    match working {
        Some(name) => format!(
            "The image is CMYK with no embedded colour profile, so it was converted to sRGB from \
             the working CMYK profile “{name}” as it was read."
        ),
        None => "The image is CMYK with no embedded colour profile and no working CMYK profile \
                 is set, so its colours were converted to sRGB without colour management as it \
                 was read."
            .to_string(),
    }
}

/// 1 converts from a Gray profile, 2 from a CMYK one, 3 ignores it: `decide`, for a profile no document keeps.
pub fn decided(
    (kind, name, space, length, device, able): (u32, &str, &str, usize, u32, bool),
    from: u32,
) -> (u32, String) {
    match kind {
        0 => (
            3,
            format!(
                "The embedded colour profile is not an ICC profile Doctored can read, \
                 {READ_AS_SRGB}"
            ),
        ),
        2 => (
            3,
            format!(
                "The embedded colour profile “{name}” is a device link, an abstract profile or a \
                 named-colour list, not a colour space, {READ_AS_SRGB}"
            ),
        ),
        1 if able && device == 1 && from == 1 => (1, converted_sentence(name, "Gray")),
        1 if able && device == 2 && from == 2 => (2, converted_sentence(name, "CMYK")),
        1 => {
            let space = if space == "GRAY" { "Gray" } else { space };
            (
                3,
                format!(
                    "The embedded colour profile “{name}” is a {space} profile that Doctored \
                     cannot convert this image from, {READ_AS_SRGB}"
                ),
            )
        }
        _ => (
            3,
            format!(
                "The embedded colour profile “{name}” is {length} bytes, over the 16 MiB a \
                 Doctored document can carry, {READ_AS_SRGB}"
            ),
        ),
    }
}
