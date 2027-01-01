//! Conditional typed Blend If wrapper. DRDC35 inserts its u32 version before
//! the exact prior version/body (clipping32, mask29, a blend version or a body
//! version) and is never nested inside any of them. After every prior tail,
//! including `LCLP`: `LBIF`, u32 schema=1, u32 count, then entries of u32
//! postorder index (strictly ascending), u32 channel (0 gray, 1 red, 2 green,
//! 3 blue; a CMYK document's 4 cyan, 5 magenta, 6 yellow, 7 black, #1 —
//! refused in any other document), `[u8; 4]` this-layer ramp and `[u8; 4]` underlying ramp. Entries
//! belong to raster or isolated-group records only; an identity entry, an
//! unordered ramp, an unknown channel and an empty/noncanonical table refuse
//! before decoded pixels allocate. Documents without a Blend If keep their
//! exact prior writer.
//!
//! SCHEMA 2 (written iff some entry holds more than one range;
//! otherwise schema 1, byte-identical): `LBIF`, u32 2, u32 count, entries of
//! u32 postorder index (strictly ascending), u32 n (1..=8), then n × (u32
//! channel code as in schema 1, `[u8; 4]` this-layer ramp, `[u8; 4]`
//! underlying ramp), channels strictly ascending, no identity range. It is
//! claimed by word 101 (`blend_if_channels_native`): schema 2 without the
//! word is the schema refusal ending in that word's refusal, a schema 2 table with no entry of n ≥ 2 is
//! "noncanonical native blend-if schema", an n out of range "invalid native
//! blend-if range count", a channel out of order "invalid native blend-if
//! channel order", and an identity range the schema 1 identity refusal —
//! every one before any PNG decodes.
//!
//! the conditional native v35 wrapper — the outermost version word, never nested, then the `LBIF`
//! schema1 table after `LCLP` (`35 → 32 → 29 → 34 → body/tails → LBLD6 → MOUT → LCLP → LBIF`);
//! empty/noncanonical/identity entries refuse before PNG decode (every record kind may hold one,
//! a Pass Through group included); releasing the last Blend If restores the prior writer's exact bytes.
use crate::blood;
use crate::drdc::Reader;
use crate::job_control::JobContext;
use crate::precision_document::PrecisionDocument;
use crate::precision_native::append_fields;
use crate::style::{BlendIf, BlendIfChannel, BlendIfRange};
use crate::style_blend_if::ranges;

pub const PRECISION_VERSION: u32 = 35;

/// The channel codes: 0 gray, 1 red, 2 green, 3 blue and (#1, a CMYK
/// document's plates, under DRDC 86) 4 cyan, 5 magenta, 6 yellow, 7 black.
const CHANNELS: [BlendIfChannel; 8] = [
    BlendIfChannel::Gray,
    BlendIfChannel::Red,
    BlendIfChannel::Green,
    BlendIfChannel::Blue,
    BlendIfChannel::Cyan,
    BlendIfChannel::Magenta,
    BlendIfChannel::Yellow,
    BlendIfChannel::Black,
];

/// Postorder indices and Blend If of every record that carries one, ascending.
pub(crate) fn precision_entries(document: &PrecisionDocument) -> Vec<(usize, BlendIf)> {
    (0..document.layer_count())
        .filter_map(|i| Some((i, document.layer(i)?.blend_if()?)))
        .collect()
}

/// Schema 1 when every entry holds one range (the prior writer's exact
/// bytes), else schema 2 (module doc).
pub(crate) fn encode(
    entries: &[(usize, BlendIf)],
    out: &mut Vec<u8>,
    bound: u64,
    job: JobContext<'_>,
) -> Result<(), String> {
    if entries.is_empty() {
        return Ok(());
    }
    let several = entries.iter().any(|(_, b)| b.is_multichannel());
    let head = |fields, _| blood::layer_blend_if_head(several, entries.len(), fields);
    append_fields(out, head, &[], bound, job)?;
    for (index, blend_if) in entries {
        let (ranges, count) = ranges(blend_if);
        let ranges = &ranges[..count];
        let entry =
            |fields, refusal| blood::layer_blend_if_entry(*index, ranges, several, fields, refusal);
        append_fields(out, entry, &[], bound, job)?;
    }
    Ok(())
}

/// One range: its channel's code and its two ramps.
fn range(bytes: &[u8; 9]) -> BlendIfRange {
    let &[channel, a, b, c, d, e, f, g, h] = bytes;
    BlendIfRange {
        // Blood has found the code to be a channel's.
        channel: CHANNELS[usize::from(channel)],
        this_layer: [a, b, c, d],
        underlying: [e, f, g, h],
    }
}

/// The `LBIF` table. Schema 2 needs word 101 (`multichannel`,
/// `blend_if_channels_native`); every refusal lands before any PNG decodes
/// (module doc).
pub(crate) fn parse(
    reader: &mut Reader<'_>,
    records: usize,
    multichannel: bool,
    job: JobContext<'_>,
) -> Result<Vec<(usize, BlendIf)>, String> {
    let (_, [entries]) = reader.lend(|context, cursor, [entries], refusal| {
        let job = blood::host(&job);
        blood::layer_blend_if_parse(
            context,
            cursor,
            records,
            multichannel,
            job,
            entries,
            refusal,
        )
    })?;
    let mut stored = entries.bytes.as_chunks::<9>().0.iter().map(range);
    let entries = entries.counts.as_chunks::<2>().0.iter();
    entries
        .map(|&[index, count]| {
            let ranges: Vec<_> = stored.by_ref().take(count).collect();
            let (first, rest) = ranges
                .split_first()
                .ok_or("invalid native blend-if range count")?;
            Ok((index, BlendIf::from_ranges(*first, rest)?))
        })
        .collect()
}
