//! `color_balance`, measured in Photoshop 26.10.0 at 8, 16 and 32 bits.
//! A kernel module: it names no `Adjustment`, `PrecisionDocument` or
//! `IccProfile`; `adjust` parses into it and `adjust_float` adapts it.
//!
//! Receipt: `doctored-fixtures/photoshop/adjust-parity-535-536/take6`
//! (`judged.json` authoritative; the form was fitted from take2 and take5),
//! runner `scripts/photoshop-probe/color_balance_take6.py`, sha256
//! `f1efa57d1cd31b0fdbaaad527e524e0d2fe3f031f24496334762461d6b5303d4`.
//! take6 pinned every statement at 16 and 32 bits within the runner's
//! tolerance: tone `sum` 0.64 / 0.61 units, pmid `midtrunc` 0.31 / 0.21,
//! bw `levels` 0.68 / 0.74, the form 0.68 / 0.74, and the 32-bit end
//! slopes `stages` 4.3e-4.
//!
//! # The form
//!
//! The nine amounts act in whole Photoshop units, `round(100·amount)` (the
//! PSD `blnc` writer's `hundredths`), S, M, H per tone and c = R, G, B (the
//! `cyan_red`, `magenta_green`, `yellow_blue` axes). Each channel is a
//! Levels: a black point b, a white point w and a gamma.
//!
//! * Preserve Luminosity off: `b = max(0, −S_c)`, `w = 255 − max(0, H_c)`,
//!   `t = M_c + trunc((S_c + H_c)/2)`.
//! * Preserve Luminosity on: each tone's vector is renormalised rather than
//!   any luminance being held: `b = max(S) − S_c`,
//!   `w = 255 − (H_c − min(H))`, `t = M_c − trunc((max(M) + min(M))/2)`.
//!
//! `γ = r2(2^(t/100))` with `r2(v) = floor(100·v + ½)/100`, `p = 1/γ`,
//! `y = (x − b/255)·255/(w − b)`, and the curve is `y^p` on `clamp(y, 0, 1)`
//! — with a toe for γ > 1, below.
//!
//! **Why r2.** Photoshop carries the gamma as a two-decimal number, the
//! value its Levels dialog would show: take2 missed the unrounded gamma by
//! 12 tolerance units and r2 by 0.38.
//!
//! **Why the toe, and why x0.** `y^p` with p < 1 has an infinite slope at
//! 0, which no table-driven curve can have. Photoshop replaces it below
//! `x0 = 2·2^(γ/(p − 1))` with the cubic Hermite from (0, 0) at slope
//! `S0 = 2^γ` to `(x0, x0^p)` at the power's own slope `p·x0^(p−1)`, so the
//! curve and its slope are continuous at x0. Both constants are the ones
//! fitted from take2 and pinned by take5 (the Hermite 0.33 units, a linear
//! cap `min(S0·y, y^p)` 136, no toe 224); x0 shrinks as γ grows (1/8 at
//! γ = 2), so the toe only ever touches the deepest shadows. Levels shares
//! this toe ([`Toe`], `adjust_levels::stage_curve`): #2 fitted Photoshop's
//! Levels toe back onto these constants and one take confirmed it.
//!
//! # 32 bits
//!
//! In range the same curve. Outside [0, 1] Photoshop continues each end
//! along a slope read off its 4096-entry stage tables (`stages`): with
//! `L = clamp(rnd(4096·y(4095/4096)), 0, 4096)` the high slope is
//! `(rnd(32768·g(1)) − rnd(32768·g(L/4096)))/8`, and the low slope the same
//! between `L1` and `L0` at x = 1/4096 and x = 0 (g the in-range curve on
//! y). At γ = 1 the slope is instead `rnd(32768·(f(1) − f(4095/4096)))/8`
//! of the composed curve, `rnd(2040/(w − b))/8` on a sloped end and 0 on a
//! flat one, computed here in integers because 2040/240 and 2040/80 are
//! exact halves. **Why a LUT slope:** the measured end slopes are whole
//! eighths (9/8, 10/8, 23/8 …), which neither the analytic derivative nor
//! the 32768-step difference of the final curve predicts on a black or
//! white point (take5: 4.4e4 and 4.6e4 units; `stages` 5.5e-4). The output
//! is `1 + (x − 1)·hi` above 1 and `x·lo` below 0.
//!
//! A channel whose black point reaches its white point (`w ≤ b`, possible
//! only with Preserve Luminosity on and opposed shadows and highlights) is
//! unmeasured; its span is taken as 1 so the curve stays a finite step.
//!
//! The kernel is Blood's (`blood/adjust_color_balance.blood`, under the same names); this module is its Rust
//! face.

use serde_json::{Map, Value};

use crate::adjust_parse::{boolean, nested_f64};
use crate::blood;

/// A parsed `color_balance` op: the three channel curves, and the whole units
/// `[S, M, H][R, G, B]` they and Preserve Luminosity were derived from. Blood fills it
/// ([`ColorBalance::new`]) and has its layout.
#[derive(Clone)]
#[repr(C)]
pub struct ColorBalance {
    curves: [ChannelCurve; 3],
    units: [[i32; 3]; 3],
}

/// One channel's Levels curve (module doc), its toe read only when `has_toe` is 1.
#[derive(Clone, Copy)]
#[repr(C)]
struct ChannelCurve {
    black: f64,
    white: f64,
    gamma: f64,
    slope_hi: f64,
    slope_lo: f64,
    toe: Toe,
    has_toe: u64,
}

/// The cubic Hermite below x0 (module doc "Why the toe"): its end, start
/// slope, end value and end slope; also Levels' toe (#2).
/// In Blood's layout.
#[derive(Clone, Copy, PartialEq)]
#[repr(C)]
pub struct Toe {
    x0: f64,
    s0: f64,
    p1: f64,
    m1: f64,
}

impl Toe {
    /// No toe's numbers, for a stage that has none.
    pub(crate) const NONE: Toe = Toe {
        x0: 0.0,
        s0: 0.0,
        p1: 0.0,
        m1: 0.0,
    };

    /// The toe of a stage with this gamma: `None` unless `gamma > 1` (a NaN
    /// gamma gives `None`).
    pub fn new(gamma: f64) -> Option<Toe> {
        let (mut toe, mut found) = ([Toe::NONE], false);
        blood::toe_new(gamma, &mut toe, &mut found);
        found.then_some(toe[0])
    }

    /// The Hermite at `y` when `y < x0`; `None` at `y >= x0`, where
    /// `y^(1/gamma)` applies.
    pub fn value(&self, y: f64) -> Option<f64> {
        let (mut out, mut found) = (0.0, false);
        blood::toe_value(&[*self], y, &mut out, &mut found);
        found.then_some(out)
    }
}

/// `floor(n/d + ½)` for d > 0, exactly.
pub fn round_ratio(n: i64, d: i64) -> i64 {
    let mut out = 0;
    blood::round_ratio(n, d, &mut out);
    out
}

impl ColorBalance {
    /// Parses the `color_balance` params per the schema row in `adjust`.
    pub(crate) fn parse(params: &Map<String, Value>) -> Option<ColorBalance> {
        let keys = ["cyan_red", "magenta_green", "yellow_blue"];
        let tone = |key| nested_f64(params, key, keys, -1.0..=1.0, [0.0; 3]);
        let amounts = [tone("shadows")?, tone("midtones")?, tone("highlights")?];
        let preserve = boolean(params, "preserve_luminosity", true)?;
        Some(ColorBalance::new(amounts, preserve))
    }

    /// The op of the shadows', midtones' and highlights' amounts, each R, G, B in [-1, 1].
    pub fn new(amounts: [[f64; 3]; 3], preserve: bool) -> ColorBalance {
        let curve = ChannelCurve {
            black: 0.0,
            white: 0.0,
            gamma: 0.0,
            slope_hi: 0.0,
            slope_lo: 0.0,
            toe: Toe::NONE,
            has_toe: 0,
        };
        let mut op = [ColorBalance {
            curves: [curve; 3],
            units: [[0; 3]; 3],
        }];
        blood::color_balance_new(amounts.as_flattened(), preserve, &mut op);
        let [op] = op;
        op
    }

    /// [`Self::apply`] of every colour of a run, in one call.
    pub(crate) fn apply_run(&self, rgb: &mut [[f32; 3]]) {
        blood::color_balance_apply(std::slice::from_ref(self), false, rgb.as_flattened_mut());
    }

    /// One straight RGB triple at 8/16 bits: each channel clamped to [0, 1]
    /// and through its curve.
    pub fn apply(&self, mut rgb: [f32; 3]) -> [f32; 3] {
        blood::color_balance_apply(std::slice::from_ref(self), false, &mut rgb);
        rgb
    }

    /// One stored triple at 32 bits, any sign or magnitude.
    pub fn apply_float(&self, mut rgb: [f32; 3]) -> [f32; 3] {
        blood::color_balance_apply(std::slice::from_ref(self), true, &mut rgb);
        rgb
    }

    /// All nine whole units are 0 (Preserve Luminosity alone changes
    /// nothing then).
    pub fn is_identity(&self) -> bool {
        self.units == [[0; 3]; 3]
    }
}
