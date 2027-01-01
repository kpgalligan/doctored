//! The Blood port's own tests of a PSD's records, Phase 4.13 (`suite_blood_4` holds the PSD batches before it): ported code against the Rust it
//! replaced (`blood_*`), as one binary.
#![allow(clippy::duplicate_mod)]

mod common;

#[allow(dead_code)]
#[path = "common/fill_align_box_oracle.rs"]
mod fill_align_box_oracle;
#[path = "common/icc_lut_builders.rs"]
mod icc_lut_builders;
#[allow(dead_code)]
#[path = "common/psd_comp_records_oracle.rs"]
mod psd_comp_records_oracle;
#[allow(dead_code)]
#[path = "common/psd_comp_records_replaced_oracle.rs"]
mod psd_comp_records_replaced_oracle;
#[allow(dead_code)]
#[path = "common/psd_comps_oracle.rs"]
mod psd_comps_oracle;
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
#[path = "common/psd_feature_markers_oracle.rs"]
mod psd_feature_markers_oracle;
#[allow(dead_code)]
#[path = "common/psd_framing_oracle.rs"]
mod psd_framing_oracle;
#[allow(dead_code)]
#[path = "common/psd_framing_replaced_oracle.rs"]
mod psd_framing_replaced_oracle;
#[allow(dead_code)]
#[path = "common/psd_group_records_oracle.rs"]
mod psd_group_records_oracle;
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
#[path = "common/psd_paths_oracle.rs"]
mod psd_paths_oracle;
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
#[path = "common/psd_spot_oracle.rs"]
mod psd_spot_oracle;
#[allow(dead_code)]
#[path = "common/psd_spot_records_oracle.rs"]
mod psd_spot_records_oracle;
#[allow(dead_code)]
#[path = "common/psd_style_inputs.rs"]
mod psd_style_inputs;
#[allow(dead_code)]
#[path = "common/psd_vector_mask_bake_oracle.rs"]
mod psd_vector_mask_bake_oracle;
#[allow(dead_code)]
#[path = "common/psd_zip_oracle.rs"]
mod psd_zip_oracle;
#[allow(dead_code)]
#[path = "common/random_bits.rs"]
mod random_bits;
#[allow(dead_code)]
#[path = "common/tiff_inputs.rs"]
mod tiff_inputs;
#[allow(dead_code)]
#[path = "common/tiff_layers_oracle.rs"]
mod tiff_layers_oracle;

#[path = "blood_psd_comps.rs"]
mod blood_psd_comps;
#[path = "blood_psd_groups.rs"]
mod blood_psd_groups;
#[path = "blood_psd_notes.rs"]
mod blood_psd_notes;
#[path = "blood_psd_paths.rs"]
mod blood_psd_paths;
#[path = "blood_psd_spots.rs"]
mod blood_psd_spots;
