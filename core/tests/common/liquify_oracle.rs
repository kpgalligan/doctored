//! The Rust kernel `blood/liquify.blood` replaced, kept as its oracle: the core's own code as it stood, but for its JSON.

use std::cell::RefCell;

use doctored_core::pixels::RgbaImage;

use crate::filter_kernels_oracle::SampleRange;
use crate::job_oracle::{reserved_vec, Job, JobContext};
use crate::sampling_oracle::{Kernel, Unorm};
use crate::sampling_walk_oracle::map_into;

pub trait LinearUnit {
    fn linear(&self, encoded: [f32; 3]) -> [f32; 3];
    fn encoded(&self, linear: [f32; 3]) -> [f32; 3];
}

pub const FIELD_MAX_SIDE: u32 = 2048;

pub const MAX_WORK: u64 = 1_000_000_000;

pub const RATE: f64 = 0.1;

pub const TWIRL_RADIANS: f64 = 0.15;

const RENDER_BAND_ROWS: u32 = 64;

const WORK_REFUSAL: &str = "liquify strokes exceed the limit of 1 billion field updates; \
    use fewer or shorter strokes or a smaller brush";

const RECT_REFUSAL: &str = "liquify render rect must be a non-empty rectangle inside the image";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiquifyTool {
    ForwardWarp,
    Pucker,
    Bloat,
    TwirlClockwise,
    TwirlCounterclockwise,
    Reconstruct,
    Freeze,
    Thaw,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LiquifyStroke {
    pub tool: LiquifyTool,
    pub size: f64,
    pub strength: f64,
    pub density: f64,
    pub continued: bool,
    pub points: Vec<[f64; 2]>,
}

#[derive(Clone, Copy)]
struct Grid {
    cell: u32,
    columns: u32,
    rows: u32,
}

impl Grid {
    fn of(dimensions: (u32, u32)) -> Self {
        let (w, h) = dimensions;
        let cell = w.max(h).div_ceil(FIELD_MAX_SIDE).max(1);
        Self {
            cell,
            columns: w.div_ceil(cell),
            rows: h.div_ceil(cell),
        }
    }

    fn nodes(self) -> u64 {
        u64::from(self.columns) * u64::from(self.rows)
    }

    fn brush(self, size: f64) -> (f64, f64) {
        let cell = f64::from(self.cell);
        let radius = (size / 2.0).max(1.5 * cell);
        (radius, cell.max(radius / 4.0))
    }

    fn work(self, stroke: &LiquifyStroke) -> u64 {
        let (radius, step) = self.brush(stroke.size);
        let span = 2 * (radius / f64::from(self.cell)).ceil() as u64 + 1;
        let area = span.min(u64::from(self.columns)) * span.min(u64::from(self.rows));
        let mut dabs = u64::from(!stroke.continued);
        for pair in stroke.points.windows(2) {
            dabs = dabs.saturating_add(segment_dabs(length(pair[0], pair[1]), step));
        }
        dabs.saturating_mul(area)
    }
}

fn length(from: [f64; 2], to: [f64; 2]) -> f64 {
    (to[0] - from[0]).hypot(to[1] - from[1])
}

fn segment_dabs(length: f64, step: f64) -> u64 {
    if length == 0.0 {
        1
    } else {
        ((length / step).ceil() as u64).max(1)
    }
}

pub struct LiquifyField {
    dimensions: (u32, u32),
    grid: Grid,
    pub displacement: Vec<[f32; 2]>,
    pub freeze: Vec<f32>,
    work: u64,
}

impl LiquifyField {
    pub fn new(dimensions: (u32, u32)) -> Result<Self, String> {
        let grid = Grid::of(dimensions);
        let nodes = grid.nodes() as usize;
        let mut displacement = reserved_vec(nodes)?;
        displacement.resize(nodes, [0.0; 2]);
        let mut freeze = reserved_vec(nodes)?;
        freeze.resize(nodes, 0.0);
        Ok(Self {
            dimensions,
            grid,
            displacement,
            freeze,
            work: 0,
        })
    }

    pub fn apply(&mut self, strokes: &[LiquifyStroke], job: JobContext<'_>) -> Result<(), String> {
        let total: u64 = strokes
            .iter()
            .fold(0, |sum, s| sum.saturating_add(self.grid.work(s)));
        let mut done = 0_u64;
        let mut scratch = Vec::new();
        let mut polled = 0_usize;
        for stroke in strokes {
            let work = self.grid.work(stroke);
            let sum = self.work.saturating_add(work);
            if sum > MAX_WORK {
                return Err(WORK_REFUSAL.into());
            }
            self.work = sum;
            let (radius, step) = self.grid.brush(stroke.size);
            let segments = stroke.points.len().max(2) - 1;
            if !stroke.continued {
                let still = [0.0; 2];
                self.dab(
                    stroke,
                    radius,
                    stroke.points[0],
                    still,
                    1.0,
                    &mut scratch,
                    &mut polled,
                    job,
                )?;
            }
            for (index, pair) in stroke.points.windows(2).enumerate() {
                let (from, to) = (pair[0], pair[1]);
                let reach = length(from, to);
                if reach == 0.0 {
                    self.dab(
                        stroke,
                        radius,
                        to,
                        [0.0; 2],
                        1.0,
                        &mut scratch,
                        &mut polled,
                        job,
                    )?;
                } else {
                    let count = segment_dabs(reach, step);
                    let k = count as f64;
                    let motion = [(to[0] - from[0]) / k, (to[1] - from[1]) / k];
                    let weight = reach / (k * step);
                    for j in 1..=count {
                        let along = j as f64 / k;
                        let centre = [
                            from[0] + (to[0] - from[0]) * along,
                            from[1] + (to[1] - from[1]) * along,
                        ];
                        self.dab(
                            stroke,
                            radius,
                            centre,
                            motion,
                            weight,
                            &mut scratch,
                            &mut polled,
                            job,
                        )?;
                    }
                }
                if total > 0 {
                    let part = work as f64 * (index + 1) as f64 / segments as f64;
                    job.report((done as f64 + part) / total as f64, 6)?;
                }
            }
            done = done.saturating_add(work);
        }
        job.check()
    }

    #[allow(clippy::too_many_arguments)]
    fn dab(
        &mut self,
        stroke: &LiquifyStroke,
        radius: f64,
        centre: [f64; 2],
        motion: [f64; 2],
        weight: f64,
        scratch: &mut Vec<[f32; 2]>,
        polled: &mut usize,
        job: JobContext<'_>,
    ) -> Result<(), String> {
        let cell = f64::from(self.grid.cell);
        // The nodes whose centre can lie within `radius` of `centre`, clamped
        // to the grid. `as i64` saturates, and the clamp follows.
        let span = |c: f64, count: u32| -> Option<(usize, usize)> {
            let lo = (((c - radius) / cell - 0.5).ceil() as i64).max(0);
            let hi = (((c + radius) / cell - 0.5).floor() as i64).min(i64::from(count) - 1);
            (lo <= hi).then_some((lo as usize, hi as usize))
        };
        let (Some((i0, i1)), Some((j0, j1))) = (
            span(centre[0], self.grid.columns),
            span(centre[1], self.grid.rows),
        ) else {
            return Ok(());
        };
        let columns = self.grid.columns as usize;
        let full = 0.9 * stroke.density;
        // `(index, u, strength·falloff)` of a node inside the disc.
        let reach = |i: usize, j: usize| -> Option<(usize, [f64; 2], f64)> {
            let u = [
                (i as f64 + 0.5) * cell - centre[0],
                (j as f64 + 0.5) * cell - centre[1],
            ];
            let t = u[0].hypot(u[1]) / radius;
            if t >= 1.0 {
                return None;
            }
            let falloff = if t <= full {
                1.0
            } else {
                let s = (1.0 - t) / (1.0 - full);
                s * s * (3.0 - 2.0 * s)
            };
            Some((j * columns + i, u, stroke.strength * falloff))
        };
        let poll = |polled: &mut usize| {
            *polled += 1;
            if *polled & 63 == 0 {
                job.check()
            } else {
                Ok(())
            }
        };
        match stroke.tool {
            LiquifyTool::Freeze | LiquifyTool::Thaw => {
                for j in j0..=j1 {
                    poll(polled)?;
                    for i in i0..=i1 {
                        let Some((at, _, amount)) = reach(i, j) else {
                            continue;
                        };
                        let step = (amount * weight).min(1.0);
                        let frozen = f64::from(self.freeze[at]);
                        let next = if stroke.tool == LiquifyTool::Freeze {
                            frozen + (1.0 - frozen) * step
                        } else {
                            frozen * (1.0 - step)
                        };
                        self.freeze[at] = next as f32;
                    }
                }
            }
            LiquifyTool::Reconstruct => {
                for j in j0..=j1 {
                    poll(polled)?;
                    for i in i0..=i1 {
                        let Some((at, _, amount)) = reach(i, j) else {
                            continue;
                        };
                        let a = amount * (1.0 - f64::from(self.freeze[at]));
                        let keep = 1.0 - (a * weight).min(1.0);
                        let d = self.displacement[at];
                        self.displacement[at] = [
                            (f64::from(d[0]) * keep) as f32,
                            (f64::from(d[1]) * keep) as f32,
                        ];
                    }
                }
            }
            LiquifyTool::ForwardWarp
            | LiquifyTool::Pucker
            | LiquifyTool::Bloat
            | LiquifyTool::TwirlClockwise
            | LiquifyTool::TwirlCounterclockwise => {
                // Every read is of the field before this dab, so the new
                // values of the box are collected first and stored after.
                let width = i1 - i0 + 1;
                scratch.clear();
                scratch
                    .try_reserve(width * (j1 - j0 + 1))
                    .map_err(|_| "could not allocate liquify scratch".to_string())?;
                for j in j0..=j1 {
                    poll(polled)?;
                    for i in i0..=i1 {
                        let at = j * columns + i;
                        let before = self.displacement[at];
                        let Some((_, u, amount)) = reach(i, j) else {
                            scratch.push(before);
                            continue;
                        };
                        let a = amount * (1.0 - f64::from(self.freeze[at]));
                        let e = match stroke.tool {
                            LiquifyTool::ForwardWarp => [-a * motion[0], -a * motion[1]],
                            LiquifyTool::Pucker => {
                                [a * weight * RATE * u[0], a * weight * RATE * u[1]]
                            }
                            LiquifyTool::Bloat => {
                                [-a * weight * RATE * u[0], -a * weight * RATE * u[1]]
                            }
                            _ => {
                                // Content turning clockwise on the y-down
                                // plane is sampled from the point the standard
                                // rotation by −θ reaches.
                                let theta = a * weight * TWIRL_RADIANS;
                                let (sin, cos) = if stroke.tool == LiquifyTool::TwirlClockwise {
                                    (-theta).sin_cos()
                                } else {
                                    theta.sin_cos()
                                };
                                [
                                    u[0] * cos - u[1] * sin - u[0],
                                    u[0] * sin + u[1] * cos - u[1],
                                ]
                            }
                        };
                        if e == [0.0; 2] {
                            scratch.push(before);
                            continue;
                        }
                        let point = [
                            (i as f64 + 0.5) * cell + e[0],
                            (j as f64 + 0.5) * cell + e[1],
                        ];
                        let d = self.displacement_at(point);
                        scratch.push([(d[0] + e[0]) as f32, (d[1] + e[1]) as f32]);
                    }
                }
                for (row, values) in scratch.chunks_exact(width).enumerate() {
                    let start = (j0 + row) * columns + i0;
                    self.displacement[start..start + width].copy_from_slice(values);
                }
            }
        }
        Ok(())
    }

    fn corners(&self, p: [f64; 2]) -> [(usize, f64); 4] {
        let cell = f64::from(self.grid.cell);
        let axis = |v: f64, count: u32| -> (usize, usize, f64) {
            let f = v / cell - 0.5;
            let base = f.floor();
            let last = i64::from(count) - 1;
            // `as i64` saturates for a point far outside the plane.
            let lo = (base as i64).clamp(0, last);
            let hi = (base as i64).saturating_add(1).clamp(0, last);
            (lo as usize, hi as usize, f - base)
        };
        let (x0, x1, tx) = axis(p[0], self.grid.columns);
        let (y0, y1, ty) = axis(p[1], self.grid.rows);
        let columns = self.grid.columns as usize;
        [
            (y0 * columns + x0, (1.0 - tx) * (1.0 - ty)),
            (y0 * columns + x1, tx * (1.0 - ty)),
            (y1 * columns + x0, (1.0 - tx) * ty),
            (y1 * columns + x1, tx * ty),
        ]
    }

    fn displacement_at(&self, p: [f64; 2]) -> [f64; 2] {
        let mut out = [0.0; 2];
        for (at, weight) in self.corners(p) {
            let d = self.displacement[at];
            out[0] += weight * f64::from(d[0]);
            out[1] += weight * f64::from(d[1]);
        }
        out
    }

    pub fn is_identity(&self) -> bool {
        self.displacement.iter().all(|d| *d == [0.0; 2])
    }

    pub fn render(
        &self,
        read: impl Fn(usize) -> [f32; 4],
        source: (u32, u32),
        rect: (u32, u32, u32, u32),
        range: &SampleRange,
        linear: Option<&dyn LinearUnit>,
        job: JobContext<'_>,
    ) -> Result<Vec<[f32; 4]>, String> {
        let (sw, sh) = source;
        let (rx, ry, rw, rh) = rect;
        if rw == 0
            || rh == 0
            || u64::from(rx) + u64::from(rw) > u64::from(sw)
            || u64::from(ry) + u64::from(rh) > u64::from(sh)
        {
            return Err(RECT_REFUSAL.into());
        }
        let scale = [
            f64::from(self.dimensions.0) / f64::from(sw),
            f64::from(self.dimensions.1) / f64::from(sh),
        ];
        let count = rw as usize * rh as usize;
        let mut out = reserved_vec(count)?;
        out.resize(count, [0.0_f32; 4]);
        // Below half a 16-bit code the alpha quantizes to transparent at
        // either depth, and dividing a colour sum by it would invent a colour
        // nobody can see (`ops_spatial::box_plane`'s floor). A float layer's
        // floor is 2^-24 (`SampleRange::alpha_floor`).
        let floor = range.alpha_floor();
        // Set by the map for each pixel of a row's batch and read by the writes
        // that follow it: `map_into` calls them in that order, never across a row.
        let untouched = RefCell::new(vec![false; rw as usize]);
        map_into(
            source,
            (rw, rh),
            Kernel::Bicubic,
            |x, y, _| {
                let centre = [f64::from(rx) + x, f64::from(ry) + y];
                let d = self.displacement_at([centre[0] * scale[0], centre[1] * scale[1]]);
                let still = d == [0.0; 2];
                untouched.borrow_mut()[x as usize] = still;
                if still {
                    return Ok(centre);
                }
                // Clamped to the pixel centres, so a point beyond the picture
                // samples the edge pixel itself.
                Ok([
                    (centre[0] + d[0] / scale[0]).clamp(0.5, f64::from(sw) - 0.5),
                    (centre[1] + d[1] / scale[1]).clamp(0.5, f64::from(sh) - 0.5),
                ])
            },
            &read,
            // Premultiplied, as `doc_warp::render_pixels` accumulates; the
            // fifth sum is the weight of the taps that were inside.
            |acc: &mut [f64; 5], p: [f32; 4], weight| {
                let rgb = match linear {
                    Some(transfer) => transfer.linear([p[0], p[1], p[2]]),
                    None => [p[0], p[1], p[2]],
                };
                let alpha = weight * f64::from(p[3]);
                for c in 0..3 {
                    acc[c] += alpha * f64::from(rgb[c]);
                }
                acc[3] += alpha;
                acc[4] += weight;
            },
            |acc| {
                if acc[4] <= 0.0 || acc[3] / acc[4] < floor {
                    return [0.0_f32; 4];
                }
                let rgb = [0, 1, 2].map(|c| range.resampled(c, acc[c] / acc[3]) as f32);
                let rgb = match linear {
                    Some(transfer) => transfer.encoded(rgb),
                    None => rgb,
                };
                [rgb[0], rgb[1], rgb[2], (acc[3] / acc[4]).min(1.0) as f32]
            },
            |i, value| {
                let (x, y) = (i % rw as usize, i / rw as usize);
                out[i] = if untouched.borrow()[x] {
                    read((ry as usize + y) * sw as usize + rx as usize + x)
                } else {
                    value
                };
            },
            job,
        )?;
        Ok(out)
    }

    pub fn render_rgba8(
        &self,
        image: &RgbaImage,
        previous: Option<&RgbaImage>,
        rect: (u32, u32, u32, u32),
    ) -> Result<RgbaImage, String> {
        let (w, h) = image.dimensions();
        let (rx, ry, rw, rh) = if previous.is_some() {
            rect
        } else {
            (0, 0, w, h)
        };
        if rw == 0
            || rh == 0
            || u64::from(rx) + u64::from(rw) > u64::from(w)
            || u64::from(ry) + u64::from(rh) > u64::from(h)
        {
            return Err(RECT_REFUSAL.into());
        }
        let raw = image.as_raw().as_chunks::<4>().0;
        let mut out: Vec<u8> = reserved_vec(raw.len() * 4)?;
        match previous {
            Some(previous) if previous.dimensions() != (w, h) => {
                return Err("liquify previous image must match the image size".into());
            }
            Some(previous) => out.extend_from_slice(previous.as_raw()),
            None => out.resize(raw.len() * 4, 0),
        }
        let unit = |i: usize| raw[i].map(|v| f32::from(v) / 255.0);
        let mut top = ry;
        while top < ry + rh {
            let rows = RENDER_BAND_ROWS.min(ry + rh - top);
            let band = self.render(
                unit,
                (w, h),
                (rx, top, rw, rows),
                &SampleRange::Unit,
                None,
                JobContext::new(&Job::default()),
            )?;
            for (row, samples) in band.chunks_exact(rw as usize).enumerate() {
                let start = ((top as usize + row) * w as usize + rx as usize) * 4;
                for (pixel, sample) in out[start..start + rw as usize * 4]
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(samples)
                {
                    if sample.iter().any(|v| !v.is_finite()) {
                        return Err("filter produced an invalid component".into());
                    }
                    *pixel = sample.map(|v| u8::quantize(v * 255.0));
                }
            }
            top += rows;
        }
        RgbaImage::from_raw(w, h, out).ok_or_else(|| "invalid liquify image dimensions".into())
    }

    pub fn freeze(&self, dimensions: (u32, u32)) -> Result<Vec<u8>, String> {
        let count = dimensions.0 as usize * dimensions.1 as usize;
        let scale = [
            f64::from(self.dimensions.0) / f64::from(dimensions.0),
            f64::from(self.dimensions.1) / f64::from(dimensions.1),
        ];
        let mut out = reserved_vec(count)?;
        for y in 0..dimensions.1 {
            for x in 0..dimensions.0 {
                let p = [
                    (f64::from(x) + 0.5) * scale[0],
                    (f64::from(y) + 0.5) * scale[1],
                ];
                let frozen: f64 = self
                    .corners(p)
                    .iter()
                    .map(|&(at, weight)| weight * f64::from(self.freeze[at]))
                    .sum();
                out.push((frozen * 255.0).round().clamp(0.0, 255.0) as u8);
            }
        }
        Ok(out)
    }
}

impl LiquifyField {
    pub fn work_of(dimensions: (u32, u32), stroke: &LiquifyStroke) -> u64 {
        Grid::of(dimensions).work(stroke)
    }

    /// `displacement_at`, the freeze `freeze` rounds, and a moving tool's new displacement in `dab`, before it
    /// is stored: NaN where the node stays.
    pub fn numbers(
        &self,
        stroke: &LiquifyStroke,
        dab: [f64; 5],
        (i, j): (usize, usize),
        point: [f64; 2],
    ) -> [f64; 5] {
        let [cx, cy, mx, my, weight] = dab;
        let d = self.displacement_at(point);
        let frozen: f64 = self
            .corners(point)
            .iter()
            .map(|&(at, weight)| weight * f64::from(self.freeze[at]))
            .sum();
        let moved = || {
            let cell = f64::from(self.grid.cell);
            let (radius, _) = self.grid.brush(stroke.size);
            let full = 0.9 * stroke.density;
            let u = [(i as f64 + 0.5) * cell - cx, (j as f64 + 0.5) * cell - cy];
            let t = u[0].hypot(u[1]) / radius;
            if t >= 1.0 {
                return None;
            }
            let falloff = if t <= full {
                1.0
            } else {
                let s = (1.0 - t) / (1.0 - full);
                s * s * (3.0 - 2.0 * s)
            };
            let amount = stroke.strength * falloff;
            let at = j * self.grid.columns as usize + i;
            let a = amount * (1.0 - f64::from(self.freeze[at]));
            let e = match stroke.tool {
                LiquifyTool::ForwardWarp => [-a * mx, -a * my],
                LiquifyTool::Pucker => [a * weight * RATE * u[0], a * weight * RATE * u[1]],
                LiquifyTool::Bloat => [-a * weight * RATE * u[0], -a * weight * RATE * u[1]],
                _ => {
                    let theta = a * weight * TWIRL_RADIANS;
                    let (sin, cos) = if stroke.tool == LiquifyTool::TwirlClockwise {
                        (-theta).sin_cos()
                    } else {
                        theta.sin_cos()
                    };
                    [
                        u[0] * cos - u[1] * sin - u[0],
                        u[0] * sin + u[1] * cos - u[1],
                    ]
                }
            };
            if e == [0.0; 2] {
                return None;
            }
            let point = [
                (i as f64 + 0.5) * cell + e[0],
                (j as f64 + 0.5) * cell + e[1],
            ];
            let d = self.displacement_at(point);
            Some([d[0] + e[0], d[1] + e[1]])
        };
        let next = moved().unwrap_or([f64::NAN; 2]);
        [d[0], d[1], frozen, next[0], next[1]]
    }
}
