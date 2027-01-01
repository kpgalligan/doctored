//! Phase 5 of the Blood port: counted blocks, the tile store and the byte rasters over them, against the Rust they replaced (`blood_*`), as one
//! binary. What a call that goes wrong leaves is `block_faults`'s, a process of its own.
#![allow(clippy::duplicate_mod)]

mod common;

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
#[path = "common/tile_store_oracle.rs"]
mod tile_store_oracle;

#[path = "blood_blocks.rs"]
mod blood_blocks;
#[path = "blood_raster.rs"]
mod blood_raster;
#[path = "blood_raster_blocks.rs"]
mod blood_raster_blocks;
#[path = "blood_tile_store.rs"]
mod blood_tile_store;
