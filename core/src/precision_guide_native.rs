//! The conditional typed GUIDES / RULER-ORIGIN table. DRDC **48** is the
//! second version word that sits INSIDE the identity wrapper, beside 47:
//! `46 → 47 → 48 → 44 → …`, and its `LGDE` table lands after every prior
//! tail but BEFORE `LIDS` (`… → LCMP → LLNK → LGDE → LIDS`).
//!
//! That slot is `precision_lock_native`'s, and it is taken for exactly the
//! same reason: 12E-1 fixed two invariants — 46 is the FIRST word of every
//! typed `.rz` this build writes, and `LIDS` is the LAST table — and the
//! host's only reader of the version word
//! (`RasterDocument+PrecisionMetadata.swift`'s sniffer) together with
//! `tests/common/identity.rs`' identity peel both rest on them. Guides need
//! neither broken. An older build refuses a 48 body word by name, which is
//! the same forward contract every wrapper carries.
//!
//! The table is written ONLY when the document carries a guide or has moved
//! its ruler origin, so a plain document is byte-for-byte the file the
//! 12E-1b writer made — and clearing the last guide with the origin back at
//! `(0, 0)` restores those bytes exactly. Reopen → resave is byte-identical
//! because the reader adopts what it reads.
//!
//! Framing: `LGDE`, u32 schema = 1, f64 ruler-origin x, f64 ruler-origin y,
//! u32 guide count (at most `doc_guide::MAX_GUIDES`), then per guide u8
//! orientation (0 horizontal, 1 vertical) and f64 position — the BYTE
//! version-8 block's layout verbatim, after this format's 8-byte tag/schema
//! prefix, so the two depths store the same nine bytes per guide.
//!
//! The REPAIR/REFUSE split is `drdc_read`'s and is deliberate: a position is
//! REPAIRED (non-finite drops that guide, out of canvas clamps, everything
//! quantizes) because a nonsense number is a broken value the format mends,
//! while the orientation byte and the count are structural claims and are
//! REFUSED. The writer runs the same `sane_origin` / `sane_position` the
//! reader does, so it can never emit a file its own reader would change.
//!
//! Guide IDENTITIES are deliberately NOT stored, at either depth: `Guide::id`
//! is a host handle for as long as a document is open, so the reader mints
//! fresh ones through `Guide::new` (`doc_guide`).
//!
//! the writer runs the reader's own `sane_origin`/`sane_position`, positions are REPAIRED and the
//! orientation byte and the count REFUSED, and guide IDS are deliberately not persisted at either
//! depth.

use crate::blood;
use crate::doc_guide::{normalized, sane_origin, sane_position, Guide, GuideOrientation};
use crate::drdc::Reader;
use crate::job_control::JobContext;
use crate::precision_document::PrecisionDocument;
use crate::precision_native::append_fields;

pub const PRECISION_VERSION: u32 = 48;

/// What the writer stores: the sanitized ruler origin, then one
/// `(orientation byte, position)` pair per guide. Named because the plan,
/// the writer and the size helper all pass it around, and an anonymous tuple
/// that deep reads as noise at every one of them.
pub(crate) type GuideEntries = ((f64, f64), Vec<(u8, f64)>);

/// The sanitized origin and the sanitized `(orientation, position)` list, or
/// `None` when the document has NOTHING to say — no guide and the origin
/// still at the canvas's top-left — which is what makes the table
/// conditional.
pub(crate) fn precision_entries(document: &PrecisionDocument) -> Option<GuideEntries> {
    let (width, height) = document.dimensions();
    let origin = sane_origin(document.ruler_origin(), width, height);
    let guides: Vec<(u8, f64)> = document
        .guides()
        .iter()
        .filter_map(|guide| {
            let extent = match guide.orientation {
                GuideOrientation::Horizontal => f64::from(height),
                GuideOrientation::Vertical => f64::from(width),
            };
            Some((
                guide.orientation.to_c() as u8,
                sane_position(guide.position, extent)?,
            ))
        })
        .collect();
    if guides.is_empty() && origin == (0.0, 0.0) {
        return None;
    }
    Some((origin, guides))
}

pub(crate) fn encode(
    entries: &Option<GuideEntries>,
    out: &mut Vec<u8>,
    bound: u64,
    job: JobContext<'_>,
) -> Result<(), String> {
    let Some((origin, guides)) = entries else {
        return Ok(());
    };
    let (orientations, positions): (Vec<_>, Vec<_>) = guides.iter().copied().unzip();
    let origin = [origin.0, origin.1];
    let layout = |fields, refusal| {
        blood::typed_guide_encode(&origin, &orientations, &positions, fields, refusal)
    };
    append_fields(out, layout, &[], bound, job)
}

pub(crate) fn parse(
    reader: &mut Reader<'_>,
    width: u32,
    height: u32,
    job: JobContext<'_>,
) -> Result<((f64, f64), Vec<Guide>), String> {
    let mut origin = [0.0; 2];
    let (_, [list]) = reader.lend(|context, cursor, [list], refusal| {
        let job = blood::host(&job);
        let canvas = [width, height];
        blood::typed_guide_parse(context, cursor, &canvas, &mut origin, job, list, refusal)
    })?;
    Ok((origin.into(), normalized(crate::drdc::guides_of(list))))
}
