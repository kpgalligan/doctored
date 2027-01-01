//! The Blood port's own tests of Phase 4's second lane, the PSD files, from 4.9 on (`suite_blood_3` holds the first lane's): ported code
//! against the Rust it replaced (`blood_*`), as one binary.
#![allow(clippy::duplicate_mod)]

mod common;

#[allow(dead_code)]
#[path = "common/random_bits.rs"]
mod random_bits;
#[allow(dead_code)]
#[path = "common/tiff_inputs.rs"]
mod tiff_inputs;

#[path = "blood_psd_layers.rs"]
mod blood_psd_layers;
