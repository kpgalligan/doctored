//! The Rust loops `blood/ops_photographic.blood` replaced, kept as its oracle: the core's own code as it stood, but for the plans.

use doctored_core::pixels::RgbaImage;

use crate::filter_kernels_oracle::{evaluated, FilterKind, SampleRange};
use crate::filter_neighborhood_oracle::{neighborhood_plane_in, Neighborhood};
use crate::job_oracle::{reserved_vec, JobContext};
use crate::sampling_oracle::Unorm;

static UNIT: [f32; 256] = {
    let mut table = [0.0; 256];
    let mut v = 0;
    while v < 256 {
        table[v] = v as f32 / 255.0;
        v += 1;
    }
    table
};

pub fn apply(
    img: &RgbaImage,
    neighborhood: Neighborhood,
    kind: FilterKind,
    job: JobContext<'_>,
) -> Result<Option<RgbaImage>, String> {
    let (width, height) = img.dimensions();
    // Refuse an over-budget kernel BEFORE any pixel allocation. The plane pass
    // charges the same ceiling, but only after this function has already filled
    // a 16 bytes/px float plane — at the 100 MP image ceiling that is 1.6 GB
    // written and thrown away to learn the radius was never admissible. The
    // ceiling is `destructive_work_cap(job)`: none under a job control.
    let source = img.as_raw().as_chunks::<4>().0;
    let unit = |pixel: &[u8; 4]| pixel.map(|v| UNIT[usize::from(v)]);
    let plane = neighborhood_plane_in(
        neighborhood,
        (width, height),
        &SampleRange::Unit,
        |index| unit(&source[index]),
        job,
    )?;
    let mut out: Vec<u8> = reserved_vec(source.len() * 4)?;
    for (index, pixel) in source.iter().enumerate() {
        let value = evaluated(kind, unit(pixel), plane[index]);
        if value.iter().any(|v| !v.is_finite()) {
            return Err("filter produced an invalid component".into());
        }
        out.extend_from_slice(&value.map(|v| u8::quantize(v * 255.0)));
    }
    RgbaImage::from_raw(width, height, out)
        .map(Some)
        .ok_or_else(|| "invalid filtered image dimensions".into())
}

fn gaussian_radius(sigma: f64) -> Result<Neighborhood, String> {
    if !sigma.is_finite() || !(0.0..=64.0).contains(&sigma) {
        return Err("filter radius must be a finite number of pixels in [0,64]".into());
    }
    Ok(Neighborhood::Gaussian { sigma })
}

pub fn unsharp_mask_runs<'a, T: Unorm + 'a>(
    runs: impl Iterator<Item = &'a [[T; 4]]>,
    count: usize,
    dimensions: (u32, u32),
    sigma: f64,
    amount: f64,
    threshold: f64,
    job: JobContext<'_>,
) -> Result<Option<Vec<[T; 4]>>, String> {
    let neighborhood = gaussian_radius(sigma)?;
    if !amount.is_finite()
        || !(0.0..=5.0).contains(&amount)
        || !threshold.is_finite()
        || !(0.0..=1.0).contains(&threshold)
    {
        return Err(
            "unsharp mask amount must be in [0,5] and threshold in [0,1] normalized units".into(),
        );
    }
    if sigma == 0.0 || amount == 0.0 {
        return Ok(None);
    }
    let (width, height) = dimensions;
    if count != (width as usize).saturating_mul(height as usize) {
        return Err("unsharp mask sample count differs from the dimensions".into());
    }
    // Refuse an over-budget kernel BEFORE any pixel allocation, exactly as
    // `apply` does: the plane pass charges the same ceiling, but only after a
    // 16 bytes/px float plane has already been filled and thrown away. The
    // ceiling is `destructive_work_cap(job)`: none under a job control.
    let kind = FilterKind::UnsharpMask { amount, threshold };
    let mut straight: Vec<[f32; 4]> = reserved_vec(count)?;
    for run in runs {
        for pixel in run {
            straight.push(pixel.map(|v| v.raw() / T::MAX));
        }
    }
    let plane = {
        let input: &[[f32; 4]] = &straight;
        neighborhood_plane_in(
            neighborhood,
            dimensions,
            &SampleRange::Unit,
            |index| input[index],
            job,
        )?
    };
    let mut out: Vec<[T; 4]> = reserved_vec(count)?;
    for (index, sample) in straight.iter().enumerate() {
        let value = evaluated(kind, *sample, plane[index]);
        if value.iter().any(|v| !v.is_finite()) {
            return Err("filter produced an invalid component".into());
        }
        out.push(value.map(|v| T::quantize(v * T::MAX)));
    }
    Ok(Some(out))
}
