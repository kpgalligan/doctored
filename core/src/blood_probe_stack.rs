//! The rules of a stack's depths (`blood/doc_group.blood`) as Rust's own readers ask them, for their parity test (`core/tests/blood_document_stack.rs`).
//! Nothing else calls this.

use std::ops::Range;

use crate::doc::Layer;
use crate::{doc_group, doc_structure};

pub fn subtree(layers: &[Layer], idx: usize) -> Range<usize> {
    doc_group::subtree(layers, idx)
}

pub fn parent(layers: &[Layer], idx: usize) -> Option<usize> {
    doc_group::parent(layers, idx)
}

pub fn level_range(layers: &[Layer], idx: usize) -> Range<usize> {
    doc_group::level_range(layers, idx)
}

/// Each unit's start and its entry.
pub fn units(layers: &[Layer], range: Range<usize>, depth: u16) -> Vec<(usize, usize)> {
    let units = doc_group::units(layers, range, depth);
    units.iter().map(|unit| (unit.start, unit.idx)).collect()
}

pub fn independent_roots(layers: &[Layer], idx: &[usize]) -> Option<Vec<usize>> {
    doc_structure::independent_roots(layers, idx)
}
