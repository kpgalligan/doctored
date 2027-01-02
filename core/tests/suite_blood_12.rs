//! Phase 4b's tests: the codec crate against the libraries it wraps, and the core's pixel buffers against the `image` crate's (`blood_*`).
#![allow(clippy::duplicate_mod)]

#[path = "common/blocks_left.rs"]
mod blocks_left;

#[path = "common/cmyk_jpeg_builder.rs"]
mod cmyk_jpeg_builder;
#[path = "common/dr_image_oracle.rs"]
mod dr_image_oracle;
#[path = "common/exr_builder.rs"]
mod exr_builder;
#[path = "common/exr_float_oracle.rs"]
mod exr_float_oracle;
#[path = "common/exr_forms.rs"]
mod exr_forms;
#[path = "common/inflate_oracle.rs"]
mod inflate_oracle;
#[allow(dead_code)]
#[path = "common/job_oracle.rs"]
mod job_oracle;
#[allow(dead_code)]
#[path = "common/png_forms.rs"]
mod png_forms;
#[path = "common/png_rows8_decode_oracle.rs"]
mod png_rows8_decode_oracle;
#[allow(dead_code)]
#[path = "common/png_rows8_read_oracle.rs"]
mod png_rows8_read_oracle;
#[path = "common/radiance_hdr_oracle.rs"]
mod radiance_hdr_oracle;
#[allow(dead_code)]
#[path = "common/random_bits.rs"]
mod random_bits;

#[allow(dead_code)]
#[path = "common/tiff_forms.rs"]
mod tiff_forms;
#[allow(dead_code)]
#[path = "common/tiff_inputs.rs"]
mod tiff_inputs;
#[allow(dead_code)]
#[path = "common/writing_sink.rs"]
mod writing_sink;

#[path = "blood_codec_float.rs"]
mod blood_codec_float;
#[path = "blood_codec_picture.rs"]
mod blood_codec_picture;
#[path = "blood_codec_png.rs"]
mod blood_codec_png;
#[path = "blood_codec_tiff.rs"]
mod blood_codec_tiff;
#[path = "blood_codec_tiff_write.rs"]
mod blood_codec_tiff_write;
#[path = "blood_codecs.rs"]
mod blood_codecs;
#[path = "blood_pixels.rs"]
mod blood_pixels;
#[path = "blood_png_rows8.rs"]
mod blood_png_rows8;
