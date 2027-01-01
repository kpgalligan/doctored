//! The Blood port's own tests of Phase 4's second lane, the PSD files, from 4.9 on (`suite_blood_3` holds the first lane's): ported code
//! against the Rust it replaced (`blood_*`), as one binary.
#![allow(clippy::duplicate_mod)]

mod common;

#[allow(dead_code)]
#[path = "common/asl_oracle.rs"]
mod asl_oracle;
#[allow(dead_code)]
#[path = "common/asl_write_oracle.rs"]
mod asl_write_oracle;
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
#[path = "common/psd_fill_layer_oracle.rs"]
mod psd_fill_layer_oracle;
#[allow(dead_code)]
#[path = "common/psd_framing_oracle.rs"]
mod psd_framing_oracle;
#[allow(dead_code)]
#[path = "common/psd_framing_replaced_oracle.rs"]
mod psd_framing_replaced_oracle;
#[allow(dead_code)]
#[path = "common/psd_gradient_fill_oracle.rs"]
mod psd_gradient_fill_oracle;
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
#[path = "common/psd_pattern_fill_oracle.rs"]
mod psd_pattern_fill_oracle;
#[allow(dead_code)]
#[path = "common/psd_patterns_oracle.rs"]
mod psd_patterns_oracle;
#[allow(dead_code)]
#[path = "common/psd_raster_masks_oracle.rs"]
mod psd_raster_masks_oracle;
#[allow(dead_code)]
#[path = "common/psd_samplers_oracle.rs"]
mod psd_samplers_oracle;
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
#[path = "common/tiff_inputs.rs"]
mod tiff_inputs;
#[allow(dead_code)]
#[path = "common/tiff_layers_oracle.rs"]
mod tiff_layers_oracle;

#[path = "blood_asl.rs"]
mod blood_asl;
#[path = "blood_psd_containers.rs"]
mod blood_psd_containers;
#[path = "blood_psd_descriptors.rs"]
mod blood_psd_descriptors;
#[path = "blood_psd_fills.rs"]
mod blood_psd_fills;
#[path = "blood_psd_layers.rs"]
mod blood_psd_layers;
#[path = "blood_psd_planes.rs"]
mod blood_psd_planes;
#[path = "blood_psd_styles.rs"]
mod blood_psd_styles;
