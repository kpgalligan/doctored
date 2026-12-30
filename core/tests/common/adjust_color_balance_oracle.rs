//! The Rust kernel `blood/adjust_color_balance.blood` replaced, kept as its oracle: the core's own code as it
//! stood, but for its JSON and the toe, which is in
//! `adjust_levels_oracle.rs`.

use crate::adjust_levels_oracle::Toe;

/// One stage table's resolution and the 15-bit scale its entries round to.
const STAGES: i64 = 4096;
const SCALE: f64 = 32768.0;

/// A parsed `color_balance` op: its whole units `[S, M, H][R, G, B]` and
/// the three channel curves derived from them and Preserve Luminosity.
#[derive(Clone)]
pub struct ColorBalance {
    units: [[i32; 3]; 3],
    curves: [ChannelCurve; 3],
}

/// One channel's Levels curve (module doc).
#[derive(Clone, Copy)]
struct ChannelCurve {
    black: f64,
    white: f64,
    gamma: f64,
    toe: Option<Toe>,
    slope_hi: f64,
    slope_lo: f64,
}

/// Whole Photoshop units of one amount: `psd_adjustment::hundredths`' own
/// rounding (the master; half away from zero), on the same unnarrowed f64.
fn units(amount: f64) -> i32 {
    (amount * 100.0).round() as i32
}

/// `floor(n/d + ½)` for d > 0, exactly.
pub fn round_ratio(n: i64, d: i64) -> i64 {
    (2 * n + d).div_euclid(2 * d)
}

/// `(b, w, t)` per channel under the decided members (module doc).
fn channel_params(units: &[[i32; 3]; 3], preserve: bool) -> [(i32, i32, f64); 3] {
    let [s, m, h] = *units;
    if !preserve {
        return std::array::from_fn(|c| {
            let t = m[c] + (s[c] + h[c]) / 2;
            ((-s[c]).max(0), 255 - h[c].max(0), f64::from(t))
        });
    }
    let top = s.iter().copied().max().unwrap_or(0);
    let bottom = h.iter().copied().min().unwrap_or(0);
    let mid = m.iter().copied().max().unwrap_or(0) + m.iter().copied().min().unwrap_or(0);
    std::array::from_fn(|c| (top - s[c], 255 - (h[c] - bottom), f64::from(m[c] - mid / 2)))
}

impl ChannelCurve {
    fn new(black: i32, white: i32, t: f64) -> Self {
        let gamma = (100.0 * 2f64.powf(t / 100.0) + 0.5).floor() / 100.0;
        let toe = Toe::new(gamma);
        let mut curve = ChannelCurve {
            black: f64::from(black),
            white: f64::from(white),
            gamma,
            toe,
            slope_hi: 0.0,
            slope_lo: 0.0,
        };
        (curve.slope_hi, curve.slope_lo) = curve.stage_slopes();
        curve
    }

    /// The end slopes `(hi, lo)` of the stage tables (module doc).
    fn stage_slopes(&self) -> (f64, f64) {
        let black = self.black as i64;
        let span = (self.white as i64 - black).max(1);
        if self.gamma == 1.0 {
            // f(1) = 1 and f(0) = 0 always; an end is sloped exactly when
            // its point is at the rail (w = 255 above, b = 0 below).
            let end = |sloped: bool| {
                if sloped {
                    round_ratio(2040, span) as f64 / 8.0
                } else {
                    0.0
                }
            };
            return (end(self.white == 255.0), end(black == 0));
        }
        // rnd(4096·y(k/4096)) clamped, y = (255·k/4096 − b)/(w − b).
        let stage = |k: i64| round_ratio(255 * k - STAGES * black, span).clamp(0, STAGES);
        let level = |l: i64| (SCALE * self.g(l as f64 / STAGES as f64) + 0.5).floor();
        (
            (level(STAGES) - level(stage(STAGES - 1))) / 8.0,
            (level(stage(1)) - level(stage(0))) / 8.0,
        )
    }

    /// The in-range curve on y in [0, 1].
    fn g(&self, y: f64) -> f64 {
        self.toe
            .and_then(|toe| toe.value(y))
            .unwrap_or_else(|| y.powf(1.0 / self.gamma))
    }

    /// f(x) for x in [0, 1].
    fn value(&self, x: f64) -> f64 {
        let span = (self.white - self.black).max(1.0);
        self.g(((x - self.black / 255.0) * 255.0 / span).clamp(0.0, 1.0))
    }

    /// f(x) for any x: the curve in range, the stage slopes outside.
    fn value_float(&self, x: f64) -> f64 {
        if x > 1.0 {
            1.0 + (x - 1.0) * self.slope_hi
        } else if x < 0.0 {
            // A flat end stores +0, never `x·0 = −0`.
            let v = x * self.slope_lo;
            if v == 0.0 {
                0.0
            } else {
                v
            }
        } else {
            self.value(x)
        }
    }
}

impl ColorBalance {
    pub fn new(amounts: [[f64; 3]; 3], preserve: bool) -> ColorBalance {
        let units = amounts.map(|amounts| amounts.map(units));
        let curves = channel_params(&units, preserve)
            .map(|(black, white, t)| ChannelCurve::new(black, white, t));
        ColorBalance { units, curves }
    }

    /// One straight RGB triple at 8/16 bits: each channel clamped to [0, 1]
    /// and through its curve.
    pub fn apply(&self, rgb: [f32; 3]) -> [f32; 3] {
        std::array::from_fn(|c| self.curves[c].value(f64::from(rgb[c]).clamp(0.0, 1.0)) as f32)
    }

    /// One stored triple at 32 bits, any sign or magnitude.
    pub fn apply_float(&self, rgb: [f32; 3]) -> [f32; 3] {
        std::array::from_fn(|c| self.curves[c].value_float(f64::from(rgb[c])) as f32)
    }

    /// All nine whole units are 0 (Preserve Luminosity alone changes
    /// nothing then).
    pub fn is_identity(&self) -> bool {
        self.units == [[0; 3]; 3]
    }
}
