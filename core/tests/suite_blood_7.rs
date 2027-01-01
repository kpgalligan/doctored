//! The Blood port's tests from Phase 4.19 on that `suite_blood_5` has no time for: the typed native file's reader against the Rust it
//! replaced (`blood_typed_read*`), as one binary, since it makes, cuts and spoils millions of files.
#![allow(clippy::duplicate_mod)]

mod common;

#[path = "common/cmyk_fixture.rs"]
mod cmyk_fixture;
#[allow(dead_code)]
#[path = "common/doc_perspective_oracle.rs"]
mod doc_perspective_oracle;
#[allow(dead_code)]
#[path = "common/drdc_inputs.rs"]
mod drdc_inputs;
#[allow(dead_code)]
#[path = "common/drdc_oracle.rs"]
mod drdc_oracle;
#[allow(dead_code)]
#[path = "common/gen_variations_oracle.rs"]
mod gen_variations_oracle;
#[path = "common/icc_lut_builders.rs"]
mod icc_lut_builders;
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
#[path = "common/typed_inputs.rs"]
mod typed_inputs;
#[allow(dead_code)]
#[path = "common/typed_plan_oracle.rs"]
mod typed_plan_oracle;
#[allow(dead_code)]
#[path = "common/typed_read_oracle.rs"]
mod typed_read_oracle;
#[allow(dead_code)]
#[path = "common/typed_read_tables_oracle.rs"]
mod typed_read_tables_oracle;
#[allow(dead_code)]
#[path = "common/typed_tables_oracle.rs"]
mod typed_tables_oracle;
#[allow(dead_code)]
#[path = "common/typed_write_oracle.rs"]
mod typed_write_oracle;
#[allow(dead_code)]
#[path = "common/warp_field_oracle.rs"]
mod warp_field_oracle;

#[path = "blood_typed_read.rs"]
mod blood_typed_read;
