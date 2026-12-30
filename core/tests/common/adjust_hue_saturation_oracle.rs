//! The Rust kernel `blood/adjust_hue_saturation.blood` replaced, kept as its oracle: the core's own code as it
//! stood, but for its JSON.

use crate::adjust_math_oracle::{hexcone, hsl_to_rgb, rgb_to_hsl, two_sided, two_sided_extended};

/// Photoshop's hue wheel: 1536 units a turn (256 per 60 deg sector).
const WHEEL_UNITS: usize = 1536;
/// The largest gain Photoshop's table holds, in 1/256 units.
const GAIN_CAP: f32 = 32767.0;

/// One editable hue band as parsed, plus R0's derived values.
#[derive(Clone, Copy)]
struct Band {
    hue: f32,
    saturation: f32,
    lightness: f32,
    center: f32,
    inner: f32,
    falloff: f32,
    /// The four handles on the 1536-unit wheel (step 2).
    quad: [f32; 4],
    /// `q(hue)`, the band's shift on the 1/24576-turn grid.
    grid_hue: f32,
}

/// A parsed `hue_saturation` op.
#[derive(Clone)]
pub struct HueSaturation {
    hue: f32,
    saturation: f32,
    lightness: f32,
    bands: [Band; 6],
    /// True when at least one band actually edits something.
    banded: bool,
    colorize: bool,
    colorize_hue: f32,
    colorize_saturation: f32,
    colorize_lightness: f32,
    /// The master gain K (step 5) with no band saturation.
    gain: f32,
    /// The band-saturation table `T(k)` with `T(1536) = T(0)` appended so
    /// the interpolation needs no wrap; empty when no band sets saturation.
    table: Vec<f32>,
}

/// T4-hue's pinned member (`s4096t`): a hue shift in degrees on Photoshop's
/// 1/24576-turn grid (1/4096 of a 60 deg sector), truncated toward zero.
/// The product is formed in f64 so that an f32 setting a multiple of 15 deg,
/// which lands exactly on the grid, cannot be pushed below its integer by
/// f32 noise and lose a whole step.
fn grid_hue(degrees: f32) -> f32 {
    const STEPS: f64 = 24576.0;
    ((f64::from(degrees) * STEPS / 360.0).trunc() * 360.0 / STEPS) as f32
}

/// A slider in Photoshop's integer units (`v · 100`). The dialog's values
/// are integers, and `0.29_f32 · 100` is 28.999999; an f32 that names an
/// integer to within 1e-3 IS that integer, so `floor(2.54 s)` below cannot
/// lose a step to the narrowing.
fn slider_units(v: f32) -> f64 {
    let units = f64::from(v) * 100.0;
    let whole = units.round();
    if (units - whole).abs() < 1e-3 {
        whole
    } else {
        units
    }
}

/// `G = 256·K` on Photoshop's grid for a saturation slider (`tid`, module
/// doc): `Km = 255/(255 − floor(254 s/100))` above 0, `1 + s/100` at or
/// below it, then `256 + trunc(256·Km − 256)`. Not capped.
fn grid_gain(saturation: f32) -> f64 {
    let s = slider_units(saturation);
    let km = if s <= 0.0 {
        1.0 + s / 100.0
    } else {
        255.0 / (255.0 - (254.0 * s / 100.0).floor())
    };
    256.0 + (256.0 * km - 256.0).trunc()
}

/// `H(d)`: a handle in degrees on the 1536-unit wheel, as Photoshop places
/// it (`floor(d·1536/359 + 1/2) mod 1536`, take3's F-wheel).
fn handle(degrees: f32) -> f32 {
    let d = f64::from(degrees).rem_euclid(360.0);
    ((d * WHEEL_UNITS as f64 / 359.0 + 0.5).floor() as usize % WHEEL_UNITS) as f32
}

/// A band's weight at wheel position `t`: rises from handle A to B, 1 from
/// B to C, falls from C to D, 0 elsewhere (arcs taken mod 1536).
fn weight(t: f32, [a, b, c, d]: [f32; 4]) -> f32 {
    let wheel = WHEEL_UNITS as f32;
    let t = (t - a).rem_euclid(wheel);
    let (tb, tc, td) = (
        (b - a).rem_euclid(wheel),
        (c - a).rem_euclid(wheel),
        (d - a).rem_euclid(wheel),
    );
    if t <= tb {
        if tb > 0.0 {
            t / tb
        } else {
            1.0
        }
    } else if t <= tc {
        1.0
    } else if t <= td && td > tc {
        (td - t) / (td - tc)
    } else {
        0.0
    }
}

/// Step 5: `c' = L + (c − L)·k` about `L = (M + m)/2`, with `k` lowered so
/// no component leaves [0, 1]. A grey is returned as is.
fn saturate(v: [f32; 3], k: f32) -> [f32; 3] {
    let big = v[0].max(v[1]).max(v[2]);
    let small = v[0].min(v[1]).min(v[2]);
    if big == small {
        return v;
    }
    let mid = (big + small) / 2.0;
    let mut k = k;
    for c in v {
        if c > mid {
            k = k.min((1.0 - mid) / (c - mid));
        } else if c < mid {
            k = k.min(-mid / (c - mid));
        }
    }
    v.map(|c| mid + (c - mid) * k)
}

impl HueSaturation {
    /// The core's `parse`, on its numbers.
    pub fn new(
        master: [f32; 3],
        colorize: Option<[f32; 3]>,
        bands: [[f32; 6]; 6],
    ) -> HueSaturation {
        let mut bands = bands.map(
            |[hue, saturation, lightness, center, inner, falloff]| Band {
                hue,
                saturation,
                lightness,
                center,
                inner,
                falloff,
                quad: [0.0; 4],
                grid_hue: 0.0,
            },
        );
        for band in &mut bands {
            let (c, i, f) = (band.center, band.inner, band.falloff);
            band.quad = [c - i - f, c - i, c + i, c + i + f].map(handle);
            band.grid_hue = grid_hue(band.hue);
        }
        let banded = bands
            .iter()
            .any(|b| b.hue != 0.0 || b.saturation != 0.0 || b.lightness != 0.0);
        let [hue, saturation, lightness] = master;
        let g0 = grid_gain(saturation);
        let table = gain_table(g0, &bands);
        let [colorize_hue, colorize_saturation, colorize_lightness] = colorize.unwrap_or_default();
        HueSaturation {
            hue,
            saturation,
            lightness,
            bands,
            banded,
            colorize: colorize.is_some(),
            colorize_hue,
            colorize_saturation,
            colorize_lightness,
            gain: (g0.min(f64::from(GAIN_CAP)) / 256.0) as f32,
            table,
        }
    }

    pub fn table(&self) -> &Vec<f32> {
        &self.table
    }

    /// One straight RGB triple in [0, 1] through R0 (module doc), or
    /// Colorize's `C16`. An identity setting returns its input exactly.
    pub fn apply(&self, rgb: [f32; 3]) -> [f32; 3] {
        if self.colorize {
            let hsl = rgb_to_hsl(rgb);
            return hsl_to_rgb([
                self.colorize_hue,
                self.colorize_saturation,
                two_sided(hsl[2], self.colorize_lightness),
            ]);
        }
        if self.is_identity() {
            return rgb;
        }
        let mut v = rgb;
        if self.lightness != 0.0 {
            v = v.map(|c| two_sided(c, self.lightness));
        }
        let big = v[0].max(v[1]).max(v[2]);
        let small = v[0].min(v[1]).min(v[2]);
        if big == small {
            // A grey has no hue: no rotation, no band, no saturation.
            return v;
        }
        let [h, _, _] = rgb_to_hsl(v);
        let p = h * WHEEL_UNITS as f32 / 360.0;
        let mut shift = grid_hue(self.hue);
        let mut band_lightness = 0.0;
        if self.banded {
            for band in &self.bands {
                if band.hue == 0.0 && band.lightness == 0.0 {
                    continue;
                }
                let w = weight(p, band.quad);
                shift += w * band.grid_hue;
                band_lightness += w * band.lightness;
            }
        }
        if shift != 0.0 {
            v = hexcone((big + small) / 2.0, big - small, h + shift);
        }
        if band_lightness != 0.0 {
            let big = v[0].max(v[1]).max(v[2]);
            let small = v[0].min(v[1]).min(v[2]);
            v = if band_lightness > 0.0 {
                v.map(|c| c + (big - c) * band_lightness)
            } else {
                v.map(|c| c + (c - small) * band_lightness)
            };
        }
        let k = if self.table.is_empty() {
            self.gain
        } else {
            let k = (p.floor() as usize).min(WHEEL_UNITS - 1);
            let f = p - k as f32;
            (self.table[k] + f * (self.table[k + 1] - self.table[k])) / 256.0
        };
        if k != 1.0 {
            v = saturate(v, k);
        }
        v.map(|c| c.clamp(0.0, 1.0))
    }

    /// The 32-bit form on stored linear values (any sign or magnitude), or
    /// `None` when take3 / take4 pinned none for these settings: a
    /// Saturation edit, Hue with another master slider, or any band edit,
    /// has no measured 32-bit form.
    ///
    /// * Colorize on (the master and band values are ignored, as at 8/16
    ///   bits): `C32`. `Y` is the pixel's `(max + min) / 2` through
    ///   [`two_sided_extended`], so a lightness already past the slider's
    ///   end is held; the chroma is `(1 − |2Y − 1|) · S · (1 − |a|)`, NOT
    ///   clamped at 0, and the triple is [`hexcone`] at `colorize_hue`.
    ///   Both the `(1 − |a|)` factor and the unclamped (so, above `Y = 1`,
    ///   negative) chroma are measured, not derived: they are what
    ///   Photoshop 26.10.0 renders at 32 bits (take3 max 0.11 tolerance
    ///   units).
    /// * Only master Lightness moved: [`two_sided_extended`] per component,
    ///   each component past the target held (take3 max 0.60 units).
    /// * Only master Hue moved: the hexcone rotation of the pixel's own
    ///   lightness `(max + min) / 2` and chroma `max − min` by
    ///   [`grid_hue`]'s shift, unbounded; a grey (`max == min`) has no hue
    ///   and is returned as is (take4 max 0.74 units).
    pub fn apply_float(&self, rgb: [f32; 3]) -> Option<[f32; 3]> {
        if self.colorize {
            let a = self.colorize_lightness;
            let y = two_sided_extended(rgb_to_hsl(rgb)[2], a);
            let chroma = (1.0 - (2.0 * y - 1.0).abs()) * self.colorize_saturation * (1.0 - a.abs());
            return Some(hexcone(y, chroma, self.colorize_hue));
        }
        if self.hue == 0.0 && self.saturation == 0.0 && !self.banded {
            return Some(rgb.map(|c| two_sided_extended(c, self.lightness)));
        }
        if self.saturation == 0.0 && self.lightness == 0.0 && !self.banded {
            let chroma = rgb[0].max(rgb[1]).max(rgb[2]) - rgb[0].min(rgb[1]).min(rgb[2]);
            if chroma == 0.0 {
                return Some(rgb);
            }
            let [h, _, l] = rgb_to_hsl(rgb);
            return Some(hexcone(l, chroma, h + grid_hue(self.hue)));
        }
        None
    }

    pub fn is_identity(&self) -> bool {
        !self.colorize
            && !self.banded
            && self.hue == 0.0
            && self.saturation == 0.0
            && self.lightness == 0.0
    }
}

/// The `mgrid` band-saturation table (module doc), or an empty one when no
/// band sets saturation. `g0` is the master's uncapped `G`.
fn gain_table(g0: f64, bands: &[Band; 6]) -> Vec<f32> {
    let deltas: Vec<([f32; 4], f64)> = bands
        .iter()
        .filter(|b| b.saturation != 0.0)
        .map(|b| {
            (
                b.quad,
                (g0 * (grid_gain(b.saturation) - 256.0) / 256.0).round(),
            )
        })
        .collect();
    if deltas.is_empty() {
        return Vec::new();
    }
    let mut table: Vec<f32> = (0..WHEEL_UNITS)
        .map(|k| {
            let sum: f64 = deltas
                .iter()
                .map(|&(quad, d)| (f64::from(weight(k as f32, quad)) * d).round())
                .sum();
            (g0 + sum).clamp(0.0, f64::from(GAIN_CAP)) as f32
        })
        .collect();
    table.push(table[0]);
    table
}
