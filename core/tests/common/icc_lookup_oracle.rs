//! The Rust `blood/icc_lookup.blood` replaced, kept as its oracle: the core's own code as it stood, from a look's bytes to its
//! params.

use serde_json::{json, Value};

use crate::icc_encode_refusal_oracle::own_profile_error;
use crate::icc_intent_oracle::DocumentPcs;
use crate::icc_lut_replaced_oracle::{
    abstract_table, lab_to_xyz, missing_table_refusal, transform_table, xyz_to_lab, LutPipeline,
    PcsEncoding, PcsSpace,
};
use crate::icc_oracle::{IccBytes, IccProfile};

/// `adjust_lut`'s, which this port leaves as they are.
const MAX_STORED_3D: i64 = 33;
const MAX_TITLE_CHARS: usize = 128;

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard base64 with padding — a few lines rather than a new dependency
/// (`core/Cargo.toml` is deliberately untouched by this feature).
fn base64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b1 = chunk.get(1).copied().unwrap_or(0);
        let b2 = chunk.get(2).copied().unwrap_or(0);
        let n = (u32::from(chunk[0]) << 16) | (u32::from(b1) << 8) | u32::from(b2);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(B64[((n >> (18 - 6 * i)) & 0x3f) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The params object `adjust_lut::lookup_params_json` writes.
fn lookup_params_json(
    title: &str,
    size: usize,
    source_size: usize,
    table: &[f32],
) -> Result<String, String> {
    let title: String = title.chars().take(MAX_TITLE_CHARS).collect();
    let bytes: Vec<u8> = table.iter().flat_map(|v| v.to_le_bytes()).collect();
    let mut params = json!({
        "kind": "3d", "size": size, "source_size": source_size,
        "domain_min": [0.0, 0.0, 0.0], "domain_max": [1.0, 1.0, 1.0],
        "table": base64_encode(&bytes),
    });
    if !title.is_empty() {
        params["title"] = title.into();
    }
    Ok(params.to_string())
}

/// The params key an abstract look keeps its profile under: standard base64
/// of the profile's own bytes. Only abstracts write it.
pub const ABSTRACT_KEY: &str = "abstract_profile";

/// Largest abstract profile a layer KEEPS. A layer's meta is capped at
/// 16 MiB (`drdc::MAX_DRDC_META_LEN`) and must also hold the ~575 KB baked
/// table, so a profile anywhere near the 64 MiB load cap could never be
/// stored; 4 MiB of profile is about 5.6 MiB of base64, which leaves the
/// meta well inside its cap. Every abstract Adobe ships is under 100 KB.
pub const MAX_ABSTRACT_LOOK_BYTES: usize = 4 << 20;

/// The two classes of look this reader accepts; an abstract names the PCS
/// of each side of its table.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Look {
    Link,
    Abstract(PcsSpace, PcsSpace),
}

/// [`parse_profile_file`]'s params from the profile's BYTES, with no path in
/// any error. An abstract over [`MAX_ABSTRACT_LOOK_BYTES`] refuses, because
/// its bytes are kept in the layer.
pub fn bake_profile_bytes(bytes: &[u8], document: Option<&IccProfile>) -> Result<String, String> {
    let icc = IccBytes::new(bytes).ok_or("the file is not an ICC profile")?;
    let class = icc.class_name();
    let pcs_of = |space: &[u8]| match space {
        b"Lab " => Some(PcsSpace::Lab),
        b"XYZ " => Some(PcsSpace::Xyz),
        _ => None,
    };
    let look = match (class.as_str(), icc.data_space(), icc.pcs_space()) {
        ("link", b"RGB ", b"RGB ") => Some(Look::Link),
        ("abst", input, output) => pcs_of(input)
            .zip(pcs_of(output))
            .map(|(i, o)| Look::Abstract(i, o)),
        _ => None,
    };
    let Some(look) = look else {
        return Err(format!(
            "a \"{class}\" profile from {} to {} is not a look Color Lookup can load; \
             it loads RGB-to-RGB device links (link) and abstract profiles (abst) from Lab or XYZ \
             to Lab or XYZ",
            icc.space_name(),
            String::from_utf8_lossy(icc.pcs_space()).trim_end()
        ));
    };
    if look != Look::Link && bytes.len() > MAX_ABSTRACT_LOOK_BYTES {
        return Err(format!(
            "the abstract profile is too large to keep with its layer ({} bytes, max {MAX_ABSTRACT_LOOK_BYTES})",
            bytes.len()
        ));
    }
    let data = icc
        .tag(b"A2B0")
        .ok_or_else(|| missing_table_refusal(&icc))?;
    let (pipeline, bridge) = match look {
        // A link's output side is device RGB, never PCS, so its encoding is
        // never read; Lab is named only because the parser asks for one.
        Look::Link => (transform_table(data, PcsSpace::Lab)?, None),
        Look::Abstract(input, output) => {
            let (pipeline, input_encoding) = abstract_table(data, input, output)?;
            let profile = document.ok_or(
                "an abstract profile is applied through the document's profile, \
                 and the document has none this build can read",
            )?;
            let pcs = DocumentPcs::new(profile).map_err(|e| own_profile_error(profile, e))?;
            (pipeline, Some((pcs, input_encoding)))
        }
    };
    // A link whose A2B0 is a plain grid of at most 33 nodes is stored at its
    // own grid, the nodes read exactly; anything else is sampled at 33³
    // (module doc, "The table").
    let cap = MAX_STORED_3D as usize;
    let size = match look {
        Look::Link => pipeline.plain_grid().filter(|&n| n <= cap).unwrap_or(cap),
        Look::Abstract(..) => cap,
    };
    let source_size = match look {
        Look::Link => size.max(pipeline.clut_grid().unwrap_or(0)),
        Look::Abstract(..) => size,
    };
    let mut table = Vec::new();
    table
        .try_reserve_exact(size * size * size * 3)
        .map_err(|_| "could not allocate a colour table")?;
    let step = (size - 1) as f64;
    for b in 0..size {
        for g in 0..size {
            for r in 0..size {
                let rgb = [r as f64 / step, g as f64 / step, b as f64 / step];
                let out = match &bridge {
                    None => {
                        let raw = pipeline.eval(&rgb);
                        [raw[0] as f32, raw[1] as f32, raw[2] as f32]
                    }
                    Some((pcs, input)) => through_abstract(&pipeline, pcs, *input, rgb),
                };
                table.extend_from_slice(&out);
            }
        }
    }
    let params = lookup_params_json(&icc.name(), size, source_size, &table)?;
    if look == Look::Link {
        return Ok(params);
    }
    let Ok(Value::Object(mut object)) = serde_json::from_str::<Value>(&params) else {
        return Err("a baked look's params are not a JSON object".into());
    };
    object.insert(ABSTRACT_KEY.into(), Value::String(base64_encode(bytes)));
    Ok(Value::Object(object).to_string())
}

/// One document RGB node through an abstract profile's table, relative
/// colorimetric at both ends: each side's PCS is Lab or XYZ, read from the
/// two encodings (`input` before the table, the pipeline's own after it).
fn through_abstract(
    pipeline: &LutPipeline,
    bridge: &DocumentPcs,
    input: PcsEncoding,
    rgb: [f64; 3],
) -> [f32; 3] {
    let xyz = bridge.to_xyz(rgb);
    let pcs_in = if input == PcsEncoding::Xyz {
        xyz
    } else {
        xyz_to_lab(xyz)
    };
    let raw = pipeline.eval(&input.encode(pcs_in));
    let output = pipeline.pcs();
    let edited = output.decode([raw[0], raw[1], raw[2]]);
    let xyz = if output == PcsEncoding::Xyz {
        edited
    } else {
        lab_to_xyz(edited)
    };
    bridge.from_xyz(xyz)
}
