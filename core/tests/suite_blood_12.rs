//! The codec crate's tests, Phase 4b: what it answers against the libraries it wraps (`blood_*`), as one binary.
#![allow(clippy::duplicate_mod)]

#[path = "common/blocks_left.rs"]
mod blocks_left;

#[path = "common/cmyk_jpeg_builder.rs"]
mod cmyk_jpeg_builder;
#[path = "common/inflate_oracle.rs"]
mod inflate_oracle;
#[allow(dead_code)]
#[path = "common/random_bits.rs"]
mod random_bits;

#[path = "blood_codecs.rs"]
mod blood_codecs;
