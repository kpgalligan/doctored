//! `core/src/psd_adjustment_mixr.rs` as it was before Blood took it (`blood/psd_adjustment_mixr.blood`): the parity tests' oracle, but for what it read through other modules,
//! which is `psd_adjustment_readers_oracle`.

use serde_json::{json, Map, Value};

use crate::psd_adjustment_readers_oracle::{
    boolean, nested, nested_f64, MIXER_GRAY, MIXER_KEYS, MIXER_ROWS,
};

/// The body's length: two words, then four five-word records.
pub const BODY_LEN: usize = 44;

const RECORDS: usize = 4;
const FIELDS: usize = 5;
/// The record field that is CMYK's fourth source (K).
const K_SOURCE: usize = 3;
/// The record fields an RGB mixer reads: R, G, B sources and the constant.
const READ_FIELDS: [usize; 4] = [0, 1, 2, 4];
/// The schema's `[-2, 2]`, as whole percent.
const PERCENT_LIMIT: i16 = 200;
const SCHEMA_RANGE: std::ops::RangeInclusive<f64> = -2.0..=2.0;

const VERSION: &str = "version is not 1";
const CMYK: &str = "body holds CMYK channel settings";
const RANGE: &str = "source or constant percentage is outside -200…200";

const HIDDEN_COLOR_ROWS: &str = "keeps Red, Green and Blue output rows hidden under Monochrome; Doctored writes only the gray row (Photoshop keeps Gray in the Red record), so they are not written and reopen at their defaults.";
const HIDDEN_GRAY_ROW: &str = "keeps a Monochrome gray row hidden while Monochrome is off; a Photoshop mixr record holds only the colour rows, so it is not written and reopens at its defaults.";

/// `None` = body shorter than `BODY_LEN` (the caller reports SHORT);
/// `Some(Err(reason))` = declined; `Some(Ok(params))` = byte-form
/// `channel_mixer` params. Ignores any tail past 44 bytes.
pub fn decode(body: &[u8]) -> Option<Result<Map<String, Value>, String>> {
    let words = body.get(..BODY_LEN)?;
    let word = |index: usize| i16::from_be_bytes([words[2 * index], words[2 * index + 1]]);
    let version = word(0) as u16;
    let monochrome = word(1) != 0;
    let records: [[i16; FIELDS]; RECORDS] =
        std::array::from_fn(|r| std::array::from_fn(|f| word(2 + r * FIELDS + f)));
    if version != 1 {
        return Some(Err(VERSION.to_string()));
    }
    let used = if monochrome { 1 } else { 3 };
    let cmyk = records[..used].iter().any(|record| record[K_SOURCE] != 0)
        || (!monochrome && records[3].iter().any(|field| *field != 0));
    if cmyk {
        return Some(Err(CMYK.to_string()));
    }
    let out_of_range = records[..used].iter().any(|record| {
        READ_FIELDS
            .iter()
            .any(|&field| !(-PERCENT_LIMIT..=PERCENT_LIMIT).contains(&record[field]))
    });
    if out_of_range {
        return Some(Err(RANGE.to_string()));
    }
    let row = |record: &[i16; FIELDS]| -> Value {
        let mut object = Map::new();
        for (key, field) in MIXER_KEYS.iter().zip(READ_FIELDS) {
            object.insert((*key).into(), json!(f64::from(record[field]) / 100.0));
        }
        Value::Object(object)
    };
    let mut params = Map::new();
    params.insert("monochrome".into(), json!(monochrome));
    if monochrome {
        params.insert("gray".into(), row(&records[0]));
    } else {
        for ((name, _), record) in MIXER_ROWS.iter().zip(&records) {
            params.insert((*name).into(), row(record));
        }
    }
    Some(Ok(params))
}

/// One validated row as whole percent: `round(v · 100)` per key.
fn percents(row: [f32; 4]) -> [i16; 4] {
    row.map(|value| (f64::from(value) * 100.0).round() as i16)
}

/// The parsed rows: Monochrome, then red/green/blue and gray, each validated
/// against the schema exactly as `ChannelMixer::parse` reads them.
fn rows(params: &Map<String, Value>) -> Option<(bool, [[f32; 4]; 3], [f32; 4])> {
    let monochrome = boolean(params, "monochrome", false)?;
    let mut colour = [[0.0f32; 4]; 3];
    for (row, (name, defaults)) in colour.iter_mut().zip(MIXER_ROWS) {
        *row = nested(params, name, MIXER_KEYS, SCHEMA_RANGE, defaults)?;
    }
    let gray = nested(params, "gray", MIXER_KEYS, SCHEMA_RANGE, MIXER_GRAY)?;
    Some((monochrome, colour, gray))
}

/// Exactly `BODY_LEN` bytes; `None` when a row or the flag is the wrong JSON
/// type or outside the schema range.
pub fn encode(params: &Map<String, Value>) -> Option<Vec<u8>> {
    let (monochrome, colour, gray) = rows(params)?;
    let mut records = [[0i16; FIELDS]; RECORDS];
    let written: Vec<[f32; 4]> = if monochrome {
        vec![gray]
    } else {
        colour.to_vec()
    };
    for (record, row) in records.iter_mut().zip(written) {
        let [r, g, b, constant] = percents(row);
        *record = [r, g, b, 0, constant];
    }
    let mut out = Vec::with_capacity(BODY_LEN);
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&u16::from(monochrome).to_be_bytes());
    for field in records.iter().flatten() {
        out.extend_from_slice(&field.to_be_bytes());
    }
    Some(out)
}

/// The clause for a hidden row `encode` drops whose whole-percent values
/// differ from its schema default; `None` when nothing hidden differs (or the
/// params do not parse).
pub fn hidden_row_loss(params: &Map<String, Value>) -> Option<&'static str> {
    let (monochrome, colour, gray) = rows(params)?;
    let differs = |row: [f32; 4], defaults: [f64; 4]| {
        percents(row) != percents(defaults.map(|value| value as f32))
    };
    if monochrome {
        colour
            .iter()
            .zip(MIXER_ROWS)
            .any(|(row, (_, defaults))| differs(*row, defaults))
            .then_some(HIDDEN_COLOR_ROWS)
    } else {
        differs(gray, MIXER_GRAY).then_some(HIDDEN_GRAY_ROW)
    }
}

// ------------------------------------------------------------------ CMYK --

/// A CMYK row's keys and the CMYK kernel's defaults (`cmyk_adjust_ink`'s
/// Channel Mixer): each output its own plate, Gray from K.
const CMYK_KEYS: [&str; 5] = ["c", "m", "y", "k", "constant"];
const CMYK_ROWS: [(&str, [f64; 5]); 4] = [
    ("cyan", [1.0, 0.0, 0.0, 0.0, 0.0]),
    ("magenta", [0.0, 1.0, 0.0, 0.0, 0.0]),
    ("yellow", [0.0, 0.0, 1.0, 0.0, 0.0]),
    ("black", [0.0, 0.0, 0.0, 1.0, 0.0]),
];
const CMYK_GRAY: [f64; 5] = [0.0, 0.0, 0.0, 1.0, 0.0];

/// A CMYK document's `mixr` body (#1; Photoshop take1's `adjust9.psd`):
/// Monochrome off, records 0–3 are the Cyan, Magenta, Yellow and Black
/// outputs, each `{c, m, y, k, constant}` = `percent / 100`; on, record 0 is
/// the Gray output. Every field read lies in −200…200, else declined; `None`
/// is a body shorter than 44 bytes.
pub fn decode_cmyk_body(body: &[u8]) -> Option<Result<Map<String, Value>, String>> {
    let words = body.get(..BODY_LEN)?;
    let word = |index: usize| i16::from_be_bytes([words[2 * index], words[2 * index + 1]]);
    if word(0) as u16 != 1 {
        return Some(Err(VERSION.to_string()));
    }
    let monochrome = word(1) != 0;
    let records: [[i16; FIELDS]; RECORDS] =
        std::array::from_fn(|r| std::array::from_fn(|f| word(2 + r * FIELDS + f)));
    let used = if monochrome { 1 } else { RECORDS };
    if records[..used]
        .iter()
        .flatten()
        .any(|field| !(-PERCENT_LIMIT..=PERCENT_LIMIT).contains(field))
    {
        return Some(Err(RANGE.to_string()));
    }
    let row = |record: &[i16; FIELDS]| -> Value {
        let mut object = Map::new();
        for (key, field) in CMYK_KEYS.iter().zip(record) {
            object.insert((*key).into(), json!(f64::from(*field) / 100.0));
        }
        Value::Object(object)
    };
    let mut params = Map::new();
    params.insert("monochrome".into(), json!(monochrome));
    if monochrome {
        params.insert("gray".into(), row(&records[0]));
    } else {
        for ((name, _), record) in CMYK_ROWS.iter().zip(&records) {
            params.insert((*name).into(), row(record));
        }
    }
    Some(Ok(params))
}

/// CMYK `channel_mixer` params as the 44-byte body ([`decode_cmyk_body`]'s
/// layout): Monochrome writes Gray into record 0 and zeros elsewhere, else
/// the four outputs. `None` when a row or the flag does not parse.
pub fn encode_cmyk_body(params: &Map<String, Value>) -> Option<Vec<u8>> {
    let monochrome = boolean(params, "monochrome", false)?;
    let mut records = [[0i16; FIELDS]; RECORDS];
    if monochrome {
        let gray = nested_f64(params, "gray", CMYK_KEYS, SCHEMA_RANGE, CMYK_GRAY)?;
        records[0] = gray.map(|v| (v * 100.0).round() as i16);
    } else {
        for (record, (name, defaults)) in records.iter_mut().zip(CMYK_ROWS) {
            let row = nested_f64(params, name, CMYK_KEYS, SCHEMA_RANGE, defaults)?;
            *record = row.map(|v| (v * 100.0).round() as i16);
        }
    }
    let mut out = Vec::with_capacity(BODY_LEN);
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&u16::from(monochrome).to_be_bytes());
    for field in records.iter().flatten() {
        out.extend_from_slice(&field.to_be_bytes());
    }
    Some(out)
}
