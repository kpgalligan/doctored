//! Phase 5 of the Blood port, from 5-3 on: the byte document's two forms and the stack's operations over its blocks (`blood_*`), as one binary. What a
//! call that goes wrong leaves is `block_faults`'s.

mod common;

#[path = "common/full_stacks.rs"]
mod full_stacks;
#[path = "common/random_stacks.rs"]
mod random_stacks;

#[path = "blood_document.rs"]
mod blood_document;
