//! The Blood port's own tests of a layered TIFF's blocks and bytes, a flat one's spot channels and paths, and a Gray document's edits and
//! export, Phase 4.16, and of the one-plane PSD files, the cube, preset and HEIF files, the zipped bundle and the local masks, Phase 4.17b,
//! and what 4.17c found left: the local shapes and the flat files' small kernels: ported code against the Rust it replaced (`blood_*`), as one binary.
#![allow(clippy::duplicate_mod)]

mod common;

#[allow(dead_code)]
#[path = "common/adjust_lut_oracle.rs"]
mod adjust_lut_oracle;
#[allow(dead_code)]
#[path = "common/adjustment_preset_file_oracle.rs"]
mod adjustment_preset_file_oracle;
#[allow(dead_code)]
#[path = "common/bitmap_codec_oracle.rs"]
mod bitmap_codec_oracle;
#[allow(dead_code)]
#[path = "common/bitmap_psd_oracle.rs"]
mod bitmap_psd_oracle;
#[allow(dead_code)]
#[path = "common/cmyk_preset_file_oracle.rs"]
mod cmyk_preset_file_oracle;
#[allow(dead_code)]
#[path = "common/file_info_legacy_oracle.rs"]
mod file_info_legacy_oracle;
#[allow(dead_code)]
#[path = "common/fill_align_box_oracle.rs"]
mod fill_align_box_oracle;
#[allow(dead_code)]
#[path = "common/gray_export_oracle.rs"]
mod gray_export_oracle;
#[allow(dead_code)]
#[path = "common/gray_profile_oracle.rs"]
mod gray_profile_oracle;
#[allow(dead_code)]
#[path = "common/hdr_toning_preset_file_oracle.rs"]
mod hdr_toning_preset_file_oracle;
#[allow(dead_code)]
#[path = "common/heif_container_oracle.rs"]
mod heif_container_oracle;
#[allow(dead_code)]
#[path = "common/indexed_palette_oracle.rs"]
mod indexed_palette_oracle;
#[allow(dead_code)]
#[path = "common/indexed_psd_oracle.rs"]
mod indexed_psd_oracle;
#[allow(dead_code)]
#[path = "common/indexed_psd_records_oracle.rs"]
mod indexed_psd_records_oracle;
#[allow(dead_code)]
#[path = "common/job_oracle.rs"]
mod job_oracle;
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
#[path = "common/metadata_xmp_split_oracle.rs"]
mod metadata_xmp_split_oracle;
#[allow(dead_code)]
#[path = "common/open_profile_oracle.rs"]
mod open_profile_oracle;
#[allow(dead_code)]
#[path = "common/psd_container_oracle.rs"]
mod psd_container_oracle;
#[allow(dead_code)]
#[path = "common/psd_contour_oracle.rs"]
mod psd_contour_oracle;
#[allow(dead_code)]
#[path = "common/psd_descriptor_oracle.rs"]
mod psd_descriptor_oracle;
#[allow(dead_code)]
#[path = "common/psd_export_encode_oracle.rs"]
mod psd_export_encode_oracle;
#[allow(dead_code)]
#[path = "common/psd_framing_oracle.rs"]
mod psd_framing_oracle;
#[allow(dead_code)]
#[path = "common/psd_framing_replaced_oracle.rs"]
mod psd_framing_replaced_oracle;
#[allow(dead_code)]
#[path = "common/psd_layer_effects_fx_oracle.rs"]
mod psd_layer_effects_fx_oracle;
#[allow(dead_code)]
#[path = "common/psd_layer_effects_oracle.rs"]
mod psd_layer_effects_oracle;
#[allow(dead_code)]
#[path = "common/psd_path_records_oracle.rs"]
mod psd_path_records_oracle;
#[allow(dead_code)]
#[path = "common/psd_paths_oracle.rs"]
mod psd_paths_oracle;
#[allow(dead_code)]
#[path = "common/psd_pattern_fill_oracle.rs"]
mod psd_pattern_fill_oracle;
#[allow(dead_code)]
#[path = "common/psd_patterns_oracle.rs"]
mod psd_patterns_oracle;
#[allow(dead_code)]
#[path = "common/psd_record_inputs.rs"]
mod psd_record_inputs;
#[allow(dead_code)]
#[path = "common/psd_samplers_oracle.rs"]
mod psd_samplers_oracle;
#[allow(dead_code)]
#[path = "common/psd_spot_oracle.rs"]
mod psd_spot_oracle;
#[allow(dead_code)]
#[path = "common/psd_spot_records_oracle.rs"]
mod psd_spot_records_oracle;
#[allow(dead_code)]
#[path = "common/psd_zip_oracle.rs"]
mod psd_zip_oracle;
#[allow(dead_code)]
#[path = "common/random_bits.rs"]
mod random_bits;
#[allow(dead_code)]
#[path = "common/raw_local_coverage_oracle.rs"]
mod raw_local_coverage_oracle;
#[allow(dead_code)]
#[path = "common/raw_local_mask_oracle.rs"]
mod raw_local_mask_oracle;
#[allow(dead_code)]
#[path = "common/selection_paint_oracle.rs"]
mod selection_paint_oracle;
#[allow(dead_code)]
#[path = "common/tiff_directory_oracle.rs"]
mod tiff_directory_oracle;
#[allow(dead_code)]
#[path = "common/tiff_encode_oracle.rs"]
mod tiff_encode_oracle;
#[allow(dead_code)]
#[path = "common/tiff_inputs.rs"]
mod tiff_inputs;
#[allow(dead_code)]
#[path = "common/tiff_layers_oracle.rs"]
mod tiff_layers_oracle;
#[allow(dead_code)]
#[path = "common/tiff_layers_order_oracle.rs"]
mod tiff_layers_order_oracle;
#[allow(dead_code)]
#[path = "common/tiff_layers_write_oracle.rs"]
mod tiff_layers_write_oracle;
#[allow(dead_code)]
#[path = "common/tiff_paths_oracle.rs"]
mod tiff_paths_oracle;
#[allow(dead_code)]
#[path = "common/tiff_spot_oracle.rs"]
mod tiff_spot_oracle;
#[allow(dead_code)]
#[path = "common/tiff_spot_samples_oracle.rs"]
mod tiff_spot_samples_oracle;
#[allow(dead_code)]
#[path = "common/tiff_view_oracle.rs"]
mod tiff_view_oracle;
#[allow(dead_code)]
#[path = "common/tiff_view_replaced_oracle.rs"]
mod tiff_view_replaced_oracle;
#[allow(dead_code)]
#[path = "common/xmp_rdf_oracle.rs"]
mod xmp_rdf_oracle;
#[allow(dead_code)]
#[path = "common/zip_store_oracle.rs"]
mod zip_store_oracle;

#[path = "blood_cube_files.rs"]
mod blood_cube_files;
#[path = "blood_flat_files.rs"]
mod blood_flat_files;
#[path = "blood_gray_edits.rs"]
mod blood_gray_edits;
#[path = "blood_kept_room.rs"]
mod blood_kept_room;
#[path = "blood_local_masks.rs"]
mod blood_local_masks;
#[path = "blood_local_shapes.rs"]
mod blood_local_shapes;
#[path = "blood_one_plane_psd.rs"]
mod blood_one_plane_psd;
#[path = "blood_small_files.rs"]
mod blood_small_files;
#[path = "blood_tiff_layers.rs"]
mod blood_tiff_layers;
#[path = "blood_tiff_records.rs"]
mod blood_tiff_records;
#[path = "blood_tiff_writing.rs"]
mod blood_tiff_writing;
