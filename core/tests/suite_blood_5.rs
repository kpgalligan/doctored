//! The Blood port's tests from Phase 4.8 on that `suite_blood_3` has no time for: the native file's reader against the Rust it
//! replaced (`blood_drdc_read*`), as one binary, since it cuts and spoils thousands of files on disk.
#![allow(clippy::duplicate_mod)]

#[path = "common/blocks_left.rs"]
mod blocks_left;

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
#[path = "common/gen_variations_oracle.rs"]
mod gen_variations_oracle;
#[allow(dead_code)]
#[path = "common/job_oracle.rs"]
mod job_oracle;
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
#[path = "common/precision_png_oracle.rs"]
mod precision_png_oracle;
#[allow(dead_code)]
#[path = "common/random_bits.rs"]
mod random_bits;
#[allow(dead_code)]
#[path = "common/source_transform_oracle.rs"]
mod source_transform_oracle;
#[allow(dead_code)]
#[path = "common/typed_plan_oracle.rs"]
mod typed_plan_oracle;
#[allow(dead_code)]
#[path = "common/typed_tables_oracle.rs"]
mod typed_tables_oracle;
#[allow(dead_code)]
#[path = "common/typed_write_oracle.rs"]
mod typed_write_oracle;
#[allow(dead_code)]
#[path = "common/warp_field_oracle.rs"]
mod warp_field_oracle;

#[path = "blood_drdc_read.rs"]
mod blood_drdc_read;
#[path = "blood_drdc_readers.rs"]
mod blood_drdc_readers;
#[path = "blood_typed_layout.rs"]
mod blood_typed_layout;
#[path = "blood_typed_plan.rs"]
mod blood_typed_plan;
#[path = "blood_typed_tables.rs"]
mod blood_typed_tables;
