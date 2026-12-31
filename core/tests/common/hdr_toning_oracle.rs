//! The Rust kernel `blood/hdr_toning.blood` replaced, kept as its oracle: the core's own code as it stood, but for its request
//! and its plan, with the curve of `blood/float_document.blood`.

use crate::adjust_tone_oracle::Exposure;
use crate::equalize_oracle::Histogram;

pub const LOG_FLOOR: f32 = 1.0 / 1_048_576.0;

const LEVELS: usize = 65536;

#[derive(Clone)]
pub enum HdrMethod {
    ExposureGamma(Exposure),
    HighlightCompression,
    EqualizeHistogram,
}

pub trait DisplayCurve {
    fn encode(&self, rgb: [f32; 3]) -> [f32; 3];
}

pub struct PlaneStats {
    pub max: f32,
    pub equalize: Option<Equalized>,
}

pub struct Equalized {
    pub low: f32,
    pub span: f32,
    pub lut: Vec<u16>,
}

impl Equalized {
    fn level(&self, value: f32) -> usize {
        let log = value.max(LOG_FLOOR).log2();
        let t = ((log - self.low) / self.span).clamp(0.0, 1.0);
        (t * (LEVELS - 1) as f32).round() as usize
    }
}

pub fn analyse<I: Iterator<Item = [f32; 4]>>(
    method: &HdrMethod,
    pixels: impl Fn() -> I,
) -> PlaneStats {
    let mut stats = PlaneStats {
        max: 0.0,
        equalize: None,
    };
    match method {
        HdrMethod::ExposureGamma(_) => {}
        HdrMethod::HighlightCompression => {
            for pixel in pixels().filter(|p| p[3] > 0.0) {
                stats.max = stats.max.max(pixel[0]).max(pixel[1]).max(pixel[2]);
            }
        }
        HdrMethod::EqualizeHistogram => {
            let (mut low, mut high) = (f32::INFINITY, f32::NEG_INFINITY);
            for pixel in pixels().filter(|p| p[3] > 0.0) {
                for v in &pixel[..3] {
                    let log = v.max(LOG_FLOOR).log2();
                    low = low.min(log);
                    high = high.max(log);
                }
            }
            if high > low {
                let Ok(mut histogram) = Histogram::new(LEVELS) else {
                    return stats;
                };
                let mut table = Equalized {
                    low,
                    span: high - low,
                    lut: Vec::new(),
                };
                for pixel in pixels().filter(|p| p[3] > 0.0) {
                    for v in &pixel[..3] {
                        histogram.add(table.level(*v), f64::from(pixel[3]));
                    }
                }
                if let Some(lut) = histogram.lut() {
                    table.lut = lut;
                    stats.equalize = Some(table);
                }
            }
        }
    }
    stats
}

pub fn map_pixel(
    method: &HdrMethod,
    stats: &PlaneStats,
    curve: &dyn DisplayCurve,
    linear: [f32; 3],
) -> [f32; 3] {
    match method {
        HdrMethod::ExposureGamma(exposure) => {
            let mapped = exposure.apply_linear(linear.map(f64::from));
            curve.encode(mapped.map(|v| (v as f32).clamp(0.0, 1.0)))
        }
        HdrMethod::HighlightCompression => {
            let white = stats.max.clamp(1.0, FLOAT_RANGE_MAX);
            curve.encode(reinhard(linear, white))
        }
        HdrMethod::EqualizeHistogram => match &stats.equalize {
            Some(table) => linear.map(|v| f32::from(table.lut[table.level(v)]) / 65535.0),
            None => curve.encode(linear.map(|v| v.clamp(0.0, 1.0))),
        },
    }
}

const FLOAT_RANGE_MAX: f32 = 65504.0;

/// `float_document::ToneMap::Reinhard`'s arm.
pub fn reinhard(rgb: [f32; 3], white: f32) -> [f32; 3] {
    rgb.map(|v| {
        let u = v.max(0.0);
        let y = u * (1.0 + u / (white * white)) / (1.0 + u);
        y.min(1.0)
    })
}
