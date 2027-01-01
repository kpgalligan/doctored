//! `core/src/jxl_encode.rs` as it was before Blood took the samples (`blood/jxl_encode.blood`): the parity tests' oracle.

use doctored_core::pixels::RgbaImage;
use zune_jpeg::zune_core::bit_depth::BitDepth;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::EncoderOptions;
use zune_jpegxl::JxlSimpleEncoder;

/// The refusal for an image the encoder cannot hold.
pub const TOO_SMALL: &str = "a JPEG XL export needs at least 2 pixels on each side";

/// `pixels` as a lossless JPEG XL codestream: RGB when every alpha is 255,
/// else RGBA with straight alpha. `Err` for a side under 2 pixels, or when
/// the encoder itself fails.
pub fn encode_rgba8(pixels: &RgbaImage) -> Result<Vec<u8>, String> {
    let (width, height) = pixels.dimensions();
    if width < 2 || height < 2 {
        return Err(TOO_SMALL.into());
    }
    let raw = pixels.as_raw();
    let opaque = raw.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 255);
    let rgb: Vec<u8>;
    let (data, colorspace): (&[u8], ColorSpace) = if opaque {
        rgb = raw
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
            .collect();
        (&rgb, ColorSpace::RGB)
    } else {
        (raw, ColorSpace::RGBA)
    };
    let options = EncoderOptions::new(width as usize, height as usize, colorspace, BitDepth::Eight);
    let mut out = Vec::new();
    JxlSimpleEncoder::new(data, options)
        .encode(&mut out)
        .map_err(|e| format!("JPEG XL encoding failed: {}", format!("{e:?}").trim_end()))?;
    Ok(out)
}
