//! The port's tests, fourteenth suite: the walks round the style kernels (batch 5-B4). `blood/CLAUDE.md` lists the suites.

#![allow(clippy::duplicate_mod)]

mod common;

#[allow(dead_code)]
#[path = "common/blend_fill_oracle.rs"]
mod blend_fill_oracle;
#[allow(dead_code)]
#[path = "common/blend_oracle.rs"]
mod blend_oracle;
#[allow(dead_code)]
#[path = "common/byte_compositor_oracle.rs"]
mod byte_compositor_oracle;
#[allow(dead_code)]
#[path = "common/clip_unit_oracle.rs"]
mod clip_unit_oracle;
#[allow(dead_code)]
#[path = "common/job_oracle.rs"]
mod job_oracle;
#[allow(dead_code)]
#[path = "common/opacity_byte_oracle.rs"]
mod opacity_byte_oracle;
#[allow(dead_code)]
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
#[path = "common/style_knockout_oracle.rs"]
mod style_knockout_oracle;
#[allow(dead_code)]
#[path = "common/style_stroke_distance_oracle.rs"]
mod style_stroke_distance_oracle;
#[allow(dead_code)]
#[path = "common/styled_compositor_oracle.rs"]
mod styled_compositor_oracle;

#[path = "blood_styled_stacks.rs"]
mod blood_styled_stacks;
