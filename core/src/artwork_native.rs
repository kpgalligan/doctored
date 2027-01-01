//! Typed v20 follows the v13 record body, then a u32 embedded-source schema
//! (13/15/17/19), its existing optional RSRC table, and `ADSC`, u32 count,
//! repeated u32 postorder raster index + u32 UTF-8 length + description bytes.
//! Description slots are bounded at 64 KiB, or at the 16 MiB meta cap when the file
//! claims `.rz` word 102 (`large_description_native`), and all references
//! validate before PNG.
//!
//! Validate all records before pixel decode. Description-free files retain older compatible
//! writers. Raw raster replacement, geometry and Assign invalidate descriptions; only the host can
//! restore a corrected description after a native rerender. Shared description allocations count in
//! resource and serialized-capacity plans.
use crate::artwork_document::validate;
use crate::blood;
use crate::drdc::Reader;
use crate::job_control::JobContext;
use crate::precision_document::{Content, PrecisionDocument, PrecisionDocumentLayer};
use crate::precision_native::append_fields;
use std::sync::Arc;

/// Every record's description at its postorder index, ascending.
pub(crate) fn precision_entries(doc: &PrecisionDocument) -> Vec<(usize, &str)> {
    (0..doc.layer_count())
        .filter_map(|i| Some((i, doc.artwork_description(i)?)))
        .collect()
}
pub(crate) fn encode(
    entries: &[(usize, &str)],
    out: &mut Vec<u8>,
    bound: u64,
    job: JobContext<'_>,
) -> Result<(), String> {
    let head = |fields, _| blood::artwork_table_head(entries.len(), fields);
    append_fields(out, head, &[], bound, job)?;
    for &(index, text) in entries {
        validate(text)?;
        let entry = |fields, _| blood::artwork_table_entry(index, text.len(), fields);
        append_fields(out, entry, &[text.as_bytes()], bound, job)?;
    }
    Ok(())
}
/// The ADSC table, each entry at most `cap` bytes (`MAX_DESCRIPTION`, or
/// `MAX_LARGE_DESCRIPTION` under word 102).
pub(crate) fn parse<'a>(
    reader: &mut Reader<'a>,
    records: usize,
    cap: usize,
) -> Result<Vec<(usize, &'a str)>, String> {
    let mut count = 0;
    reader.lend(|context, cursor, [], refusal| {
        blood::artwork_table_open(context, cursor, records, &mut count, refusal)
    })?;
    let mut out = Vec::with_capacity(count);
    let mut least = 0;
    for _ in 0..count {
        let (mut index, mut place) = (0, 0);
        let (takes, []) = reader.lend(|context, cursor, [], refusal| {
            blood::artwork_table_read(
                context, cursor, least, records, cap, &mut index, &mut place, refusal,
            )
        })?;
        let text = std::str::from_utf8(takes[place])
            .map_err(|_| "typed artwork description is not UTF-8")?;
        out.push((index, text));
        least = index + 1;
    }
    Ok(out)
}
pub(crate) fn attach(
    layers: &mut [PrecisionDocumentLayer],
    descriptions: &[(usize, &str)],
    index: &mut usize,
) -> Result<(), String> {
    for layer in layers {
        if let Content::Group(children) | Content::PassThrough(children) = &mut layer.content {
            attach(Arc::make_mut(children).as_mut_slice(), descriptions, index)?;
        }
        if let Ok(found) = descriptions.binary_search_by_key(index, |(i, _)| *i) {
            if (layer.source().is_none() && layer.cmyk_source().is_none())
                || layer.retained_source.is_some()
            {
                return Err("artwork description requires an ordinary raster fallback".into());
            }
            layer.description = Some(Arc::new(descriptions[found].1.to_owned()));
        }
        *index += 1;
    }
    Ok(())
}
