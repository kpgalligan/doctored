//! The Rust kernel `blood/filter_kernels.blood` replaced, kept as its oracle: the core's own code as it stood, with `sampling_denoise`'s `applied_in`.

use crate::sampling_oracle::{straight_extended, ColorRange, EXTENDED_ALPHA_FLOOR};

const LUMA_R: f32 = 0.2126;
const LUMA_G: f32 = 0.7152;
const LUMA_B: f32 = 0.0722;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FilterKind {
    GaussianBlur,
    UnsharpMask {
        amount: f64,
        threshold: f64,
    },
    HighPass,
    ReduceNoise {
        luminance: f64,
        detail: f64,
        color: f64,
    },
    DustAndScratches {
        threshold: f64,
    },
}

pub fn straight(value: [f32; 4]) -> [f32; 4] {
    if value[3] > 0.0 {
        [
            value[0] / value[3],
            value[1] / value[3],
            value[2] / value[3],
            value[3],
        ]
    } else {
        [0.0; 4]
    }
}

#[derive(Clone, Copy, Debug)]
pub enum SampleRange {
    Unit,
    Extended { visible: ColorRange },
}

impl SampleRange {
    pub fn alpha_floor(&self) -> f64 {
        match self {
            Self::Unit => 0.5 / 65535.0,
            Self::Extended { .. } => f64::from(EXTENDED_ALPHA_FLOOR),
        }
    }

    pub fn color(&self, v: f64) -> f64 {
        match self {
            Self::Unit => v.clamp(0.0, 1.0),
            Self::Extended { .. } => v,
        }
    }

    pub fn resampled(&self, channel: usize, v: f64) -> f64 {
        match self {
            Self::Unit => v.clamp(0.0, 1.0),
            Self::Extended { visible } => v.clamp(
                f64::from(visible.min[channel]),
                f64::from(visible.max[channel]),
            ),
        }
    }

    pub fn display_bounded(&self, channel: usize, v: f64) -> f64 {
        match self {
            Self::Unit => v.clamp(0.0, 1.0),
            Self::Extended { visible } => v.clamp(
                f64::from(visible.min[channel]).min(0.0),
                f64::from(visible.max[channel]).max(1.0),
            ),
        }
    }

    pub fn straight(&self, premultiplied: [f32; 4]) -> [f32; 4] {
        match self {
            Self::Unit => straight(premultiplied),
            Self::Extended { visible } => straight_extended(premultiplied, visible),
        }
    }
}

pub fn evaluated(kind: FilterKind, source: [f32; 4], neighborhood: [f32; 4]) -> [f32; 4] {
    evaluated_in(kind, source, neighborhood, &SampleRange::Unit)
}

pub fn evaluated_in(
    kind: FilterKind,
    source: [f32; 4],
    neighborhood: [f32; 4],
    range: &SampleRange,
) -> [f32; 4] {
    let extended = matches!(range, SampleRange::Extended { .. });
    match kind {
        FilterKind::GaussianBlur => range.straight(neighborhood),
        FilterKind::UnsharpMask { amount, threshold } => {
            if source[3] <= 0.0 {
                return source;
            }
            let low = range.straight(neighborhood);
            if extended && low[3] <= 0.0 {
                return source;
            }
            let mut out = source;
            for c in 0..3 {
                // The edge test: only detail whose contrast exceeds the
                // threshold is amplified, which is what keeps film grain and
                // sensor noise from being sharpened along with real edges.
                //
                // In a float layer both sides of the test are stored linear
                // values, so the threshold compares LINEAR differences: the
                // same number gates a smaller visible step in the highlights
                // than in the shadows. The sharpened value is not clamped
                // there; a value below 0 or above 1 is one a float layer
                // keeps.
                let detail = f64::from(source[c]) - f64::from(low[c]);
                if detail.abs() > threshold {
                    out[c] = range.color(f64::from(source[c]) + amount * detail) as f32;
                }
            }
            out
        }
        FilterKind::HighPass => {
            if source[3] <= 0.0 {
                return source;
            }
            let low = range.straight(neighborhood);
            if extended && low[3] <= 0.0 {
                return source;
            }
            let mut out = source;
            for c in 0..3 {
                // The detail image around a neutral pivot, exactly as the
                // frequency-separation workflow expects: a constant plane at
                // any radius returns the pivot and nothing else.
                //
                // The pivot is the STORED value 0.5 at every depth. In a float
                // layer that is linear 0.5, which displays lighter than
                // mid-grey, and the result is not clamped. One constant at
                // every depth is what keeps `source = low + (high − 0.5)`
                // true whatever the storage, which is the identity frequency
                // separation is built on; a display-referred pivot (linear
                // 0.2140) would make the recombination depend on the depth.
                // It is also what Photoshop 26.10.0's 32-bit High Pass
                // measured (the record of 71d0f663).
                out[c] = range.color(0.5 + f64::from(source[c]) - f64::from(low[c])) as f32;
            }
            out
        }
        FilterKind::ReduceNoise { detail, color, .. } => {
            if source[3] <= 0.0 {
                return source;
            }
            // The plane holds the opponent CORRECTION, so an inactive half is
            // an exact zero here and needs no branch. `luminance` decided what
            // counted as noise when that plane was built and has no part in
            // the mix, which is why dragging Preserve Details or Colour Noise
            // reuses it.
            //
            // In a float layer the float route hands this the layer's
            // DISPLAY-ENCODED copy (`display_encoding`), so Luminance,
            // Preserve Details and Colour Noise mean what they mean at 16
            // bits on every value inside 0…1, and the correction is not
            // clamped (`sampling_denoise::applied_in`): a value above white
            // is smoothed in code and decoded back above white.
            applied_in(
                source,
                (1.0 - detail) * f64::from(neighborhood[0]),
                color * f64::from(neighborhood[1]),
                color * f64::from(neighborhood[2]),
                range,
            )
        }
        FilterKind::DustAndScratches { threshold } => {
            if source[3] <= 0.0 {
                return source;
            }
            let mut out = source;
            for c in 0..3 {
                // Strict `>`, exactly as Unsharp Mask's edge test: a channel is
                // skipped only where the median already equals the sample, so
                // threshold 0 is the plain median bit for bit rather than a
                // bypass. A selected element is a member of the input plane, so
                // there is nothing to clamp.
                //
                // In a float layer both sides are DISPLAY-ENCODED codes (the
                // float route runs the median on the encoded copy,
                // `display_encoding`), so the threshold gates the same visible
                // step it gates at 16 bits, and a median above white is a
                // member of the plane, decoded back to the light it held.
                if (f64::from(neighborhood[c]) - f64::from(source[c])).abs() > threshold {
                    out[c] = neighborhood[c];
                }
            }
            out
        }
    }
}

const WR: f64 = LUMA_R as f64;
const WG: f64 = LUMA_G as f64;
const WB: f64 = LUMA_B as f64;
const KR: f64 = WR / WG;
const KB: f64 = WB / WG;

pub fn applied_in(source: [f32; 4], dy: f64, du: f64, dv: f64, range: &SampleRange) -> [f32; 4] {
    [
        range.color(f64::from(source[0]) + dy + dv) as f32,
        range.color(f64::from(source[1]) + dy - KR * dv - KB * du) as f32,
        range.color(f64::from(source[2]) + dy + du) as f32,
        source[3],
    ]
}
