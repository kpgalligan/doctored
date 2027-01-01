//! The Blood port's own tests from its batch 3e on: ported kernels against the Rust they replaced
//! (`blood_*`), as one binary. The earlier ones are in `suite_style_adjust` and `suite_regional`.
#![allow(clippy::duplicate_mod)]

#[path = "common/blocks_left.rs"]
mod blocks_left;

#[allow(dead_code)]
#[path = "common/adjust_bw8_oracle.rs"]
mod adjust_bw8_oracle;
#[allow(dead_code)]
#[path = "common/adjust_color_oracle.rs"]
mod adjust_color_oracle;
#[allow(dead_code)]
#[path = "common/adjust_curves_oracle.rs"]
mod adjust_curves_oracle;
#[allow(dead_code)]
#[path = "common/adjust_guide_oracle.rs"]
mod adjust_guide_oracle;
#[allow(dead_code)]
#[path = "common/adjust_levels_oracle.rs"]
mod adjust_levels_oracle;
#[allow(dead_code)]
#[path = "common/adjust_math_oracle.rs"]
mod adjust_math_oracle;
#[allow(dead_code)]
#[path = "common/adjust_mix_oracle.rs"]
mod adjust_mix_oracle;
#[allow(dead_code)]
#[path = "common/adjust_tone_oracle.rs"]
mod adjust_tone_oracle;
#[allow(dead_code)]
#[path = "common/adjust_white_balance_oracle.rs"]
mod adjust_white_balance_oracle;
#[allow(dead_code)]
#[path = "common/align_distortion_match_oracle.rs"]
mod align_distortion_match_oracle;
#[allow(dead_code)]
#[path = "common/align_distortion_oracle.rs"]
mod align_distortion_oracle;
#[allow(dead_code)]
#[path = "common/align_projection_oracle.rs"]
mod align_projection_oracle;
#[allow(dead_code)]
#[path = "common/align_vignette_oracle.rs"]
mod align_vignette_oracle;
#[allow(dead_code)]
#[path = "common/art_history_stroke_oracle.rs"]
mod art_history_stroke_oracle;
#[allow(dead_code)]
#[path = "common/background_eraser_oracle.rs"]
mod background_eraser_oracle;
#[allow(dead_code)]
#[path = "common/bayesian_color_oracle.rs"]
mod bayesian_color_oracle;
#[allow(dead_code)]
#[path = "common/bayesian_matting_oracle.rs"]
mod bayesian_matting_oracle;
#[allow(dead_code)]
#[path = "common/blend_float_oracle.rs"]
mod blend_float_oracle;
#[allow(dead_code)]
#[path = "common/blend_oracle.rs"]
mod blend_oracle;
#[allow(dead_code)]
#[path = "common/brush_coverage_oracle.rs"]
mod brush_coverage_oracle;
#[allow(dead_code)]
#[path = "common/brush_texture_oracle.rs"]
mod brush_texture_oracle;
#[allow(dead_code)]
#[path = "common/closed_form_matting_oracle.rs"]
mod closed_form_matting_oracle;
#[allow(dead_code)]
#[path = "common/color_range_band_oracle.rs"]
mod color_range_band_oracle;
#[allow(dead_code)]
#[path = "common/crop_background_oracle.rs"]
mod crop_background_oracle;
#[allow(dead_code)]
#[path = "common/depth_blur_oracle.rs"]
mod depth_blur_oracle;
#[allow(dead_code)]
#[path = "common/doc_perspective_oracle.rs"]
mod doc_perspective_oracle;
#[allow(dead_code)]
#[path = "common/doc_select_oracle.rs"]
mod doc_select_oracle;
#[allow(dead_code)]
#[path = "common/edge_map_oracle.rs"]
mod edge_map_oracle;
#[allow(dead_code)]
#[path = "common/edge_refine_oracle.rs"]
mod edge_refine_oracle;
#[allow(dead_code)]
#[path = "common/edge_trace_corridor_oracle.rs"]
mod edge_trace_corridor_oracle;
#[allow(dead_code)]
#[path = "common/edge_trace_cost_oracle.rs"]
mod edge_trace_cost_oracle;
#[allow(dead_code)]
#[path = "common/edge_trace_oracle.rs"]
mod edge_trace_oracle;
#[allow(dead_code)]
#[path = "common/equalize_oracle.rs"]
mod equalize_oracle;
#[allow(dead_code)]
#[path = "common/fill_align_box_oracle.rs"]
mod fill_align_box_oracle;
#[allow(dead_code)]
#[path = "common/filter_kernels_oracle.rs"]
mod filter_kernels_oracle;
#[allow(dead_code)]
#[path = "common/filter_neighborhood_oracle.rs"]
mod filter_neighborhood_oracle;
#[allow(dead_code)]
#[path = "common/focus_area_oracle.rs"]
mod focus_area_oracle;
#[allow(dead_code)]
#[path = "common/focus_stack_oracle.rs"]
mod focus_stack_oracle;
#[allow(dead_code)]
#[path = "common/foreground_protection_oracle.rs"]
mod foreground_protection_oracle;
#[allow(dead_code)]
#[path = "common/foreground_solve_oracle.rs"]
mod foreground_solve_oracle;
#[allow(dead_code)]
#[path = "common/gaussian_blur_filter_oracle.rs"]
mod gaussian_blur_filter_oracle;
#[allow(dead_code)]
#[path = "common/gaussian_plane_oracle.rs"]
mod gaussian_plane_oracle;
#[allow(dead_code)]
#[path = "common/gen_fill_oracle.rs"]
mod gen_fill_oracle;
#[allow(dead_code)]
#[path = "common/gen_variations_oracle.rs"]
mod gen_variations_oracle;
#[allow(dead_code)]
#[path = "common/gradient_field_oracle.rs"]
mod gradient_field_oracle;
#[allow(dead_code)]
#[path = "common/graph_cut_oracle.rs"]
mod graph_cut_oracle;
#[allow(dead_code)]
#[path = "common/hdr_local_adaptation_oracle.rs"]
mod hdr_local_adaptation_oracle;
#[allow(dead_code)]
#[path = "common/hdr_toning_oracle.rs"]
mod hdr_toning_oracle;
#[allow(dead_code)]
#[path = "common/hdr_transfer_oracle.rs"]
mod hdr_transfer_oracle;
#[allow(dead_code)]
#[path = "common/heal_components_oracle.rs"]
mod heal_components_oracle;
#[allow(dead_code)]
#[path = "common/icc_lut_oracle.rs"]
mod icc_lut_oracle;
#[allow(dead_code)]
#[path = "common/inpaint_em_oracle.rs"]
mod inpaint_em_oracle;
#[allow(dead_code)]
#[path = "common/inpaint_exemplar_oracle.rs"]
mod inpaint_exemplar_oracle;
#[allow(dead_code)]
#[path = "common/inpaint_sample_oracle.rs"]
mod inpaint_sample_oracle;
#[allow(dead_code)]
#[path = "common/job_oracle.rs"]
mod job_oracle;
#[allow(dead_code)]
#[path = "common/kernel_parity.rs"]
mod kernel_parity;
#[allow(dead_code)]
#[path = "common/lab_encode_oracle.rs"]
mod lab_encode_oracle;
#[allow(dead_code)]
#[path = "common/lab_oracle.rs"]
mod lab_oracle;
#[allow(dead_code)]
#[path = "common/lab_select_oracle.rs"]
mod lab_select_oracle;
#[allow(dead_code)]
#[path = "common/lab_stack_oracle.rs"]
mod lab_stack_oracle;
#[allow(dead_code)]
#[path = "common/lab_tone_oracle.rs"]
mod lab_tone_oracle;
#[allow(dead_code)]
#[path = "common/layer_detail_oracle.rs"]
mod layer_detail_oracle;
#[allow(dead_code)]
#[path = "common/lens_db_oracle.rs"]
mod lens_db_oracle;
#[allow(dead_code)]
#[path = "common/lens_interp_oracle.rs"]
mod lens_interp_oracle;
#[allow(dead_code)]
#[path = "common/lens_model_oracle.rs"]
mod lens_model_oracle;
#[allow(dead_code)]
#[path = "common/liquify_oracle.rs"]
mod liquify_oracle;
#[allow(dead_code)]
#[path = "common/local_detail_oracle.rs"]
mod local_detail_oracle;
#[allow(dead_code)]
#[path = "common/mask_grow_oracle.rs"]
mod mask_grow_oracle;
#[allow(dead_code)]
#[path = "common/matting_laplacian_oracle.rs"]
mod matting_laplacian_oracle;
#[allow(dead_code)]
#[path = "common/matting_samples_oracle.rs"]
mod matting_samples_oracle;
#[allow(dead_code)]
#[path = "common/merge_hdr_oracle.rs"]
mod merge_hdr_oracle;
#[allow(dead_code)]
#[path = "common/model_mask_oracle.rs"]
mod model_mask_oracle;
#[allow(dead_code)]
#[path = "common/neural_colorize_oracle.rs"]
mod neural_colorize_oracle;
#[allow(dead_code)]
#[path = "common/neural_tiling_oracle.rs"]
mod neural_tiling_oracle;
#[allow(dead_code)]
#[path = "common/opacity_byte_oracle.rs"]
mod opacity_byte_oracle;
#[allow(dead_code)]
#[path = "common/ops_filters_oracle.rs"]
mod ops_filters_oracle;
#[allow(dead_code)]
#[path = "common/ops_oracle.rs"]
mod ops_oracle;
#[allow(dead_code)]
#[path = "common/ops_photographic_oracle.rs"]
mod ops_photographic_oracle;
#[allow(dead_code)]
#[path = "common/ops_spatial_oracle.rs"]
mod ops_spatial_oracle;
#[allow(dead_code)]
#[path = "common/panorama_gain_oracle.rs"]
mod panorama_gain_oracle;
#[allow(dead_code)]
#[path = "common/panorama_seam_oracle.rs"]
mod panorama_seam_oracle;
#[allow(dead_code)]
#[path = "common/patchmatch_nnf_oracle.rs"]
mod patchmatch_nnf_oracle;
#[allow(dead_code)]
#[path = "common/patchmatch_oracle.rs"]
mod patchmatch_oracle;
#[allow(dead_code)]
#[path = "common/pattern_tile_oracle.rs"]
mod pattern_tile_oracle;
#[allow(dead_code)]
#[path = "common/perspective_crop_oracle.rs"]
mod perspective_crop_oracle;
#[allow(dead_code)]
#[path = "common/perspective_mesh_oracle.rs"]
mod perspective_mesh_oracle;
#[allow(dead_code)]
#[path = "common/perspective_plane_oracle.rs"]
mod perspective_plane_oracle;
#[allow(dead_code)]
#[path = "common/perspective_warp_oracle.rs"]
mod perspective_warp_oracle;
#[allow(dead_code)]
#[path = "common/plane_blur_oracle.rs"]
mod plane_blur_oracle;
#[allow(dead_code)]
#[path = "common/plane_scale_offset_oracle.rs"]
mod plane_scale_offset_oracle;
#[allow(dead_code)]
#[path = "common/plane_swatch_oracle.rs"]
mod plane_swatch_oracle;
#[allow(dead_code)]
#[path = "common/puppet_arap_oracle.rs"]
mod puppet_arap_oracle;
#[allow(dead_code)]
#[path = "common/puppet_cholesky_oracle.rs"]
mod puppet_cholesky_oracle;
#[allow(dead_code)]
#[path = "common/puppet_mesh_oracle.rs"]
mod puppet_mesh_oracle;
#[allow(dead_code)]
#[path = "common/puppet_render_oracle.rs"]
mod puppet_render_oracle;
#[allow(dead_code)]
#[path = "common/random_bits.rs"]
mod random_bits;
#[allow(dead_code)]
#[path = "common/raw_local_range_oracle.rs"]
mod raw_local_range_oracle;
#[allow(dead_code)]
#[path = "common/raw_local_tone_oracle.rs"]
mod raw_local_tone_oracle;
#[allow(dead_code)]
#[path = "common/reference_point_oracle.rs"]
mod reference_point_oracle;
#[allow(dead_code)]
#[path = "common/remove_model_oracle.rs"]
mod remove_model_oracle;
#[allow(dead_code)]
#[path = "common/render_clouds_oracle.rs"]
mod render_clouds_oracle;
#[allow(dead_code)]
#[path = "common/rng_oracle.rs"]
mod rng_oracle;
#[allow(dead_code)]
#[path = "common/sampled_matting_oracle.rs"]
mod sampled_matting_oracle;
#[allow(dead_code)]
#[path = "common/sampling_box_oracle.rs"]
mod sampling_box_oracle;
#[allow(dead_code)]
#[path = "common/sampling_dehaze_oracle.rs"]
mod sampling_dehaze_oracle;
#[allow(dead_code)]
#[path = "common/sampling_denoise_oracle.rs"]
mod sampling_denoise_oracle;
#[allow(dead_code)]
#[path = "common/sampling_develop_filter_oracle.rs"]
mod sampling_develop_filter_oracle;
#[allow(dead_code)]
#[path = "common/sampling_disc_oracle.rs"]
mod sampling_disc_oracle;
#[allow(dead_code)]
#[path = "common/sampling_gaussian_fast_oracle.rs"]
mod sampling_gaussian_fast_oracle;
#[allow(dead_code)]
#[path = "common/sampling_gaussian_oracle.rs"]
mod sampling_gaussian_oracle;
#[allow(dead_code)]
#[path = "common/sampling_gaussian_replaced_oracle.rs"]
mod sampling_gaussian_replaced_oracle;
#[allow(dead_code)]
#[path = "common/sampling_lens_oracle.rs"]
mod sampling_lens_oracle;
#[allow(dead_code)]
#[path = "common/sampling_linear_oracle.rs"]
mod sampling_linear_oracle;
#[allow(dead_code)]
#[path = "common/sampling_motion_oracle.rs"]
mod sampling_motion_oracle;
#[allow(dead_code)]
#[path = "common/sampling_offset_oracle.rs"]
mod sampling_offset_oracle;
#[allow(dead_code)]
#[path = "common/sampling_oracle.rs"]
mod sampling_oracle;
#[allow(dead_code)]
#[path = "common/sampling_presence_oracle.rs"]
mod sampling_presence_oracle;
#[allow(dead_code)]
#[path = "common/sampling_radial_oracle.rs"]
mod sampling_radial_oracle;
#[allow(dead_code)]
#[path = "common/sampling_rank_oracle.rs"]
mod sampling_rank_oracle;
#[allow(dead_code)]
#[path = "common/sampling_smart_sharpen_oracle.rs"]
mod sampling_smart_sharpen_oracle;
#[allow(dead_code)]
#[path = "common/sampling_surface_oracle.rs"]
mod sampling_surface_oracle;
#[allow(dead_code)]
#[path = "common/sampling_walk_oracle.rs"]
mod sampling_walk_oracle;
#[allow(dead_code)]
#[path = "common/selection_quick_oracle.rs"]
mod selection_quick_oracle;
#[allow(dead_code)]
#[path = "common/selection_region_oracle.rs"]
mod selection_region_oracle;
#[allow(dead_code)]
#[path = "common/selection_similar_oracle.rs"]
mod selection_similar_oracle;
#[allow(dead_code)]
#[path = "common/sky_decontaminate_oracle.rs"]
mod sky_decontaminate_oracle;
#[allow(dead_code)]
#[path = "common/sky_group_oracle.rs"]
mod sky_group_oracle;
#[allow(dead_code)]
#[path = "common/sky_harmonize_oracle.rs"]
mod sky_harmonize_oracle;
#[allow(dead_code)]
#[path = "common/spot_heal_type_oracle.rs"]
mod spot_heal_type_oracle;
#[allow(dead_code)]
#[path = "common/stack_moments_oracle.rs"]
mod stack_moments_oracle;
#[allow(dead_code)]
#[path = "common/stack_stat_oracle.rs"]
mod stack_stat_oracle;
#[allow(dead_code)]
#[path = "common/style_composite_oracle.rs"]
mod style_composite_oracle;
#[allow(dead_code)]
#[path = "common/style_stroke_distance_oracle.rs"]
mod style_stroke_distance_oracle;
#[allow(dead_code)]
#[path = "common/thumbnail_reduce_oracle.rs"]
mod thumbnail_reduce_oracle;
#[allow(dead_code)]
#[path = "common/tiled_soft_matting_oracle.rs"]
mod tiled_soft_matting_oracle;
#[allow(dead_code)]
#[path = "common/trim_bounds_oracle.rs"]
mod trim_bounds_oracle;
#[allow(dead_code)]
#[path = "common/trimap_strokes_oracle.rs"]
mod trimap_strokes_oracle;
#[allow(dead_code)]
#[path = "common/unpremultiply_oracle.rs"]
mod unpremultiply_oracle;
#[allow(dead_code)]
#[path = "common/vibrance_law_oracle.rs"]
mod vibrance_law_oracle;

#[path = "blood_art_history.rs"]
mod blood_art_history;
#[path = "blood_detail.rs"]
mod blood_detail;
#[path = "blood_develop.rs"]
mod blood_develop;
#[path = "blood_edges.rs"]
mod blood_edges;
#[path = "blood_field.rs"]
mod blood_field;
#[path = "blood_fill.rs"]
mod blood_fill;
#[path = "blood_gaussian.rs"]
mod blood_gaussian;
#[path = "blood_generate.rs"]
mod blood_generate;
#[path = "blood_heal.rs"]
mod blood_heal;
#[path = "blood_lab.rs"]
mod blood_lab;
#[path = "blood_liquify.rs"]
mod blood_liquify;
#[path = "blood_masks.rs"]
mod blood_masks;
#[path = "blood_matting.rs"]
mod blood_matting;
#[path = "blood_neural.rs"]
mod blood_neural;
#[path = "blood_ops.rs"]
mod blood_ops;
#[path = "blood_panorama.rs"]
mod blood_panorama;
#[path = "blood_perspective.rs"]
mod blood_perspective;
#[path = "blood_puppet.rs"]
mod blood_puppet;
#[path = "blood_refine.rs"]
mod blood_refine;
#[path = "blood_sampling.rs"]
mod blood_sampling;
#[path = "blood_selections.rs"]
mod blood_selections;
#[path = "blood_sky.rs"]
mod blood_sky;
#[path = "blood_spatial.rs"]
mod blood_spatial;
#[path = "blood_stacks.rs"]
mod blood_stacks;
#[path = "blood_tone.rs"]
mod blood_tone;
