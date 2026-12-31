//! The Rust kernel `blood/style_plane_ops.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::job_oracle::JobContext;
use crate::plane_blur_oracle::{downsample_factor, feather_radius, reduced_sigma};

// ------------------------------------------------------------- numerics --

pub fn sigma_for_size(size_px: f32) -> f32 {
    if size_px.is_finite() {
        (size_px / 2.0).max(0.0)
    } else {
        0.0
    }
}

pub fn blur_reach(sigma: f32) -> u32 {
    if sigma.is_nan() || sigma <= 0.0 {
        return 0;
    }
    let f = downsample_factor(sigma);
    if f == 1 {
        feather_radius(sigma).ceil() as u32 + 1
    } else {
        f * (feather_radius(reduced_sigma(sigma, f)).ceil() as u32 + 1 + 2)
    }
}

pub fn spread_split(size: f32, spread: f32) -> (f32, f32) {
    let size = if size.is_finite() { size.max(0.0) } else { 0.0 };
    let spread = if spread.is_finite() {
        spread.clamp(0.0, 1.0)
    } else {
        0.0
    };
    (size * spread, sigma_for_size(size * (1.0 - spread)))
}

pub fn light_offset(angle_deg: f32, distance: f32) -> (i32, i32) {
    if !angle_deg.is_finite() || !distance.is_finite() {
        return (0, 0);
    }
    let a = f64::from(angle_deg).to_radians();
    let d = f64::from(distance);
    let snap = |v: f64| {
        let snapped = (v * 1e6).round() / 1e6;
        snapped
            .round()
            .clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32
    };
    (snap(-d * a.cos()), snap(d * a.sin()))
}

pub fn blur_plane_with_job(
    plane: &mut [u8],
    w: u32,
    h: u32,
    sigma: f32,
    job: JobContext<'_>,
) -> Result<(), String> {
    crate::plane_blur_oracle::bytes_with_job(plane, w, h, sigma, job)
}

pub fn dilate_plane_with_job(
    plane: &mut [u8],
    w: u32,
    h: u32,
    px: f32,
    job: JobContext<'_>,
) -> Result<(), String> {
    if !px.is_finite() || px <= 0.0 || w == 0 || h == 0 || plane.len() != w as usize * h as usize {
        return Ok(());
    }
    crate::doc_select_oracle::offset_contour(plane, w as usize, h as usize, px, job)
}

pub fn erode_plane_with_job(
    plane: &mut [u8],
    w: u32,
    h: u32,
    px: f32,
    job: JobContext<'_>,
) -> Result<(), String> {
    if !px.is_finite() || px <= 0.0 || w == 0 || h == 0 || plane.len() != w as usize * h as usize {
        return Ok(());
    }
    crate::doc_select_oracle::offset_contour(plane, w as usize, h as usize, -px, job)
}

pub fn shift_plane(plane: &[u8], w: u32, h: u32, dx: i32, dy: i32, fill: u8) -> Vec<u8> {
    let (wi, hi) = (i64::from(w), i64::from(h));
    let mut out = vec![fill; plane.len()];
    if plane.len() != w as usize * h as usize {
        return out;
    }
    for y in 0..hi {
        let sy = y - i64::from(dy);
        if sy < 0 || sy >= hi {
            continue;
        }
        for x in 0..wi {
            let sx = x - i64::from(dx);
            if sx < 0 || sx >= wi {
                continue;
            }
            out[(y * wi + x) as usize] = plane[(sy * wi + sx) as usize];
        }
    }
    out
}

pub fn multiply_planes(a: &mut [u8], b: &[u8]) {
    for (x, &y) in a.iter_mut().zip(b) {
        *x = ((u32::from(*x) * u32::from(y) + 127) / 255) as u8;
    }
}

pub fn subtract_planes(a: &mut [u8], b: &[u8]) {
    for (x, &y) in a.iter_mut().zip(b) {
        *x = x.saturating_sub(y);
    }
}

pub fn invert_plane(a: &mut [u8]) {
    for x in a.iter_mut() {
        *x = 255 - *x;
    }
}

pub fn outside_stroke_band(
    coverage: &[u8],
    w: u32,
    h: u32,
    px: f32,
    job: JobContext<'_>,
) -> Result<Vec<u8>, String> {
    job.check()?;
    let mut grown = coverage.to_vec();
    job.check()?;
    dilate_plane_with_job(&mut grown, w, h, px, job)?;
    job.check()?;
    let inverted: Vec<u8> = coverage.iter().map(|&v| 255 - v).collect();
    job.check()?;
    multiply_planes(&mut grown, &inverted);
    Ok(grown)
}

pub fn inside_stroke_band(
    coverage: &[u8],
    w: u32,
    h: u32,
    px: f32,
    job: JobContext<'_>,
) -> Result<Vec<u8>, String> {
    job.check()?;
    let mut shrunk = coverage.to_vec();
    job.check()?;
    erode_plane_with_job(&mut shrunk, w, h, px, job)?;
    job.check()?;
    let mut band = coverage.to_vec();
    job.check()?;
    subtract_planes(&mut band, &shrunk);
    Ok(band)
}
