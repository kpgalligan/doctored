//! The Rust kernel `blood/style_aa_band.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::doc_select_oracle::signed_distance_from_membership;
use crate::job_oracle::JobContext;
use crate::style_plane_ops_oracle::dilate_plane_with_job;

pub struct AaBand {
    pub full: Vec<u8>,
    pub partial: Vec<u8>,
}

impl AaBand {
    pub fn joined(&self) -> Vec<u8> {
        self.full
            .iter()
            .zip(&self.partial)
            .map(|(&a, &b)| a.max(b))
            .collect()
    }
}

pub fn is_partial(v: u8) -> bool {
    (1..=254).contains(&v)
}

pub fn has_partial(u: &[u8]) -> bool {
    u.iter().any(|&v| is_partial(v))
}

pub const SHELL_MARGIN: f64 = 1e-4;

pub fn aa_band_with_job(
    u: &[u8],
    w: u32,
    h: u32,
    n: f32,
    job: JobContext<'_>,
) -> Result<AaBand, String> {
    let (wu, hu) = (w as usize, h as usize);
    let len = wu * hu;
    if u.len() != len {
        return Err("internal error: anti-aliased band plane size".into());
    }
    let n = if n.is_finite() { n.max(0.0) } else { 0.0 };
    job.check()?;
    let mut full = vec![0u8; len];
    for (i, (f, &v)) in full.iter_mut().zip(u).enumerate() {
        job.every(i)?;
        if v == 255 {
            *f = 255;
        }
    }
    dilate_plane_with_job(&mut full, w, h, n, job)?;
    let mut partial = vec![0u8; len];
    if !has_partial(u) {
        return Ok(AaBand { full, partial });
    }
    let s = signed_distance_from_membership(wu, hu, |i| is_partial(u[i]), job)?;
    let nn = f64::from(n);
    let offsets = offsets_within(nn + 1.0);
    for i in 0..len {
        job.every(i)?;
        let d_part = if is_partial(u[i]) {
            0.0
        } else {
            0.5 - f64::from(s[i])
        };
        if d_part <= nn - 1.0 - SHELL_MARGIN {
            partial[i] = 255;
            continue;
        }
        if d_part >= nn + 1.0 + SHELL_MARGIN || full[i] == 255 {
            continue;
        }
        let (x, y) = ((i % wu) as i64, (i / wu) as i64);
        let first = offsets.partition_point(|o| o.2 < d_part - SHELL_MARGIN);
        let mut best = f64::INFINITY;
        for &(dx, dy, length) in &offsets[first..] {
            if length >= (nn + 1.0).min(best + 1.0) {
                break;
            }
            let (qx, qy) = (x + i64::from(dx), y + i64::from(dy));
            if qx < 0 || qy < 0 || qx >= wu as i64 || qy >= hu as i64 {
                continue;
            }
            let uq = u[qy as usize * wu + qx as usize];
            if is_partial(uq) {
                best = best.min(length - f64::from(uq) / 255.0);
            }
        }
        let b = (nn - best).clamp(0.0, 1.0);
        partial[i] = (255.0 * b).round() as u8;
    }
    Ok(AaBand { full, partial })
}

pub fn offsets_within(reach: f64) -> Vec<(i32, i32, f64)> {
    let r = reach.floor() as i32;
    let mut out = Vec::new();
    for dy in -r..=r {
        for dx in -r..=r {
            let length = f64::from(dx).hypot(f64::from(dy));
            if length < reach {
                out.push((dx, dy, length));
            }
        }
    }
    out.sort_by(|a, b| a.2.total_cmp(&b.2));
    out
}
