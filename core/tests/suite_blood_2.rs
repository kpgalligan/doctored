//! The Blood port's own tests from its batch 3l on, as `suite_blood` (near its size limit) holds those before: ported
//! kernels against the Rust they replaced (`blood_*`), as one binary.
#![allow(clippy::duplicate_mod)]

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
#[path = "common/job_oracle.rs"]
mod job_oracle;
#[allow(dead_code)]
#[path = "common/kernel_parity.rs"]
mod kernel_parity;
#[allow(dead_code)]
#[path = "common/landmark_region_oracle.rs"]
mod landmark_region_oracle;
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
#[path = "common/random_bits.rs"]
mod random_bits;
#[allow(dead_code)]
#[path = "common/vector_mask_combine_oracle.rs"]
mod vector_mask_combine_oracle;

#[path = "blood_coverage.rs"]
mod blood_coverage;
#[path = "blood_outlines.rs"]
mod blood_outlines;
#[path = "blood_path_trace.rs"]
mod blood_path_trace;
#[path = "blood_paths.rs"]
mod blood_paths;
