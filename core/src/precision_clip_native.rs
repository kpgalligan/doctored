//! Conditional typed clipping wrapper. DRDC32 inserts its u32 version before
//! the exact prior version/body (mask29, a blend version or a body version).
//! After every prior tail, including `MOUT`: `LCLP`, u32 schema=1, u32 count,
//! strictly ascending u32 postorder record indexes. Each entry means the record
//! is a clipping member (`clipped = true`); absent entries mean false. Any
//! record kind may carry the flag; a baseless flag is stored, as in byte
//! documents. Empty/noncanonical tables refuse before decoded pixels allocate.
//! Documents without a flag keep their exact prior writer.
//!
//! the typed `clipped` flag's conditional native v32 wrapper: the outermost version word, then the
//! `LCLP` schema1 table of ascending postorder indices after MOUT (`32 → 29 → 31 → body/tails →
//! LBLD → MOUT → LCLP`). Any record kind may carry the flag; empty/noncanonical tables refuse
//! before PNG decode; releasing the last flag restores the prior writer's exact bytes. Clip units
//! render in `precision_render.rs` through `PrecisionLayer::with_clipped_members` with the byte
//! `composite_walk.blood`'s `clip_group` rule, derived per level in `precision_document::render_layers` from
//! `clipped` alone.
use crate::blood;
use crate::drdc::Reader;
use crate::job_control::JobContext;
use crate::precision_document::PrecisionDocument;
use crate::precision_native::append_fields;

pub const PRECISION_VERSION: u32 = 32;

/// Postorder indices of every clipped record, ascending.
pub(crate) fn precision_indices(document: &PrecisionDocument) -> Vec<usize> {
    (0..document.layer_count())
        .filter(|&i| document.layer(i).is_some_and(|l| l.clipped()))
        .collect()
}
pub(crate) fn encode(
    indices: &[usize],
    out: &mut Vec<u8>,
    bound: u64,
    job: JobContext<'_>,
) -> Result<(), String> {
    let layout = |fields, _| blood::clip_encode(indices, fields);
    append_fields(out, layout, &[], bound, job)
}
pub(crate) fn parse(
    reader: &mut Reader<'_>,
    records: usize,
    job: JobContext<'_>,
) -> Result<Vec<usize>, String> {
    let (_, [indices]) = reader.lend(|context, cursor, [entries], refusal| {
        let job = blood::host(&job);
        blood::clip_parse(context, cursor, records, job, entries, refusal)
    })?;
    Ok(indices.counts)
}
