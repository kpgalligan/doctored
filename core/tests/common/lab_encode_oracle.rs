//! The Rust kernel `blood/lab_encode.blood` replaced, kept as its oracle: the core's own code as it stood.

/// Lab white in the document's codes: L\* 100, a\* = b\* = 0. The one home
/// of the matte both ways (`psd_import_lab`'s unmatte, [`matte_white`]).
pub const LAB_WHITE: [u16; 3] = [65535, 32896, 32896];

/// How a Lab file stores its samples (module doc's reading).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabFileEncoding {
    /// A PSD, a PSB, or a layered TIFF's layer block (measured).
    Psd,
    /// A TIFF's PhotometricInterpretation 8 (measured).
    CieLab,
    /// A TIFF's PhotometricInterpretation 9 (declared from the published
    /// spec, not measured against Photoshop).
    IccLab,
}

/// `numerator / denominator` rounded to the nearest code, ties up, clamped
/// to the u16 range.
fn ratio(numerator: u64, denominator: u64) -> u16 {
    ((numerator * 2 + denominator) / (denominator * 2)).min(65535) as u16
}

/// A 16-bit PSD, PSB or layer-block a\*/b\* sample as the document's code
/// (module doc): i = round(v·32768/65535) on Photoshop's 15-bit grid, a\* =
/// (i − 16384)/128, whose ICC v4 code (a\* + 128)·257 is i·257/128, rounded
/// (ties up) and clamped to 65535. The ONE src decode of that sample.
pub fn psd16_ab_code(sample: u16) -> u16 {
    // v·32768/65535 is never a tie (65535 is odd and v·65536 even).
    let i = ratio(u64::from(sample) * 32768, 65535);
    ratio(u64::from(i) * 257, 128)
}

/// The inverse of [`psd16_ab_code`], the ONE src encode of a 16-bit PSD
/// a\*/b\* sample (module doc's writing): i = round(code·128/257), at most
/// 32768, then v = round(i·65535/32768), both ties up (i = 16384, a\* = 0,
/// is 32767.5 → 32768).
pub fn psd16_ab_sample(code: u16) -> u16 {
    let i = ratio(u64::from(code) * 128, 257).min(32768);
    ratio(u64::from(i) * 65535, 32768)
}

/// One document code of `channel` (0 L\*, 1 a\*, 2 b\*) as the sample a
/// `bits`-deep Lab PSD stores (module doc's writing): at 8 bits its nearest
/// byte (P8), at 16 the L\* code unchanged and a\*/b\* through
/// [`psd16_ab_sample`].
pub fn psd_sample(bits: u16, channel: usize, code: u16) -> u16 {
    if bits == 8 {
        return u16::from(crate::selection_similar_oracle::nearest(code));
    }
    if channel == 0 {
        code
    } else {
        psd16_ab_sample(code)
    }
}

/// `code` of `channel` over [`LAB_WHITE`] at `alpha`, linearly in the codes
/// and rounded to the nearest code: (code·α + white·(65535 − α)) / 65535,
/// the flat picture's matte (module doc), which `psd_import_lab`'s unmatte
/// inverts.
pub fn matte_white(channel: usize, code: u16, alpha: u16) -> u16 {
    let a = u64::from(alpha);
    let white = u64::from(LAB_WHITE[channel.min(2)]);
    ratio(u64::from(code) * a + white * (65535 - a), 65535)
}

/// One stored sample of `channel` (0 L\*, 1 a\*, 2 b\*) as the document's
/// ICC v4 u16 code (module doc). `bits` is 8 or 16; an 8-bit `sample` is
/// its byte (0…255) and a signed sample arrives as its unsigned bits.
pub fn storage_code(encoding: LabFileEncoding, bits: u16, channel: usize, sample: u16) -> u16 {
    let lightness = channel == 0;
    if bits == 8 {
        let byte = sample & 0xFF;
        // CIELab's a*/b* byte is an i8: its offset form is the byte XOR 0x80.
        let offset = if encoding == LabFileEncoding::CieLab && !lightness {
            byte ^ 0x80
        } else {
            byte
        };
        return offset * 257;
    }
    let v = u64::from(sample);
    match (encoding, lightness) {
        // L* = 100v/65535: the document's own scale.
        (LabFileEncoding::Psd | LabFileEncoding::CieLab, true) => sample,
        // L* = 100v/65280 → code = v · 65535 / 65280.
        (LabFileEncoding::IccLab, true) => ratio(v * 65535, 65280),
        // The PSD's a* on the 15-bit grid (module doc).
        (LabFileEncoding::Psd, false) => psd16_ab_code(sample),
        // ICCLab: a* = v/256 − 128 → code = (a* + 128) · 257 = v · 257/256.
        (LabFileEncoding::IccLab, false) => ratio(v * 257, 256),
        // a* = i16/256: its offset form is the sample XOR 0x8000, then as ICCLab.
        (LabFileEncoding::CieLab, false) => ratio(u64::from(sample ^ 0x8000) * 257, 256),
    }
}

/// `pixels`' 8-bit CIELab samples, appended to `out` (module doc).
pub fn tiff_samples8(pixels: &[[u16; 4]], alpha: bool, out: &mut Vec<u8>) {
    let byte = crate::selection_similar_oracle::nearest;
    for pixel in pixels {
        out.push(byte(pixel[0]));
        for c in [pixel[1], pixel[2]] {
            out.push((i16::from(byte(c)) - 128) as i8 as u8);
        }
        if alpha {
            out.push(byte(pixel[3]));
        }
    }
}

/// `pixels`' 16-bit CIELab samples, appended to `out` (module doc).
pub fn tiff_samples16(pixels: &[[u16; 4]], alpha: bool, out: &mut Vec<u16>) {
    let signed = |code: u16| {
        let star = 255.0 * f64::from(code) / 65535.0 - 128.0;
        (star * 256.0).round().clamp(-32768.0, 32767.0) as i16 as u16
    };
    for pixel in pixels {
        out.push(pixel[0]);
        out.push(signed(pixel[1]));
        out.push(signed(pixel[2]));
        if alpha {
            out.push(pixel[3]);
        }
    }
}
