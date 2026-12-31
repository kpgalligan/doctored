//! The Rust kernel `blood/gray_working.blood` replaced, kept as its oracle: the core's own code as it stood, but for its names.
//!
//! The core's callers choose a space while they run, and its machine code calls `pow` with whichever exponent that
//! gives. A test binary that inlines the choice sees Dot Gain 25 %'s, exactly 0.5, and takes a square root, one ulp apart;
//! `black_box` keeps the call the core made.

/// The eight Gray working spaces (Color Settings' seven and sGray), by their
/// wire name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrayWorkingSpace {
    DotGain10,
    DotGain15,
    DotGain20,
    DotGain25,
    DotGain30,
    GrayGamma18,
    GrayGamma22,
    SGray,
}

impl GrayWorkingSpace {
    pub const ALL: [GrayWorkingSpace; 8] = [
        GrayWorkingSpace::DotGain10,
        GrayWorkingSpace::DotGain15,
        GrayWorkingSpace::DotGain20,
        GrayWorkingSpace::DotGain25,
        GrayWorkingSpace::DotGain30,
        GrayWorkingSpace::GrayGamma18,
        GrayWorkingSpace::GrayGamma22,
        GrayWorkingSpace::SGray,
    ];

    /// Dot Gain d %: ln 0.5 / ln(0.5 − d/100), the power that sends a 50 %
    /// grey to the reflectance `0.5 − d/100` prints it at. Gray Gamma γ: 1/γ.
    /// sGray is not a power curve: [`Self::gray`] and [`Self::linear`] take
    /// the IEC formula for it, and this answers its nominal 1/2.2.
    pub fn exponent(self) -> f64 {
        let dot_gain = |d: f64| 0.5f64.ln() / (0.5 - d / 100.0).ln();
        match self {
            GrayWorkingSpace::DotGain10 => dot_gain(10.0),
            GrayWorkingSpace::DotGain15 => dot_gain(15.0),
            GrayWorkingSpace::DotGain20 => dot_gain(20.0),
            GrayWorkingSpace::DotGain25 => dot_gain(25.0),
            GrayWorkingSpace::DotGain30 => dot_gain(30.0),
            GrayWorkingSpace::GrayGamma18 => 1.0 / 1.8,
            GrayWorkingSpace::GrayGamma22 | GrayWorkingSpace::SGray => 1.0 / 2.2,
        }
    }

    /// clamp(y, 0, 1)^exponent: the gray of relative luminance `y`; for
    /// sGray the IEC 61966-2-1 encode.
    pub fn gray(self, y: f64) -> f64 {
        let y = y.clamp(0.0, 1.0);
        match self {
            GrayWorkingSpace::SGray if y <= 0.0031308 => 12.92 * y,
            GrayWorkingSpace::SGray => 1.055 * y.powf(1.0 / 2.4) - 0.055,
            _ => y.powf(std::hint::black_box(self.exponent())),
        }
    }

    /// The forward curve, [`Self::gray`]'s inverse: the relative luminance a
    /// gray code `v` in [0, 1] carries (`v^(1/exponent)`; for sGray the IEC
    /// decode).
    pub fn linear(self, v: f64) -> f64 {
        let v = v.clamp(0.0, 1.0);
        match self {
            GrayWorkingSpace::SGray if v <= 0.04045 => v / 12.92,
            GrayWorkingSpace::SGray => ((v + 0.055) / 1.055).powf(2.4),
            _ => v.powf(std::hint::black_box(1.0 / self.exponent())),
        }
    }
}
