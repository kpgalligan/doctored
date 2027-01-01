//! The Rust `cmyk_preset_file`'s two readings as they were before `blood/cmyk_preset_file.blood` replaced them.

use serde_json::{json, Map, Value};

use crate::adjustment_preset_file_oracle::{u16_at, MAX_CURVES, TRUNCATED};

const LEVELS_IDENTITY: [u16; 5] = [0, 255, 0, 255, 100];

/// A Levels record as a stage, which the core answers.
fn levels_stage(record: [u16; 5]) -> Map<String, Value> {
    let stage = doctored_core::blood::probe_adjustments::levels_stage(record);
    serde_json::from_str(&stage).expect("a stage is an object")
}

/// The channel keys of a CMYK preset, after the composite.
const INKS: [&str; 4] = ["c", "m", "y", "k"];

/// Records (and curves) a CMYK preset uses: the composite and four inks.
const CMYK_RECORDS: usize = 5;

pub fn levels(bytes: &[u8]) -> Result<Value, String> {
    let truncated = "levels preset is truncated";
    let word = |at: usize| u16_at(bytes, at).map_err(|_| truncated.to_string());
    if word(0)? != 2 {
        return Err("this Photoshop Levels preset cannot be used: its version is not 2".into());
    }
    let mut records = [[0u16; 5]; CMYK_RECORDS];
    for (r, record) in records.iter_mut().enumerate() {
        for (f, field) in record.iter_mut().enumerate() {
            *field = word(2 + (r * 5 + f) * 2)?;
        }
    }
    // The rest of the 29 records must be present, as in a `levl` body.
    word(2 + (29 * 5 - 1) * 2)?;
    for [floor, ceil, _, _, gamma] in &records {
        if ceil <= floor {
            return Err("this Photoshop Levels preset cannot be used: its input ceiling does not exceed its floor".into());
        }
        if !(10..=999).contains(gamma) {
            return Err(
                "this Photoshop Levels preset cannot be used: its gamma is outside 0.10…9.99"
                    .into(),
            );
        }
    }
    let mut params = levels_stage(records[0]);
    for (name, record) in INKS.iter().zip(&records[1..]) {
        if *record != LEVELS_IDENTITY {
            params.insert((*name).to_string(), Value::Object(levels_stage(*record)));
        }
    }
    Ok(json!({"op":"levels","params":params}))
}

pub fn curves(bytes: &[u8]) -> Result<Value, String> {
    let version = u16_at(bytes, 0)?;
    let count = u16_at(bytes, 2)?;
    if !matches!(version, 1 | 4) {
        return Err(format!("curves preset version {version} is not 1 or 4"));
    }
    if !(1..=MAX_CURVES).contains(&count) {
        return Err(format!(
            "curves preset holds {count} curves; expected 1 to {MAX_CURVES}"
        ));
    }
    if usize::from(count) < CMYK_RECORDS {
        return Err(format!(
            "this curves preset holds {count} curves, an RGB preset; a CMYK document needs a CMYK preset of five curves"
        ));
    }
    let mut params = Map::new();
    let mut at = 4usize;
    for index in 0..usize::from(count) {
        let n = usize::from(u16_at(bytes, at)?);
        let start = at + 2;
        let end = start + n * 4;
        bytes.get(start..end).ok_or(TRUNCATED)?;
        let mut points: Vec<(u16, u16)> = (0..n)
            .map(|p| {
                let output = u16_at(bytes, start + p * 4)?;
                let input = u16_at(bytes, start + p * 4 + 2)?;
                Ok((input, output))
            })
            .collect::<Result<_, String>>()?;
        at = end;
        if index >= CMYK_RECORDS {
            if points != [(0, 0), (255, 255)] {
                return Err(format!(
                    "curves preset curve {} is not identity; a CMYK preset holds five curves",
                    index + 1
                ));
            }
            continue;
        }
        if points.iter().any(|(i, o)| *i > 255 || *o > 255) {
            return Err(format!(
                "curves preset curve {} has a point outside 0…255",
                index + 1
            ));
        }
        if points == [(0, 0), (255, 255)] {
            continue;
        }
        // The point reflection onto the ink axes (module doc).
        points.reverse();
        let reflected: Vec<Value> = points
            .iter()
            .map(|(i, o)| json!([255 - i, 255 - o]))
            .collect();
        let key = if index == 0 { "cmyk" } else { INKS[index - 1] };
        params.insert(key.to_string(), Value::Array(reflected));
    }
    Ok(json!({"op":"curves","params":params}))
}
