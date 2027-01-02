//! `core/src/exr_float.rs` before batch 4b-6: the `exr` crate called directly. The oracle of `blood_codec_exr.rs`.

use std::cell::Cell;
use std::io::{Cursor, Seek, Write};

use exr::image::{Blocks, Encoding, Image, SpecificChannels};
use exr::math::Vec2;
use exr::meta::attribute::{Compression, LineOrder};
use exr::meta::header::Header;
use exr::meta::MetaData;
use exr::prelude::{ReadChannels, ReadLayers, WritableImage};

use doctored_core::tiff_float::FloatSampleType;

fn pixel_count(width: u32, height: u32) -> Result<usize, String> {
    let count = u64::from(width) * u64::from(height);
    if count == 0 || count > 100_000_000 {
        return Err("precision prototype dimensions exceed the supported pixel limit".into());
    }
    Ok(count as usize)
}

fn reserved_vec<T>(count: usize) -> Result<Vec<T>, String> {
    let mut out = Vec::new();
    out.try_reserve_exact(count)
        .map_err(|_| "no room".to_string())?;
    Ok(out)
}

/// xy chromaticities, in this order everywhere: red, green, blue, white.
pub type Chromaticities = [[f32; 2]; 4];

/// The four bytes every OpenEXR file starts with.
const MAGIC: [u8; 4] = [0x76, 0x2f, 0x31, 0x01];

/// True when `bytes` start with the OpenEXR magic number.
pub fn is_exr(bytes: &[u8]) -> bool {
    bytes.starts_with(&MAGIC)
}

/// What an OpenEXR file's headers say about the part a decode would open.
#[derive(Clone, Debug, PartialEq)]
pub struct ExrPlan {
    /// The opened part's DATA window.
    pub width: u32,
    pub height: u32,
    /// The DISPLAY window's size.
    pub canvas: (u32, u32),
    /// The data window's origin minus the display window's.
    pub offset: (i32, i32),
    /// True when the part has an `A` channel.
    pub alpha: bool,
    /// The opened part's index, and how many parts the file holds.
    pub part: usize,
    pub parts: usize,
    pub part_name: Option<String>,
    /// The `chromaticities` attribute; `None` when the file has none, which
    /// OpenEXR defines as Rec.709 primaries.
    pub chromaticities: Option<Chromaticities>,
    pub pixel_aspect: f32,
    /// The RGBA f32 plane a decode returns plus the codec's working copies.
    pub scratch_bytes: u64,
}

/// One decoded part: `samples` is RGBA as stored (associated alpha), row 0 =
/// top, `A = 1` when the part has no alpha channel.
#[derive(Clone, Debug)]
pub struct ExrImage {
    pub plan: ExrPlan,
    pub samples: Vec<f32>,
    /// How many samples were NaN or infinite. They are in `samples`
    /// unchanged; this is the disclosure, not a repair.
    pub non_finite: u64,
}

fn problem(category: &str, label: &str, error: impl std::fmt::Display) -> String {
    format!("OpenEXR {category} for {label}: {error}")
}

/// True when `header` has a channel named exactly `name`.
fn has_channel(header: &Header, name: &str) -> bool {
    header
        .channels
        .list
        .iter()
        .any(|channel| channel.name.eq(name))
}

/// Header-only inspection. Allocates no pixels.
pub fn inspect(bytes: &[u8], label: &str) -> Result<ExrPlan, String> {
    if !is_exr(bytes) {
        return Err(problem("format", label, "input is not an OpenEXR file"));
    }
    let meta = MetaData::read_from_buffered(Cursor::new(bytes), false)
        .map_err(|e| problem("decode", label, e))?;
    let headers = &meta.headers;
    if headers.is_empty() {
        return Err(problem("format", label, "the file has no part"));
    }
    let deep = headers.iter().filter(|header| header.deep).count();
    if deep == headers.len() {
        return Err(problem(
            "format",
            label,
            "the file holds only deep data, which is unavailable",
        ));
    }
    if deep > 0 {
        return Err(problem(
            "format",
            label,
            "the file mixes deep parts with flat ones, which is unavailable",
        ));
    }
    MetaData::validate(headers, false).map_err(|e| problem("decode", label, e))?;
    let (part, header) = headers
        .iter()
        .enumerate()
        .find(|(_, header)| ["R", "G", "B"].iter().all(|name| has_channel(header, name)))
        .ok_or_else(|| {
            problem(
                "format",
                label,
                "no part has R, G and B channels; grayscale and luminance-chroma files are unavailable",
            )
        })?;
    let side = |value: usize| {
        u32::try_from(value)
            .map_err(|_| problem("capacity", label, "a window side exceeds 32 bits"))
    };
    let (width, height) = (
        side(header.layer_size.width())?,
        side(header.layer_size.height())?,
    );
    let display = header.shared_attributes.display_window;
    let canvas = (side(display.size.width())?, side(display.size.height())?);
    let count = pixel_count(width, height).map_err(|e| problem("capacity", label, e))? as u64;
    pixel_count(canvas.0, canvas.1).map_err(|e| problem("capacity", label, e))?;
    let position = header.own_attributes.layer_position;
    let offset = (
        position
            .x()
            .checked_sub(display.position.x())
            .ok_or_else(|| problem("format", label, "the data window lies outside 32 bits"))?,
        position
            .y()
            .checked_sub(display.position.y())
            .ok_or_else(|| problem("format", label, "the data window lies outside 32 bits"))?,
    );
    let chromaticities = header.shared_attributes.chromaticities.map(|c| {
        [
            [c.red.x(), c.red.y()],
            [c.green.x(), c.green.y()],
            [c.blue.x(), c.blue.y()],
            [c.white.x(), c.white.y()],
        ]
    });
    Ok(ExrPlan {
        width,
        height,
        canvas,
        offset,
        alpha: has_channel(header, "A"),
        part,
        parts: headers.len(),
        part_name: header
            .own_attributes
            .layer_name
            .as_ref()
            .map(ToString::to_string),
        chromaticities,
        pixel_aspect: header.shared_attributes.pixel_aspect,
        scratch_bytes: count * 32 + 1024 * 1024,
    })
}

/// Decodes the part [`inspect`] plans, when it costs at most `limit` scratch
/// bytes.
pub fn decode(bytes: &[u8], label: &str, limit: u64) -> Result<ExrImage, String> {
    let plan = inspect(bytes, label)?;
    if plan.scratch_bytes > limit {
        return Err(problem(
            "capacity",
            label,
            "decoding this OpenEXR file needs more working memory than the caller allowed",
        ));
    }
    let (width, height) = (plan.width as usize, plan.height as usize);
    let length = width * height * 4;
    let mut plane: Vec<f32> = reserved_vec(length)?;
    plane.resize(length, 0.0);
    // The crate's `create` callback is `Fn`, so the plane it hands out is
    // taken from a cell; a part of another size than the planned one gets an
    // empty plane, every write misses, and the size check below refuses.
    let prepared = Cell::new(Some(plane));
    let decoded = exr::image::read::read()
        .no_deep_data()
        .largest_resolution_level()
        .rgba_channels(
            |size: Vec2<usize>, _| {
                if (size.width(), size.height()) == (width, height) {
                    prepared.take().unwrap_or_default()
                } else {
                    Vec::new()
                }
            },
            move |pixels: &mut Vec<f32>,
                  position: Vec2<usize>,
                  (r, g, b, a): (f32, f32, f32, f32)| {
                let at = (position.y() * width + position.x()) * 4;
                if let Some(slot) = pixels.get_mut(at..at + 4) {
                    slot.copy_from_slice(&[r, g, b, a]);
                }
            },
        )
        .first_valid_layer()
        .all_attributes()
        .from_buffered(Cursor::new(bytes))
        .map_err(|e| problem("decode", label, e))?;
    let part = decoded.layer_data;
    let samples = part.channel_data.pixels;
    if (part.size.width(), part.size.height()) != (width, height) || samples.len() != length {
        return Err(problem(
            "decode",
            label,
            "sample count differs from the declared dimensions",
        ));
    }
    let non_finite = samples.iter().filter(|v| !v.is_finite()).count() as u64;
    Ok(ExrImage {
        plan,
        samples,
        non_finite,
    })
}

/// Writes `rgba` into `out`, the writer the core made a `Polled` over a vector.
pub fn encode(
    width: u32,
    height: u32,
    rgba: &[f32],
    samples: FloatSampleType,
    chromaticities: Chromaticities,
    out: &mut (impl Write + Seek),
) -> Result<(), String> {
    let expected = u64::from(width) * u64::from(height) * 4;
    if width == 0 || height == 0 || rgba.len() as u64 != expected {
        return Err("OpenEXR encode: sample count differs from the declared dimensions".into());
    }
    let size = (width as usize, height as usize);
    let stride = width as usize;
    let pixel = |position: Vec2<usize>| {
        let at = (position.y() * stride + position.x()) * 4;
        (rgba[at], rgba[at + 1], rgba[at + 2], rgba[at + 3])
    };
    let encoding = Encoding {
        compression: Compression::ZIP16,
        blocks: Blocks::ScanLines,
        line_order: LineOrder::Increasing,
    };
    let point = |xy: [f32; 2]| Vec2(xy[0], xy[1]);
    let declared = exr::meta::attribute::Chromaticities {
        red: point(chromaticities[0]),
        green: point(chromaticities[1]),
        blue: point(chromaticities[2]),
        white: point(chromaticities[3]),
    };
    let written = match samples {
        FloatSampleType::F32 => {
            let mut image =
                Image::from_encoded_channels(size, encoding, SpecificChannels::rgba(pixel));
            image.attributes.chromaticities = Some(declared);
            image.write().to_buffered(&mut *out)
        }
        FloatSampleType::F16 => {
            let half = |position: Vec2<usize>| {
                let (r, g, b, a) = pixel(position);
                (
                    half::f16::from_f32(r),
                    half::f16::from_f32(g),
                    half::f16::from_f32(b),
                    half::f16::from_f32(a),
                )
            };
            let mut image =
                Image::from_encoded_channels(size, encoding, SpecificChannels::rgba(half));
            image.attributes.chromaticities = Some(declared);
            image.write().to_buffered(&mut *out)
        }
    };
    written.map_err(|e| format!("OpenEXR encode failed: {e}"))
}
