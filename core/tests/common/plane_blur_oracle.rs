//! The Rust kernel `blood/plane_blur.blood` replaced, kept as its oracle: the core's own code as it stood, with the numbers of `style_plane_ops`.

use crate::gaussian_plane_oracle::{self, Scalar};
use crate::job_oracle::JobContext;

trait Sample: Scalar {
    fn resize(
        source: &[Self],
        from: (u32, u32),
        to: (u32, u32),
        job: JobContext<'_>,
    ) -> Result<Vec<Self>, String>;
}
impl Sample for u8 {
    fn resize(
        source: &[Self],
        from: (u32, u32),
        to: (u32, u32),
        job: JobContext<'_>,
    ) -> Result<Vec<Self>, String> {
        job.check()?;
        let image = image::ImageBuffer::<image::Luma<u8>, _>::from_raw(from.0, from.1, source)
            .ok_or("invalid scalar blur source")?;
        let result =
            image::imageops::resize(&image, to.0, to.1, image::imageops::FilterType::Triangle)
                .into_raw();
        job.check()?;
        Ok(result)
    }
}
impl Sample for f32 {
    fn resize(
        source: &[Self],
        from: (u32, u32),
        to: (u32, u32),
        job: JobContext<'_>,
    ) -> Result<Vec<Self>, String> {
        Ok(
            crate::sampling_oracle::resize_fields::<1>(source.as_chunks::<1>().0, from, to, job)?
                .into_flattened(),
        )
    }
}
fn blur<T: Sample>(
    plane: &mut [T],
    w: u32,
    h: u32,
    sigma: f32,
    job: JobContext<'_>,
) -> Result<(), String> {
    job.check()?;
    if sigma.is_nan() || sigma <= 0.0 || w == 0 || h == 0 || plane.len() != w as usize * h as usize
    {
        return Ok(());
    }
    let factor = downsample_factor(sigma);
    if factor == 1 {
        return gaussian_plane_oracle::feather(plane, w, h, feather_radius(sigma), job);
    }
    let we = w.div_ceil(factor) * factor;
    let he = h.div_ceil(factor) * factor;
    let mut extended = vec![T::from_filtered(0.0); we as usize * he as usize];
    for y in 0..h as usize {
        job.check()?;
        for start in (0..w as usize).step_by(4096) {
            job.check()?;
            let end = (start + 4096).min(w as usize);
            extended[y * we as usize + start..y * we as usize + end]
                .copy_from_slice(&plane[y * w as usize + start..y * w as usize + end]);
        }
    }
    let (rw, rh) = (we / factor, he / factor);
    let mut reduced = T::resize(&extended, (we, he), (rw, rh), job)?;
    gaussian_plane_oracle::feather(
        &mut reduced,
        rw,
        rh,
        feather_radius(reduced_sigma(sigma, factor)),
        job,
    )?;
    let back = T::resize(&reduced, (rw, rh), (we, he), job)?;
    for y in 0..h as usize {
        job.check()?;
        for start in (0..w as usize).step_by(4096) {
            job.check()?;
            let end = (start + 4096).min(w as usize);
            plane[y * w as usize + start..y * w as usize + end]
                .copy_from_slice(&back[y * we as usize + start..y * we as usize + end]);
        }
    }
    job.check()
}
pub fn bytes_with_job(
    plane: &mut [u8],
    w: u32,
    h: u32,
    sigma: f32,
    job: JobContext<'_>,
) -> Result<(), String> {
    blur(plane, w, h, sigma, job)
}
pub fn floats(
    plane: &mut [f32],
    w: u32,
    h: u32,
    sigma: f32,
    job: JobContext<'_>,
) -> Result<(), String> {
    blur(plane, w, h, sigma, job)
}

pub fn feather_radius(sigma: f32) -> f32 {
    ((sigma - 0.8) / 0.3 + 1.0).max(0.5)
}

pub fn downsample_factor(sigma: f32) -> u32 {
    if sigma.is_nan() || sigma <= 3.0 {
        1
    } else if sigma <= 6.0 {
        2
    } else if sigma <= 12.0 {
        4
    } else {
        8
    }
}

pub fn reduced_sigma(sigma: f32, f: u32) -> f32 {
    let f = f as f32;
    (sigma * sigma - f * f / 3.0).max(0.0).sqrt() / f
}
