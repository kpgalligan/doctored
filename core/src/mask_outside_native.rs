//! Conditional outside-mask wrappers. DRDC28 (byte) /29 (typed) inserts its
//! u32 version before the exact prior version/body. After every prior tail:
//! `MOUT`, u32 schema=1, u32 count, strictly ascending u32 record indexes.
//! Each entry means raw outside coverage255; absent entries mean0. Every
//! referenced record must own a mask. Empty/noncanonical tables refuse before
//! decoded pixels allocate. Default-only documents keep their exact old writer.
//!
//! Conditional byte28/typed29 MOUT wrappers retain outside255 after compatible prior tails,
//! preflight before pixels and restore exact prior writers for default-only masks.
//!
//! The table's layout, its size and its checks are Blood's, both ways (`blood/mask_outside_native.blood`); what a document has is found here.
use crate::drdc::Reader;
use crate::job_control::JobContext;
use crate::precision_document::PrecisionDocument;
use crate::precision_native::append_fields;

pub const BYTE_VERSION: u32 = 28;
pub const PRECISION_VERSION: u32 = 29;

pub(crate) fn byte_indices(document: &crate::doc::DrDocument) -> Vec<usize> {
    document
        .layers
        .iter()
        .enumerate()
        .filter_map(|(i, layer)| {
            (layer.mask.is_some() && layer.mask_properties.outside_coverage == 255).then_some(i)
        })
        .collect()
}
pub(crate) fn precision_indices(document: &PrecisionDocument) -> Vec<usize> {
    (0..document.layer_count())
        .filter(|&i| {
            document
                .layer(i)
                .and_then(|l| l.mask())
                .is_some_and(|m| m.properties().outside_coverage == 255)
        })
        .collect()
}
pub(crate) fn header_bytes(count: usize) -> u64 {
    let mut out = 0;
    crate::blood::mask_outside_size(count, &mut out);
    out
}
pub(crate) fn encode(
    indices: &[usize],
    out: &mut Vec<u8>,
    bound: u64,
    job: JobContext<'_>,
) -> Result<(), String> {
    let layout = |fields, _| crate::blood::mask_outside_encode(indices, fields);
    append_fields(out, layout, &[], bound, job)
}
pub(crate) fn parse(
    reader: &mut Reader<'_>,
    records: usize,
    job: JobContext<'_>,
) -> Result<Vec<usize>, String> {
    let (_, [indices]) = reader.lend(|context, cursor, [entries], refusal| {
        let job = crate::blood::host(&job);
        crate::blood::mask_outside_parse(context, cursor, records, job, entries, refusal)
    })?;
    Ok(indices.counts)
}
