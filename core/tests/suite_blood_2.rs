//! The Blood port's own tests from its batch 3l on, as `suite_blood` (near its size limit) holds those before: ported
//! kernels against the Rust they replaced (`blood_*`), as one binary.
#![allow(clippy::duplicate_mod)]

#[path = "common/blocks_left.rs"]
mod blocks_left;

#[allow(dead_code)]
#[path = "common/adjust_bw8_oracle.rs"]
mod adjust_bw8_oracle;
#[allow(dead_code)]
#[path = "common/adjust_color_balance_oracle.rs"]
mod adjust_color_balance_oracle;
#[allow(dead_code)]
#[path = "common/adjust_curve_maps_oracle.rs"]
mod adjust_curve_maps_oracle;
#[allow(dead_code)]
#[path = "common/adjust_curves_oracle.rs"]
mod adjust_curves_oracle;
#[allow(dead_code)]
#[path = "common/adjust_hue_saturation_oracle.rs"]
mod adjust_hue_saturation_oracle;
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
#[path = "common/adjust_replace_color_oracle.rs"]
mod adjust_replace_color_oracle;
#[allow(dead_code)]
#[path = "common/adjust_white_balance_oracle.rs"]
mod adjust_white_balance_oracle;
#[allow(dead_code)]
#[path = "common/artwork_coverage_oracle.rs"]
mod artwork_coverage_oracle;
#[allow(dead_code)]
#[path = "common/artwork_ops_coverage_oracle.rs"]
mod artwork_ops_coverage_oracle;
#[allow(dead_code)]
#[path = "common/artwork_pair_sweep_oracle.rs"]
mod artwork_pair_sweep_oracle;
#[allow(dead_code)]
#[path = "common/artwork_window_oracle.rs"]
mod artwork_window_oracle;
#[allow(dead_code)]
#[path = "common/bitmap_codec_oracle.rs"]
mod bitmap_codec_oracle;
#[allow(dead_code)]
#[path = "common/bitmap_method_oracle.rs"]
mod bitmap_method_oracle;
#[allow(dead_code)]
#[path = "common/blend_oracle.rs"]
mod blend_oracle;
#[allow(dead_code)]
#[path = "common/capture_inputs.rs"]
mod capture_inputs;
#[allow(dead_code)]
#[path = "common/clip_unit_oracle.rs"]
mod clip_unit_oracle;
#[allow(dead_code)]
#[path = "common/cmyk_adjust_ink_oracle.rs"]
mod cmyk_adjust_ink_oracle;
#[allow(dead_code)]
#[path = "common/cmyk_adjust_oracle.rs"]
mod cmyk_adjust_oracle;
#[allow(dead_code)]
#[path = "common/cmyk_artwork_render_oracle.rs"]
mod cmyk_artwork_render_oracle;
#[allow(dead_code)]
#[path = "common/cmyk_composite_oracle.rs"]
mod cmyk_composite_oracle;
#[allow(dead_code)]
#[path = "common/cmyk_style_row_oracle.rs"]
mod cmyk_style_row_oracle;
#[allow(dead_code)]
#[path = "common/display_encoding_oracle.rs"]
mod display_encoding_oracle;
#[allow(dead_code)]
#[path = "common/doc_retouch_oracle.rs"]
mod doc_retouch_oracle;
#[allow(dead_code)]
#[path = "common/doc_select_oracle.rs"]
mod doc_select_oracle;
#[allow(dead_code)]
#[path = "common/duotone_ado_oracle.rs"]
mod duotone_ado_oracle;
#[allow(dead_code)]
#[path = "common/duotone_ink_oracle.rs"]
mod duotone_ink_oracle;
#[allow(dead_code)]
#[path = "common/effect_inputs.rs"]
mod effect_inputs;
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
#[path = "common/filter_kernels_oracle.rs"]
mod filter_kernels_oracle;
#[allow(dead_code)]
#[path = "common/flat_png_oracle.rs"]
mod flat_png_oracle;
#[allow(dead_code)]
#[path = "common/float_primaries_oracle.rs"]
mod float_primaries_oracle;
#[allow(dead_code)]
#[path = "common/gaussian_blur_filter_oracle.rs"]
mod gaussian_blur_filter_oracle;
#[allow(dead_code)]
#[path = "common/gaussian_plane_oracle.rs"]
mod gaussian_plane_oracle;
#[allow(dead_code)]
#[path = "common/gradient_field_oracle.rs"]
mod gradient_field_oracle;
#[allow(dead_code)]
#[path = "common/gray_working_oracle.rs"]
mod gray_working_oracle;
#[allow(dead_code)]
#[path = "common/icc_black_point_oracle.rs"]
mod icc_black_point_oracle;
#[allow(dead_code)]
#[path = "common/icc_builtin_oracle.rs"]
mod icc_builtin_oracle;
#[allow(dead_code)]
#[path = "common/icc_encode_refusal_oracle.rs"]
mod icc_encode_refusal_oracle;
#[allow(dead_code)]
#[path = "common/icc_inputs.rs"]
mod icc_inputs;
#[allow(dead_code)]
#[path = "common/icc_intent_oracle.rs"]
mod icc_intent_oracle;
#[allow(dead_code)]
#[path = "common/icc_lookup_oracle.rs"]
mod icc_lookup_oracle;
#[path = "common/icc_lut_builders.rs"]
mod icc_lut_builders;
#[allow(dead_code)]
#[path = "common/icc_lut_oracle.rs"]
mod icc_lut_oracle;
#[allow(dead_code, clippy::wrong_self_convention)]
#[path = "common/icc_lut_replaced_oracle.rs"]
mod icc_lut_replaced_oracle;
#[allow(dead_code)]
#[path = "common/icc_oracle.rs"]
mod icc_oracle;
#[allow(dead_code)]
#[path = "common/icc_transform_oracle.rs"]
mod icc_transform_oracle;
#[allow(dead_code)]
#[path = "common/icc_transform_replaced_oracle.rs"]
mod icc_transform_replaced_oracle;
#[allow(dead_code)]
#[path = "common/indexed_act_oracle.rs"]
mod indexed_act_oracle;
#[allow(dead_code)]
#[path = "common/indexed_dither_oracle.rs"]
mod indexed_dither_oracle;
#[allow(dead_code)]
#[path = "common/indexed_edge_oracle.rs"]
mod indexed_edge_oracle;
#[allow(dead_code)]
#[path = "common/indexed_palette_oracle.rs"]
mod indexed_palette_oracle;
#[allow(dead_code)]
#[path = "common/indexed_psd_records_oracle.rs"]
mod indexed_psd_records_oracle;
#[allow(dead_code)]
#[path = "common/job_oracle.rs"]
mod job_oracle;
#[allow(dead_code)]
#[path = "common/jxl_encode_oracle.rs"]
mod jxl_encode_oracle;
#[allow(dead_code)]
#[path = "common/kernel_parity.rs"]
mod kernel_parity;
#[allow(dead_code)]
#[path = "common/landmark_region_oracle.rs"]
mod landmark_region_oracle;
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
#[path = "common/opacity_byte_oracle.rs"]
mod opacity_byte_oracle;
#[allow(dead_code)]
#[path = "common/outline_envelope_oracle.rs"]
mod outline_envelope_oracle;
#[allow(dead_code)]
#[path = "common/outline_map_oracle.rs"]
mod outline_map_oracle;
#[allow(dead_code)]
#[path = "common/path_along_oracle.rs"]
mod path_along_oracle;
#[allow(dead_code)]
#[path = "common/path_edit_oracle.rs"]
mod path_edit_oracle;
#[allow(dead_code)]
#[path = "common/path_fit_oracle.rs"]
mod path_fit_oracle;
#[allow(dead_code)]
#[path = "common/path_flatten_oracle.rs"]
mod path_flatten_oracle;
#[allow(dead_code)]
#[path = "common/path_geometry_oracle.rs"]
mod path_geometry_oracle;
#[allow(dead_code)]
#[path = "common/path_inputs.rs"]
mod path_inputs;
#[allow(dead_code)]
#[path = "common/path_trace_oracle.rs"]
mod path_trace_oracle;
#[allow(dead_code)]
#[path = "common/pattern_define_oracle.rs"]
mod pattern_define_oracle;
#[allow(dead_code)]
#[path = "common/pattern_presets_oracle.rs"]
mod pattern_presets_oracle;
#[allow(dead_code)]
#[path = "common/pattern_samples_oracle.rs"]
mod pattern_samples_oracle;
#[allow(dead_code)]
#[path = "common/pattern_tile_levels_oracle.rs"]
mod pattern_tile_levels_oracle;
#[allow(dead_code)]
#[path = "common/pattern_tile_oracle.rs"]
mod pattern_tile_oracle;
#[allow(dead_code)]
#[path = "common/plane_blur_oracle.rs"]
mod plane_blur_oracle;
#[allow(dead_code)]
#[path = "common/png_declared_oracle.rs"]
mod png_declared_oracle;
#[allow(dead_code)]
#[path = "common/png_rows8_oracle.rs"]
mod png_rows8_oracle;
#[allow(dead_code)]
#[path = "common/png_rows8_read_oracle.rs"]
mod png_rows8_read_oracle;
#[allow(dead_code)]
#[path = "common/psd_comp_records_oracle.rs"]
mod psd_comp_records_oracle;
#[allow(dead_code)]
#[path = "common/psd_framing_oracle.rs"]
mod psd_framing_oracle;
#[allow(dead_code)]
#[path = "common/psd_path_records_oracle.rs"]
mod psd_path_records_oracle;
#[allow(dead_code)]
#[path = "common/psd_spot_records_oracle.rs"]
mod psd_spot_records_oracle;
#[allow(dead_code)]
#[path = "common/radiance_hdr_oracle.rs"]
mod radiance_hdr_oracle;
#[allow(dead_code)]
#[path = "common/random_bits.rs"]
mod random_bits;
#[allow(dead_code)]
#[path = "common/rng_oracle.rs"]
mod rng_oracle;
#[allow(dead_code)]
#[path = "common/sampling_box_oracle.rs"]
mod sampling_box_oracle;
#[allow(dead_code)]
#[path = "common/sampling_gaussian_fast_oracle.rs"]
mod sampling_gaussian_fast_oracle;
#[allow(dead_code)]
#[path = "common/sampling_gaussian_oracle.rs"]
mod sampling_gaussian_oracle;
#[allow(dead_code)]
#[path = "common/sampling_oracle.rs"]
mod sampling_oracle;
#[allow(dead_code)]
#[path = "common/sampling_walk_oracle.rs"]
mod sampling_walk_oracle;
#[allow(dead_code)]
#[path = "common/sha256_oracle.rs"]
mod sha256_oracle;
#[allow(dead_code)]
#[path = "common/style_aa_band_oracle.rs"]
mod style_aa_band_oracle;
#[allow(dead_code)]
#[path = "common/style_bevel_chisel_oracle.rs"]
mod style_bevel_chisel_oracle;
#[allow(dead_code)]
#[path = "common/style_bevel_smooth_oracle.rs"]
mod style_bevel_smooth_oracle;
#[allow(dead_code)]
#[path = "common/style_blend_if_oracle.rs"]
mod style_blend_if_oracle;
#[allow(dead_code)]
#[path = "common/style_composite_landing_oracle.rs"]
mod style_composite_landing_oracle;
#[allow(dead_code)]
#[path = "common/style_composite_oracle.rs"]
mod style_composite_oracle;
#[allow(dead_code)]
#[path = "common/style_contour_oracle.rs"]
mod style_contour_oracle;
#[allow(dead_code)]
#[path = "common/style_fx_bevel_emboss_oracle.rs"]
mod style_fx_bevel_emboss_oracle;
#[allow(dead_code)]
#[path = "common/style_fx_color_overlay_oracle.rs"]
mod style_fx_color_overlay_oracle;
#[allow(dead_code)]
#[path = "common/style_fx_drop_shadow_oracle.rs"]
mod style_fx_drop_shadow_oracle;
#[allow(dead_code)]
#[path = "common/style_fx_gradient_overlay_oracle.rs"]
mod style_fx_gradient_overlay_oracle;
#[allow(dead_code)]
#[path = "common/style_fx_inner_glow_oracle.rs"]
mod style_fx_inner_glow_oracle;
#[allow(dead_code)]
#[path = "common/style_fx_inner_shadow_oracle.rs"]
mod style_fx_inner_shadow_oracle;
#[allow(dead_code)]
#[path = "common/style_fx_outer_glow_oracle.rs"]
mod style_fx_outer_glow_oracle;
#[allow(dead_code)]
#[path = "common/style_fx_pattern_overlay_oracle.rs"]
mod style_fx_pattern_overlay_oracle;
#[allow(dead_code)]
#[path = "common/style_fx_satin_oracle.rs"]
mod style_fx_satin_oracle;
#[allow(dead_code)]
#[path = "common/style_fx_stroke_oracle.rs"]
mod style_fx_stroke_oracle;
#[allow(dead_code)]
#[path = "common/style_glow_gradient_oracle.rs"]
mod style_glow_gradient_oracle;
#[allow(dead_code)]
#[path = "common/style_gradient_oracle.rs"]
mod style_gradient_oracle;
#[allow(dead_code)]
#[path = "common/style_inputs.rs"]
mod style_inputs;
#[allow(dead_code)]
#[path = "common/style_inside_layer_oracle.rs"]
mod style_inside_layer_oracle;
#[allow(dead_code)]
#[path = "common/style_matte_oracle.rs"]
mod style_matte_oracle;
#[allow(dead_code)]
#[path = "common/style_noise_oracle.rs"]
mod style_noise_oracle;
#[allow(dead_code)]
#[path = "common/style_plane_ops_oracle.rs"]
mod style_plane_ops_oracle;
#[allow(dead_code)]
#[path = "common/style_shape_oracle.rs"]
mod style_shape_oracle;
#[allow(dead_code)]
#[path = "common/style_stroke_distance_oracle.rs"]
mod style_stroke_distance_oracle;
#[allow(dead_code)]
#[path = "common/style_stroke_fill_oracle.rs"]
mod style_stroke_fill_oracle;
#[allow(dead_code)]
#[path = "common/style_texture_oracle.rs"]
mod style_texture_oracle;
#[allow(dead_code)]
#[path = "common/tiff_directory_oracle.rs"]
mod tiff_directory_oracle;
#[allow(dead_code)]
#[path = "common/tiff_inputs.rs"]
mod tiff_inputs;
#[allow(dead_code)]
#[path = "common/tiff_layer_block_oracle.rs"]
mod tiff_layer_block_oracle;
#[allow(dead_code)]
#[path = "common/tiff_layers_oracle.rs"]
mod tiff_layers_oracle;
#[allow(dead_code)]
#[path = "common/tiff_pages_oracle.rs"]
mod tiff_pages_oracle;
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
#[path = "common/tile_pool_codec_oracle.rs"]
mod tile_pool_codec_oracle;
#[allow(dead_code)]
#[path = "common/tile_pool_oracle.rs"]
mod tile_pool_oracle;
#[allow(dead_code)]
#[path = "common/vector_mask_combine_oracle.rs"]
mod vector_mask_combine_oracle;
#[allow(dead_code)]
#[path = "common/xmp_inputs.rs"]
mod xmp_inputs;
#[allow(dead_code)]
#[path = "common/xmp_rdf_oracle.rs"]
mod xmp_rdf_oracle;

#[path = "blood_bitmap.rs"]
mod blood_bitmap;
#[path = "blood_cmyk_ops.rs"]
mod blood_cmyk_ops;
#[path = "blood_cmyk_rows.rs"]
mod blood_cmyk_rows;
#[path = "blood_coverage.rs"]
mod blood_coverage;
#[path = "blood_display.rs"]
mod blood_display;
#[path = "blood_duotone.rs"]
mod blood_duotone;
#[path = "blood_icc_colours.rs"]
mod blood_icc_colours;
#[path = "blood_icc_files.rs"]
mod blood_icc_files;
#[path = "blood_icc_looks.rs"]
mod blood_icc_looks;
#[path = "blood_icc_profiles.rs"]
mod blood_icc_profiles;
#[path = "blood_image_files.rs"]
mod blood_image_files;
#[path = "blood_indexed.rs"]
mod blood_indexed;
#[path = "blood_indexed_edge.rs"]
mod blood_indexed_edge;
#[path = "blood_metadata.rs"]
mod blood_metadata;
#[path = "blood_outlines.rs"]
mod blood_outlines;
#[path = "blood_path_trace.rs"]
mod blood_path_trace;
#[path = "blood_paths.rs"]
mod blood_paths;
#[path = "blood_pattern_levels.rs"]
mod blood_pattern_levels;
#[path = "blood_png_files.rs"]
mod blood_png_files;
#[path = "blood_png_stored.rs"]
mod blood_png_stored;
#[path = "blood_psd_records.rs"]
mod blood_psd_records;
#[path = "blood_style_bevel.rs"]
mod blood_style_bevel;
#[path = "blood_style_effects.rs"]
mod blood_style_effects;
#[path = "blood_style_gradient.rs"]
mod blood_style_gradient;
#[path = "blood_style_planes.rs"]
mod blood_style_planes;
#[path = "blood_tiff_files.rs"]
mod blood_tiff_files;
#[path = "blood_tile_pool.rs"]
mod blood_tile_pool;
#[path = "blood_tiles.rs"]
mod blood_tiles;
#[path = "blood_xmp.rs"]
mod blood_xmp;
