//! The Rust kernel `blood/adjust_levels.blood` and `blood/adjust_color_balance.blood` replaced, kept
//! as their oracle: the core's own code as it stood, but for its JSON.

use std::sync::Arc;

/// The cubic Hermite below x0 (module doc "Why the toe"): its end, start
/// slope, end value and end slope; also Levels' toe (#2).
#[derive(Clone, Copy, PartialEq)]
pub struct Toe {
    x0: f64,
    s0: f64,
    p1: f64,
    m1: f64,
}

impl Toe {
    /// The toe of a stage with this gamma: `None` unless `gamma > 1` (a NaN
    /// gamma gives `None`).
    pub fn new(gamma: f64) -> Option<Toe> {
        let p = 1.0 / gamma;
        (gamma > 1.0).then(|| {
            let x0 = 2.0 * 2f64.powf(gamma / (p - 1.0));
            Toe {
                x0,
                s0: 2f64.powf(gamma),
                p1: x0.powf(p),
                m1: p * x0.powf(p - 1.0),
            }
        })
    }

    /// The Hermite at `y` when `y < x0`; `None` at `y >= x0`, where
    /// `y^(1/gamma)` applies.
    pub fn value(&self, y: f64) -> Option<f64> {
        (y < self.x0).then(|| {
            let u = y / self.x0;
            (u * u * u - 2.0 * u * u + u) * self.x0 * self.s0
                + (-2.0 * u * u * u + 3.0 * u * u) * self.p1
                + (u * u * u - u * u) * self.x0 * self.m1
        })
    }
}

/// How close (in codes) a value must be to an integer for
/// [`LevelsStage::apply8`] to read it as that code. A byte `v = code/255`
/// in f32 lands within about 2e-5 code of it and a parsed point `k/255`
/// within about 3e-5, so 1e-3 catches every one; a real-valued channel
/// output that close to a code is read as it, a shift of at most 1e-3 code
/// before the stage's own roundings (the runner snaps the same way).
const CODE_SNAP: f64 = 1e-3;

fn snap_code(c: f64) -> f64 {
    let r = c.round();
    if (c - r).abs() <= CODE_SNAP {
        r
    } else {
        c
    }
}

/// The toe of a stage with this gamma (module doc): Color Balance's Hermite,
/// `None` (no toe) at gamma ≤ 1 or NaN.
pub fn levels_toe(gamma: f32) -> Option<Toe> {
    Toe::new(f64::from(gamma))
}

/// One stage's curve on its input position `t`: `t` clamped to [0, 1], then
/// the toe's Hermite below its x0 (in f64, narrowed to f32) and
/// `t.powf(inv_gamma)` elsewhere; with no toe exactly
/// `t.clamp(0, 1).powf(inv_gamma)`, the curve before the toe. THE one
/// statement of the Levels curve at 8 and 16 bits (the adjustment, the Auto
/// commands' `ops_filters::levels_channels` and the typed `LevelsChannels`).
pub fn stage_curve(t: f32, inv_gamma: f32, toe: Option<&Toe>) -> f32 {
    let t = t.clamp(0.0, 1.0);
    match toe.and_then(|toe| toe.value(f64::from(t))) {
        Some(v) => v as f32,
        None => t.powf(inv_gamma),
    }
}

/// One parsed stage: the input black point and range, the reciprocal gamma,
/// the output black point and (signed) range, and the toe (`None`: none).
#[derive(Clone, Copy, PartialEq)]
pub struct LevelsStage {
    black: f32,
    range: f32,
    inv_gamma: f32,
    out_black: f32,
    out_range: f32,
    pub toe: Option<Toe>,
}

impl LevelsStage {
    const IDENTITY: LevelsStage = LevelsStage {
        black: 0.0,
        range: 1.0,
        inv_gamma: 1.0,
        out_black: 0.0,
        out_range: 1.0,
        toe: None,
    };

    /// The core's `parse`, on the five keys' numbers.
    pub fn from_params(params: [f64; 5]) -> Option<LevelsStage> {
        let [black, white, gamma, out_black, out_white] = params.map(|v| v as f32);
        // The input condition is [`LevelsStage::input`]'s, the one
        // `ops_filters::levels_channels` keeps per channel; the output pair
        // only has to lie in [0, 1].
        if !((0.0..=1.0).contains(&out_black) && (0.0..=1.0).contains(&out_white)) {
            return None;
        }
        Some(LevelsStage {
            out_black,
            out_range: out_white - out_black,
            ..LevelsStage::input(black, white, gamma)?
        })
    }

    /// The input half of a stage, its output line the identity: `None`
    /// unless `0 <= black < white <= 1` and gamma is in [0.1, 10] (NaN fails
    /// every comparison).
    pub fn input(black: f32, white: f32, gamma: f32) -> Option<LevelsStage> {
        if !(black >= 0.0 && black < white && white <= 1.0 && (0.1..=10.0).contains(&gamma)) {
            return None;
        }
        Some(LevelsStage {
            black,
            range: white - black,
            inv_gamma: 1.0 / gamma,
            out_black: 0.0,
            out_range: 1.0,
            toe: levels_toe(gamma),
        })
    }

    pub fn is_identity(&self) -> bool {
        *self == Self::IDENTITY
    }

    pub fn apply(&self, v: f32) -> f32 {
        let t = stage_curve(
            (v - self.black) / self.range,
            self.inv_gamma,
            self.toe.as_ref(),
        );
        if self.out_black == 0.0 && self.out_range == 1.0 {
            t
        } else {
            self.out_black + self.out_range * t
        }
    }

    /// The 8-bit form of [`LevelsStage::apply`] (module doc, R8(h,h,x)), in
    /// f64 on codes: `c = 255·v`, `in_lo = 255·black` and `in_hi =
    /// 255·(black + range)`, each snapped to its nearest integer only within
    /// [`CODE_SNAP`] (a byte input or a code-valued point lands there; a
    /// real-valued channel output stays real); `s = clamp((c − in_lo)·255 /
    /// (in_hi − in_lo), 0, 255)` rounded half up to a code; the curve
    /// ([`stage_curve`]) at that code, rounded half up to a code; then the
    /// output line. Two points closer than [`CODE_SNAP`] that snap to one
    /// code keep their unsnapped values, so the span is never zero. The
    /// statements are split into [`Self::span8`], [`Self::code8`] and
    /// [`Self::value8`] so [`Codes8`] can memoize the output half.
    pub fn apply8(&self, v: f32) -> f32 {
        self.value8(Self::code8(self.span8(), v))
    }

    /// [`Self::apply8`]'s snapped input span `(in_lo, in_hi)`.
    fn span8(&self) -> (f64, f64) {
        let lo = 255.0 * f64::from(self.black);
        let hi = 255.0 * (f64::from(self.black) + f64::from(self.range));
        match (snap_code(lo), snap_code(hi)) {
            (l, h) if h > l => (l, h),
            _ => (lo, hi),
        }
    }

    /// [`Self::apply8`]'s input half: the code `s` rounds to, an integer in
    /// 0..=255, or NaN for a NaN `v` (the clamp passes NaN through).
    fn code8((in_lo, in_hi): (f64, f64), v: f32) -> f64 {
        let c = snap_code(255.0 * f64::from(v));
        let s = ((c - in_lo) * 255.0 / (in_hi - in_lo)).clamp(0.0, 255.0);
        (s + 0.5).floor()
    }

    /// [`Self::apply8`]'s output half at `code`: the curve, rounded half up
    /// to a code, then the output line.
    fn value8(&self, code: f64) -> f32 {
        let f = f64::from(stage_curve(
            (code / 255.0) as f32,
            self.inv_gamma,
            self.toe.as_ref(),
        ));
        let f = (255.0 * f + 0.5).floor() / 255.0;
        (f64::from(self.out_black) + f64::from(self.out_range) * f) as f32
    }

    /// The 32-bit float form of [`LevelsStage::apply`], its master: the same
    /// stage with every clamp removed and the power taken signed,
    /// `t = (v - black) / (white - black)`, `sgn(t)·|t|^(1/gamma)`, then the
    /// output line. Photoshop 26.10.0's 32-bit Levels, measured (take2:
    /// within 1.5e-6 relative over every patch, profile and set).
    fn apply_float(&self, v: f32) -> f32 {
        let t = (v - self.black) / self.range;
        let p = t.signum() * t.abs().powf(self.inv_gamma);
        if self.out_black == 0.0 && self.out_range == 1.0 {
            p
        } else {
            self.out_black + self.out_range * p
        }
    }
}

/// [`LevelsStage::apply8`] memoized for one stage (13A-latency): its input
/// span snapped once and its output half at each of the 256 codes the input
/// half rounds to, so a component costs the input half and one load instead
/// of the curve's power. Bit for bit `apply8`: the table is filled by
/// [`LevelsStage::value8`] itself at each code, and a code outside 0..=255
/// (a NaN input) takes `value8` directly.
#[derive(Clone)]
struct Codes8 {
    span: (f64, f64),
    out: [f32; 256],
}

impl Codes8 {
    fn new(stage: &LevelsStage) -> Codes8 {
        Codes8 {
            span: stage.span8(),
            out: std::array::from_fn(|code| stage.value8(code as f64)),
        }
    }

    fn apply(&self, stage: &LevelsStage, v: f32) -> f32 {
        let code = LevelsStage::code8(self.span, v);
        if (0.0..=255.0).contains(&code) {
            self.out[code as usize]
        } else {
            stage.value8(code)
        }
    }
}

/// A parsed `levels` op: the master stage and the red, green and blue
/// stages (identity when absent), and — in the 8-bit form, set at parse;
/// derived, never persisted — each non-identity stage's [`Codes8`] memo
/// (red, green, blue, then the master; `None` for an identity stage, which
/// is skipped). `eight_bit` is `None` in the 16-bit form.
#[derive(Clone)]
pub struct Levels {
    master: LevelsStage,
    channels: [LevelsStage; 3],
    eight_bit: Option<Arc<[Option<Codes8>; 4]>>,
}

impl Levels {
    /// The core's `parse`, on each stage's five numbers (red, green, blue, master).
    pub fn from_stages(channels: [LevelsStage; 3], master: LevelsStage) -> Levels {
        let stages = [&channels[0], &channels[1], &channels[2], &master];
        let codes = stages.map(|stage| (!stage.is_identity()).then(|| Codes8::new(stage)));
        Levels {
            master,
            channels,
            eight_bit: Some(Arc::new(codes)),
        }
    }

    /// The 16-bit form: every stage continuous ([`LevelsStage::apply`]).
    /// `PrecisionAdjustment::parse` calls it; the byte parse keeps the 8-bit
    /// form.
    pub fn use_precision(&mut self) {
        self.eight_bit = None;
    }

    /// One straight RGB triple in [0, 1]: each channel's stage, then the
    /// master's (the module doc's measured order), through
    /// [`LevelsStage::apply8`] in the 8-bit form (its [`Codes8`] memo), the
    /// channel's output passed on unrounded. Identity stages are skipped.
    pub fn apply(&self, rgb: [f32; 3]) -> [f32; 3] {
        let master = (!self.master.is_identity()).then_some(&self.master);
        let run = |at: usize, stage: &LevelsStage, v: f32| match self.eight_bit.as_deref() {
            Some(codes) => match &codes[at] {
                Some(memo) => memo.apply(stage, v),
                None => stage.apply8(v),
            },
            None => stage.apply(v),
        };
        std::array::from_fn(|c| {
            let channel = &self.channels[c];
            let mut v = rgb[c];
            if !channel.is_identity() {
                v = run(c, channel, v);
            }
            match master {
                Some(stage) => run(3, stage, v),
                None => v,
            }
        })
    }

    /// The 32-bit float form of [`Levels::apply`], its master: the same
    /// order and the same skipped identity stages, each stage through
    /// [`LevelsStage::apply_float`], on stored linear values with no clamp.
    pub fn apply_float(&self, rgb: [f32; 3]) -> [f32; 3] {
        let master = (!self.master.is_identity()).then_some(&self.master);
        std::array::from_fn(|c| {
            let channel = &self.channels[c];
            let mut v = rgb[c];
            if !channel.is_identity() {
                v = channel.apply_float(v);
            }
            match master {
                Some(stage) => stage.apply_float(v),
                None => v,
            }
        })
    }
}
