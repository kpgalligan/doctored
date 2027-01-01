//! The Grayscale document in the typed `.rz` (#1 phase 1a, DRDC 106).
//!
//! Word 106 sits in the CMYK slot — the FIRST word inside the identity
//! wrapper 46 — written iff the document is Gray; a document is never both
//! Gray and CMYK, so the slot holds one or the other. The body is the RGB
//! format's own (storage tag 1, or the float tag under 40 for a 32-bit
//! document), whose profile slot holds the policy's RGB twin
//! (`icc_builtin::twin_blob`). The `GRAY` table — u32 schema 1, u8 declared
//! depth (8, 16 or 32), u32 length plus the Gray ICC bytes verbatim (≤
//! `MAX_DRDC_BLOB_LEN`) — is written last before `LIDS`, where the CMYK
//! table goes. The reader requires the word iff the table, the depth to
//! agree with the storage (32 ⇔ float), and the body's profile to be
//! byte-equal to `twin_blob` of the table's ICC, else it refuses by name. A
//! reader that knows no 106 meets it where it expects a body version and
//! refuses the file; every earlier file reads unchanged. `DRDC_VERSION`
//! stays 89: 106 is a conditional word like 90 to 105.

use crate::blood;
use crate::drdc::Reader;
use crate::gray_document::{GrayDepth, GrayPolicy};
use crate::job_control::JobContext;
use crate::native_stream::gather;
use crate::precision_native::append;

/// The Gray document word.
pub(crate) const WORD: u32 = 106;

/// The `GRAY` table's bytes (module doc).
pub(crate) fn table_bytes(policy: &GrayPolicy) -> Result<Vec<u8>, String> {
    let (depth, bytes) = (policy.depth().bits(), policy.bytes());
    let mut out = Vec::with_capacity(13 + bytes.len());
    let table = |fields, _| blood::gray_table_encode(depth, bytes.len(), fields);
    gather(&mut out, table, &[bytes])?;
    Ok(out)
}

/// Writes the `GRAY` table for a Gray document; nothing otherwise.
pub(crate) fn encode(
    policy: Option<&GrayPolicy>,
    out: &mut Vec<u8>,
    bound: u64,
    job: JobContext<'_>,
) -> Result<(), String> {
    match policy {
        Some(policy) => append(out, &table_bytes(policy)?, bound, job),
        None => Ok(()),
    }
}

/// Reads the table into a policy. A schema, depth or profile this build does
/// not admit refuses before any pixel decodes.
pub(crate) fn parse(reader: &mut Reader<'_>) -> Result<GrayPolicy, String> {
    let (depth, profile) = stated(reader)?;
    GrayPolicy::new(profile, depth)
}

/// The depth and the profile the table states.
pub(crate) fn stated<'a>(reader: &mut Reader<'a>) -> Result<(GrayDepth, &'a [u8]), String> {
    let (mut depth, mut place) = (0, 0);
    let (takes, []) = reader.lend(|context, cursor, [], refusal| {
        blood::gray_table_parse(context, cursor, &mut depth, &mut place, refusal)
    })?;
    let depth = GrayDepth::from_bits(depth).ok_or("invalid native Gray depth")?;
    Ok((depth, takes[place]))
}

/// The reader's checks of a parsed policy against the body (module doc):
/// 32 ⇔ float, and the body's profile byte-equal to the twin of the ICC.
pub(crate) fn check(policy: &GrayPolicy, float: bool, profile: &[u8]) -> Result<(), String> {
    let depth = float != (policy.depth() == GrayDepth::ThirtyTwo);
    crate::native_modes::check(WORD, &[depth])?;
    let twin = crate::icc_builtin::twin_blob(policy.bytes())? != profile;
    crate::native_modes::check(WORD, &[depth, twin])
}
