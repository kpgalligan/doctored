//! The Rust kernel `blood/indexed_dither.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::bitmap_method_oracle::{bayer, PATTERN_ORDER};
use crate::indexed_palette_oracle::{NearestMap, Rgb};

/// The threshold's reach in 8-bit codes: the Web cube's step, 255/5 = 51.
/// Declared, and kept by phase 3d's take (module doc): no fitted spread
/// passed on both of Photoshop's Pattern ramps, and Noise was refused.
pub const DITHER_SPREAD: f64 = 51.0;

/// The two ordered dithers (module doc).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ordered {
    Pattern,
    Noise,
}

/// The threshold in [0, 1) at canvas pixel (x, y) (module doc).
pub fn threshold(kind: Ordered, x: u32, y: u32) -> f64 {
    match kind {
        Ordered::Pattern => {
            let cells = PATTERN_ORDER * PATTERN_ORDER;
            f64::from(2 * bayer(PATTERN_ORDER, x, y) + 1) / f64::from(2 * cells)
        }
        Ordered::Noise => f64::from(crate::blend_oracle::dissolve_threshold(
            i64::from(x),
            i64::from(y),
        )),
    }
}

/// One row `y` of prepared pixels (`None` transparent) dithered onto the
/// map's palette (module doc).
pub fn ordered_row(
    map: &mut NearestMap,
    kind: Ordered,
    y: u32,
    source: &[Option<Rgb>],
    transparent: u8,
    out: &mut [u8],
) {
    for (x, (pixel, slot)) in source.iter().zip(out.iter_mut()).enumerate() {
        *slot = match pixel {
            Some(src) => {
                let offset = (threshold(kind, x as u32, y) - 0.5) * DITHER_SPREAD;
                let w = src.map(|c| (f64::from(c) + offset).clamp(0.0, 255.0).round() as u8);
                map.index(w)
            }
            None => transparent,
        };
    }
}
