//! `vector_mask_combine` as the core ran it before Blood, for `blood_coverage.rs`.

use crate::path_geometry_oracle::SubpathOp;

/// The operation a length record's operation word names
/// (`psd_path_records`), `None` for an unknown one.
pub fn op_from_word(word: i16) -> Option<SubpathOp> {
    match word {
        0 => Some(SubpathOp::Exclude),
        1 => Some(SubpathOp::Unite),
        2 => Some(SubpathOp::Subtract),
        3 => Some(SubpathOp::Intersect),
        _ => None,
    }
}

/// [`op_from_word`]'s inverse: the length record's word for `op`.
pub fn word_of(op: SubpathOp) -> i16 {
    match op {
        SubpathOp::Exclude => 0,
        SubpathOp::Unite => 1,
        SubpathOp::Subtract => 2,
        SubpathOp::Intersect => 3,
    }
}
