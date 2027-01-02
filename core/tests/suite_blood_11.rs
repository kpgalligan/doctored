//! Phase 5 of the Blood port: counted blocks, the tile store, the byte rasters over them and the byte document's compositor, against the Rust they
//! replaced (`blood_*`), as one binary. What a call that goes wrong leaves is `block_faults`'s, a process of its own.
#![allow(clippy::duplicate_mod)]

mod common;

#[allow(dead_code)]
#[path = "common/blend_fill_oracle.rs"]
mod blend_fill_oracle;
#[allow(dead_code)]
#[path = "common/blend_oracle.rs"]
mod blend_oracle;
#[path = "common/byte_compositor_oracle.rs"]
mod byte_compositor_oracle;
#[allow(dead_code)]
#[path = "common/clip_unit_oracle.rs"]
mod clip_unit_oracle;
#[allow(dead_code)]
#[path = "common/composite_region_oracle.rs"]
mod composite_region_oracle;
#[allow(dead_code)]
#[path = "common/gray_raster_oracle.rs"]
mod gray_raster_oracle;
#[allow(dead_code)]
#[path = "common/job_oracle.rs"]
mod job_oracle;
#[allow(dead_code)]
#[path = "common/layer_raster_oracle.rs"]
mod layer_raster_oracle;
#[allow(dead_code)]
#[path = "common/opacity_byte_oracle.rs"]
mod opacity_byte_oracle;
#[path = "common/random_stacks.rs"]
mod random_stacks;
#[allow(dead_code)]
#[path = "common/stack_parity.rs"]
mod stack_parity;
#[allow(dead_code)]
#[path = "common/style_blend_if_oracle.rs"]
mod style_blend_if_oracle;
#[allow(dead_code)]
#[path = "common/style_composite_oracle.rs"]
mod style_composite_oracle;
#[allow(dead_code)]
#[path = "common/style_inside_layer_oracle.rs"]
mod style_inside_layer_oracle;
#[allow(dead_code)]
#[path = "common/style_stroke_distance_oracle.rs"]
mod style_stroke_distance_oracle;
#[allow(dead_code)]
#[path = "common/styled_compositor_oracle.rs"]
mod styled_compositor_oracle;
#[allow(dead_code)]
#[path = "common/tile_store_oracle.rs"]
mod tile_store_oracle;

#[path = "blood_blocks.rs"]
mod blood_blocks;
#[path = "blood_compositor.rs"]
mod blood_compositor;
#[path = "blood_raster.rs"]
mod blood_raster;
#[path = "blood_raster_blocks.rs"]
mod blood_raster_blocks;
#[path = "blood_region.rs"]
mod blood_region;
#[path = "blood_tile_store.rs"]
mod blood_tile_store;
