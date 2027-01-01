//! Conditional RSPJ table for retained projective master mappings. The
//! legacy RSRC transform slot remains affine and is written as identity for
//! these bindings. This table is parsed before any fallback PNG allocation.
//!
//! A projective binding writes conditional byte word 51 or typed word 52 immediately inside
//! identity 45/46, with a strict `RSPJ` table before `LIDS`; affine/source-free files keep their
//! legacy bytes.
//!
//! The table's layout, its size and its checks are Blood's, both ways (`blood/source_transform_native.blood`); what a document has is found here.

use crate::blood;
use crate::drdc::Reader;
use crate::native_sources::{Binding, PendingSources};
use crate::native_stream::laid;
use crate::source_transform::SourceTransform;

pub(crate) const BYTE_VERSION: u32 = 51;
pub(crate) const PRECISION_VERSION: u32 = 52;

pub(crate) fn entries(bindings: &[Binding]) -> Vec<(u32, [f64; 9])> {
    let mut entries: Vec<_> = bindings
        .iter()
        .filter_map(|binding| match binding.transform {
            SourceTransform::Projective(matrix) => Some((binding.layer as u32, matrix)),
            SourceTransform::Affine(_) => None,
        })
        .collect();
    entries.sort_unstable_by_key(|entry| entry.0);
    entries
}

/// A pending binding as the table's reader asks of it (`Bound` in `blood/source_transform_native.blood`).
#[repr(C)]
pub(crate) struct Bound {
    layer: u64,
    width: u32,
    height: u32,
    identity: u64,
}

pub(crate) fn encoded_len(count: usize) -> u64 {
    let mut out = 0;
    blood::source_map_size(count, &mut out);
    out
}

pub(crate) fn encode(entries: &[(u32, [f64; 9])]) -> Result<Vec<u8>, String> {
    let (indices, matrices): (Vec<_>, Vec<_>) = (entries.iter())
        .map(|&(index, matrix)| (index as usize, matrix))
        .unzip();
    let layout = |table, refusal| blood::source_map_encode(&indices, &matrices, table, refusal);
    Ok(laid(layout)?.bytes)
}

pub(crate) fn parse(
    reader: &mut Reader<'_>,
    sources: &mut PendingSources<'_>,
    records: usize,
) -> Result<(), String> {
    let bindings: Vec<_> = (sources.bindings.iter())
        .map(|binding| {
            let (width, height) = sources.assets[binding.asset].dimensions;
            let identity = binding.transform == SourceTransform::Affine([1., 0., 0., 1., 0., 0.]);
            Bound {
                layer: binding.layer as u64,
                width,
                height,
                identity: identity.into(),
            }
        })
        .collect();
    let (_, [maps]) = reader.lend(|context, cursor, [maps], refusal| {
        blood::source_map_parse(context, cursor, &bindings, records, maps, refusal)
    })?;
    for (&binding, &matrix) in maps.counts.iter().zip(maps.numbers.as_chunks::<9>().0) {
        sources.bindings[binding].transform = SourceTransform::Projective(matrix);
    }
    Ok(())
}
