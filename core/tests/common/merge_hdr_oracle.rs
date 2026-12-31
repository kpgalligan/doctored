//! The Rust kernel `blood/merge_hdr.blood` replaced, kept as its oracle: the core's own code as it stood, but for its plan.

use crate::job_oracle::{reserved_vec, JobContext};
use doctored_core::blood::probe::stacks::{FrameRows, FrameSample};

pub const LEVEL_DARK: f32 = 0.02;

pub const LEVEL_LOW: f32 = 0.10;

pub const LEVEL_HIGH: f32 = 0.90;

pub const LEVEL_CLIP: f32 = 0.98;

pub const LATTICE_SAMPLES: u64 = 262_144;

pub const MIN_PAIR_SAMPLES: usize = 64;

pub const DEGHOST_SIGMAS: f64 = 4.0;

pub const DEGHOST_FLOOR: f64 = 0.10;

const MAD_TO_SIGMA: f64 = 1.4826;

pub fn weight(level: f32) -> f32 {
    if level.is_nan() || level <= LEVEL_DARK || level >= LEVEL_CLIP {
        0.0
    } else if level < LEVEL_LOW {
        (level - LEVEL_DARK) / (LEVEL_LOW - LEVEL_DARK)
    } else if level <= LEVEL_HIGH {
        1.0
    } else {
        (LEVEL_CLIP - level) / (LEVEL_CLIP - LEVEL_HIGH)
    }
}

fn covering(sample: &FrameSample) -> bool {
    sample.alpha > 0.0
        && sample.alpha.is_finite()
        && sample.level.is_finite()
        && sample.linear.iter().all(|v| v.is_finite())
}

fn well_exposed(sample: &FrameSample) -> bool {
    covering(sample) && sample.alpha == 1.0 && weight(sample.level) == 1.0
}

fn mean_linear(sample: &FrameSample) -> f64 {
    sample.linear.iter().map(|v| f64::from(*v)).sum::<f64>() / 3.0
}

fn median(values: &mut [f64]) -> Option<f64> {
    values.sort_unstable_by(f64::total_cmp);
    let n = values.len();
    match n {
        0 => None,
        _ if n % 2 == 1 => Some(values[n / 2]),
        _ => Some((values[n / 2 - 1] + values[n / 2]) / 2.0),
    }
}

fn lattice_stride(width: u32, height: u32) -> u32 {
    let ratio = f64::from(width) * f64::from(height) / LATTICE_SAMPLES as f64;
    (ratio.sqrt().ceil() as u32).max(1)
}

fn lattice_count(width: u32, height: u32) -> u64 {
    let stride = lattice_stride(width, height);
    u64::from(width.div_ceil(stride)) * u64::from(height.div_ceil(stride))
}

struct Lattice {
    count: usize,
    y: Vec<Vec<f64>>,
    level: Vec<Vec<f32>>,
}

impl Lattice {
    fn read(rows: &dyn FrameRows, job: JobContext<'_>) -> Result<Self, String> {
        let frames = rows.frames();
        let (width, height) = rows.size();
        let stride = lattice_stride(width, height) as usize;
        let count = usize::try_from(lattice_count(width, height))
            .map_err(|_| "merge to hdr lattice exceeds addressable memory".to_string())?;
        let mut y = Vec::with_capacity(frames);
        let mut level = Vec::with_capacity(frames);
        for _ in 0..frames {
            y.push(reserved_vec::<f64>(count)?);
            level.push(reserved_vec::<f32>(count)?);
        }
        let mut row: Vec<FrameSample> = reserved_vec(width as usize)?;
        row.resize(width as usize, FrameSample::default());
        for line in (0..height).step_by(stride) {
            job.report(f64::from(line) / f64::from(height.max(1)), 1)?;
            for frame in 0..frames {
                rows.row(frame, line, &mut row);
                for sample in row.iter().step_by(stride) {
                    y[frame].push(if well_exposed(sample) {
                        mean_linear(sample)
                    } else {
                        f64::NAN
                    });
                    level[frame].push(if covering(sample) {
                        sample.level
                    } else {
                        f32::NAN
                    });
                }
            }
        }
        Ok(Self { count, y, level })
    }

    fn joint(&self, a: usize, b: usize, out: &mut Vec<f64>, f: impl Fn(f64, f64) -> f64) {
        out.clear();
        for (ya, yb) in self.y[a].iter().zip(&self.y[b]) {
            if !ya.is_nan() && !yb.is_nan() {
                out.push(f(*ya, *yb));
            }
        }
    }
}

pub enum Estimate {
    Evs(Vec<f64>),
    Unpaired { a: usize, b: usize },
}

pub fn estimate_evs(rows: &dyn FrameRows, job: JobContext<'_>) -> Result<Estimate, String> {
    let frames = rows.frames();
    let lattice = Lattice::read(rows, job.range(0.0, 0.9))?;
    let mut scratch: Vec<f64> = reserved_vec(lattice.count)?;
    let mut medians = Vec::with_capacity(frames);
    for levels in &lattice.level {
        job.check()?;
        scratch.clear();
        scratch.extend(levels.iter().filter(|v| !v.is_nan()).map(|v| f64::from(*v)));
        medians.push(median(&mut scratch).unwrap_or(0.0));
    }
    let mut order: Vec<usize> = (0..frames).collect();
    order.sort_by(|a, b| medians[*a].total_cmp(&medians[*b]).then(a.cmp(b)));
    let mut evs = vec![0.0f64; frames];
    for pair in order.windows(2) {
        job.check()?;
        let (a, b) = (pair[0], pair[1]);
        lattice.joint(a, b, &mut scratch, |ya, yb| (yb / ya).log2());
        if scratch.len() < MIN_PAIR_SAMPLES {
            return Ok(Estimate::Unpaired { a, b });
        }
        let Some(step) = median(&mut scratch) else {
            return Ok(Estimate::Unpaired { a, b });
        };
        evs[b] = evs[a] + step;
    }
    let base = evs.first().copied().unwrap_or(0.0);
    job.report(1.0, 1)?;
    Ok(Estimate::Evs(evs.iter().map(|ev| ev - base).collect()))
}

#[derive(Clone, Copy)]
pub struct Ghost {
    pub median: f64,
    pub tau: f64,
    pub sigma: f64,
}

/// `merge`'s ghost tests with the lattice they read.
pub fn ghosts(
    rows: &dyn FrameRows,
    exposure: &[f64],
    reference: usize,
    job: JobContext<'_>,
) -> Result<Vec<Option<Ghost>>, String> {
    let lattice = Lattice::read(rows, job.range(0.0, 0.08))?;
    ghost_tests(&lattice, exposure, reference, job.range(0.08, 0.1))
}

fn ghost_tests(
    lattice: &Lattice,
    exposure: &[f64],
    reference: usize,
    job: JobContext<'_>,
) -> Result<Vec<Option<Ghost>>, String> {
    let frames = exposure.len();
    let mut residuals: Vec<f64> = reserved_vec(lattice.count)?;
    let mut deviations: Vec<f64> = reserved_vec(lattice.count)?;
    let mut tests = vec![None; frames];
    for frame in (0..frames).filter(|frame| *frame != reference) {
        job.check()?;
        let shift = exposure[frame] * std::f64::consts::LN_2;
        lattice.joint(frame, reference, &mut residuals, |y, y_reference| {
            y.ln() - y_reference.ln() - shift
        });
        if residuals.len() < MIN_PAIR_SAMPLES {
            continue;
        }
        let Some(middle) = median(&mut residuals) else {
            continue;
        };
        deviations.clear();
        deviations.extend(residuals.iter().map(|r| (r - middle).abs()));
        let Some(spread) = median(&mut deviations) else {
            continue;
        };
        let sigma = MAD_TO_SIGMA * spread;
        let tau = (DEGHOST_SIGMAS * sigma).max((1.0 + DEGHOST_FLOOR).ln());
        tests[frame] = Some(Ghost {
            median: middle,
            tau,
            sigma,
        });
    }
    Ok(tests)
}

pub struct Merged {
    pub pixels: Vec<[f32; 4]>,
    pub all_clipped: u64,
    pub all_dark: u64,
    pub deghosted: u64,
    pub noise_sigma: Vec<Option<f64>>,
}

pub fn merge(
    rows: &dyn FrameRows,
    evs: &[f64],
    reference: usize,
    deghost: bool,
    job: JobContext<'_>,
) -> Result<Merged, String> {
    let frames = rows.frames();
    if frames == 0 || evs.len() != frames || reference >= frames {
        return Err(
            "merge to hdr needs one exposure value per frame and a reference among them".into(),
        );
    }
    let (width, height) = rows.size();
    let exposure: Vec<f64> = evs.iter().map(|ev| ev - evs[reference]).collect();
    let gain: Vec<f64> = exposure.iter().map(|e| e.exp2()).collect();
    let tests = if deghost {
        ghosts(rows, &exposure, reference, job)?
    } else {
        vec![None; frames]
    };
    let noise_sigma = tests.iter().map(|test| test.map(|t| t.sigma)).collect();
    let rows_job = job.range(0.1, 1.0);
    let w = width as usize;
    let count = w
        .checked_mul(height as usize)
        .ok_or("merge to hdr canvas exceeds addressable memory")?;
    let mut pixels: Vec<[f32; 4]> = reserved_vec(count)?;
    let held = frames
        .checked_mul(w)
        .ok_or("merge to hdr row buffer exceeds addressable memory")?;
    let mut buffer: Vec<FrameSample> = reserved_vec(held)?;
    buffer.resize(held, FrameSample::default());
    let (mut all_clipped, mut all_dark, mut deghosted) = (0u64, 0u64, 0u64);
    for y in 0..height {
        rows_job.report(f64::from(y) / f64::from(height), 6)?;
        for (frame, row) in buffer.chunks_exact_mut(w.max(1)).enumerate() {
            rows.row(frame, y, row);
        }
        for x in 0..w {
            let anchor = buffer[reference * w + x];
            let judged = deghost && well_exposed(&anchor);
            let mut sum = [0.0f64; 3];
            let mut total = 0.0f64;
            let mut alpha = 0.0f32;
            let mut ghost = false;
            // The shortest covering exposure, and the longest one below the
            // clip level; the first listed frame wins a tie.
            let mut shortest: Option<usize> = None;
            let mut longest: Option<usize> = None;
            for frame in 0..frames {
                let sample = buffer[frame * w + x];
                if !covering(&sample) {
                    continue;
                }
                alpha = alpha.max(sample.alpha);
                let own = f64::from(sample.alpha) * f64::from(weight(sample.level)) * gain[frame];
                for (channel, value) in sum.iter_mut().zip(sample.linear) {
                    *channel += own * (f64::from(value) / gain[frame]);
                }
                total += own;
                if shortest.is_none_or(|k| exposure[frame] < exposure[k]) {
                    shortest = Some(frame);
                }
                if sample.level < LEVEL_CLIP
                    && longest.is_none_or(|k| exposure[frame] > exposure[k])
                {
                    longest = Some(frame);
                }
                if judged && frame != reference && well_exposed(&sample) {
                    if let Some(test) = tests[frame] {
                        let residual = mean_linear(&sample).ln()
                            - mean_linear(&anchor).ln()
                            - exposure[frame] * std::f64::consts::LN_2;
                        ghost |= (residual - test.median).abs() > test.tau;
                    }
                }
            }
            let alone = |frame: usize| {
                let sample = buffer[frame * w + x];
                sample.linear.map(|v| (f64::from(v) / gain[frame]) as f32)
            };
            let rgb = match (shortest, longest) {
                (None, _) => {
                    pixels.push([0.0; 4]);
                    continue;
                }
                _ if ghost => {
                    deghosted += 1;
                    anchor.linear
                }
                _ if total > 0.0 => sum.map(|v| (v / total) as f32),
                (_, Some(frame)) => {
                    all_dark += 1;
                    alone(frame)
                }
                (Some(frame), None) => {
                    all_clipped += 1;
                    alone(frame)
                }
            };
            pixels.push([rgb[0], rgb[1], rgb[2], alpha]);
        }
    }
    rows_job.report(1.0, 6)?;
    Ok(Merged {
        pixels,
        all_clipped,
        all_dark,
        deghosted,
        noise_sigma,
    })
}
