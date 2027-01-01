//! Conditional layer-label wrappers. DRDC41 (byte) /42 (typed) is the
//! OUTERMOST version word — it inserts its u32 before the exact prior
//! version/body, 38/40 included, so every earlier optional feature keeps its
//! own framing — and appends one table after every prior tail: `LLBL`, u32
//! schema=1, u32 count, then count pairs of u32 record index (strictly
//! ascending) and u32 label code (1..=7). `evaluation_native.rs` is the shape
//! this follows.
//!
//! The byte index is the bottom-first layer index (`MOUT`'s convention); the
//! typed index is the postorder record index (`LCLP`'s). The table is written
//! ONLY when some entry carries a label: a document with none is byte-for-byte
//! the file the prior writer made, first word included. Code 0 is therefore
//! never written and is refused on read — an entry in the one table that
//! exists to say "labelled" cannot say "unlabelled". An empty or noncanonical
//! table, a code above 7 and a trailing word all refuse BEFORE a single PNG is
//! decoded, as every other conditional table does.
//!
//! `label_native` is the outermost conditional `.rz` wrapper — byte 41 / typed 42 before every
//! prior version word, 38/40 included, and one `LLBL` table after every prior tail (`u32` schema 1,
//! `u32` count, then count pairs of ascending `u32` index and `u32` code 1…7) — following
//! `evaluation_native.rs`'s shape. The byte index is the bottom-first layer index (`MOUT`'s
//! convention), the typed one the postorder record index (`LCLP`'s). Written ONLY when some entry
//! carries a label, so an unlabelled document's bytes are exactly the prior writer's and releasing
//! the last label restores them; code 0, an empty or noncanonical table, a code above 7 and a
//! trailing word refuse before any PNG decodes.
//!
//! The table's layout, its size and its checks are Blood's, both ways (`blood/label_native.blood`); what a document has is found here.
use crate::doc::DrDocument;
use crate::drdc::Reader;
use crate::job_control::JobContext;
use crate::precision_document::PrecisionDocument;
use crate::precision_native::append_fields;

pub const BYTE_VERSION: u32 = 41;
pub const PRECISION_VERSION: u32 = 42;

/// Bottom-first (index, code) pairs for every labelled byte entry, ascending.
pub(crate) fn byte_entries(document: &DrDocument) -> Vec<(usize, u8)> {
    document
        .layers
        .iter()
        .enumerate()
        .filter(|(_, layer)| layer.label != 0)
        .map(|(i, layer)| (i, layer.label))
        .collect()
}

/// Postorder (index, code) pairs for every labelled typed record, ascending.
pub(crate) fn precision_entries(document: &PrecisionDocument) -> Vec<(usize, u8)> {
    (0..document.layer_count())
        .filter_map(|i| {
            let label = document.layer(i).map_or(0, |l| l.label());
            (label != 0).then_some((i, label))
        })
        .collect()
}

/// The table's own size, or 0 when it is not written.
pub(crate) fn header_bytes(count: usize) -> u64 {
    let mut out = 0;
    crate::blood::label_size(count, &mut out);
    out
}

pub(crate) fn encode(
    entries: &[(usize, u8)],
    out: &mut Vec<u8>,
    bound: u64,
    job: JobContext<'_>,
) -> Result<(), String> {
    let entries: Vec<_> = (entries.iter())
        .map(|&(index, label)| [index, label.into()])
        .collect();
    let layout = |fields, _| crate::blood::label_encode(&entries, fields);
    append_fields(out, layout, &[], bound, job)
}

pub(crate) fn parse(
    reader: &mut Reader<'_>,
    records: usize,
    job: JobContext<'_>,
) -> Result<Vec<(usize, u8)>, String> {
    let (_, [entries]) = reader.lend(|context, cursor, [entries], refusal| {
        let job = crate::blood::host(&job);
        crate::blood::label_parse(context, cursor, records, job, entries, refusal)
    })?;
    let entries = entries.counts.as_chunks::<2>().0.iter();
    Ok(entries.map(|&[index, code]| (index, code as u8)).collect())
}
