//! ICC LOOKS for Color Lookup: a device-link or abstract ICC
//! profile baked into the ordinary 3D `color_lookup` table, so the live
//! layer, the destructive filter, 8 bits and 16 bits all run the existing
//! `adjust_lut` path and nothing downstream knows a profile was involved.
//!
//! # What loads
//!
//! Two classes, which between them cover every look Adobe ships in its Color
//! Profiles folder that this build can read:
//!
//! * a DEVICE LINK (`link`) from `RGB ` to `RGB `. Its `A2B0` maps the
//!   document's own numbers straight to new numbers, so the table is the
//!   link sampled at each node — no profile is consulted.
//! * an ABSTRACT profile (`abst`) whose data colour space and PCS are each
//!   `Lab ` or `XYZ ` (all four combinations, `icc_lut::abstract_table`). Its
//!   `A2B0` edits colours in the PCS, so it is baked THROUGH THE DOCUMENT'S
//!   PROFILE, relative colorimetric: each node goes RGB → PCS XYZ (→ Lab when
//!   the input side is Lab) → abstract → (Lab → XYZ when the output side is
//!   Lab) → PCS XYZ → RGB (`icc_intent::DocumentPcs` for the two ends).
//!
//! Everything else is REFUSED BY NAME rather than half-believed: other
//! classes (a pixel profile is a colour space, not a look), a CMYK link, a
//! profile whose `A2B0` is missing (`missing_table_refusal` names the first
//! floating-point `D2B0..3` or `B2D0..3` it carries instead) or is an `mpet`
//! element, and an abstract with no readable document profile.
//!
//! # An abstract look keeps its profile, and is re-baked
//!
//! An Abstract look's profile is stored in the layer and the look is
//! evaluated through the document's CURRENT profile: an abstract
//! look's params carry [`ABSTRACT_KEY`], the standard base64 of the profile's
//! own bytes, and every profile write (Assign, Convert, a Don't-Convert
//! paste — `doc_look` at 8 bits, `PrecisionAdjustmentState::rebind` at 16)
//! runs [`rebake_meta`], which replaces the table through the new profile
//! and keeps every other key (`strength` among them). A link or a `.cube`
//! carries no such key and is never touched: its numbers are the document's
//! numbers. A re-bake that fails fails the whole profile write, naming the
//! look and the profile. The kept bytes are capped at
//! [`MAX_ABSTRACT_LOOK_BYTES`]; `.rz` word 71 (`look_native`) guards the key.
//!
//! # The table
//!
//! A device link whose `A2B0` is a PLAIN GRID (`icc_lut::LutPipeline::plain_grid`:
//! linear curves around one 3-input `n³` CLUT, no matrix) of at most 33
//! nodes is stored at its OWN grid, `n³` nodes at `k / (n − 1)`, red fastest,
//! each node the link's own entry — so the tetrahedral read of the stored
//! table is Photoshop's read of the link
//! (receipt
//! `float-adjust-473/take5`, runner `float_adjust_take5.py` sha `3d2ac9fb…`,
//! LG: `own` 0.048 tolerance units at 16 bits and 1.2e-4 at 32 on 6- and
//! 11-node links, where the 33-node bake missed by 31 and trilinear by 47).
//! Every other link (a larger grid, a non-linear curve, a matrix) and every
//! abstract is sampled at 33³ nodes at `k / 32` — `adjust_lut::MAX_STORED_3D`,
//! the largest 3D table a layer stores, so a look is sampled exactly as finely
//! as a resampled `.cube` would be. `source_size` is the larger of `size` and
//! the link's own CLUT grid (an abstract's is 33). `adjust_lut::lookup_params_json`
//! writes the params through the `.cube` writer, so the stored shape has one author.
//! The file is size-checked from its metadata before it is read, against
//! [`MAX_LOOKUP_PROFILE_BYTES`], and the table's own CLUT is charged against
//! `MAX_CLUT_BYTES` (`blood/icc_lut_parse.blood`).
//!
//! The `A2B0` is parsed by `icc_lut::transform_table` (a link) or `icc_lut::abstract_table` (an
//! abstract, Lab or XYZ on either side); a link is sampled as it stands, an abstract is baked
//! through the DOCUMENT profile, relative colorimetric (`icc_intent::DocumentPcs` shares
//! `General::color`'s decode/encode), keeps its bytes under `abstract_profile` and is re-baked by
//! [`rebake_meta`] on every profile write.
//!
//! Which look a profile is, the grid and the nodes are Blood's (`blood/icc_lookup.blood`); the file, the table's memory and the
//! params as JSON are here.

use serde_json::Value;

use crate::adjust_lut::{base64_decode, base64_encode, lookup_params_json, MAX_STORED_3D};
use crate::blood;
use crate::blood_host::refusable;
use crate::icc::{profile_name, IccProfile};
use crate::icc_encode_refusal::{own_profile_error, own_profile_sentence};
use crate::icc_intent::DocumentPcs;
use crate::icc_lut::{abstract_table, transform_table, PcsSpace};

/// Largest profile file this reader opens, checked BEFORE reading it. The
/// same 64 MiB bound as the `.cube` reader and as `MAX_CLUT_BYTES`: a look
/// larger than its own decoded table cap cannot be one this build keeps.
const MAX_LOOKUP_PROFILE_BYTES: u64 = 64 << 20;

/// The params key an abstract look keeps its profile under: standard base64
/// of the profile's own bytes. Only abstracts write it.
pub(crate) const ABSTRACT_KEY: &str = "abstract_profile";

/// Largest abstract profile a layer KEEPS. A layer's meta is capped at
/// 16 MiB (`drdc::MAX_DRDC_META_LEN`) and must also hold the ~575 KB baked
/// table, so a profile anywhere near the 64 MiB load cap could never be
/// stored; 4 MiB of profile is about 5.6 MiB of base64, which leaves the
/// meta well inside its cap. Every abstract Adobe ships is under 100 KB.
pub(crate) const MAX_ABSTRACT_LOOK_BYTES: usize = 4 << 20;

/// The params keys a bake writes, which a re-bake replaces as one set.
const BAKED_KEYS: [&str; 8] = [
    "kind",
    "size",
    "source_size",
    "domain_min",
    "domain_max",
    "table",
    "title",
    ABSTRACT_KEY,
];

/// Reads the ICC profile at `path` and returns the `color_lookup` params
/// object for it as a JSON string: `{"kind":"3d","size":n,"source_size":m,
/// "domain_min":[0,0,0],"domain_max":[1,1,1],"table":…,"title":<desc>}`,
/// plus `abstract_profile` for an abstract. `n` is a plain-grid link's own
/// grid up to 33, else 33; `m` is the larger of `n` and the link's own CLUT
/// grid (module doc, "The table"). `document` is the document's
/// profile, which an abstract profile is baked through; a device link
/// ignores it. Every failure is an `Err` naming the path and the reason;
/// nothing panics.
pub(crate) fn parse_profile_file(
    path: &str,
    document: Option<&IccProfile>,
) -> Result<String, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("failed to read {path}: {e}"))?;
    if !meta.is_file() {
        return Err(format!("failed to read {path}: not a regular file"));
    }
    if meta.len() > MAX_LOOKUP_PROFILE_BYTES {
        return Err(format!(
            "failed to read {path}: the profile is too large to load as a look ({} bytes, max {MAX_LOOKUP_PROFILE_BYTES})",
            meta.len()
        ));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("failed to read {path}: {e}"))?;
    bake_profile_bytes(&bytes, document).map_err(|reason| {
        // An abstract look encodes into the document's own profile; when that
        // profile fails the precision check the look file is not at
        // fault, so its sentence stands alone rather than as a read failure.
        if document.is_some_and(|p| reason == own_profile_sentence(p.name())) {
            reason
        } else {
            format!("failed to read {path}: {reason}")
        }
    })
}

/// [`parse_profile_file`]'s params from the profile's BYTES, with no path in
/// any error. An abstract over [`MAX_ABSTRACT_LOOK_BYTES`] refuses, because
/// its bytes are kept in the layer.
pub(crate) fn bake_profile_bytes(
    bytes: &[u8],
    document: Option<&IccProfile>,
) -> Result<String, String> {
    let (mut sides, mut at) = ([0; 2], [0; 2]);
    refusable(|refusal| {
        blood::icc_look(bytes, MAX_ABSTRACT_LOOK_BYTES, &mut sides, &mut at, refusal)
    })?;
    let data = &bytes[at[0]..at[0] + at[1]];
    // An abstract's two sides; a link has none.
    let sides = PcsSpace::from_code(sides[0]).zip(PcsSpace::from_code(sides[1]));
    let (pipeline, bridge) = match sides {
        // A link's output side is device RGB, never PCS, so its encoding is
        // never read; Lab is named only because the parser asks for one.
        None => (transform_table(data, PcsSpace::Lab)?, None),
        Some((input, output)) => {
            let (pipeline, input_encoding) = abstract_table(data, input, output)?;
            let profile = document.ok_or(
                "an abstract profile is applied through the document's profile, \
                 and the document has none this build can read",
            )?;
            let pcs = DocumentPcs::new(profile).map_err(|e| own_profile_error(profile, e))?;
            (pipeline, Some((pcs, input_encoding)))
        }
    };
    let link = bridge.is_none();
    let [size, source_size] = pipeline.look_grid(link, MAX_STORED_3D as usize);
    let mut table = Vec::new();
    table
        .try_reserve_exact(size * size * size)
        .map_err(|_| "could not allocate a colour table")?;
    table.resize(size * size * size, [0.0f32; 3]);
    match &bridge {
        None => pipeline.bake_link(size, &mut table),
        Some((pcs, input)) => pcs.bake(&pipeline, *input, size, &mut table),
    }
    let table = table.as_flattened();
    let name = profile_name(bytes).unwrap_or_default();
    let params = lookup_params_json(&name, size, source_size, table)?;
    if link {
        return Ok(params);
    }
    let Ok(Value::Object(mut object)) = serde_json::from_str::<Value>(&params) else {
        return Err("a baked look's params are not a JSON object".into());
    };
    object.insert(ABSTRACT_KEY.into(), Value::String(base64_encode(bytes)));
    Ok(Value::Object(object).to_string())
}

/// True when `meta` is a `color_lookup` adjustment carrying
/// [`ABSTRACT_KEY`] — an abstract look a profile write re-bakes, and the
/// predicate `.rz` word 71 is written by.
pub(crate) fn is_abstract_look(meta: &str) -> bool {
    crate::levels_native::params_carry(meta, "color_lookup", &[ABSTRACT_KEY])
}

/// `meta` with its abstract look re-baked through `document`: `Ok(None)`
/// when the meta is not an abstract look ([`is_abstract_look`]). Otherwise
/// the params keys a bake writes (`kind`, `size`, `source_size`,
/// `domain_min`, `domain_max`, `table`, `title`, `abstract_profile`) are
/// replaced by [`bake_profile_bytes`]' and every other key, at either level,
/// is kept. `Err` names the look and the profile and fails the whole
/// profile write.
pub(crate) fn rebake_meta(meta: &str, document: &IccProfile) -> Result<Option<String>, String> {
    if !is_abstract_look(meta) {
        return Ok(None);
    }
    let Ok(Value::Object(mut root)) = serde_json::from_str::<Value>(meta) else {
        return Ok(None);
    };
    let Some(Value::Object(params)) = root.get_mut("params") else {
        return Ok(None);
    };
    let title = params
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("untitled")
        .to_string();
    let failed = |reason: String| {
        format!(
            "the Color Lookup abstract look \"{title}\" cannot be re-baked through \"{}\": {reason}",
            document.name()
        )
    };
    let bytes = params
        .get(ABSTRACT_KEY)
        .and_then(Value::as_str)
        .and_then(base64_decode)
        .ok_or_else(|| failed("its kept profile is not valid base64".into()))?;
    let baked = bake_profile_bytes(&bytes, Some(document)).map_err(failed)?;
    let Ok(Value::Object(baked)) = serde_json::from_str::<Value>(&baked) else {
        return Err(failed("the baked params are not a JSON object".into()));
    };
    for key in BAKED_KEYS {
        params.remove(key);
    }
    params.extend(baked);
    Ok(Some(Value::Object(root).to_string()))
}
