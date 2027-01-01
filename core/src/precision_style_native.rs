//! Conditional typed layer-style wrapper. DRDC36 inserts its u32 version
//! before the exact prior version/body (Blend If35, clipping32, mask29, a
//! blend version or a body version) and is never nested inside any of them.
//! After every prior tail, including `LBIF`: `LSTY`, u32 schema=1, u32 count
//! ≥ 1, then entries of u32 postorder index (strictly ascending), u32 length
//! (1..=`MAX_STYLE_JSON_LEN`) and that many bytes of the style's CANONICAL
//! JSON (`LayerStyle::to_json`: `fill_opacity`, `blend_if` null, the effects
//! with every key). Entries belong to raster or isolated-group records only;
//! a non-canonical body (unknown key, unknown `type`, reordered or shortened
//! keys), a Blend If inside the style, an identity style, an empty or
//! non-ascending table and a plane past `MAX_PIXELS` (checked at the attach
//! walk against the record's declared dimensions) refuse before decoded
//! pixels allocate. Documents without a style keep their exact prior writer.
//!
//! Native v36 is the outermost word, never nested, then the `LSTY` schema1 table after `LBIF` (`36
//! → 35 → 32 → 29 → 34 → body/tails → … → LBIF → LSTY`) of canonical `to_json` bodies (`to_json()
//! == stored` is the frozen whitelist); releasing the last style restores the prior writer's exact
//! bytes.
//!
//! An entry whose style holds native pattern samples (`pattern_samples_native`, word 115) may
//! reach `MAX_SAMPLES_STYLE_JSON_LEN`; the reader admits a body past `MAX_STYLE_JSON_LEN` only in
//! a file that claims word 115, and only when the parsed style holds samples, so every body the
//! writer emits reads back and no other body grows.
use std::sync::Arc;

use crate::blood;
use crate::blood_host::refusable;
use crate::drdc::Reader;
use crate::job_control::JobContext;
use crate::pattern_samples_native::holds_samples;
use crate::precision_document::PrecisionDocument;
use crate::precision_native::append_fields;
use crate::style::LayerStyle;

pub const PRECISION_VERSION: u32 = 36;
/// The largest canonical style body an entry may carry: the effects with
/// 32-stop gradients are a few kilobytes, and a Pattern Overlay's custom
/// tile is at most 512² × 4 bytes as base64, 1,398,104 bytes; 2 MiB
/// holds that with every other effect beside it. A style holding native
/// pattern samples takes `MAX_SAMPLES_STYLE_JSON_LEN` instead (module doc).
pub(crate) const MAX_STYLE_JSON_LEN: usize = 2 * 1024 * 1024;

/// A style's canonical JSON at its record's postorder index, and whether it holds native pattern samples, which says its cap
/// (module doc).
pub(crate) type Entry = (usize, String, bool);

/// The entry of every record that carries a style, ascending.
pub(crate) fn precision_entries(document: &PrecisionDocument) -> Vec<Entry> {
    (0..document.layer_count())
        .filter_map(|i| {
            let style = document.layer(i)?.style()?;
            Some((i, style.to_json(), holds_samples(style)))
        })
        .collect()
}
pub(crate) fn encode(
    entries: &[Entry],
    out: &mut Vec<u8>,
    bound: u64,
    job: JobContext<'_>,
) -> Result<(), String> {
    if entries.is_empty() {
        return Ok(());
    }
    let head = |fields, _| blood::layer_style_head(entries.len(), fields);
    append_fields(out, head, &[], bound, job)?;
    for (index, json, samples) in entries {
        let entry = |fields, refusal| {
            blood::layer_style_entry(*index, json.len(), *samples, fields, refusal)
        };
        append_fields(out, entry, &[json.as_bytes()], bound, job)?;
    }
    Ok(())
}
/// The `LSTY` table of a file with `records` records; `samples` is whether
/// the file claims word 115 (module doc).
pub(crate) fn parse(
    reader: &mut Reader<'_>,
    records: usize,
    samples: bool,
    job: JobContext<'_>,
) -> Result<Vec<(usize, Arc<LayerStyle>)>, String> {
    let mut count = 0;
    reader.lend(|context, cursor, [], refusal| {
        blood::layer_style_open(context, cursor, records, &mut count, refusal)
    })?;
    let mut out: Vec<(usize, Arc<LayerStyle>)> = Vec::with_capacity(count);
    for _ in 0..count {
        job.check()?;
        let least = out.last().map_or(0, |&(previous, _)| previous + 1);
        let (mut index, mut place) = (0, 0);
        let (takes, []) = reader.lend(|context, cursor, [], refusal| {
            blood::layer_style_read(
                context, cursor, least, records, samples, &mut index, &mut place, refusal,
            )
        })?;
        let bytes = takes[place];
        let text = std::str::from_utf8(bytes)
            .map_err(|_| "native layer style body is not UTF-8".to_string())?;
        let style = LayerStyle::from_json(text)
            .map_err(|e| format!("invalid native layer style body: {e}"))?;
        let held = holds_samples(&style);
        refusable(|refusal| blood::layer_style_length(bytes.len(), held, refusal))?;
        if style.blend_if.is_some() {
            return Err("native layer style body carries a Blend If".into());
        }
        if style.is_identity() {
            return Err("invalid native layer style identity entry".into());
        }
        if style.to_json().as_bytes() != bytes {
            return Err("native layer style body is not canonical".into());
        }
        out.push((index, Arc::new(style)));
    }
    Ok(out)
}
