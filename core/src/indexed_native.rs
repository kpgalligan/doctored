//! The Indexed Color document in the typed `.rz` (#1 Indexed phase 1a,
//! DRDC 108).
//!
//! Word 108 sits in the CMYK slot — the FIRST word inside the identity
//! wrapper 46 — written iff the document is Indexed; a document is never
//! Indexed and CMYK, Gray or Lab, so the slot holds one of 82–88 or 106–108.
//! The body is the RGB format's own (storage tag 1, u16): its one layer is
//! the policy's render, in an RGB profile. The `INDX` table is written last
//! before `LIDS`, where the CMYK, GRAY and LAB tables go: `"INDX"`, u32
//! schema 1, u16 count (2..=256), count × 3 RGB bytes, i16 transparent
//! index (−1 for none), u32 width, u32 height, width × height index bytes.
//! The reader requires the word iff the table, u16 storage, one
//! canvas-sized raster at the origin, every index inside the palette and the
//! body equal to the table's render ([`check`]), else it refuses by name;
//! the writer runs the same [`check`] first. A reader that knows no 108
//! meets it where it expects a body version and refuses the file; every
//! earlier file reads unchanged. `DRDC_VERSION` stays 89: 108 is a
//! conditional word like 90 to 107.

use crate::blood;
use crate::drdc::Reader;
use crate::indexed_document::IndexedPolicy;
use crate::job_control::JobContext;
use crate::native_stream::gather;
use crate::precision_document::{Content, PrecisionDocument};
use crate::precision_native::append;

/// The Indexed document word.
pub(crate) const WORD: u32 = 108;

/// The `INDX` table's bytes (module doc).
pub(crate) fn table_bytes(policy: &IndexedPolicy) -> Result<Vec<u8>, String> {
    let ((width, height), colors) = (policy.dimensions(), policy.palette());
    let transparent = policy.transparent().map_or(-1, i32::from);
    let mut out = Vec::with_capacity(28 + 3 * colors.len() + policy.indices().len());
    let table =
        |fields, _| blood::indexed_table_encode(colors.len(), transparent, width, height, fields);
    gather(&mut out, table, &[colors.as_flattened(), policy.indices()])?;
    Ok(out)
}

/// Writes the `INDX` table for an Indexed document; nothing otherwise.
pub(crate) fn encode(
    policy: Option<&IndexedPolicy>,
    out: &mut Vec<u8>,
    bound: u64,
    job: JobContext<'_>,
) -> Result<(), String> {
    match policy {
        Some(policy) => append(out, &table_bytes(policy)?, bound, job),
        None => Ok(()),
    }
}

/// Reads the table into a policy. A schema, count, transparent index or
/// index this build does not admit refuses before any pixel decodes.
pub(crate) fn parse(reader: &mut Reader<'_>) -> Result<IndexedPolicy, String> {
    let (mut transparent, mut size, mut places) = (0, [0; 2], [0; 2]);
    let (takes, []) = reader.lend(|context, cursor, [], refusal| {
        blood::indexed_table_parse(
            context,
            cursor,
            &mut transparent,
            &mut size,
            &mut places,
            refusal,
        )
    })?;
    let [palette, indices] = places.map(|place| takes[place]);
    let palette = palette.as_chunks::<3>().0.to_vec();
    let [width, height] = size;
    // -1 for none, and Blood has found any other inside the palette.
    let transparent = u8::try_from(transparent).ok();
    IndexedPolicy::new(palette, transparent, indices.to_vec(), width, height)
        .map_err(|e| format!("native Indexed Color document: {e}"))
}

/// The reader's (and writer's) checks of a policy against the document
/// (module doc): u16 storage, one canvas-sized raster at the origin, and
/// its pixels the policy's render.
pub(crate) fn check(
    policy: &IndexedPolicy,
    document: &PrecisionDocument,
    job: JobContext<'_>,
) -> Result<(), String> {
    let image = match document.root_layers() {
        [layer] => match &layer.content {
            Content::Raster {
                image,
                offset: (0, 0),
            } => Some(image),
            _ => None,
        },
        _ => None,
    };
    let mut failed = [
        document.is_float(),
        policy.dimensions() != document.dimensions(),
        image.is_none(),
        !crate::indexed_document::is_rgb_profile(document.profile()),
        false,
    ];
    crate::native_modes::check(WORD, &failed)?;
    if let Some(image) = image {
        failed[4] = !policy.renders(image, job)?;
    }
    crate::native_modes::check(WORD, &failed)
}
