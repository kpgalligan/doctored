//! The primary item's colour facts, read from an ISO-BMFF/HEIF file's own
//! boxes. This is a bounded box reader, not a decoder: it walks the
//! top-level boxes to `meta`, then reads `pitm`, `iprp` (`ipco` + every
//! `ipma`) and `iref`, and answers two facts about the primary item — the
//! `matrix_coefficients` of the first `colr`/`nclx` property associated with
//! it, and whether an `iref` `prem` reference starts at it.
//!
//! Why the host needs them: macOS's ImageIO decodes a 12-bit AVIF whose
//! primary item declares the identity matrix (`nclx` matrix 0) LEFT-ALIGNED
//! in 16 bits (`v << 4`, white 65520), while every other 12-bit AVIF comes
//! back full scale, and no ImageIO property tells the two apart. A
//! premultiplied (`prem`) file is the exception: ImageIO returns it full
//! scale whatever the matrix. So the host asks the container.
//!
//! Bounds: it never recurses below `meta` → `iprp` → `ipco`, never allocates
//! (declared counts are iterated, and each iteration consumes bytes or
//! refuses as truncated), and never panics — every read is a checked slice.
//! A size smaller than its header or past its parent, a truncated field, a
//! property index past `ipco` and a file that does not begin with `ftyp` are
//! `Err`; a well-formed file lacking `meta`, `pitm`, `iprp` or an `nclx`
//! answers `None` / `false`.
//!
//! Bounded: no recursion below `meta` → `iprp` → `ipco`, no allocation (declared counts iterated),
//! checked reads only; a short/overrunning size, a truncated field, a property index past `ipco` or
//! a file not beginning with `ftyp` is `Err`, a file lacking a part answers `None`/`false`. The
//! host reads it to choose the `_left12` host-pixel token for a 12-bit identity-matrix AVIF
//! (`HostStillDecoder`). Tests: `tests/heif_container.rs`.
//!
//! [`premultiplied_reference`] is the same walk answering WHERE that `prem` reference's
//! `from_item_ID` field is: ImageIO drops the alpha of a premultiplied AVIF, so the host decodes
//! a copy whose field no longer names the primary item and declares the samples premultiplied
//! itself (`HostStillDecoder`, the `_premultiplied` host-pixel tokens).
//!
//! The walk is `blood/heif_container.blood`'s.

use crate::blood;
use crate::blood_host::refusable;

/// The two facts. `matrix_coefficients` is the first `colr`/`nclx` that
/// `ipma` associates with the primary item (`None` if none);
/// `premultiplied_alpha` is true when an `iref` `prem` child has the primary
/// item as its `from_item_ID` (it lists the alpha item among its
/// `to_item_IDs`), which is libavif's direction (`colorItem->premByID = toID`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrimaryColorFacts {
    pub matrix_coefficients: Option<u16>,
    pub premultiplied_alpha: bool,
}

/// Reads the primary item's colour facts from `bytes` (a whole file).
pub fn primary_color_facts(bytes: &[u8]) -> Result<PrimaryColorFacts, String> {
    let (mut matrix, mut premultiplied_alpha) = (-1, false);
    refusable(|refusal| {
        blood::heif_primary_facts(bytes, &mut matrix, &mut premultiplied_alpha, refusal)
    })?;
    Ok(PrimaryColorFacts {
        matrix_coefficients: u16::try_from(matrix).ok(),
        premultiplied_alpha,
    })
}

/// Where the primary item's `prem` reference names it. `Ok(None)`: no
/// `iref` `prem` child whose `from_item_ID` is the primary item — the files
/// [`primary_color_facts`] answers `premultiplied_alpha: false` for.
/// `Some((offset, width))`: the byte offset in `bytes` of that child's
/// `from_item_ID` field and the field's width, 2 for an `iref` of version 0
/// and 4 otherwise. Only the FIRST such child is located; a file with a
/// second one still reads as premultiplied after the first is detached.
/// Refusals and bounds are `primary_color_facts`'s: nothing is allocated and
/// every `iref` child is still checked for a complete `to_item_IDs` list.
pub fn premultiplied_reference(bytes: &[u8]) -> Result<Option<(usize, usize)>, String> {
    let (mut offset, mut width) = (0, 0);
    refusable(|refusal| {
        blood::heif_premultiplied_reference(bytes, &mut offset, &mut width, refusal)
    })?;
    Ok((width != 0).then_some((offset, width)))
}
