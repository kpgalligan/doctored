//! `core/src/gray16_import.rs` as it was before `blood/gray16_import.blood`.

use doctored_core::blood::probe_icc;
use doctored_core::gray16_import::GrayInterpretation;
use doctored_core::icc::IccProfile;
use doctored_core::icc_transform::{Curve, PrecisionToneEncoder};

use crate::job_oracle::{reserved_vec, JobContext};

/// Turns `channels`-per-pixel gray samples into straight RGBA16 pixels under
/// `interpretation`. `channels` is 1 (Gray) or 2 (Gray + unassociated alpha);
/// `encoder` is the DOCUMENT profile's forward encoder, which is always
/// sRGB's here and is passed in rather than built so a caller that imports
/// many planes builds its table once.
///
/// The arithmetic, stated so a test can reproduce it without reading code:
///
/// * `GrayProfile(curve)`: `y = curve.eval(g / 65535)` is the LINEAR
///   luminance the file's own curve says that code carries; `c` is that
///   value encoded by sRGB's forward curve (`encoder.rgb([y, y, y])[0]`);
///   the stored code is `round(65535 · c)`, written into R, G and B alike.
/// * `SrgbCodes`: R = G = B = `g`, exactly.
/// * Alpha is the second sample when `channels == 2`, else 65535.
pub fn gray_to_rgba16(
    samples: &[u16],
    channels: u8,
    interpretation: &GrayInterpretation,
    encoder: &PrecisionToneEncoder,
    job: JobContext<'_>,
) -> Result<Vec<[u16; 4]>, String> {
    if channels != 1 && channels != 2 {
        return Err("grayscale import: gray input has one or two samples per pixel".into());
    }
    let stride = usize::from(channels);
    if !samples.len().is_multiple_of(stride) {
        return Err("grayscale import: sample count differs from the declared channels".into());
    }
    let count = samples.len() / stride;
    let mut out = reserved_vec(count)?;
    // The curve is a pure function of ONE u16 code, so it is tabulated once
    // rather than evaluated per pixel: 65536 entries is 128 KiB and turns a
    // 100 MP import from 100 million curve evaluations into 65536.
    let table = match interpretation {
        GrayInterpretation::SrgbCodes => None,
        GrayInterpretation::GrayProfile(curve) => {
            let mut table: Vec<u16> = reserved_vec(65536)?;
            for code in 0..=u16::MAX {
                let encoded = encoded_gray(curve, encoder, f64::from(code) / 65535.0);
                table.push((encoded * 65535.0).round().clamp(0.0, 65535.0) as u16);
            }
            Some(table)
        }
    };
    for i in 0..count {
        job.every(i)?;
        let gray = samples[i * stride];
        let code = match &table {
            None => gray,
            Some(table) => table[usize::from(gray)],
        };
        let alpha = if channels == 2 {
            samples[i * stride + 1]
        } else {
            65535
        };
        out.push([code, code, code, alpha]);
    }
    job.check()?;
    Ok(out)
}

/// THE per-code Gray rule, shared by [`gray_to_rgba16`] and the flat open
/// (`open_profile::gray_to_srgb8`): `x` in [0, 1] is a gray code, `y =
/// curve(x)` the linear luminance the file's own curve says it carries, and
/// the answer is that luminance re-encoded by `encoder` (sRGB's forward
/// curve) as a CONTINUOUS code in [0, 1]. Each caller rounds it to its own
/// depth.
pub fn encoded_gray(curve: &Curve, encoder: &PrecisionToneEncoder, x: f64) -> f64 {
    let y = probe_icc::evaluated(curve, x)[0];
    f64::from(encoder.rgb([y, y, y])[0])
}

/// The document profile every gray import lands in, and the encoder the
/// `GrayProfile` rule re-encodes through. One call so the two can never be a
/// different space.
pub fn srgb_encoder() -> Result<PrecisionToneEncoder, String> {
    let srgb = IccProfile::srgb();
    let model = srgb
        .model()
        .ok_or("grayscale import: the built-in sRGB profile has no matrix/TRC model")?;
    PrecisionToneEncoder::new(model)
}
