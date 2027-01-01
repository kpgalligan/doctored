//! The Blood port's own tests from Phase 4.4 on, as `suite_blood_2` (near its size limit) holds those before: ported code
//! against the Rust it replaced (`blood_*`), as one binary.
#![allow(clippy::duplicate_mod)]

#[allow(dead_code)]
#[path = "common/adjust_math_oracle.rs"]
mod adjust_math_oracle;
#[allow(dead_code)]
#[path = "common/blend_oracle.rs"]
mod blend_oracle;
#[allow(dead_code)]
#[path = "common/capture_inputs.rs"]
mod capture_inputs;
#[allow(dead_code)]
#[path = "common/codec_inputs.rs"]
mod codec_inputs;
#[allow(dead_code)]
#[path = "common/doc_perspective_oracle.rs"]
mod doc_perspective_oracle;
#[allow(dead_code)]
#[path = "common/drdc_capacity_oracle.rs"]
mod drdc_capacity_oracle;
#[allow(dead_code)]
#[path = "common/drdc_inputs.rs"]
mod drdc_inputs;
#[allow(dead_code)]
#[path = "common/drdc_oracle.rs"]
mod drdc_oracle;
#[allow(dead_code)]
#[path = "common/drdc_read_oracle.rs"]
mod drdc_read_oracle;
#[allow(dead_code)]
#[path = "common/drdc_reopen_plan_oracle.rs"]
mod drdc_reopen_plan_oracle;
#[allow(dead_code)]
#[path = "common/drdc_save_plan_oracle.rs"]
mod drdc_save_plan_oracle;
#[allow(dead_code)]
#[path = "common/file_info_legacy_oracle.rs"]
mod file_info_legacy_oracle;
#[allow(dead_code)]
#[path = "common/file_info_oracle.rs"]
mod file_info_oracle;
#[allow(dead_code)]
#[path = "common/file_info_replaced_oracle.rs"]
mod file_info_replaced_oracle;
#[allow(dead_code)]
#[path = "common/file_info_write_oracle.rs"]
mod file_info_write_oracle;
#[allow(dead_code)]
#[path = "common/gen_variations_oracle.rs"]
mod gen_variations_oracle;
#[allow(dead_code)]
#[path = "common/gray16_import_oracle.rs"]
mod gray16_import_oracle;
#[allow(dead_code)]
#[path = "common/gray_fixture.rs"]
mod gray_fixture;
#[allow(dead_code)]
#[path = "common/gray_io_oracle.rs"]
mod gray_io_oracle;
#[allow(dead_code)]
#[path = "common/icc_inputs.rs"]
mod icc_inputs;
#[path = "common/icc_lut_builders.rs"]
mod icc_lut_builders;
#[allow(dead_code)]
#[path = "common/job_oracle.rs"]
mod job_oracle;
#[allow(dead_code)]
#[path = "common/kernel_parity.rs"]
mod kernel_parity;
#[allow(dead_code)]
#[path = "common/lab_oracle.rs"]
mod lab_oracle;
#[allow(dead_code)]
#[path = "common/md5_oracle.rs"]
mod md5_oracle;
#[allow(dead_code)]
#[path = "common/metadata_oracle.rs"]
mod metadata_oracle;
#[allow(dead_code)]
#[path = "common/metadata_tiff_oracle.rs"]
mod metadata_tiff_oracle;
#[allow(dead_code)]
#[path = "common/metadata_write_oracle.rs"]
mod metadata_write_oracle;
#[allow(dead_code)]
#[path = "common/metadata_xmp_extended_oracle.rs"]
mod metadata_xmp_extended_oracle;
#[allow(dead_code)]
#[path = "common/metadata_xmp_oracle.rs"]
mod metadata_xmp_oracle;
#[allow(dead_code)]
#[path = "common/metadata_xmp_replaced_oracle.rs"]
mod metadata_xmp_replaced_oracle;
#[allow(dead_code)]
#[path = "common/metadata_xmp_split_oracle.rs"]
mod metadata_xmp_split_oracle;
#[allow(dead_code)]
#[path = "common/native_framing_oracle.rs"]
mod native_framing_oracle;
#[allow(dead_code)]
#[path = "common/native_inputs.rs"]
mod native_inputs;
#[allow(dead_code)]
#[path = "common/native_readers_oracle.rs"]
mod native_readers_oracle;
#[allow(dead_code)]
#[path = "common/native_sources_oracle.rs"]
mod native_sources_oracle;
#[allow(dead_code)]
#[path = "common/native_stream_oracle.rs"]
mod native_stream_oracle;
#[allow(dead_code)]
#[path = "common/native_tables_oracle.rs"]
mod native_tables_oracle;
#[allow(dead_code)]
#[path = "common/pixel_orientation_oracle.rs"]
mod pixel_orientation_oracle;
#[allow(dead_code)]
#[path = "common/precision_clipboard_codec_oracle.rs"]
mod precision_clipboard_codec_oracle;
#[allow(dead_code)]
#[path = "common/precision_codec_oracle.rs"]
mod precision_codec_oracle;
#[allow(dead_code)]
#[path = "common/precision_png_oracle.rs"]
mod precision_png_oracle;
#[allow(dead_code)]
#[path = "common/psd_adjustment_cmyk_oracle.rs"]
mod psd_adjustment_cmyk_oracle;
#[allow(dead_code)]
#[path = "common/psd_adjustment_extra_oracle.rs"]
mod psd_adjustment_extra_oracle;
#[allow(dead_code)]
#[path = "common/psd_adjustment_grdm_oracle.rs"]
mod psd_adjustment_grdm_oracle;
#[allow(dead_code)]
#[path = "common/psd_adjustment_inputs.rs"]
mod psd_adjustment_inputs;
#[allow(dead_code)]
#[path = "common/psd_adjustment_mixr_oracle.rs"]
mod psd_adjustment_mixr_oracle;
#[allow(dead_code)]
#[path = "common/psd_adjustment_oracle.rs"]
mod psd_adjustment_oracle;
#[allow(dead_code)]
#[path = "common/psd_adjustment_readers_oracle.rs"]
mod psd_adjustment_readers_oracle;
#[path = "common/psd_descriptor_fixture.rs"]
mod psd_descriptor_fixture;
#[allow(dead_code)]
#[path = "common/psd_descriptor_oracle.rs"]
mod psd_descriptor_oracle;
#[allow(dead_code)]
#[path = "common/random_bits.rs"]
mod random_bits;
#[allow(dead_code)]
#[path = "common/source_transform_oracle.rs"]
mod source_transform_oracle;
#[allow(dead_code)]
#[path = "common/tiff_encode_oracle.rs"]
mod tiff_encode_oracle;
#[allow(dead_code)]
#[path = "common/tiff_float_oracle.rs"]
mod tiff_float_oracle;
#[allow(dead_code)]
#[path = "common/tiff_inputs.rs"]
mod tiff_inputs;
#[allow(dead_code)]
#[path = "common/tiff_view_oracle.rs"]
mod tiff_view_oracle;
#[allow(dead_code)]
#[path = "common/tiff_view_replaced_oracle.rs"]
mod tiff_view_replaced_oracle;
#[allow(dead_code)]
#[path = "common/unpremultiply_oracle.rs"]
mod unpremultiply_oracle;
#[allow(dead_code)]
#[path = "common/warp_field_oracle.rs"]
mod warp_field_oracle;
#[allow(dead_code)]
#[path = "common/writing_sink.rs"]
mod writing_sink;
#[allow(dead_code)]
#[path = "common/xmp_inputs.rs"]
mod xmp_inputs;
#[allow(dead_code)]
#[path = "common/xmp_rdf_oracle.rs"]
mod xmp_rdf_oracle;

#[path = "blood_clipboard.rs"]
mod blood_clipboard;
#[path = "blood_drdc_layout.rs"]
mod blood_drdc_layout;
#[path = "blood_drdc_read.rs"]
mod blood_drdc_read;
#[path = "blood_drdc_readers.rs"]
mod blood_drdc_readers;
#[path = "blood_drdc_tables.rs"]
mod blood_drdc_tables;
#[path = "blood_file_info.rs"]
mod blood_file_info;
#[path = "blood_file_info_write.rs"]
mod blood_file_info_write;
#[path = "blood_gray_files.rs"]
mod blood_gray_files;
#[path = "blood_metadata_write.rs"]
mod blood_metadata_write;
#[path = "blood_native_sizes.rs"]
mod blood_native_sizes;
#[path = "blood_native_sources.rs"]
mod blood_native_sources;
#[path = "blood_png16.rs"]
mod blood_png16;
#[path = "blood_precision_codec.rs"]
mod blood_precision_codec;
#[path = "blood_psd_adjustments.rs"]
mod blood_psd_adjustments;
#[path = "blood_tiff_float.rs"]
mod blood_tiff_float;
#[path = "blood_tiff_write.rs"]
mod blood_tiff_write;
