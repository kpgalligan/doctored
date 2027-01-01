//! The Blood port's own tests of the layered export, Phase 4.14, and of the PSD imports, 4.15 (`suite_blood_6` holds the PSD batch before them): ported code against the Rust
//! it replaced (`blood_*`), as one binary.
#![allow(clippy::duplicate_mod)]

mod common;

#[allow(dead_code)]
#[path = "common/blend_oracle.rs"]
mod blend_oracle;
#[allow(dead_code)]
#[path = "common/cmyk_composite_oracle.rs"]
mod cmyk_composite_oracle;
#[allow(dead_code)]
#[path = "common/fill_align_box_oracle.rs"]
mod fill_align_box_oracle;
#[path = "common/icc_lut_builders.rs"]
mod icc_lut_builders;
#[allow(dead_code)]
#[path = "common/job_oracle.rs"]
mod job_oracle;
#[allow(dead_code)]
#[path = "common/lab_encode_oracle.rs"]
mod lab_encode_oracle;
#[path = "common/psd16_fixture.rs"]
mod psd16_fixture;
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
#[path = "common/psd_export_modes_oracle.rs"]
mod psd_export_modes_oracle;
#[allow(dead_code)]
#[path = "common/psd_export_preflight_oracle.rs"]
mod psd_export_preflight_oracle;
#[allow(dead_code)]
#[path = "common/psd_feature_markers_oracle.rs"]
mod psd_feature_markers_oracle;
#[allow(dead_code)]
#[path = "common/psd_framing_oracle.rs"]
mod psd_framing_oracle;
#[allow(dead_code)]
#[path = "common/psd_framing_replaced_oracle.rs"]
mod psd_framing_replaced_oracle;
#[allow(dead_code)]
#[path = "common/psd_import_oracle.rs"]
mod psd_import_oracle;
#[allow(dead_code)]
#[path = "common/psd_import_report_oracle.rs"]
mod psd_import_report_oracle;
#[allow(dead_code)]
#[path = "common/psd_import_words_oracle.rs"]
mod psd_import_words_oracle;
#[allow(dead_code)]
#[path = "common/psd_layer_effects_fx_oracle.rs"]
mod psd_layer_effects_fx_oracle;
#[allow(dead_code)]
#[path = "common/psd_layer_effects_oracle.rs"]
mod psd_layer_effects_oracle;
#[allow(dead_code)]
#[path = "common/psd_layer_pixels_oracle.rs"]
mod psd_layer_pixels_oracle;
#[allow(dead_code)]
#[path = "common/psd_locks_oracle.rs"]
mod psd_locks_oracle;
#[allow(dead_code)]
#[path = "common/psd_path_records_oracle.rs"]
mod psd_path_records_oracle;
#[allow(dead_code)]
#[path = "common/psd_pattern_fill_oracle.rs"]
mod psd_pattern_fill_oracle;
#[allow(dead_code)]
#[path = "common/psd_patterns_oracle.rs"]
mod psd_patterns_oracle;
#[allow(dead_code)]
#[path = "common/psd_raster_masks_oracle.rs"]
mod psd_raster_masks_oracle;
#[allow(dead_code)]
#[path = "common/psd_record_inputs.rs"]
mod psd_record_inputs;
#[allow(dead_code)]
#[path = "common/psd_record_notes_oracle.rs"]
mod psd_record_notes_oracle;
#[allow(dead_code)]
#[path = "common/psd_samplers_oracle.rs"]
mod psd_samplers_oracle;
#[allow(dead_code)]
#[path = "common/psd_spot_records_oracle.rs"]
mod psd_spot_records_oracle;
#[allow(dead_code)]
#[path = "common/psd_style_inputs.rs"]
mod psd_style_inputs;
#[allow(dead_code)]
#[path = "common/psd_zip_oracle.rs"]
mod psd_zip_oracle;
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
#[path = "common/tiff_layers_oracle.rs"]
mod tiff_layers_oracle;

#[path = "blood_psd_export_encode.rs"]
mod blood_psd_export_encode;
#[path = "blood_psd_export_planes.rs"]
mod blood_psd_export_planes;
#[path = "blood_psd_export_preflight.rs"]
mod blood_psd_export_preflight;
#[path = "blood_psd_import.rs"]
mod blood_psd_import;
#[path = "blood_psd_import_report.rs"]
mod blood_psd_import_report;
