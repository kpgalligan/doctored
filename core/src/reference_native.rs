//! The conditional layer REFERENCE POINT word and table: Photoshop's
//! `fxrp`, each layer's point moved by its translations and mapped by Image
//! Size, Canvas Size, Crop, the angled crop, turns, flips and Free Transform
//! (`reference_point`; `Layer::reference`,
//! the typed `PrecisionDocumentLayer::reference`), which
//! is where a linked Pattern Overlay set without an anchor anchors
//! (`style_pattern`'s Placement). `label_native.rs` is the shape this follows.
//!
//! Word 91 is one number at both depths: in a byte file the FIRST word inside
//! 45 (ahead of 90), in a typed file the word right after the CMYK slot
//! (ahead of 90). Its table, `LREF`, is u32 schema 1, u32 count (1..=records),
//! then count × (u32 record index strictly ascending, i32 x, i32 y), never
//! (0, 0): in a byte file the last table before LIDS, in a typed file after
//! every prior tail but CMYK's and LIDS. The byte index is the bottom-first
//! layer index, the typed one the postorder record index (`LLBL`'s).
//!
//! Both are written ONLY when some record's reference is not (0, 0), so a
//! document whose layers never moved is byte-for-byte the prior writer's
//! file. A pre-91 reader refuses the word by its number (`DRDC_VERSION` stays
//! 89, as with word 90). A bad schema, count, order, index or a (0, 0) point
//! refuses before any pixel decodes, as every other conditional table does.
//!
//! The table's layout, its size and its checks are Blood's, both ways (`blood/reference_native.blood`); what a document has is found here.
use crate::doc::DrDocument;
use crate::drdc::Reader;
use crate::job_control::JobContext;
use crate::precision_document::PrecisionDocument;
use crate::precision_native::append_fields;

pub const BYTE_VERSION: u32 = 91;
pub const PRECISION_VERSION: u32 = 91;

/// One table entry: a record index and its reference point.
pub(crate) type Entry = (usize, (i32, i32));

/// Bottom-first (index, reference) pairs for every moved byte entry, ascending.
pub(crate) fn byte_entries(document: &DrDocument) -> Vec<Entry> {
    document
        .layers
        .iter()
        .enumerate()
        .filter(|(_, layer)| layer.reference != (0, 0))
        .map(|(i, layer)| (i, layer.reference))
        .collect()
}

/// Postorder (index, reference) pairs for every moved typed record, ascending.
pub(crate) fn precision_entries(document: &PrecisionDocument) -> Vec<Entry> {
    (0..document.layer_count())
        .filter_map(|i| {
            let reference = document.layer(i).map_or((0, 0), |l| l.reference());
            (reference != (0, 0)).then_some((i, reference))
        })
        .collect()
}

/// The word and the table's size together (4 + 12 + 12 · count), or 0 when
/// neither is written.
pub(crate) fn header_bytes(count: usize) -> u64 {
    let mut out = 0;
    crate::blood::reference_size(count, &mut out);
    out
}

pub(crate) fn encode(
    entries: &[Entry],
    out: &mut Vec<u8>,
    bound: u64,
    job: JobContext<'_>,
) -> Result<(), String> {
    let (indices, points): (Vec<_>, Vec<_>) =
        (entries.iter().map(|&(index, (x, y))| (index, [x, y]))).unzip();
    let layout = |fields, _| crate::blood::reference_encode(&indices, &points, fields);
    append_fields(out, layout, &[], bound, job)
}

pub(crate) fn parse(
    reader: &mut Reader<'_>,
    records: usize,
    job: JobContext<'_>,
) -> Result<Vec<Entry>, String> {
    let (_, [entries]) = reader.lend(|context, cursor, [entries], refusal| {
        let job = crate::blood::host(&job);
        crate::blood::reference_parse(context, cursor, records, job, entries, refusal)
    })?;
    // Each coordinate is an i32, which an f64 holds as it is.
    let points = entries.points.iter().map(|&[x, y]| (x as i32, y as i32));
    Ok(entries.counts.iter().copied().zip(points).collect())
}
