//! OpenEXR and Radiance written through any writer, and their pixels given and taken by any closure, for
//! `core/tests/blood_codec_float.rs`.

use std::io::{Seek, Write};

use crate::blood;
use crate::blood_host::refusable;
use crate::codecs_float::{exr_written, Exr};
use crate::exr_float::{self, Chromaticities};
use crate::radiance_hdr;
use crate::tiff_float::FloatSampleType;

pub fn exr_into(
    out: &mut (impl Write + Seek),
    size: (u32, u32),
    rgba: &[f32],
    samples: FloatSampleType,
    chromaticities: Chromaticities,
) -> Result<(), String> {
    exr_float::encode_into(out, size, rgba, samples, chromaticities)
}

/// An OpenEXR file of the floats `pixels` gives.
pub fn exr_given(
    out: &mut (impl Write + Seek),
    (width, height): (u32, u32),
    pixels: impl Fn(usize, usize, &mut [f32]) + Sync,
) -> Result<i32, String> {
    exr_written(out, pixels, |runs, sink| {
        refusable(|refusal| {
            blood::exr_encode(width, height, false, &[0.25; 8], runs, sink, refusal)
        })
    })
}

/// An OpenEXR file's pixels as `store` is handed them, the caller having made room for `width` × `height`.
pub fn exr_taken(
    bytes: &[u8],
    (width, height): (u32, u32),
    store: impl FnMut(usize, usize, &[[f32; 4]]),
) -> Result<i32, String> {
    Exr::new(bytes).decoded(store, |exr, runs| {
        refusable(|refusal| blood::exr_decode(exr, width, height, b"a file", runs, refusal))
    })
}

/// The codec's own Radiance file.
pub fn radiance_into(
    out: &mut impl Write,
    (width, height): (u32, u32),
    rgb: &[f32],
) -> Result<(), String> {
    radiance_hdr::encode_into(out, width, height, rgb)
}

/// Floats as halves and halves as floats.
pub fn halves_of(samples: &[f32], out: &mut [u16]) {
    blood::halves_of(samples, out);
}

pub fn halves_widened(halves: &[u16], out: &mut [f32]) {
    blood::halves_widened(halves, out);
}
