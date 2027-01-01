//! Photoshop's Levels and Curves preset files with ink channels (#1 phase
//! 5): an `.alv` or `.acv` loaded into a CMYK document's Levels or Curves
//! (From Photoshop Preset…, MCP `read_photoshop_adjustment_preset` with
//! `color_mode:"cmyk"`), decoded to the `{op, params}` of `cmyk_adjust`'s
//! schema.
//!
//! * **`.alv`** is a `levl` record body: `u16 version = 2`, then 29 records
//!   of `(in_floor, in_ceil, out_floor, out_ceil, gamma × 100)`. In a CMYK
//!   preset records 0–4 are the composite and C, M, Y, K, in the stored `L`
//!   domain Levels already runs in (`cmyk_adjust`), so each converts to a
//!   stage's keys through `psd_adjustment::levels_stage` (the RGB import's
//!   own conversion): record 0 the top-level stage, records 1–4 `c`, `m`,
//!   `y`, `k` when not the identity. Each of the five is checked as the
//!   RGB decode checks records 0–3 (ceiling above floor, gamma 0.10–9.99).
//! * **`.acv`** is `u16 version (1|4), u16 count`, then `count` curves of
//!   `u16 n` and `n × (u16 output, u16 input)`, read with
//!   `adjustment_preset_file`'s own reader. A CMYK preset's curves 1–5 are
//!   the composite and C, M, Y, K, stored in the `L` domain; the ink axes
//!   `cmyk_adjust` takes are their point reflection `(255 − in, 255 − out)`
//!   (lossless: the natural spline commutes with it, `cmyk_adjust`'s module
//!   doc). A file with fewer than five curves is an RGB preset and refuses
//!   by name, as does a curve past the fifth that is not the two-point
//!   identity.
//!
//! Every other extension refuses: "A .<ext> preset is unavailable in a CMYK
//! document". Files are capped as the RGB decode caps them.
//!
//! The records and the curves are read by `blood/cmyk_preset_file.blood`.

use serde_json::{json, Map, Value};

use crate::adjustment_preset_file::{too_large, MAX_FILE_BYTES};
use crate::blood;
use crate::blood_host::refusable;
use crate::cmyk_document::refused_sentence;
use crate::native_stream::laid;
use crate::psd_adjustment::{levels_stage, LEVELS_IDENTITY};

/// The channel keys of a CMYK preset, after the composite.
const INKS: [&str; 4] = ["c", "m", "y", "k"];

/// Records (and curves) a CMYK preset uses: the composite and four inks.
const CMYK_RECORDS: usize = 5;

/// Decodes a CMYK `.alv` or `.acv` (module doc): `{"op","params"}`.
pub(crate) fn decode_cmyk(bytes: &[u8], extension: &str) -> Result<Value, String> {
    if bytes.len() > MAX_FILE_BYTES {
        return Err(too_large(bytes.len()));
    }
    match extension.to_ascii_lowercase().as_str() {
        "alv" => levels(bytes),
        "acv" => curves(bytes),
        other => Err(refused_sentence(&format!("A .{other} preset"))),
    }
}

fn levels(bytes: &[u8]) -> Result<Value, String> {
    let mut records = [[0; 5]; CMYK_RECORDS];
    refusable(|refusal| blood::cmyk_preset_levels(bytes, &mut records, refusal))?;
    let mut params = levels_stage(records[0]);
    for (name, record) in INKS.iter().zip(&records[1..]) {
        if *record != LEVELS_IDENTITY {
            params.insert((*name).to_string(), Value::Object(levels_stage(*record)));
        }
    }
    Ok(json!({"op":"levels","params":params}))
}

fn curves(bytes: &[u8]) -> Result<Value, String> {
    let made = laid(|context, refusal| blood::cmyk_preset_curves(bytes, context, refusal))?;
    let (mut params, mut from) = (Map::new(), 0);
    for place in made.counts.as_chunks::<2>().0 {
        let &[index, end] = place;
        let points = made.points[from..end].iter();
        from = end;
        let points = points.map(|p| json!(p.map(|v| v as u16))).collect();
        let key = if index == 0 { "cmyk" } else { INKS[index - 1] };
        params.insert(key.to_string(), Value::Array(points));
    }
    Ok(json!({"op":"curves","params":params}))
}
