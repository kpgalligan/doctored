//! The Rust kernel `blood/hdr_local_adaptation.blood` replaced, kept as its oracle: the core's own code as it stood, but for its
//! request and its plan with the work ceiling.

use crate::adjust_color_oracle::Vibrance;
use crate::adjust_curves_oracle::Spline;
use crate::adjust_tone_oracle::ShadowsHighlights;
use crate::equalize_oracle::Histogram;
use crate::filter_kernels_oracle::SampleRange;
use crate::hdr_toning_oracle::{DisplayCurve, LOG_FLOOR};
use crate::job_oracle::{reserved_vec, JobContext};
use crate::sampling_presence_oracle::{base_delta_in, RADIUS_LIMIT};

const LUMA_R: f32 = 0.2126;
const LUMA_G: f32 = 0.7152;
const LUMA_B: f32 = 0.0722;

const LOW_QUANTILE: f64 = 0.001;

const MIN_SPAN_STOPS: f32 = 1.0;

const DISPLAY_STOPS: f64 = 8.0;

const RANGE_LEVELS: usize = 65536;

const HISTOGRAM_BINS: usize = 256;

const FLOOR_BAND_STOPS: f32 = 1.0;

const FLOOR_SHARE: f64 = 0.25;

const FLOOR_LEVELS: usize = 256;
const FLOOR_LEVELS_PER_STOP: f32 = 8.0;

const FLOOR_CHROMA_SCALE: f64 = 8.0;

const FLOOR_TOP_SCALE: f64 = 7.0;

pub struct LocalAdaptation {
    pub radius: f64,
    pub strength: f64,
    pub smooth_edges: bool,
    pub gamma: f64,
    pub exposure: f64,
    pub detail: f64,
    /// The curve's red spline, the identity, and its composite one.
    pub curve: Option<[Spline; 2]>,
    pub color: Vibrance,
    pub tone: Option<ShadowsHighlights>,
}

impl LocalAdaptation {
    pub fn guided_radius(&self) -> u32 {
        (self.radius.round() as u32).clamp(1, RADIUS_LIMIT)
    }

    pub fn epsilon_level(&self, span: f32) -> f64 {
        let level = self.strength / f64::from(span);
        if self.smooth_edges {
            level / 2.0
        } else {
            level
        }
    }

    fn compression(&self, span: f32) -> f64 {
        (DISPLAY_STOPS / f64::from(span)).min(1.0) / self.gamma
    }
}

#[derive(Clone, Copy, Debug)]
pub struct LogRange {
    pub low: f32,
    pub span: f32,
    pub floor_low: f32,
    pub high: f32,
}

impl LogRange {
    fn position(self, log: f32) -> f32 {
        ((log - self.low) / self.span).clamp(0.0, 1.0)
    }
}

fn luminance(linear: [f32; 3]) -> ([f32; 3], f32, f32) {
    let c = linear.map(|v| v.max(0.0));
    let y = LUMA_R * c[0] + LUMA_G * c[1] + LUMA_B * c[2];
    (c, y, y.max(LOG_FLOOR).log2())
}

fn signed_luminance(linear: [f32; 3]) -> f32 {
    LUMA_R * linear[0] + LUMA_G * linear[1] + LUMA_B * linear[2]
}

pub fn log_range<I: Iterator<Item = [f32; 4]>>(pixels: impl Fn() -> I) -> LogRange {
    let (mut min, mut max) = (f32::INFINITY, f32::NEG_INFINITY);
    for pixel in pixels().filter(|p| p[3] > 0.0) {
        let (_, _, log) = luminance([pixel[0], pixel[1], pixel[2]]);
        min = min.min(log);
        max = max.max(log);
    }
    if min > max {
        return LogRange {
            low: 0.0,
            span: MIN_SPAN_STOPS,
            floor_low: 0.0,
            high: 0.0,
        };
    }
    let (mut low, mut floor_low) = (min, min);
    if max > min {
        if let Ok(mut histogram) = Histogram::new(RANGE_LEVELS) {
            let width = max - min;
            let scale = RANGE_LEVELS as f32 / width;
            let (mut total, mut black) = (0.0_f64, 0.0_f64);
            for pixel in pixels().filter(|p| p[3] > 0.0) {
                let (_, _, log) = luminance([pixel[0], pixel[1], pixel[2]]);
                let level = (((log - min) * scale).max(0.0) as usize).min(RANGE_LEVELS - 1);
                let weight = f64::from(pixel[3]);
                histogram.add(level, weight);
                total += weight;
                if pixel[..3] == [0.0; 3] {
                    black += weight;
                }
            }
            let edge = |level: usize| min + level as f32 * width / RANGE_LEVELS as f32;
            if let Some(level) = histogram.quantile(LOW_QUANTILE) {
                low = edge(level);
            }
            floor_low = low;
            if black > 0.0 && total > black {
                let fraction = (black + LOW_QUANTILE * (total - black)) / total;
                if let Some(level) = histogram.quantile(fraction) {
                    floor_low = edge(level);
                }
            }
        }
    }
    LogRange {
        low,
        span: (max - low).max(MIN_SPAN_STOPS),
        floor_low,
        high: max,
    }
}

struct FloorEvidence {
    band_top: f32,
    range_top: f32,
    band: f64,
    below_zero: f64,
    levels: Histogram,
}

impl FloorEvidence {
    fn new(range: LogRange) -> Result<Self, String> {
        Ok(Self {
            band_top: range.floor_low + FLOOR_BAND_STOPS,
            range_top: range.high,
            band: 0.0,
            below_zero: 0.0,
            levels: Histogram::new(FLOOR_LEVELS)?,
        })
    }

    fn add(&mut self, linear: [f32; 3], log: f32, alpha: f32) {
        if alpha.is_nan() || alpha <= 0.0 || log >= self.band_top || linear == [0.0; 3] {
            return;
        }
        let weight = f64::from(alpha);
        self.band += weight;
        if linear.iter().any(|&v| v < 0.0) {
            self.below_zero += weight;
            let magnitude = signed_luminance(linear).abs().max(LOG_FLOOR);
            let level = (magnitude.log2() - LOG_FLOOR.log2()) * FLOOR_LEVELS_PER_STOP;
            self.levels.add(level as usize, weight);
        }
    }

    fn floor(&self) -> f32 {
        if !(self.below_zero > 0.0 && self.below_zero >= FLOOR_SHARE * self.band) {
            return 0.0;
        }
        let Some(level) = self.levels.quantile(0.5) else {
            return 0.0;
        };
        let floor = (LOG_FLOOR.log2() + (level as f32 + 0.5) / FLOOR_LEVELS_PER_STOP).exp2();
        let reach = FLOOR_TOP_SCALE * FLOOR_CHROMA_SCALE * f64::from(floor);
        if reach > f64::from(self.range_top).exp2() {
            return 0.0;
        }
        floor
    }
}

pub struct Adapted {
    pub range: LogRange,
    pub delta: Vec<f32>,
    pub floor: f32,
}

fn toned(la: &LocalAdaptation, range: LogRange, log: f32) -> f32 {
    let t = range.position(log);
    match &la.curve {
        Some([red, all]) => (all.value(red.value(f64::from(t) * 255.0)) / 255.0) as f32,
        None => t,
    }
}

pub fn adapt<I: Iterator<Item = [f32; 4]>>(
    la: &LocalAdaptation,
    pixels: impl Fn() -> I,
    dimensions: (u32, u32),
    job: JobContext<'_>,
) -> Result<Adapted, String> {
    let range = log_range(&pixels);
    job.check()?;
    job.range(0.0, 0.2).report(1.0, 5)?;
    let count = dimensions.0 as usize * dimensions.1 as usize;
    let mut plane: Vec<[f32; 2]> = reserved_vec(count)?;
    let mut evidence = FloorEvidence::new(range)?;
    for (i, pixel) in pixels().enumerate() {
        job.every(i)?;
        let linear = [pixel[0], pixel[1], pixel[2]];
        let (_, _, log) = luminance(linear);
        plane.push([toned(la, range, log), pixel[3]]);
        evidence.add(linear, log, pixel[3]);
    }
    let floor = evidence.floor();
    drop(evidence);
    if plane.len() != count {
        job.check()?;
        return Err("hdr toning read a plane of the wrong size".into());
    }
    let delta = base_delta_in(
        |i| {
            let [t, alpha] = plane[i];
            [t, t, t, alpha]
        },
        dimensions,
        la.guided_radius(),
        la.epsilon_level(range.span),
        &SampleRange::Unit,
        job.range(0.2, 1.0),
    )?;
    drop(plane);
    Ok(Adapted {
        range,
        delta,
        floor,
    })
}

fn chroma_weight(linear: [f32; 3], floor: f32) -> f64 {
    let signal = f64::from(signed_luminance(linear));
    if signal <= 0.0 {
        0.0
    } else if floor > 0.0 {
        let noise = FLOOR_CHROMA_SCALE * f64::from(floor);
        signal * signal / (signal * signal + noise * noise)
    } else {
        1.0
    }
}

pub fn map_pixel(
    la: &LocalAdaptation,
    adapted: &Adapted,
    index: usize,
    curve: &dyn DisplayCurve,
    linear: [f32; 3],
) -> [f32; 3] {
    let range = adapted.range;
    let (c, y, log) = luminance(linear);
    let t = f64::from(toned(la, range, log));
    let d = f64::from(adapted.delta.get(index).copied().unwrap_or(0.0));
    let span = f64::from(range.span);
    let k = la.compression(range.span);
    let base = (t + d - 1.0) * span * k + la.exposure;
    let stops = base + (1.0 + la.detail / 100.0) * -d * span;
    let target = stops.exp2();
    let weight = chroma_weight(linear, adapted.floor);
    let scaled = if y > 0.0 && weight > 0.0 {
        let gain = target / f64::from(y);
        if weight < 1.0 {
            c.map(|v| (target + (f64::from(v) * gain - target) * weight) as f32)
        } else {
            c.map(|v| (f64::from(v) * gain) as f32)
        }
    } else {
        [target as f32; 3]
    };
    let colored = la.color.saturation_linear(la.color.vibrance_linear(scaled));
    let encoded = curve.encode(colored);
    match &la.tone {
        Some(tone) => {
            let guide = (base.exp2() as f32).clamp(0.0, 1.0);
            tone.apply(encoded, curve.encode([guide; 3])[0])
        }
        None => encoded,
    }
}

pub fn histogram<I: Iterator<Item = [f32; 4]>>(
    pixels: impl Fn() -> I,
) -> ([f64; HISTOGRAM_BINS], LogRange) {
    let range = log_range(&pixels);
    let mut bins = [0.0_f64; HISTOGRAM_BINS];
    for pixel in pixels().filter(|p| p[3] > 0.0) {
        let (_, _, log) = luminance([pixel[0], pixel[1], pixel[2]]);
        let bin = (range.position(log) * (HISTOGRAM_BINS - 1) as f32).round() as usize;
        bins[bin.min(HISTOGRAM_BINS - 1)] += f64::from(pixel[3]);
    }
    (bins, range)
}
