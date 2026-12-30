//! The Rust kernel `blood/raw_local_range.blood` replaced, kept as its oracle: the core's own code as it stood but for the profile a sample
//! goes to XYZ through, with `lab.rs`'s two conversions.

use serde::Deserialize;

pub const SAMPLE_WINDOW: u32 = 5;

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LuminanceRange {
    pub low: f64,
    pub high: f64,
    pub low_falloff: f64,
    pub high_falloff: f64,
    pub invert: bool,
}
#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ColorRange {
    pub lab: [f64; 3],
    pub amount: f64,
    pub falloff: f64,
    pub invert: bool,
}
#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalRange {
    #[serde(default)]
    pub luminance: Option<LuminanceRange>,
    #[serde(default)]
    pub color: Option<ColorRange>,
}

fn within(v: f64, low: f64, high: f64) -> bool {
    v.is_finite() && (low..=high).contains(&v)
}
fn smooth(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}
impl LuminanceRange {
    fn valid(&self) -> bool {
        within(self.low, 0.0, 1.0)
            && within(self.high, self.low, 1.0)
            && within(self.low_falloff, 0.0, 1.0)
            && within(self.high_falloff, 0.0, 1.0)
    }
    fn coverage(&self, l: f64) -> f64 {
        let value = if l < self.low {
            if self.low_falloff == 0.0 {
                0.0
            } else {
                smooth(((l - self.low + self.low_falloff) / self.low_falloff).clamp(0.0, 1.0))
            }
        } else if l > self.high {
            if self.high_falloff == 0.0 {
                0.0
            } else {
                1.0 - smooth(((l - self.high) / self.high_falloff).clamp(0.0, 1.0))
            }
        } else {
            1.0
        };
        if self.invert {
            1.0 - value
        } else {
            value
        }
    }
}
impl ColorRange {
    fn valid(&self) -> bool {
        within(self.lab[0], 0.0, 100.0)
            && within(self.lab[1], -256.0, 256.0)
            && within(self.lab[2], -256.0, 256.0)
            && within(self.amount, 0.0, 200.0)
            && within(self.falloff, 0.0, 200.0)
    }
    fn coverage(&self, lab: [f64; 3]) -> f64 {
        let d = (0..3)
            .map(|c| (lab[c] - self.lab[c]).powi(2))
            .sum::<f64>()
            .sqrt();
        let value = if d <= self.amount {
            1.0
        } else if self.falloff == 0.0 || d >= self.amount + self.falloff {
            0.0
        } else {
            1.0 - smooth((d - self.amount) / self.falloff)
        };
        if self.invert {
            1.0 - value
        } else {
            value
        }
    }
}
impl LocalRange {
    pub fn validate(&self) -> Result<(), String> {
        if (self.luminance.is_none() && self.color.is_none())
            || self.luminance.is_some_and(|r| !r.valid())
            || self.color.is_some_and(|r| !r.valid())
        {
            return Err("invalid local range bounds, falloff, amount or colour".into());
        }
        Ok(())
    }
    pub fn coverage(&self, lab: [f32; 3]) -> f32 {
        let lab = lab.map(f64::from);
        let mut value = 1.0;
        if let Some(range) = &self.luminance {
            value *= range.coverage(lab[0] / 100.0);
        }
        if let Some(range) = &self.color {
            value *= range.coverage(lab);
        }
        value as f32
    }
}

pub fn lab(xyz: [f32; 3]) -> [f32; 3] {
    let mut lab = xyz_to_lab(xyz);
    lab[0] = lab[0].clamp(0.0, 100.0);
    lab
}

pub fn window_mean(samples: &[[f32; 3]]) -> [f64; 3] {
    let mut sum = [0.0_f64; 3];
    let mut count = 0.0;
    for xyz in samples {
        for (slot, v) in sum.iter_mut().zip(lab(*xyz)) {
            *slot += f64::from(v);
        }
        count += 1.0;
    }
    sum.map(|v| v / count)
}

const D50: [f32; 3] = [0.96422, 1.00000, 0.82521];

const EPSILON: f32 = 216.0 / 24389.0;
const KAPPA: f32 = 24389.0 / 27.0;

fn f(t: f32) -> f32 {
    if t > EPSILON {
        t.cbrt()
    } else {
        (KAPPA * t + 16.0) / 116.0
    }
}

pub fn xyz_to_lab(xyz: [f32; 3]) -> [f32; 3] {
    let fx = f(xyz[0] / D50[0]);
    let fy = f(xyz[1] / D50[1]);
    let fz = f(xyz[2] / D50[2]);
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

fn f_inverse(t: f32) -> f32 {
    let cube = t * t * t;
    if cube > EPSILON {
        cube
    } else {
        (116.0 * t - 16.0) / KAPPA
    }
}

pub fn lab_to_xyz(lab: [f32; 3]) -> [f32; 3] {
    let fy = (lab[0] + 16.0) / 116.0;
    let fx = fy + lab[1] / 500.0;
    let fz = fy - lab[2] / 200.0;
    [
        f_inverse(fx) * D50[0],
        f_inverse(fy) * D50[1],
        f_inverse(fz) * D50[2],
    ]
}
