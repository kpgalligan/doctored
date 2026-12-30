//! The choice of neighbourhood `blood/filter_kernels.blood` replaced, kept as its oracle: the core's own code as it
//! stood. The rest of that module is in `filter_kernels_oracle.rs`.

use crate::filter_kernels_oracle::SampleRange;
use crate::job_oracle::JobContext;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Neighborhood {
    Gaussian {
        sigma: f64,
    },
    Rank {
        radius: f64,
    },
    Denoise {
        sigma: f64,
        luminance: f64,
        luma: bool,
        chroma: bool,
    },
}

pub fn neighborhood_plane_in(
    neighborhood: Neighborhood,
    dimensions: (u32, u32),
    range: &SampleRange,
    read: impl Fn(usize) -> [f32; 4],
    job: JobContext<'_>,
) -> Result<Vec<[f32; 4]>, String> {
    match neighborhood {
        Neighborhood::Gaussian { sigma } => crate::sampling_gaussian_replaced_oracle::blur_bounded(
            dimensions.0,
            dimensions.1,
            sigma,
            range,
            premultiplied(read),
            job,
        ),
        Neighborhood::Rank { radius } => crate::sampling_rank_oracle::median_band(
            dimensions.0,
            dimensions.1,
            radius,
            0..dimensions.1,
            read,
            job,
        ),
        Neighborhood::Denoise {
            sigma,
            luminance,
            luma,
            chroma,
        } => crate::sampling_denoise_oracle::guided_bounded_in(
            dimensions.0,
            dimensions.1,
            sigma,
            luminance,
            luma,
            chroma,
            range,
            read,
            job,
        ),
    }
}

pub fn premultiplied(read: impl Fn(usize) -> [f32; 4]) -> impl Fn(usize) -> [f32; 4] {
    move |index| {
        let p = read(index);
        [p[0] * p[3], p[1] * p[3], p[2] * p[3], p[3]]
    }
}
