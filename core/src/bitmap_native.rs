//! The Bitmap document in the typed `.rz` (#1 Bitmap phase 1a, DRDC 110).
//!
//! Word 110 sits in the CMYK slot — the FIRST word inside the identity
//! wrapper 46 — written iff the document is Bitmap, in place of the Gray
//! word 106 a Bitmap document's Gray policy would otherwise write; a
//! document is never Bitmap and CMYK, Lab or Indexed, so the slot holds one
//! of 82–88 or 106–110 (109 is Duotone's). The body is the Gray format's
//! own (storage tag 1, u16, the twin profile): its one layer is the plane's
//! render. Two tables go where the CMYK table goes, last before `LIDS`: the
//! `GRAY` table unchanged (`gray_native`), then `BTMP`: `"BTMP"`, u32
//! schema 1, u32 width, u32 height, `ceil(width / 8) · height` packed bytes
//! (`bitmap_method`'s layout: MSB first, 1 white, pad bits 0). The reader
//! requires u16 storage, an 8-bit Gray depth, one canvas-sized raster at
//! the origin, no alpha channel, the plane's dimensions equal to the
//! canvas, every pad bit 0 and the body equal to the plane's render
//! ([`check`]), else it refuses by name; the writer runs the same [`check`]
//! first. A reader that knows no 110 meets it where it expects a body
//! version and refuses the file; every earlier file reads unchanged.
//! `DRDC_VERSION` stays 89: 110 is a conditional word like 90 to 108.

use crate::bitmap_document::BitmapPolicy;
use crate::blood;
use crate::drdc::Reader;
use crate::job_control::JobContext;
use crate::native_stream::gather;
use crate::precision_document::{Content, PrecisionDocument};
use crate::precision_native::append;

/// The Bitmap document word.
pub(crate) const WORD: u32 = 110;

/// The `BTMP` table's bytes (module doc).
fn table_bytes(policy: &BitmapPolicy) -> Result<Vec<u8>, String> {
    let (width, height) = policy.dimensions();
    let mut out = Vec::with_capacity(16 + policy.packed().len());
    let table = |fields, _| blood::bitmap_table_encode(width, height, fields);
    gather(&mut out, table, &[policy.packed()])?;
    Ok(out)
}

/// Writes the `BTMP` table for a Bitmap document; nothing otherwise.
pub(crate) fn encode(
    policy: Option<&BitmapPolicy>,
    out: &mut Vec<u8>,
    bound: u64,
    job: JobContext<'_>,
) -> Result<(), String> {
    match policy {
        Some(policy) => append(out, &table_bytes(policy)?, bound, job),
        None => Ok(()),
    }
}

/// Reads the table into a policy. A schema, size or pad bit this build does
/// not admit refuses before any pixel is compared.
pub(crate) fn parse(reader: &mut Reader<'_>) -> Result<BitmapPolicy, String> {
    let (mut size, mut place) = ([0; 2], 0);
    let (takes, []) = reader.lend(|context, cursor, [], refusal| {
        blood::bitmap_table_parse(context, cursor, &mut size, &mut place, refusal)
    })?;
    let [width, height] = size;
    BitmapPolicy::new(takes[place].to_vec(), width, height)
        .map_err(|e| format!("native Bitmap document: {e}"))
}

/// The reader's (and writer's) checks of a policy against the document
/// (module doc).
pub(crate) fn check(
    policy: &BitmapPolicy,
    document: &PrecisionDocument,
    job: JobContext<'_>,
) -> Result<(), String> {
    let gray8 = document
        .gray_policy()
        .is_some_and(|p| p.depth() == crate::gray_document::GrayDepth::Eight);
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
        !gray8,
        !document.channels().is_empty(),
        policy.dimensions() != document.dimensions(),
        image.is_none(),
        false,
    ];
    crate::native_modes::check(WORD, &failed)?;
    if let Some(image) = image {
        failed[5] = !policy.renders(image, job)?;
    }
    crate::native_modes::check(WORD, &failed)
}
