//! `core/src/float_io.rs`' charge and samples as they were before `blood/float_io.blood`.

use crate::adjust_white_balance_oracle::mat_vec;
use crate::job_oracle::{reserved_vec, JobContext};
use crate::precision_png_oracle::pixel_count;

pub const FLOAT_RANGE_MAX: f32 = 65504.0;
pub const BOOKKEEPING_BYTES: u64 = 1024 * 1024;
/// The three float interchange containers, and the host-decoded HDR still
/// (open only).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FloatContainer {
    Tiff,
    Exr,
    Radiance,
    HostStill,
}

impl FloatContainer {
    /// The name a refusal or warning calls the container by.
    pub fn name(self) -> &'static str {
        match self {
            Self::Tiff => "float TIFF",
            Self::Exr => "OpenEXR",
            Self::Radiance => "Radiance HDR",
            Self::HostStill => "HDR still",
        }
    }
}

pub fn problem(
    container: FloatContainer,
    category: &str,
    label: &str,
    error: impl std::fmt::Display,
) -> String {
    format!("{} {category} for {label}: {error}", container.name())
}

/// An open's scratch, as `admit_open` summed it.
pub fn open_scratch(
    container: FloatContainer,
    dimensions: (u32, u32),
    seam_scratch: u64,
) -> Result<u64, String> {
    let count = pixel_count(dimensions.0, dimensions.1)?;
    let scratch = seam_scratch
        .checked_add(count as u64 * 16)
        .and_then(|v| v.checked_add(BOOKKEEPING_BYTES))
        .ok_or_else(|| format!("{} working-memory calculation overflow", container.name()))?;
    Ok(scratch)
}

/// What of a decoded source the rows ask.
#[derive(Clone, Debug)]
pub struct Source {
    pub size: (u32, u32),
    pub orientation: u8,
    pub channels: usize,
    pub alpha: Option<bool>,
    pub samples: Vec<f32>,
    pub matrix: Option<[[f64; 3]; 3]>,
}

/// The document's rows and how many samples they bounded, as `document_of` made them.
pub fn rows(source: &Source, job: JobContext<'_>) -> Result<(Vec<[f32; 4]>, u64), String> {
    let Source {
        size: (width, height),
        orientation,
        channels,
        alpha,
        samples,
        matrix,
    } = source.clone();
    let mut clamped = 0;
    let (sw, sh) = (width as usize, height as usize);
    let (upright_w, upright_h) = crate::pixel_orientation_oracle::dimensions(sw, sh, orientation);
    let mut fill_row = |y: u32, row: &mut [[f32; 4]]| -> Result<(), String> {
        let first = y as usize * upright_w;
        for (x, pixel) in row.iter_mut().enumerate() {
            job.every(first + x)?;
            let (sx, sy) =
                crate::pixel_orientation_oracle::source(x, y as usize, sw, sh, orientation);
            let at = (sy * sw + sx) * channels;
            let (rgb, a) = match channels {
                1 => ([samples[at]; 3], 1.0),
                2 => ([samples[at]; 3], samples[at + 1]),
                3 => ([samples[at], samples[at + 1], samples[at + 2]], 1.0),
                _ => (
                    [samples[at], samples[at + 1], samples[at + 2]],
                    samples[at + 3],
                ),
            };
            // Straight alpha is the document's storage: an associated-alpha
            // file divides here, and `α = 0` has no colour to recover, so its
            // RGB is the canonical zero rather than a division by zero.
            let mut rgb = if alpha == Some(true) {
                if a > 0.0 {
                    rgb.map(|v| v / a)
                } else {
                    [0.0; 3]
                }
            } else {
                rgb
            };
            if let Some(matrix) = matrix {
                rgb = mat_vec(matrix, rgb.map(f64::from)).map(|v| v as f32);
            }
            for value in &mut rgb {
                let bounded = value.clamp(-FLOAT_RANGE_MAX, FLOAT_RANGE_MAX);
                if bounded != *value {
                    clamped += 1;
                    *value = bounded;
                }
            }
            *pixel = [rgb[0], rgb[1], rgb[2], a];
        }
        Ok(())
    };
    let mut out = vec![[0.0; 4]; upright_w * upright_h];
    for (y, row) in out.chunks_exact_mut(upright_w).enumerate() {
        fill_row(y as u32, row)?;
    }
    Ok((out, clamped))
}

/// A gray export's samples, `runs` being the document's.
pub fn gray_samples(runs: &[&[[f32; 4]]], job: JobContext<'_>) -> Result<(bool, Vec<f32>), String> {
    let alpha = runs.iter().copied().flatten().any(|pixel| pixel[3] != 1.0);
    let mut flat = Vec::new();
    for (i, pixel) in runs.iter().copied().flatten().enumerate() {
        job.every(i)?;
        flat.push(pixel[0]);
        if alpha {
            flat.push(pixel[3]);
        }
    }
    Ok((alpha, flat))
}

/// An export's samples in its container's form.
pub fn export_samples(
    runs: &[&[[f32; 4]]],
    container: FloatContainer,
    job: JobContext<'_>,
) -> Result<Vec<f32>, String> {
    let count: usize = runs.iter().map(|run| run.len()).sum();
    let per_pixel = if container == FloatContainer::Radiance {
        3
    } else {
        4
    };
    let mut flat = reserved_vec(count * per_pixel)?;
    let mut i = 0;
    for run in runs {
        for pixel in *run {
            job.every(i)?;
            i += 1;
            let [r, g, b, a] = *pixel;
            match container {
                FloatContainer::Tiff | FloatContainer::HostStill => flat.extend_from_slice(pixel),
                // OpenEXR alpha is associated: the writer multiplies.
                FloatContainer::Exr => flat.extend_from_slice(&[r * a, g * a, b * a, a]),
                // RGBE has no alpha and no negative value.
                FloatContainer::Radiance => {
                    flat.extend_from_slice(&[r.max(0.0) * a, g.max(0.0) * a, b.max(0.0) * a]);
                }
            }
        }
    }
    Ok(flat)
}
