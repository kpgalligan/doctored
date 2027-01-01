//! The Rust `adjust_lut` as it was before `blood/adjust_lut.blood`, `blood/cube_file.blood` and `blood/base64.blood` replaced it, without its memo.
//! What it read a request's params with is at the end.

use std::sync::Arc;

use serde_json::{Map, Number, Value};

const MAX_CUBE_BYTES: u64 = 64 * 1024 * 1024;
/// Sizes the PARSER accepts from a file (the spec's 1D bound; 3D is capped
/// at 64 because that is the largest table anyone ships).
const MAX_FILE_1D: i64 = 65536;
const MAX_FILE_3D: i64 = 64;

/// Sizes this build STORES in a layer's meta (the module doc's cap).
const MAX_STORED_1D: i64 = 1024;
pub const MAX_STORED_3D: i64 = 33;

/// Longest `title` kept, in characters — display only, so a long one is
/// truncated by the file parser rather than failing the whole read.
const MAX_TITLE_CHARS: usize = 128;

/// A parsed lookup table. `table` holds `size` (1D) or `size^3` (3D) RGB
/// triples, red fastest.
#[derive(Clone)]
pub struct CubeLut {
    three_d: bool,
    size: usize,
    domain_min: [f32; 3],
    domain_max: [f32; 3],
    table: Arc<Vec<f32>>,
    strength: f32,
    /// 1D, 2 nodes, the default domain and entries exactly `[0,0,0, 1,1,1]`:
    /// the table the sheet writes while it shows "No LUT loaded".
    no_lut: bool,
}

impl CubeLut {
    pub fn validate_precision(&self) -> Result<(), String> {
        if self
            .domain_min
            .iter()
            .zip(&self.domain_max)
            .any(|(lo, hi)| {
                let span = hi - lo;
                !span.is_finite() || span <= 0.0
            })
        {
            return Err("high-depth LUT requires finite positive domain spans".into());
        }
        // Shared tetrahedral interpolation forms endpoint differences in f32.
        // Leave headroom for those differences and their nested additions;
        // ordinary HDR LUT values remain far inside this numerical limit.
        if self.table.iter().any(|v| v.abs() > f32::MAX / 4.0) {
            return Err("high-depth LUT values exceed safe interpolation range".into());
        }
        Ok(())
    }
    /// Parses the `color_lookup` params per the schema row in `adjust`.
    /// `kind`, `size` and `table` are REQUIRED; `source_size` is accepted
    /// and ignored by the math (it is what the FILE declared, kept so a host
    /// can report "resampled from 64" and so an edit round trip is not
    /// refused for an unknown key).
    pub fn parse(params: &Map<String, Value>) -> Option<CubeLut> {
        let three_d = string_enum(params, "kind", &["1d", "3d"], None)? == 1;
        let max = if three_d {
            MAX_STORED_3D
        } else {
            MAX_STORED_1D
        };
        let size = int_in(params, "size", 2..=max, None)? as usize;
        // Validated and then discarded: `source_size` is what the FILE
        // declared, for display, and must be ACCEPTED or an edit round trip
        // of a resampled LUT would be refused for an unknown key.
        int_in(params, "source_size", 2..=MAX_FILE_1D, Some(size as i64))?;
        let domain_min = triple(numbers(params, "domain_min", 3, &[0.0, 0.0, 0.0])?)?;
        let domain_max = triple(numbers(params, "domain_max", 3, &[1.0, 1.0, 1.0])?)?;
        if !domain_max.iter().zip(&domain_min).all(|(hi, lo)| hi > lo) {
            return None;
        }
        if let Some(title) = text(params, "title")? {
            if title.chars().count() > MAX_TITLE_CHARS {
                return None;
            }
        }
        // An abstract look's kept profile (`icc_lookup::ABSTRACT_KEY`): never
        // read by the math, but a non-string is malformed.
        text(params, ABSTRACT_KEY)?;
        let encoded = text(params, "table")??;
        let bytes = base64_decode(encoded)?;
        let entries = node_count(three_d, size).checked_mul(3)?;
        if bytes.len() != entries.checked_mul(4)? {
            return None;
        }
        let mut table = Vec::with_capacity(entries);
        for chunk in bytes.as_chunks::<4>().0 {
            let v = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
            if !v.is_finite() {
                return None;
            }
            table.push(v);
        }
        let default_domain = domain_min == [0.0; 3] && domain_max == [1.0; 3];
        Some(CubeLut {
            three_d,
            size,
            domain_min,
            domain_max,
            no_lut: !three_d
                && size == 2
                && default_domain
                && table == [0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
            table: Arc::new(table),
            strength: num_in(params, "strength", 0.0..=1.0, 1.0)?,
        })
    }

    /// One straight RGB triple, lerped from the original by `strength`
    /// (1 = the LUT alone, 0 = the identity). THE Color Lookup entry at every
    /// depth: 8 and 16 bits hand it encoded values in [0, 1], a 32-bit float
    /// document its stored linear values of any sign or magnitude (module
    /// doc, "32 bits"), which `axis` clamps into the table's domain.
    pub fn apply(&self, rgb: [f32; 3]) -> [f32; 3] {
        let node = [0, 1, 2].map(|c| self.axis(c, rgb[c]));
        let mapped = if self.three_d {
            sample_3d(&self.table, self.size, node)
        } else {
            [0, 1, 2].map(|c| sample_1d(&self.table, self.size, node[c], c))
        };
        // At full strength the answer is the table value itself, not the
        // lerp below: f32 rounds `mapped − rgb` at `rgb`'s ulp, which is
        // 1/256 above 32768, so a float document's 40000.0 through a table
        // value of 0.2715 came back 0.2734375.
        if self.strength == 1.0 {
            return mapped;
        }
        [0, 1, 2].map(|c| rgb[c] + (mapped[c] - rgb[c]) * self.strength)
    }

    /// Channel `c`'s input value in NODE space, [0, size - 1].
    fn axis(&self, c: usize, v: f32) -> f32 {
        let span = self.domain_max[c] - self.domain_min[c];
        ((v - self.domain_min[c]) / span).clamp(0.0, 1.0) * (self.size - 1) as f32
    }
}

/// `size` for a 1D table, `size^3` for a 3D one.
fn node_count(three_d: bool, size: usize) -> usize {
    if three_d {
        size * size * size
    } else {
        size
    }
}

/// The lower node index and the fraction above it for a node-space
/// coordinate. The `min(.., n - 2)` is what keeps the top of the domain from
/// indexing past the end. `n` is always at least 2 — every construction path
/// (the params parse and the file parse) refuses a smaller size.
fn split(t: f32, n: usize) -> (usize, f32) {
    let i = (t.floor().max(0.0) as usize).min(n - 2);
    (i, (t - i as f32).clamp(0.0, 1.0))
}

/// Tetrahedral sample of a 3D table at a node-space coordinate — THE 3D
/// lookup, shared by evaluation at every depth and by the resample to the
/// storage cap. Photoshop's interpolation (module doc).
///
/// With (index, fraction) per axis from [`split`], the axes are ordered by
/// fraction DESCENDING (ties in r, g, b order: the sort is stable) and the
/// corner walks from (0, 0, 0) to (1, 1, 1) setting one axis at a time in
/// that order, `c0 → c1 → c2 → c3`:
/// `out = c0 + fa·(c1 − c0) + fb·(c2 − c1) + fc·(c3 − c2)`, the weights being
/// the fractions themselves. The master copy is
/// `icc_lut::Clut::tetrahedral`; this one differs in layout only (red
/// fastest rather than ICC order, f32 rather than f64, always three outputs).
fn sample_3d(table: &[f32], n: usize, t: [f32; 3]) -> [f32; 3] {
    let (ir, fr) = split(t[0], n);
    let (ig, fg) = split(t[1], n);
    let (ib, fb) = split(t[2], n);
    let mut order = [(fr, 1), (fg, n), (fb, n * n)];
    order.sort_by(|a, b| b.0.total_cmp(&a.0));
    let node = |at: usize| [table[at * 3], table[at * 3 + 1], table[at * 3 + 2]];
    let mut at = ir + ig * n + ib * n * n;
    let mut previous = node(at);
    let mut out = previous;
    for (fraction, stride) in order {
        at += stride;
        let here = node(at);
        for c in 0..3 {
            out[c] += fraction * (here[c] - previous[c]);
        }
        previous = here;
    }
    out
}

/// Linear sample of channel `c` of a 1D table at a node-space coordinate.
fn sample_1d(table: &[f32], n: usize, t: f32, c: usize) -> f32 {
    let (i, f) = split(t, n);
    table[i * 3 + c] * (1.0 - f) + table[(i + 1) * 3 + c] * f
}

/// A 3-element f64 list narrowed to finite f32.
fn triple(values: Vec<f64>) -> Option<[f32; 3]> {
    let mut out = [0.0f32; 3];
    for (slot, v) in out.iter_mut().zip(values) {
        *slot = v as f32;
        if !slot.is_finite() {
            return None;
        }
    }
    Some(out)
}

/// One domain corner in its STORED form: quantized to six decimals so a
/// `-0.1` does not round-trip as `-0.10000000149`, and `None` when that form
/// is not a number [`CubeLut::parse`] will read back.
///
/// The two ways a corner can fail are the same failure at different scales.
/// `triple` narrows every stored corner to f32, so anything past f32's range
/// (`DOMAIN_MAX 3.5e38`) has no stored representation at all; and past about
/// 1.8e302 the quantizer's own multiply overflows f64, so `Number::from_f64`
/// has nothing to write either. Both are refused rather than substituted:
/// a parser whose contract is "every failure is an `Err`" may not return
/// success carrying a domain the file never declared — that produced params
/// the compositor then refused, and the host was left holding an adjustment
/// layer that did nothing.
fn domain_number(v: f64) -> Option<Number> {
    let quantized = (v * 1e6).round() / 1e6;
    if !(quantized as f32).is_finite() {
        return None;
    }
    Number::from_f64(quantized)
}

// ------------------------------------------------------------ .cube file --

/// Reads the Adobe Cube LUT at `path` and returns the params object a
/// `color_lookup` adjustment stores, as a JSON string. A table larger than
/// this build stores is resampled down to the cap and `source_size` reports
/// what the FILE declared. Every failure is an `Err` naming the path and
/// what was wrong; nothing panics.
///
/// A leading UTF-8 BOM is dropped before the text is read. `String::from_utf8`
/// keeps it as a U+FEFF character, where it glues itself to the first token —
/// so a perfectly good file saved by a Windows tool (Notepad, `Out-File` and
/// several LUT exporters all write one) was refused with
/// "`\u{feff}LUT_3D_SIZE` is not a number", a message that blames the one
/// directive the file got right.
pub fn parse_cube_file(path: &str) -> Result<String, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("failed to read {path}: {e}"))?;
    if meta.len() > MAX_CUBE_BYTES {
        return Err(format!(
            "{path} is too large to read as a cube LUT ({} bytes, max {MAX_CUBE_BYTES})",
            meta.len()
        ));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("failed to read {path}: {e}"))?;
    let source = String::from_utf8(bytes)
        .map_err(|_| format!("failed to read {path}: not a valid UTF-8 cube LUT"))?;
    let source = source.strip_prefix('\u{feff}').unwrap_or(&source);
    let parsed = read_cube(source).map_err(|reason| format!("failed to read {path}: {reason}"))?;
    parsed
        .to_params_json()
        .map_err(|reason| format!("failed to read {path}: {reason}"))
}

/// The params object for a 3D table this crate BUILT rather than read from a
/// `.cube` file — an ICC look baked by `icc_lookup` — through the same
/// [`CubeFile::to_params_json`] writer, so the stored shape has one author.
/// `size` is stored and `source_size` reported (the grid the source itself
/// declared, at least `size`); the domain is the default [0, 1]; `title` is
/// truncated to [`MAX_TITLE_CHARS`] and omitted when empty. `table` holds
/// `size³` RGB triples, red fastest.
pub fn lookup_params_json(
    title: &str,
    size: usize,
    source_size: usize,
    table: &[f32],
) -> Result<String, String> {
    let title: String = title.chars().take(MAX_TITLE_CHARS).collect();
    CubeFile {
        three_d: true,
        size,
        source_size,
        domain_min: [0.0; 3],
        domain_max: [1.0; 3],
        table: table.to_vec(),
        title: (!title.is_empty()).then_some(title),
    }
    .to_params_json()
}

/// Everything one `.cube` file declares.
struct CubeFile {
    three_d: bool,
    size: usize,
    source_size: usize,
    domain_min: [f64; 3],
    domain_max: [f64; 3],
    table: Vec<f32>,
    title: Option<String>,
}

impl CubeFile {
    /// The stored params object, with each domain corner in the stored form
    /// [`domain_number`] defines. `read_cube` has already refused a corner
    /// with no such form, so the `Err` here is the belt to its braces: the
    /// one thing this may never do is write a number the file did not
    /// declare.
    fn to_params_json(&self) -> Result<String, String> {
        let mut params = Map::new();
        params.insert(
            "kind".into(),
            Value::String(if self.three_d { "3d" } else { "1d" }.into()),
        );
        params.insert("size".into(), Value::from(self.size));
        params.insert("source_size".into(), Value::from(self.source_size));
        for (key, values) in [
            ("domain_min", self.domain_min),
            ("domain_max", self.domain_max),
        ] {
            let mut list = Vec::with_capacity(values.len());
            for v in values {
                let number = domain_number(v)
                    .ok_or_else(|| format!("{key} {v:e} has no stored representation"))?;
                list.push(Value::Number(number));
            }
            params.insert(key.into(), Value::Array(list));
        }
        let mut bytes = Vec::with_capacity(self.table.len() * 4);
        for v in &self.table {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        params.insert("table".into(), Value::String(base64_encode(&bytes)));
        if let Some(title) = &self.title {
            params.insert("title".into(), Value::String(title.clone()));
        }
        Ok(Value::Object(params).to_string())
    }
}

/// Parses the text of a `.cube` file and resamples it to the storage cap.
fn read_cube(source: &str) -> Result<CubeFile, String> {
    let mut three_d: Option<bool> = None;
    let mut size = 0usize;
    let mut domain_min = [0.0f64, 0.0, 0.0];
    let mut domain_max = [1.0f64, 1.0, 1.0];
    let mut title: Option<String> = None;
    let mut table: Vec<f32> = Vec::new();

    for (n, raw) in source.lines().enumerate() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let head = parts.next().unwrap_or("");
        match head {
            "TITLE" => {
                let rest = line[head.len()..].trim();
                let unquoted = rest.strip_prefix('"').and_then(|s| s.strip_suffix('"'));
                title = Some(
                    unquoted
                        .unwrap_or(rest)
                        .chars()
                        .take(MAX_TITLE_CHARS)
                        .collect(),
                );
            }
            "LUT_1D_SIZE" | "LUT_3D_SIZE" => {
                if three_d.is_some() {
                    return Err(format!("line {}: a second size directive", n + 1));
                }
                if !table.is_empty() {
                    return Err(format!("line {}: the size directive follows data", n + 1));
                }
                let cube = head == "LUT_3D_SIZE";
                let max = if cube { MAX_FILE_3D } else { MAX_FILE_1D };
                let declared = number(&mut parts, n, head)?;
                if declared.fract() != 0.0 {
                    return Err(format!("line {}: {head} must be a whole number", n + 1));
                }
                let value = declared as i64;
                if !(2..=max).contains(&value) {
                    return Err(format!(
                        "line {}: {head} {value} is outside 2..={max}",
                        n + 1
                    ));
                }
                three_d = Some(cube);
                size = value as usize;
            }
            "DOMAIN_MIN" | "DOMAIN_MAX" => {
                let mut bound = [0.0f64; 3];
                for slot in bound.iter_mut() {
                    *slot = number(&mut parts, n, head)?;
                }
                if head == "DOMAIN_MIN" {
                    domain_min = bound;
                } else {
                    domain_max = bound;
                }
            }
            "LUT_1D_INPUT_RANGE" | "LUT_3D_INPUT_RANGE" => {
                let lo = number(&mut parts, n, head)?;
                let hi = number(&mut parts, n, head)?;
                domain_min = [lo; 3];
                domain_max = [hi; 3];
            }
            _ => {
                let mut row = [0.0f32; 3];
                let mut fields = line.split_whitespace();
                for slot in row.iter_mut() {
                    let v = number(&mut fields, n, "data row")?;
                    if !(v as f32).is_finite() {
                        return Err(format!("line {}: a data value is not finite", n + 1));
                    }
                    *slot = v as f32;
                }
                if fields.next().is_some() {
                    return Err(format!("line {}: a data row is not three numbers", n + 1));
                }
                if three_d.is_none() {
                    return Err(format!("line {}: data before any size directive", n + 1));
                }
                table.extend_from_slice(&row);
            }
        }
    }

    let three_d = three_d.ok_or("no LUT_1D_SIZE or LUT_3D_SIZE directive")?;
    let expected = node_count(three_d, size) * 3;
    if table.len() != expected {
        return Err(format!(
            "expected {} data rows, found {}",
            expected / 3,
            table.len() / 3
        ));
    }
    if !domain_max.iter().zip(&domain_min).all(|(hi, lo)| hi > lo) {
        return Err("the domain has zero or negative width".to_string());
    }
    // A corner the STORED form cannot hold is refused here, next to the
    // width check, so `dr_lut_parse_cube` can never hand a host params
    // `CubeLut::parse` will turn round and refuse: the file's own domain is
    // the one thing about it a caller cannot re-derive.
    for (what, bound) in [("DOMAIN_MIN", domain_min), ("DOMAIN_MAX", domain_max)] {
        for v in bound {
            if domain_number(v).is_none() {
                // `{:e}` because the values that reach here are enormous by
                // definition, and a 90-digit literal is not a message.
                return Err(format!(
                    "{what} {v:e} is outside the range a stored domain can hold"
                ));
            }
        }
    }
    let cap = if three_d {
        MAX_STORED_3D
    } else {
        MAX_STORED_1D
    } as usize;
    let (stored, resampled) = if size > cap {
        (cap, resample(&table, three_d, size, cap))
    } else {
        (size, table)
    };
    Ok(CubeFile {
        three_d,
        size: stored,
        source_size: size,
        domain_min,
        domain_max,
        table: resampled,
        title,
    })
}

/// The next whitespace-separated field of `parts` as a finite number.
pub fn number<'a>(
    parts: &mut impl Iterator<Item = &'a str>,
    line: usize,
    what: &str,
) -> Result<f64, String> {
    let field = parts
        .next()
        .ok_or_else(|| format!("line {}: {what} is missing a value", line + 1))?;
    let value: f64 = field
        .parse()
        .map_err(|_| format!("line {}: `{field}` is not a number", line + 1))?;
    if !value.is_finite() {
        return Err(format!("line {}: `{field}` is not finite", line + 1));
    }
    Ok(value)
}

/// Resamples a table from `from` nodes per axis to `to`, through the SAME
/// interpolation the lookup uses. Node index `i` of the result sits at the
/// same fraction of the domain as `i * (from - 1) / (to - 1)` of the source,
/// so the domain is carried across untouched.
fn resample(table: &[f32], three_d: bool, from: usize, to: usize) -> Vec<f32> {
    let scale = (from - 1) as f32 / (to - 1) as f32;
    let mut out = Vec::with_capacity(node_count(three_d, to) * 3);
    if three_d {
        for b in 0..to {
            for g in 0..to {
                for r in 0..to {
                    let t = [r as f32 * scale, g as f32 * scale, b as f32 * scale];
                    out.extend_from_slice(&sample_3d(table, from, t));
                }
            }
        }
    } else {
        for i in 0..to {
            let t = i as f32 * scale;
            for c in 0..3 {
                out.push(sample_1d(table, from, t, c));
            }
        }
    }
    out
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard base64 with padding — a few lines rather than a new dependency
/// (`core/Cargo.toml` is deliberately untouched by this feature).
pub fn base64_encode(bytes: &[u8]) -> String {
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

/// The inverse. ASCII whitespace is skipped (a host may wrap the string);
/// any other character outside the alphabet, or a length that is not a whole
/// number of 4-character groups, is `None`.
pub fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let mut acc: u32 = 0;
    let mut bits = 0u32;
    let mut pad = 0usize;
    let mut digits = 0usize;
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    for byte in s.bytes() {
        if byte.is_ascii_whitespace() {
            continue;
        }
        digits += 1;
        if byte == b'=' {
            pad += 1;
            continue;
        }
        if pad != 0 {
            return None; // data after padding
        }
        let value = match byte {
            b'A'..=b'Z' => u32::from(byte - b'A'),
            b'a'..=b'z' => u32::from(byte - b'a') + 26,
            b'0'..=b'9' => u32::from(byte - b'0') + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        acc = (acc << 6) | value;
        bits += 6;
        if bits == 24 {
            out.extend_from_slice(&[(acc >> 16) as u8, (acc >> 8) as u8, acc as u8]);
            acc = 0;
            bits = 0;
        }
    }
    if !digits.is_multiple_of(4) || pad > 2 {
        return None;
    }
    match (bits, pad) {
        (0, 0) => Some(out),
        (12, 2) => {
            out.push((acc >> 4) as u8);
            Some(out)
        }
        (18, 1) => {
            out.extend_from_slice(&[(acc >> 10) as u8, (acc >> 2) as u8]);
            Some(out)
        }
        _ => None,
    }
}

impl CubeLut {
    pub fn is_identity(&self) -> bool {
        self.strength == 0.0 || self.no_lut
    }
}

/// A file's text as the params a layer stores.
pub fn cube_params(source: &str) -> Result<String, String> {
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    read_cube(source)?.to_params_json()
}

// What `adjust_parse` was, for the keys above.

const ABSTRACT_KEY: &str = "abstract_profile";

/// `params[key]` as a float inside `range`, or `default` when the key is
/// absent. `None` for a present non-number, a value outside `range`, or a
/// magnitude f32 cannot hold. The f32 narrowing of [`num_in_f64`].
fn num_in(
    params: &Map<String, Value>,
    key: &str,
    range: std::ops::RangeInclusive<f64>,
    default: f64,
) -> Option<f32> {
    let narrowed = num_in_f64(params, key, range, default)? as f32;
    narrowed.is_finite().then_some(narrowed)
}

/// [`num_in`] without the narrowing: the JSON number itself, for a kernel
/// that must round the same value another writer rounds (`color_balance`'s
/// whole units and the PSD `blnc` writer's `hundredths`).
fn num_in_f64(
    params: &Map<String, Value>,
    key: &str,
    range: std::ops::RangeInclusive<f64>,
    default: f64,
) -> Option<f64> {
    let value = match params.get(key) {
        None => default,
        Some(v) => v.as_f64()?,
    };
    range.contains(&value).then_some(value)
}

/// `params[key]` as an INTEGER inside `range` (a float with a zero fraction,
/// e.g. `33.0`, is accepted — the `posterize` precedent). `default` is
/// `None` for a REQUIRED key, in which case an absent key is malformed.
fn int_in(
    params: &Map<String, Value>,
    key: &str,
    range: std::ops::RangeInclusive<i64>,
    default: Option<i64>,
) -> Option<i64> {
    let value = match params.get(key) {
        None => return default.filter(|d| range.contains(d)),
        Some(v) => v.as_f64()?,
    };
    if value.fract() != 0.0 {
        return None;
    }
    // Rust's float -> int casts saturate, so an absurd magnitude lands at
    // i64::MAX and fails the range test rather than wrapping.
    let n = value as i64;
    range.contains(&n).then_some(n)
}

/// `params[key]` as a string, with the same two-level shape as [`obj`]:
/// outer `None` = present but not a string, inner `None` = absent.
fn text<'a>(params: &'a Map<String, Value>, key: &str) -> Option<Option<&'a str>> {
    match params.get(key) {
        None => Some(None),
        Some(v) => Some(Some(v.as_str()?)),
    }
}

/// The index into `allowed` of `params[key]`'s string value. `default` is
/// `None` for a REQUIRED key; an unlisted string is always malformed.
fn string_enum(
    params: &Map<String, Value>,
    key: &str,
    allowed: &[&str],
    default: Option<usize>,
) -> Option<usize> {
    let Some(value) = params.get(key) else {
        return default;
    };
    let name = value.as_str()?;
    allowed.iter().position(|candidate| *candidate == name)
}

/// `params[key]` as an array of exactly `count` numbers, or `default` when
/// the key is absent. Kept in f64: the values these describe (a LUT's
/// domain) are written back into JSON, and narrowing them first would make
/// a round trip inexact.
fn numbers(
    params: &Map<String, Value>,
    key: &str,
    count: usize,
    default: &[f64],
) -> Option<Vec<f64>> {
    let Some(value) = params.get(key) else {
        return (default.len() == count).then(|| default.to_vec());
    };
    let list = value.as_array()?;
    if list.len() != count {
        return None;
    }
    list.iter().map(Value::as_f64).collect()
}
