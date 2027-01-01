//! The Rust `gray_export` as it was before `blood/gray_export.blood` replaced it, but for what reads a document.

use crate::job_oracle::JobContext;

pub fn refusal(format_name: &str) -> Option<String> {
    let one_channel = matches!(format_name, "png" | "tiff" | "jpeg");
    (!one_channel).then(|| {
        format!(
            "A Grayscale document exports one-channel PNG, TIFF or JPEG with profile \
             document; {} has no one-channel export in Doctored. Choose profile srgb, \
             display-p3 or file to export RGB.",
            format_name
        )
    })
}

/// The 8-bit arms' loop over the pixels of a composite of `N` samples each.
pub fn samples8<const N: usize>(
    pixels: &[[u8; N]],
    alpha: bool,
    job: JobContext<'_>,
) -> Result<Vec<u8>, String> {
    let mut samples = Vec::new();
    for (i, pixel) in pixels.iter().enumerate() {
        job.every(i)?;
        samples.push(pixel[0]);
        if alpha {
            samples.push(pixel[3]);
        }
    }
    Ok(samples)
}

/// `gray16_samples`' loop over a run.
pub fn samples16(run: &[[u16; 4]], alpha: bool) -> Vec<u16> {
    let mut samples = Vec::new();
    for pixel in run {
        samples.push(pixel[0]);
        if alpha {
            samples.push(pixel[3]);
        }
    }
    samples
}
