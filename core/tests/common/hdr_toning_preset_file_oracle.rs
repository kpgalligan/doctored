//! The Rust `hdr_toning_preset_file`'s decode as it was before `blood/hdr_toning_preset_file.blood` replaced it.

use serde_json::{json, Map, Value};

const TONING_CURVE_POINTS: std::ops::RangeInclusive<usize> = 2..=16;

/// The longest stored name, in UTF-16 units.
const MAX_NAME_UNITS: u32 = 256;

/// The method word of Local Adaptation, the only method read.
const LOCAL_ADAPTATION: u32 = 3;

/// The point flag of a corner (module doc, "The curve's pair order and
/// flags"); the other accepted value is a smooth point.
const CORNER_POINT: u8 = 0;
const SMOOTH_POINT: u8 = 1;

/// One stored curve pair as the request's `[in, out]`: the file stores the
/// output first (module doc, "The curve's pair order and flags").
fn curve_point(first: u16, second: u16) -> Value {
    json!([second, first])
}

/// A cursor over the file; every read names its field for the truncation
/// refusal.
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, len: usize, field: &str) -> Result<&'a [u8], String> {
        let bytes = self.bytes;
        let end = self
            .at
            .checked_add(len)
            .filter(|end| *end <= bytes.len())
            .ok_or_else(|| format!("hdr toning preset is truncated at its {field}"))?;
        let taken = &bytes[self.at..end];
        self.at = end;
        Ok(taken)
    }

    fn array<const N: usize>(&mut self, field: &str) -> Result<[u8; N], String> {
        let mut out = [0u8; N];
        out.copy_from_slice(self.take(N, field)?);
        Ok(out)
    }

    fn u8(&mut self, field: &str) -> Result<u8, String> {
        Ok(self.array::<1>(field)?[0])
    }

    fn u16(&mut self, field: &str) -> Result<u16, String> {
        Ok(u16::from_be_bytes(self.array(field)?))
    }

    fn u32(&mut self, field: &str) -> Result<u32, String> {
        Ok(u32::from_be_bytes(self.array(field)?))
    }

    /// A finite f32 as the f64 of its shortest decimal (module doc).
    fn value(&mut self, field: &str) -> Result<f64, String> {
        let stored = f32::from_be_bytes(self.array(field)?);
        if !stored.is_finite() {
            return Err(format!("hdr toning preset {field} is not a finite number"));
        }
        Ok(stored.to_string().parse().unwrap_or(f64::from(stored)))
    }

    /// A four-byte signature that must be `expected`.
    fn signature(&mut self, expected: &[u8; 4], field: &str) -> Result<(), String> {
        let stored: [u8; 4] = self.array(field)?;
        if &stored != expected {
            return Err(format!(
                "hdr toning preset {field} is \"{}\"; expected \"{}\"",
                stored.escape_ascii(),
                expected.escape_ascii()
            ));
        }
        Ok(())
    }

    /// A u32 that must be `expected`.
    fn word(&mut self, expected: u32, field: &str) -> Result<(), String> {
        let stored = self.u32(field)?;
        if stored != expected {
            return Err(format!(
                "hdr toning preset {field} {stored} is not {expected}"
            ));
        }
        Ok(())
    }
}

/// Decodes a `.hdt` file's `bytes` (module doc). `Err` is a lowercase
/// sentence naming why the file cannot be used. Never panics.
/// The arguments, before the request's own ranges are asked of them, and the report.
pub fn decode(bytes: &[u8]) -> Result<(Map<String, Value>, Vec<String>), String> {
    let mut file = Reader { bytes, at: 0 };
    file.signature(b"hdrt", "signature")?;
    file.word(3, "version")?;
    let strength = file.value("strength")?;
    file.word(2, "header word")?;
    let units = file.u32("name length")?;
    if !(1..=MAX_NAME_UNITS).contains(&units) {
        return Err(format!(
            "hdr toning preset name holds {units} characters; expected 1 to {MAX_NAME_UNITS}"
        ));
    }
    file.take(units as usize * 2, "name")?;
    let head = file.u16("curve header")?;
    if head != 2 {
        return Err(format!("hdr toning preset curve header {head} is not 2"));
    }
    let count = usize::from(file.u16("curve point count")?);
    if !TONING_CURVE_POINTS.contains(&count) {
        return Err(format!(
            "hdr toning preset toning curve holds {count} points; expected {} to {}",
            TONING_CURVE_POINTS.start(),
            TONING_CURVE_POINTS.end()
        ));
    }
    let mut curve = Vec::with_capacity(count);
    for _ in 0..count {
        let first = file.u16("toning curve")?;
        let second = file.u16("toning curve")?;
        curve.push(curve_point(first, second));
    }
    let mut corners = 0;
    for point in 1..=count {
        match file.u8("corner flags")? {
            CORNER_POINT => corners += 1,
            SMOOTH_POINT => {}
            other => {
                return Err(format!(
                    "hdr toning preset corner flag of point {point} is {other}; expected 0 or 1"
                ))
            }
        }
    }
    if file.take(8, "padding")?.iter().any(|byte| *byte != 0) {
        return Err("hdr toning preset padding after the corner flags is not zero".into());
    }
    let radius = file.value("radius")?;
    let method = file.u32("method")?;
    if method != LOCAL_ADAPTATION {
        return Err(format!(
            "hdr toning preset method {method} is not supported: only local adaptation \
             ({LOCAL_ADAPTATION}) is read"
        ));
    }
    file.take(8, "unread values")?;
    file.signature(b"hdra", "local adaptation signature")?;
    file.word(6, "local adaptation version")?;
    let exposure = file.value("exposure")?;
    let saturation = file.value("saturation")?;
    let detail = file.value("detail")?;
    let shadow = file.value("shadow")?;
    let highlight = file.value("highlight")?;
    let gamma = file.value("gamma")?;
    let vibrance = file.value("vibrance")?;
    let smooth_edges = match file.u8("smooth_edges")? {
        0 => false,
        1 => true,
        other => {
            return Err(format!(
                "hdr toning preset smooth_edges {other} is not 0 or 1"
            ))
        }
    };
    file.take(1, "last byte")?;
    let left = bytes.len() - file.at;
    if left > 0 {
        return Err(format!(
            "hdr toning preset has {left} bytes after its last field"
        ));
    }

    let mut report = Vec::new();
    if corners == 1 {
        report.push(format!(
            "1 of the toning curve's {count} points is a corner; imported as a smooth point"
        ));
    } else if corners > 1 {
        report.push(format!(
            "{corners} of the toning curve's {count} points are corners; imported as smooth \
             points"
        ));
    }
    let arguments: Map<String, Value> = [
        ("method", json!("local_adaptation")),
        ("radius", json!(radius)),
        ("strength", json!(strength)),
        ("smooth_edges", json!(smooth_edges)),
        ("gamma", json!(gamma)),
        ("exposure", json!(exposure)),
        ("detail", json!(detail)),
        ("shadow", json!(shadow)),
        ("highlight", json!(highlight)),
        ("vibrance", json!(vibrance)),
        ("saturation", json!(saturation)),
        ("toning_curve", Value::Array(curve)),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_string(), value))
    .collect();
    Ok((arguments, report))
}
