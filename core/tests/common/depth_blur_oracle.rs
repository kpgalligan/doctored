//! The Rust kernel `blood/depth_blur.blood` replaced, kept as its oracle: the core's own code as it stood, but for its JSON and its plan. The document's display encoding, which is Rust still, is the caller's.

use crate::adjust_color_oracle::Vibrance;
use crate::edge_refine_oracle::{refine, EdgeRefine, AREA_INCLUDE};
use crate::filter_kernels_oracle::SampleRange;
use crate::job_oracle::{reserved_vec, JobContext};
use crate::ops_spatial_oracle::{grain_plane, SpatialKernel};
use crate::sampling_develop_filter_oracle::DevelopFilter;
use crate::sampling_disc_oracle::{disc_plane, DiscWeight};
use crate::sampling_radial_oracle::sample_exact;
use crate::style_composite_oracle::mix_premultiplied_planes;
use crate::thumbnail_reduce_oracle::box_reduced;

/// `display_encoding::DisplayEncoding`'s calls.
pub trait DisplayEncoding {
    fn encode(&self, linear: [f32; 4]) -> [f32; 4];
    fn decode(&self, code: [f32; 4]) -> [f32; 4];
    fn scaled(&self, rgb: [f32; 3], op: &dyn Fn([f32; 3]) -> [f32; 3]) -> [f32; 3];
    fn decode_changed(&self, linear: [f32; 4], code: [f32; 4], result: [f32; 4]) -> [f32; 4];
}

pub const FIELD_MAX_PIXELS: u64 = 1 << 22;

const HAZE_MAX: f64 = 0.6;

const MIN_SIDE_SPAN: f64 = 0.1;

const DEPTH_GRAIN_SEED: u64 = 0x5EED_DE97;

const RADIUS_DIVISOR: f64 = 40.0;

pub struct DepthPlane {
    pub width: u32,
    pub height: u32,
    pub nearness: Vec<f32>,
    pub subject: Option<Vec<u8>>,
    pub frame: [u32; 4],
}

pub struct DepthBlur {
    pub focal_distance: f64,
    pub focal_range: f64,
    pub blur_strength: f64,
    pub haze: f64,
    pub warmth: f64,
    pub brightness: f64,
    pub saturation: f64,
    pub grain: f64,
    pub focus_subject: bool,
    pub focal_point: Option<[f64; 2]>,
    pub depth_only: bool,
    pub depth: DepthPlane,
}

struct Field {
    width: usize,
    height: usize,
    nearness: Vec<f32>,
    subject: Option<Vec<f32>>,
}

impl DepthPlane {
    pub fn normalized(mut raw: Vec<f32>) -> Result<Vec<f32>, String> {
        for n in &raw {
            if !n.is_finite() {
                return Err("depth map samples must be finite".into());
            }
        }
        let (min, max) = raw
            .iter()
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), v| {
                (lo.min(*v), hi.max(*v))
            });
        let span = f64::from(max) - f64::from(min);
        if span <= 1e-6 {
            return Err("depth map has no range".into());
        }
        for v in &mut raw {
            *v = ((f64::from(*v) - f64::from(min)) / span) as f32;
        }
        Ok(raw)
    }

    fn at(&self, (u, v): (f64, f64)) -> (f64, f64) {
        let read = |i: usize| {
            [
                self.nearness[i],
                self.subject
                    .as_ref()
                    .map_or(0.0, |s| f32::from(s[i]) / 255.0),
                0.0,
                1.0,
            ]
        };
        let s = sample_exact(
            &read,
            (self.width as usize, self.height as usize),
            (u, v),
            true,
        );
        (s[0], s[1])
    }
}

impl DepthBlur {
    fn blurs(&self) -> bool {
        !self.depth_only && self.blur_strength > 0.0 && self.focal_range < 100.0
    }

    fn grade(&self) -> DevelopFilter {
        DevelopFilter {
            temperature: self.warmth,
            tint: 0.0,
            exposure: self.brightness / 50.0,
            contrast: 0.0,
            highlights: 0.0,
            shadows: 0.0,
            whites: 0.0,
            blacks: 0.0,
            texture: 0.0,
            clarity: 0.0,
            dehaze: 0.0,
            vibrance: 0.0,
            saturation: 2.0 * self.saturation,
        }
    }

    pub fn max_radius(dimensions: (u32, u32)) -> u32 {
        (f64::from(dimensions.0.max(dimensions.1)) / RADIUS_DIVISOR)
            .round()
            .clamp(1.0, 100.0) as u32
    }

    pub fn focus(&self) -> Result<f64, String> {
        let depth = &self.depth;
        if self.focus_subject {
            let subject = depth
                .subject
                .as_ref()
                .ok_or("focus subject needs the depth input's subject mask")?;
            let mut weighted: Vec<(f64, f64)> = reserved_vec(subject.len())?;
            let mut total = 0.0;
            for (n, s) in depth.nearness.iter().zip(subject) {
                if *s > 0 {
                    let w = f64::from(*s) / 255.0;
                    weighted.push((1.0 - f64::from(*n), w));
                    total += w;
                }
            }
            if total <= 0.0 {
                return Err("focus subject found no subject in the depth input".into());
            }
            weighted.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut running = 0.0;
            for (d, w) in &weighted {
                running += w;
                if running >= total / 2.0 {
                    return Ok(*d);
                }
            }
            return Ok(weighted.last().map_or(0.0, |(d, _)| *d));
        }
        if let Some([x, y]) = self.focal_point {
            let [fx, fy, fw, fh] = depth.frame.map(f64::from);
            let u = (x - fx) / fw * f64::from(depth.width);
            let v = (y - fy) / fh * f64::from(depth.height);
            return Ok(1.0 - depth.at((u, v)).0);
        }
        Ok(self.focal_distance / 100.0)
    }

    fn frame_in(&self, dimensions: (u32, u32)) -> Result<[usize; 4], String> {
        let [x, y, w, h] = self.depth.frame;
        if u64::from(x) + u64::from(w) > u64::from(dimensions.0)
            || u64::from(y) + u64::from(h) > u64::from(dimensions.1)
        {
            return Err("depth blur frame lies outside the image".into());
        }
        Ok([x as usize, y as usize, w as usize, h as usize])
    }

    pub fn field_size(fw: usize, fh: usize) -> (usize, usize, usize) {
        let pixels = fw as f64 * fh as f64;
        let k = (pixels / FIELD_MAX_PIXELS as f64).sqrt().ceil().max(1.0) as usize;
        if k < 2 || fw < k || fh < k {
            (1, fw, fh)
        } else {
            (k, fw / k, fh / k)
        }
    }

    fn field(
        &self,
        guide: &impl Fn(usize) -> [f32; 3],
        plane_width: usize,
        frame: [usize; 4],
        job: JobContext<'_>,
    ) -> Result<Field, String> {
        let [fx, fy, fw, fh] = frame;
        let (k, w, h) = Self::field_size(fw, fh);
        let m = w * h;
        let depth = &self.depth;
        let (dw, dh) = (f64::from(depth.width), f64::from(depth.height));
        // The guide over the field: the frame itself, or each channel reduced
        // by `k` through the master box mean.
        let reduced = if k > 1 {
            let mut channels: Vec<Vec<u8>> = Vec::with_capacity(3);
            for c in 0..3 {
                let mut channel: Vec<u8> = reserved_vec(fw * fh)?;
                for y in 0..fh {
                    job.check()?;
                    for x in 0..fw {
                        let v = guide((fy + y) * plane_width + fx + x)[c];
                        channel.push((f64::from(v.clamp(0.0, 1.0)) * 255.0).round() as u8);
                    }
                }
                let (small, sw, sh) =
                    box_reduced(&channel, fw as u32, fh as u32, k as u32, |v| v, job)?
                        .ok_or("depth blur could not reduce its guide")?;
                if (sw as usize, sh as usize) != (w, h) {
                    return Err("depth blur guide size differs from its field".into());
                }
                channels.push(small);
            }
            Some(channels)
        } else {
            None
        };
        let guide_at = |i: usize| -> [f32; 3] {
            match &reduced {
                Some(channels) => std::array::from_fn(|c| f32::from(channels[c][i]) / 255.0),
                None => guide((fy + i / w) * plane_width + fx + i % w),
            }
        };
        let parameters = EdgeRefine {
            radius: ((w.max(h) as f64 / dw.max(dh)).ceil().clamp(4.0, 64.0)) as f32,
            smart: false,
        };
        let mut area: Vec<u8> = reserved_vec(m)?;
        area.resize(m, AREA_INCLUDE);
        let resampled = |subject: bool, job: JobContext<'_>| -> Result<Vec<f32>, String> {
            let mut plane: Vec<f32> = reserved_vec(m)?;
            for j in 0..h {
                job.check()?;
                for i in 0..w {
                    let u = (i as f64 + 0.5) / w as f64 * dw;
                    let v = (j as f64 + 0.5) / h as f64 * dh;
                    let (n, s) = depth.at((u, v));
                    plane.push(if subject { s } else { n } as f32);
                }
            }
            Ok(plane)
        };
        let dimensions = (w as u32, h as u32);
        let stage = job.range(0.0, 0.5);
        let coarse = resampled(false, stage)?;
        let nearness = refine(
            guide_at,
            &coarse,
            Some(&area),
            dimensions,
            parameters,
            stage,
        )?;
        drop(coarse);
        let subject = match depth.subject {
            Some(_) => {
                let stage = job.range(0.5, 1.0);
                let coarse = resampled(true, stage)?;
                Some(refine(
                    guide_at,
                    &coarse,
                    Some(&area),
                    dimensions,
                    parameters,
                    stage,
                )?)
            }
            None => None,
        };
        Ok(Field {
            width: w,
            height: h,
            nearness,
            subject,
        })
    }

    pub fn plane_in(
        &self,
        read: impl Fn(usize) -> [f32; 4],
        dimensions: (u32, u32),
        range: &SampleRange,
        encoding: Option<&dyn DisplayEncoding>,
        job: JobContext<'_>,
    ) -> Result<Vec<[f32; 4]>, String> {
        let frame = self.frame_in(dimensions)?;
        let extended = matches!(range, SampleRange::Extended { .. });
        let encoding = match (extended, encoding) {
            (true, None) => return Err("depth blur at 32 bits needs the display encoding".into()),
            (true, Some(e)) => Some(e),
            (false, _) => None,
        };
        let focus = self.focus()?;
        let (w, h) = (dimensions.0 as usize, dimensions.1 as usize);
        let n = w * h;
        let guide = |i: usize| -> [f32; 3] {
            let p = read(i);
            let rgb = match encoding {
                Some(e) => {
                    let code = e.encode([
                        p[0].clamp(0.0, 1.0),
                        p[1].clamp(0.0, 1.0),
                        p[2].clamp(0.0, 1.0),
                        p[3],
                    ]);
                    [code[0], code[1], code[2]]
                }
                None => [p[0], p[1], p[2]],
            };
            rgb.map(|v| v.clamp(0.0, 1.0) * p[3].clamp(0.0, 1.0))
        };
        let field = self.field(&guide, w, frame, job.range(0.0, 0.3))?;
        let [fx, fy, fw, fh] = frame;
        let (scale_x, scale_y) = (
            field.width as f64 / fw as f64,
            field.height as f64 / fh as f64,
        );
        // `(D, subject)` at plane pixel (x, y), None outside the frame.
        let depth_at = |x: usize, y: usize| -> Option<(f64, f64)> {
            if x < fx || y < fy || x >= fx + fw || y >= fy + fh {
                return None;
            }
            let read = |i: usize| {
                [
                    field.nearness[i],
                    field.subject.as_ref().map_or(0.0, |s| s[i]),
                    0.0,
                    1.0,
                ]
            };
            let q = (
                (x - fx) as f64 * scale_x + 0.5 * scale_x,
                (y - fy) as f64 * scale_y + 0.5 * scale_y,
            );
            let s = sample_exact(&read, (field.width, field.height), q, true);
            Some((1.0 - s[0].clamp(0.0, 1.0), s[1].clamp(0.0, 1.0)))
        };
        let strength = Self::max_radius(dimensions) as f64 * self.blur_strength / 100.0;
        let band = self.focal_range / 100.0;
        // ρ for a pixel at depth `d` and field subject `subject` (THE RADIUS).
        let rho = |d: f64, subject: f64| -> f64 {
            if band >= 1.0 {
                return 0.0;
            }
            let side = if d >= focus { 1.0 - focus } else { focus };
            let t = ((d - focus).abs() / side.max(MIN_SIDE_SPAN)).min(1.0);
            strength * ((t - band) / (1.0 - band)).clamp(0.0, 1.0) * (1.0 - subject)
        };
        let radius = |x: usize, y: usize| -> f64 { depth_at(x, y).map_or(0.0, |(d, s)| rho(d, s)) };
        let stage = job.range(0.3, 0.8);
        let mut out: Vec<[f32; 4]> = if self.depth_only {
            let mut out = reserved_vec(n)?;
            for i in 0..n {
                stage.every(i)?;
                let source = read(i);
                out.push(match depth_at(i % w, i / w) {
                    None => source,
                    Some((d, _)) => {
                        let g = (1.0 - d) as f32;
                        let grey = [g, g, g, source[3]];
                        match encoding {
                            Some(e) => e.decode(grey),
                            None => grey,
                        }
                    }
                });
            }
            return Ok(out);
        } else if self.blurs() {
            // A held pixel weighs `1 − subject` in its neighbours' discs, so the
            // subject stays out of the blur around it (THE ORDER).
            let held = |i: usize| -> f64 { depth_at(i % w, i / w).map_or(1.0, |(_, s)| 1.0 - s) };
            let weight = match field.subject {
                Some(_) => DiscWeight::Held(&held),
                None => DiscWeight::Even,
            };
            let disc = disc_plane(
                &read,
                dimensions,
                radius,
                Self::max_radius(dimensions),
                weight,
                range.alpha_floor(),
                stage,
            )?;
            // Box Blur's straight combine, through the one implementation,
            // then the soft-edge mix back toward the pixel's own sample by its
            // subject (THE ORDER), through the one premultiplied mix.
            let combine = SpatialKernel::Mean;
            let mut disc = disc;
            for (i, sample) in disc.iter_mut().enumerate() {
                stage.every(i)?;
                let own = read(i);
                *sample = match depth_at(i % w, i / w) {
                    Some((d, s)) if rho(d, s) > 0.0 => {
                        let blurred = combine.combine_in(own, *sample, range);
                        if s > 0.0 {
                            mix_premultiplied_planes(blurred, own, s as f32, !extended)
                        } else {
                            blurred
                        }
                    }
                    _ => own,
                };
            }
            disc
        } else {
            let mut out = reserved_vec(n)?;
            for i in 0..n {
                stage.every(i)?;
                out.push(read(i));
            }
            out
        };
        let grade = self.grade();
        let front = if extended {
            Some(grade.linear_front()?)
        } else {
            None
        };
        let back = if extended { grade.finish_op()? } else { None };
        let haze = self.haze / 100.0 * HAZE_MAX;
        for y in 0..h {
            job.check()?;
            for x in 0..w {
                let p = &mut out[y * w + x];
                if p[3] <= 0.0 {
                    continue;
                }
                if haze > 0.0 {
                    if let Some((d, _)) = depth_at(x, y) {
                        let t = haze * d;
                        for c in p.iter_mut().take(3) {
                            *c = (f64::from(*c) + t * (1.0 - f64::from(*c))) as f32;
                        }
                    }
                }
                if let Some(front) = &front {
                    let rgb = front.apply([p[0], p[1], p[2]]);
                    *p = [rgb[0], rgb[1], rgb[2], p[3]];
                }
                if let (Some(op), Some(e)) = (&back, encoding) {
                    let rgb = e.scaled([p[0], p[1], p[2]], &|c| Vibrance::apply(op, c));
                    *p = [rgb[0], rgb[1], rgb[2], p[3]];
                }
            }
        }
        if !extended && !grade.identity() {
            let toned = grade.plane_in(|i| out[i], dimensions, range, job.range(0.8, 0.9))?;
            out = toned;
        }
        if self.grain > 0.0 {
            let kernel = SpatialKernel::AddGrain { amount: self.grain };
            let grain = grain_plane(dimensions, 1.0, 50.0, DEPTH_GRAIN_SEED, job.range(0.9, 1.0))?;
            for (p, g) in out.iter_mut().zip(&grain) {
                *p = match encoding {
                    Some(e) => {
                        let code = e.encode(*p);
                        e.decode_changed(*p, code, kernel.combine_in(code, *g, range))
                    }
                    None => kernel.combine_in(*p, *g, range),
                };
            }
        }
        Ok(out)
    }
}

/// `plane_in`'s `depth_at` on its own: `field` is the nearness and the subject, of `size`.
pub fn depth_at(
    field: (&[f32], &[f32]),
    size: [usize; 2],
    [fx, fy, fw, fh]: [usize; 4],
    (x, y): (usize, usize),
) -> Option<(f64, f64)> {
    let (scale_x, scale_y) = (size[0] as f64 / fw as f64, size[1] as f64 / fh as f64);
    if x < fx || y < fy || x >= fx + fw || y >= fy + fh {
        return None;
    }
    let read = |i: usize| [field.0[i], field.1.get(i).copied().unwrap_or(0.0), 0.0, 1.0];
    let q = (
        (x - fx) as f64 * scale_x + 0.5 * scale_x,
        (y - fy) as f64 * scale_y + 0.5 * scale_y,
    );
    let s = sample_exact(&read, (size[0], size[1]), q, true);
    Some((1.0 - s[0].clamp(0.0, 1.0), s[1].clamp(0.0, 1.0)))
}

/// `plane_in`'s `rho` on its own: `radius` is the focus, Focal Range, Blur Strength and the largest radius.
pub fn rho(radius: (f64, f64, f64, u32), d: f64, subject: f64) -> f64 {
    let (focus, focal_range, blur_strength, reach) = radius;
    let strength = reach as f64 * blur_strength / 100.0;
    let band = focal_range / 100.0;
    if band >= 1.0 {
        return 0.0;
    }
    let side = if d >= focus { 1.0 - focus } else { focus };
    let t = ((d - focus).abs() / side.max(MIN_SIDE_SPAN)).min(1.0);
    strength * ((t - band) / (1.0 - band)).clamp(0.0, 1.0) * (1.0 - subject)
}
