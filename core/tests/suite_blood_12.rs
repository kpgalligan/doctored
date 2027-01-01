//! Phase 4b's tests: the codec crate against the libraries it wraps, and the core's pixel buffers against the `image` crate's (`blood_*`).
#![allow(clippy::duplicate_mod)]

#[path = "common/blocks_left.rs"]
mod blocks_left;

#[path = "common/cmyk_jpeg_builder.rs"]
mod cmyk_jpeg_builder;
#[path = "common/inflate_oracle.rs"]
mod inflate_oracle;
#[allow(dead_code)]
#[path = "common/random_bits.rs"]
mod random_bits;

#[allow(dead_code)]
#[path = "common/tiff_forms.rs"]
mod tiff_forms;
#[allow(dead_code)]
#[path = "common/tiff_inputs.rs"]
mod tiff_inputs;

#[path = "blood_codec_tiff.rs"]
mod blood_codec_tiff;
#[path = "blood_codecs.rs"]
mod blood_codecs;
#[path = "blood_pixels.rs"]
mod blood_pixels;
