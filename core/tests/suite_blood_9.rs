//! The Blood port's own tests of the colour modes' flat files, float interchange, a host's pixels and the modes' clipboard streams,
//! Phase 4.17a: ported code against the Rust it replaced (`blood_*`), as one binary.
#![allow(clippy::duplicate_mod)]

mod common;

#[allow(dead_code)]
#[path = "common/adjust_math_oracle.rs"]
mod adjust_math_oracle;
#[allow(dead_code)]
#[path = "common/adjust_white_balance_oracle.rs"]
mod adjust_white_balance_oracle;
#[allow(dead_code)]
#[path = "common/bitmap_codec_oracle.rs"]
mod bitmap_codec_oracle;
#[allow(dead_code)]
#[path = "common/bitmap_io_oracle.rs"]
mod bitmap_io_oracle;
#[allow(dead_code)]
#[path = "common/bitmap_method_oracle.rs"]
mod bitmap_method_oracle;
#[allow(dead_code)]
#[path = "common/blend_oracle.rs"]
mod blend_oracle;
#[allow(dead_code)]
#[path = "common/cmyk_clipboard_codec_oracle.rs"]
mod cmyk_clipboard_codec_oracle;
#[allow(dead_code)]
#[path = "common/cmyk_composite_oracle.rs"]
mod cmyk_composite_oracle;
#[path = "common/cmyk_fixture.rs"]
mod cmyk_fixture;
#[allow(dead_code)]
#[path = "common/cmyk_io_oracle.rs"]
mod cmyk_io_oracle;
#[allow(dead_code)]
#[path = "common/cmyk_jpeg_oracle.rs"]
mod cmyk_jpeg_oracle;
#[allow(dead_code)]
#[path = "common/cmyk_source_oracle.rs"]
mod cmyk_source_oracle;
#[allow(dead_code)]
#[path = "common/cmyk_tiff_read_oracle.rs"]
mod cmyk_tiff_read_oracle;
#[allow(dead_code)]
#[path = "common/duotone_files_oracle.rs"]
mod duotone_files_oracle;
#[allow(dead_code)]
#[path = "common/float_io_oracle.rs"]
mod float_io_oracle;
#[allow(dead_code)]
#[path = "common/gray_clipboard_oracle.rs"]
mod gray_clipboard_oracle;
#[allow(dead_code)]
#[path = "common/gray_fixture.rs"]
mod gray_fixture;
#[allow(dead_code)]
#[path = "common/hdr_transfer_oracle.rs"]
mod hdr_transfer_oracle;
#[allow(dead_code)]
#[path = "common/host_pixels_oracle.rs"]
mod host_pixels_oracle;
#[path = "common/icc_lut_builders.rs"]
mod icc_lut_builders;
#[allow(dead_code)]
#[path = "common/indexed_encode_oracle.rs"]
mod indexed_encode_oracle;
#[allow(dead_code)]
#[path = "common/indexed_export_oracle.rs"]
mod indexed_export_oracle;
#[allow(dead_code)]
#[path = "common/indexed_io_oracle.rs"]
mod indexed_io_oracle;
#[allow(dead_code)]
#[path = "common/indexed_tiff_oracle.rs"]
mod indexed_tiff_oracle;
#[allow(dead_code)]
#[path = "common/job_oracle.rs"]
mod job_oracle;
#[allow(dead_code)]
#[path = "common/lab_clipboard_oracle.rs"]
mod lab_clipboard_oracle;
#[allow(dead_code)]
#[path = "common/lab_encode_oracle.rs"]
mod lab_encode_oracle;
#[allow(dead_code)]
#[path = "common/lab_tiff_read_oracle.rs"]
mod lab_tiff_read_oracle;
#[allow(dead_code)]
#[path = "common/pixel_orientation_oracle.rs"]
mod pixel_orientation_oracle;
#[allow(dead_code)]
#[path = "common/precision_clipboard_codec_oracle.rs"]
mod precision_clipboard_codec_oracle;
#[allow(dead_code)]
#[path = "common/precision_png_oracle.rs"]
mod precision_png_oracle;
#[allow(dead_code)]
#[path = "common/random_bits.rs"]
mod random_bits;
#[allow(dead_code)]
#[path = "common/selection_region_oracle.rs"]
mod selection_region_oracle;
#[allow(dead_code)]
#[path = "common/selection_similar_oracle.rs"]
mod selection_similar_oracle;
#[allow(dead_code)]
#[path = "common/tiff_directory_oracle.rs"]
mod tiff_directory_oracle;
#[allow(dead_code)]
#[path = "common/tiff_inputs.rs"]
mod tiff_inputs;
#[allow(dead_code)]
#[path = "common/unpremultiply_oracle.rs"]
mod unpremultiply_oracle;

#[path = "blood_float_host.rs"]
mod blood_float_host;
#[path = "blood_indexed_files.rs"]
mod blood_indexed_files;
#[path = "blood_mode_clipboards.rs"]
mod blood_mode_clipboards;
#[path = "blood_mode_files.rs"]
mod blood_mode_files;
