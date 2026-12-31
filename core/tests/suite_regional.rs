//! The regional render (`regional_*`) and bounded-support (`bounded_*`) test files as one binary, with `blood_align` and `blood_lens` (ported kernels against their oracles).
#![allow(clippy::duplicate_mod)]

#[path = "common/align_distortion_match_oracle.rs"]
mod align_distortion_match_oracle;
#[path = "common/align_distortion_oracle.rs"]
mod align_distortion_oracle;
#[path = "common/align_distortion_pair_oracle.rs"]
mod align_distortion_pair_oracle;
#[path = "common/align_projection_oracle.rs"]
mod align_projection_oracle;
#[path = "common/align_vignette_oracle.rs"]
mod align_vignette_oracle;
#[allow(dead_code)]
#[path = "common/artwork_coverage_oracle.rs"]
mod artwork_coverage_oracle;
#[allow(dead_code)]
#[path = "common/artwork_pair_sweep_oracle.rs"]
mod artwork_pair_sweep_oracle;
mod common;
#[path = "common/feature_points_oracle.rs"]
mod feature_points_oracle;
#[path = "common/feature_register_oracle.rs"]
mod feature_register_oracle;
#[path = "common/float_fixture.rs"]
mod float_fixture;
#[allow(dead_code)]
#[path = "common/job_oracle.rs"]
mod job_oracle;
#[path = "common/lens_model_oracle.rs"]
mod lens_model_oracle;
#[path = "common/puppet_mesh_oracle.rs"]
mod puppet_mesh_oracle;
#[allow(dead_code)]
#[path = "common/random_bits.rs"]
mod random_bits;
#[path = "common/region_plan.rs"]
mod region_plan;
#[path = "common/resource_report.rs"]
mod resource_report;
#[allow(dead_code)]
#[path = "common/rng_oracle.rs"]
mod rng_oracle;
#[path = "common/sampling_gaussian_oracle.rs"]
mod sampling_gaussian_oracle;

#[path = "blood_align.rs"]
mod blood_align;
#[path = "blood_lens.rs"]
mod blood_lens;
#[path = "bounded_artwork_coverage.rs"]
mod bounded_artwork_coverage;
#[path = "bounded_brush_footprint.rs"]
mod bounded_brush_footprint;
#[path = "bounded_byte_feather.rs"]
mod bounded_byte_feather;
#[path = "bounded_selection_support.rs"]
mod bounded_selection_support;
#[path = "job_control_park.rs"]
mod job_control_park;
#[path = "regional_byte_clip_guide.rs"]
mod regional_byte_clip_guide;
#[path = "regional_byte_effects.rs"]
mod regional_byte_effects;
#[path = "regional_byte_guide.rs"]
mod regional_byte_guide;
#[path = "regional_byte_knockout.rs"]
mod regional_byte_knockout;
#[path = "regional_byte_nested_guide.rs"]
mod regional_byte_nested_guide;
#[path = "regional_byte_pass_through_guide.rs"]
mod regional_byte_pass_through_guide;
#[path = "regional_byte_preparation_cancel.rs"]
mod regional_byte_preparation_cancel;
#[path = "regional_byte_primitive_cancel.rs"]
mod regional_byte_primitive_cancel;
#[path = "regional_byte_styled_clip_guide.rs"]
mod regional_byte_styled_clip_guide;
#[path = "regional_byte_styled_groups.rs"]
mod regional_byte_styled_groups;
#[path = "regional_byte_styles.rs"]
mod regional_byte_styles;
#[path = "regional_context_preparation_cancel.rs"]
mod regional_context_preparation_cancel;
#[path = "regional_document.rs"]
mod regional_document;
#[path = "regional_group_materialization_cancel.rs"]
mod regional_group_materialization_cancel;
#[path = "regional_groups.rs"]
mod regional_groups;
#[path = "regional_masks_clips.rs"]
mod regional_masks_clips;
#[path = "regional_precision.rs"]
mod regional_precision;
#[path = "regional_precision_clip_guide.rs"]
mod regional_precision_clip_guide;
#[path = "regional_precision_groups.rs"]
mod regional_precision_groups;
#[path = "regional_precision_guide.rs"]
mod regional_precision_guide;
#[path = "regional_precision_knockout.rs"]
mod regional_precision_knockout;
#[path = "regional_precision_masks_clips.rs"]
mod regional_precision_masks_clips;
#[path = "regional_precision_nested_guide.rs"]
mod regional_precision_nested_guide;
#[path = "regional_precision_pass_through_guide.rs"]
mod regional_precision_pass_through_guide;
#[path = "regional_precision_styled_clip_guide.rs"]
mod regional_precision_styled_clip_guide;
#[path = "regional_precision_styled_groups.rs"]
mod regional_precision_styled_groups;
#[path = "regional_precision_styles.rs"]
mod regional_precision_styles;
#[path = "regional_resource_accounting.rs"]
mod regional_resource_accounting;
#[path = "regional_run_path.rs"]
mod regional_run_path;
#[path = "regional_sampling_fallback_cancel.rs"]
mod regional_sampling_fallback_cancel;
#[path = "regional_sampling_tree_cancel.rs"]
mod regional_sampling_tree_cancel;
#[path = "regional_style_preparation_cancel.rs"]
mod regional_style_preparation_cancel;
#[path = "regional_typed_preparation_cancel.rs"]
mod regional_typed_preparation_cancel;
#[path = "regional_typed_styled_composite_cancel.rs"]
mod regional_typed_styled_composite_cancel;
