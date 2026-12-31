//! The Rust kernel `blood/style_matte.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::job_oracle::JobContext;
use crate::sampling_box_oracle::box_pair;
use crate::style_aa_band_oracle::{aa_band_with_job, has_partial};
use crate::style_plane_ops_oracle::{blur_plane_with_job, dilate_plane_with_job, spread_split};

pub fn law_applies(size: f32, choke: f32) -> bool {
    spread_split(size, choke).1 > 0.0
}

pub fn law_split(size: f32, choke: f32) -> (u32, u32) {
    let size = if size.is_finite() { size.max(0.0) } else { 0.0 };
    let p = if choke.is_finite() {
        choke.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let s = (f64::from(size) + 0.5).floor().max(1.0);
    let snap = |v: f64| (v * 1e6).round() / 1e6;
    let n = (snap(s * f64::from(p)) + 0.5).floor().min(s);
    let w = s - n;
    let w = if w == 1.0 { 2.0 } else { w };
    (n as u32, w as u32)
}

pub fn law_reach(size: f32, choke: f32) -> u32 {
    let (n, w) = law_split(size, choke);
    n.saturating_add(1).saturating_add(w.saturating_sub(1))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LawBand {
    AntiAliased,
    Binarized,
}

pub fn law_matte_with_job(
    u: &[u8],
    w: u32,
    h: u32,
    size: f32,
    spread: f32,
    band: LawBand,
    job: JobContext<'_>,
) -> Result<Vec<f64>, String> {
    let (n, width) = law_split(size, spread);
    job.check()?;
    let grown = if band == LawBand::AntiAliased && has_partial(u) {
        aa_band_with_job(u, w, h, n as f32, job)?.joined()
    } else {
        let mut grown = u.to_vec();
        dilate_plane_with_job(&mut grown, w, h, n as f32, job)?;
        grown
    };
    job.check()?;
    if width > 0 {
        box_pair(
            |i| f64::from(grown[i]) / 255.0,
            w as usize,
            h as usize,
            width,
            job,
        )
    } else {
        Ok(grown.iter().map(|&v| f64::from(v) / 255.0).collect())
    }
}

pub fn law_byte(v: f64) -> u8 {
    (255.0 * v + 0.5).floor().clamp(0.0, 255.0) as u8
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatteRange {
    None,
    Scale,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Matte {
    pub ratio: f32,
    pub range: MatteRange,
    pub gamma: f32,
}

pub const TODAY: Matte = Matte {
    ratio: 0.5,
    range: MatteRange::None,
    gamma: 1.0,
};

pub const OUTER_GLOW: Matte = Matte {
    ratio: 0.4,
    range: MatteRange::Scale,
    gamma: 1.0,
};

impl Matte {
    pub fn split(&self, size: f32, spread: f32) -> (f32, f32) {
        let (dilate, sigma) = spread_split(size, spread);
        (dilate, sigma * (self.ratio / TODAY.ratio))
    }

    pub fn blur_with_job(
        &self,
        plane: &mut [u8],
        w: u32,
        h: u32,
        sigma: f32,
        job: JobContext<'_>,
    ) -> Result<(), String> {
        if self.range == MatteRange::None && self.gamma == 1.0 {
            return blur_plane_with_job(plane, w, h, sigma, job);
        }
        if sigma.is_nan() || sigma <= 0.0 {
            for chunk in plane.chunks_mut(4096) {
                job.check()?;
                for c in chunk {
                    *c = self.code(f32::from(*c) / 255.0);
                }
            }
            return Ok(());
        }
        // One exact, fallible allocation: the plan charges one f32 plane.
        let mut field: Vec<f32> = Vec::new();
        field
            .try_reserve_exact(plane.len())
            .map_err(|_| "could not allocate effect blur field".to_string())?;
        for chunk in plane.chunks(4096) {
            job.check()?;
            field.extend(chunk.iter().map(|&c| f32::from(c) / 255.0));
        }
        crate::plane_blur_oracle::floats(&mut field, w, h, sigma, job)?;
        for (out, values) in plane.chunks_mut(4096).zip(field.chunks(4096)) {
            job.check()?;
            for (c, &v) in out.iter_mut().zip(values) {
                *c = self.code(v);
            }
        }
        Ok(())
    }

    fn map(&self, v: f32) -> f32 {
        let v = match self.range {
            MatteRange::None => v,
            MatteRange::Scale => (v / 0.5).min(1.0),
        };
        if self.gamma == 1.0 {
            v
        } else {
            v.max(0.0).powf(self.gamma)
        }
    }

    fn code(&self, v: f32) -> u8 {
        (255.0 * self.map(v)).round().clamp(0.0, 255.0) as u8
    }
}
