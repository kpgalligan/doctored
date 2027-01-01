//! `core/src/psd_fill_layer.rs` as it was before Blood took it (`blood/psd_fill_layer.blood`): the parity tests' oracle. What of the file is Rust still is not here.

use serde_json::{Map, Value};

use crate::psd_descriptor_oracle::Descriptor;
use crate::psd_layer_effects_fx_oracle::{cmyc_of, colour_item, rgbc_of, FxColours};
use crate::psd_patterns_oracle::PatternTable;
use doctored_core::blood::probe_psd_styles::{
    self as live, srgb_linear, srgb_numbers, wide_out, Fill, Written,
};
use doctored_core::style::PatternFill;

/// The record's adjustment key.
pub const KEY: [u8; 4] = *b"PtFl";

/// The record's kind in the import report.
pub const KIND: &str = "Pattern Fill";

/// A `PtFl` whose pattern is not in the file's table.
pub const MISSING: &str = "pattern fill names a pattern the file does not carry";

/// `psd_gradient_fill::KEY`.
pub const GRADIENT_KEY: [u8; 4] = *b"GdFl";

/// The Solid Color Fill record's adjustment key (module doc's Solid Color).
pub const SOLID_KEY: [u8; 4] = *b"SoCo";

/// A `SoCo` record's kind in the import report.
pub const SOLID_KIND: &str = "Solid Color Fill";

/// An RGB file's `SoCo` whose `Clr ` is not an `RGBC`.
pub const NOT_RGB: &str = "colour is not an RGB colour";

/// A CMYK file's `SoCo` whose `Clr ` is not a `CMYC`.
pub const NOT_INK: &str = "colour is not a CMYK colour";

/// How far outside 0…1 a linear sRGB component may sit and still be in
/// sRGB's gamut: an in-gamut colour read out of a matrix profile lands up to
/// a few 1e-6 outside through the f32 matrix's round-off, and that must not
/// mint a wide colour (a deliberate out-of-gamut colour is 1e-3 or more off).
const GAMUT_EPSILON: f32 = 1e-5;

/// The block's Link with Layer key (module doc).
const LINK: [u8; 4] = *b"Algn";

/// The block descriptor's class (module doc).
const CLASS: &[u8] = b"null";

/// A `PtFl`, `SoCo` or `GdFl` body (`key`) as a carried fill (module doc's Reading
/// and Solid Color); `colours` is the file's colour crossing (an RGB file's
/// out-of-document conversion, or CMYK). `Err` is the decline reason, read
/// after "whose" in the import report.
pub fn decode(
    key: [u8; 4],
    body: &[u8],
    patterns: &PatternTable,
    colours: FxColours<'_>,
) -> Result<Fill, String> {
    let d = crate::psd_descriptor_oracle::read(body)?;
    if key == SOLID_KEY || key == GRADIENT_KEY {
        return Ok(if key == SOLID_KEY {
            solid(&d, colours)?
        } else {
            Fill::Gradient(crate::psd_gradient_fill_oracle::decode(&d, colours)?)
        });
    }
    let mut keys =
        crate::psd_pattern_fill_oracle::read_fill(&d, &LINK, patterns, None, (0, 0), MISSING)?;
    keys.remove("anchor");
    let parsed = live::parse_fill(&keys)?;
    let mut fill = Map::new();
    live::put_pattern_fill(
        &mut fill,
        &PatternFill {
            anchor: None,
            ..parsed
        },
    );
    let linked = fill
        .get("link_with_layer")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    Ok(Fill::Pattern(fill, linked))
}

/// A `SoCo` descriptor's colour (module doc's Solid Color).
fn solid(d: &Descriptor, colours: FxColours<'_>) -> Result<Fill, String> {
    let object = d.object(b"Clr ").ok().flatten();
    match colours {
        FxColours::Cmyk => {
            let ink = object
                .filter(|o| o.class == b"CMYC")
                .and_then(cmyc_of)
                .ok_or(NOT_INK)?;
            Ok(Fill::SolidInk(ink))
        }
        FxColours::Rgb(colors) | FxColours::Rgb16(colors) => {
            let values = object
                .filter(|o| o.class == b"RGBC")
                .and_then(rgbc_of)
                .ok_or(NOT_RGB)?;
            let numbers = values.map(|v| (v / 255.0).clamp(0.0, 1.0) as f32);
            let linear = wide_out(colors, numbers);
            let color = srgb_numbers(linear).map(f64::from);
            let inside = -GAMUT_EPSILON..=1.0 + GAMUT_EPSILON;
            let wide = !linear.iter().all(|v| inside.contains(v));
            Ok(Fill::Solid(color, wide.then_some(linear)))
        }
        // A gray file's fills keep `FxColours::Rgb` (`GroupRecords::read`),
        // and its open omits every fill (#1 phase 3a).
        FxColours::Gray(_) => Err(NOT_RGB.to_string()),
        // …and a Lab file's are omitted too (#1 Lab phase 3a).
        FxColours::Lab => Err(NOT_RGB.to_string()),
        // Write-only; the 32-bit open reads through `Rgb` (module doc's 32 bits).
        FxColours::Float(_) => Err(NOT_RGB.to_string()),
    }
}

/// The fill record's key and body (module doc's Block and Solid Color),
/// even-length: a pattern's `PtFl`, a solid's `SoCo` whose `Clr ` is the
/// document's numbers (`colours`: an RGB document's into-document
/// conversion, 8- or 16-bit, or CMYK ink), or a gradient's `GdFl`
/// (`psd_gradient_fill::items`, its stops in the same numbers).
pub fn encode(fill: &Written, colours: FxColours<'_>) -> ([u8; 4], Vec<u8>) {
    let (key, items) = match fill {
        Written::Pattern(fill) => (KEY, crate::psd_pattern_fill_oracle::fill_items(fill, &LINK)),
        Written::Solid(color, linear) => {
            let linear = linear.unwrap_or_else(|| srgb_linear(color.map(|v| v as f32)));
            (
                SOLID_KEY,
                vec![(
                    b"Clr ".to_vec(),
                    colour_item([0; 3], None, Some(linear), colours),
                )],
            )
        }
        Written::SolidInk(ink) => (
            SOLID_KEY,
            vec![(
                b"Clr ".to_vec(),
                colour_item([0; 3], Some(ink.map(|v| v as f32)), None, FxColours::Cmyk),
            )],
        ),
        Written::Gradient(carry) => (
            GRADIENT_KEY,
            crate::psd_gradient_fill_oracle::items(carry, colours),
        ),
    };
    let mut out = crate::psd_descriptor_oracle::write(&Descriptor {
        class: CLASS.to_vec(),
        items,
    });
    if !out.len().is_multiple_of(2) {
        out.push(0);
    }
    (key, out)
}

/// The rectangle (top, left, bottom, right) a written fill record's pixels
/// cover (module doc's Photoshop's form): the mask's rectangle within the
/// canvas when the mask is enabled, hides everything outside it (outside
/// coverage 0) and meets the canvas; the whole canvas otherwise, since the
/// fill then shows outside any smaller rectangle. `mask` is the mask's
/// rectangle, outside coverage and enabled state. Not the Align with Layer
/// box ([`align_frame`], the mask's coverage bounds): a different rule.
pub fn record_rect(canvas: (u32, u32), mask: Option<([i32; 4], u8, bool)>) -> [i32; 4] {
    let whole = [
        0,
        0,
        i32::try_from(canvas.1).unwrap_or(i32::MAX),
        i32::try_from(canvas.0).unwrap_or(i32::MAX),
    ];
    match mask {
        Some(([top, left, bottom, right], 0, true)) => {
            let rect = [
                top.max(0),
                left.max(0),
                bottom.min(whole[2]),
                right.min(whole[3]),
            ];
            if rect[0] < rect[2] && rect[1] < rect[3] {
                rect
            } else {
                whole
            }
        }
        _ => whole,
    }
}

/// The alpha plane then each colour plane in order (PSD's channel ids −1,
/// 0, 1, …: alpha, R, G, B for RGBA samples; alpha, C, M, Y, K for CMYKA) of
/// `rect` (top, left, bottom, right) cut from a `size` raster at `offset`
/// whose row-major `samples` hold the colours then alpha; a pixel the raster
/// does not cover is `clear`. One walk of the samples and no copy of the
/// raster.
pub fn planes<T: Copy, const N: usize>(
    samples: impl Iterator<Item = [T; N]>,
    size: (u32, u32),
    offset: (i32, i32),
    rect: [i32; 4],
    clear: T,
) -> ([u32; 2], [Vec<T>; N]) {
    let [top, left, bottom, right] = rect;
    let (w, h) = (
        (i64::from(right) - i64::from(left)).max(0) as usize,
        (i64::from(bottom) - i64::from(top)).max(0) as usize,
    );
    let mut out: [Vec<T>; N] = std::array::from_fn(|_| vec![clear; w * h]);
    let width = size.0.max(1) as usize;
    for (i, sample) in samples.enumerate().take(width * size.1 as usize) {
        let x = (i % width) as i64 + i64::from(offset.0) - i64::from(left);
        let y = (i / width) as i64 + i64::from(offset.1) - i64::from(top);
        if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
            continue;
        }
        let at = y as usize * w + x as usize;
        for (plane, value) in out.iter_mut().zip(sample.iter().cycle().skip(N - 1)) {
            plane[at] = *value;
        }
    }
    ([w as u32, h as u32], out)
}

/// The `fxrp` body of a written pattern fill record: the layer's reference,
/// always (module doc's Writing).
pub fn reference_block(reference: (i32, i32)) -> ([u8; 4], Vec<u8>) {
    let mut body = Vec::with_capacity(16);
    body.extend_from_slice(&f64::from(reference.0).to_be_bytes());
    body.extend_from_slice(&f64::from(reference.1).to_be_bytes());
    (*b"fxrp", body)
}
