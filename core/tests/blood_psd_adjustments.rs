//! A PSD's adjustment records in `blood/psd_adjustment*.blood` against the Rust they replaced (`common/psd_adjustment*_oracle.rs`):
//! the meta or the reason of every record, in an RGB document and a CMYK one, whole, cut at every length, with every byte at every
//! value, and spoilt; the bytes of every layer's record, its loss and its companion, and what each reads back as; and the colour
//! spelling both use.

use doctored_core::blood::probe_adjustments::{self as live, Decoded, Encoded, Ink};
use doctored_core::icc::IccProfile;
use serde_json::{json, Value};

use crate::psd_adjustment_inputs::{body, companion, params, KEYS, OPS};
use crate::psd_adjustment_oracle::{self as oracle, AdjustmentBody};
use crate::psd_adjustment_readers_oracle as readers;
use crate::random_bits::Random;
use crate::tiff_inputs::spoil;

// ------------------------------------------------------------ the two sides --

fn plain(body: AdjustmentBody) -> Decoded {
    match body {
        AdjustmentBody::Absent => None,
        AdjustmentBody::Carried(held) => Some((held.key, held.kind, Ok(held.meta))),
        AdjustmentBody::Declined { key, kind, reason } => Some((key, kind, Err(reason))),
    }
}

fn record(made: Option<oracle::Encoded>) -> Encoded {
    made.map(|r| (r.key, r.kind, r.body, r.unwritten, r.companion))
}

/// The documents a record may be read into: an sRGB one, one of a matrix profile, and CMYK ones whose profile answers inks, odd
/// numbers and nothing.
struct Documents {
    srgb: Ink,
    wide: Ink,
}

type Map = Result<serde_json::Map<String, Value>, String>;

type Inks = dyn Fn([u8; 3]) -> Option<[f32; 4]>;

/// A CMYK document's conversions; the last one always answers.
const INKS: [Option<&Inks>; 3] = [None, Some(&odd_inks), Some(&inks)];

fn inks(rgb: [u8; 3]) -> Option<[f32; 4]> {
    let [r, g, b] = rgb.map(|v| f32::from(v) / 255.0);
    Some([1.0 - r, 1.0 - g, 1.0 - b, r * g * 0.3])
}

fn odd_inks(rgb: [u8; 3]) -> Option<[f32; 4]> {
    match rgb[0] % 4 {
        0 => None,
        1 => Some([f32::NAN, 0.0, 0.5, 1.0]),
        2 => Some([f32::INFINITY, 0.0, 0.5, 1.0]),
        _ => Some([-0.000_04, 0.000_05, 1.000_04, 0.123_45]),
    }
}

impl Documents {
    fn new() -> Self {
        let made = Documents {
            srgb: Ink::into_document(&IccProfile::srgb()),
            wide: Ink::into_document(&IccProfile::adobe_rgb()),
        };
        assert!(!made.srgb.converts() && made.wide.converts());
        made
    }

    /// Holds a record's params, or its reason, each way to the oracle's.
    fn same(&self, key: [u8; 4], body: &[u8], beside: Option<&[u8]>) {
        let text = |params: Map| params.map(|params| Value::Object(params).to_string());
        let wide = |rgb: [u8; 3]| self.wide.color(rgb);
        if key != *b"grdm" {
            let got = live::rgb_params(key, body, beside, &self.srgb);
            let want = oracle::rgb_params(key, body, beside, None);
            assert_eq!(got, text(want), "{key:?} {body:?} {beside:?}");
        }
        if key == *b"phfl" {
            let got = live::rgb_params(key, body, None, &self.wide);
            let want = oracle::rgb_params(key, body, None, Some(&wide));
            assert_eq!(got, text(want), "{body:?}");
        }
        for to_ink in &INKS[..if key == *b"phfl" { 3 } else { 1 }] {
            let got = live::cmyk_params(key, body, beside, *to_ink);
            let want = oracle::cmyk_params(key, body, beside, *to_ink);
            let want = want.unwrap_or_else(|| Err(oracle::SHORT.to_string()));
            assert_eq!(got, text(want), "{key:?} {body:?} {beside:?}");
        }
    }

    /// The same of the whole answer, which the op's parser has had its word on. Says whether the record was carried in an RGB
    /// document and in a CMYK one.
    fn judged(&self, key: [u8; 4], body: &[u8], beside: Option<&[u8]>) -> [bool; 2] {
        let wide = |rgb: [u8; 3]| self.wide.color(rgb);
        let got = live::decode(key, body, &self.srgb);
        let want = oracle::decode(key, body, None);
        assert_eq!(got, plain(want), "{key:?} {body:?}");
        let want = oracle::decode(key, body, Some(&wide));
        assert_eq!(live::decode(key, body, &self.wide), plain(want), "{body:?}");
        let rgb = if key == *b"brit" {
            let got = live::decode_brightness(body, beside);
            let want = oracle::decode_brightness(body, beside);
            assert_eq!(got, plain(want), "{body:?} {beside:?}");
            got
        } else {
            got
        };
        let mut cmyk = None;
        for to_ink in INKS {
            cmyk = live::decode_cmyk(key, body, beside, to_ink);
            let want = oracle::decode_cmyk(key, body, beside, to_ink);
            assert_eq!(cmyk, plain(want), "{key:?} {body:?} {beside:?}");
        }
        [rgb, cmyk].map(|got| matches!(got, Some((_, _, Ok(_)))))
    }
}

fn beside(random: &mut Random, key: [u8; 4]) -> Option<Vec<u8>> {
    (key == *b"brit" && random.below(4) != 0).then(|| companion(random))
}

// -------------------------------------------------------------- the reader --

#[test]
fn records_read_the_same_whole() {
    let documents = Documents::new();
    let mut random = Random(41101);
    let mut missing = Vec::new();
    for key in KEYS {
        let mut carried = [0; 2];
        for _ in 0..20_000 {
            let beside = beside(&mut random, key);
            documents.same(key, &body(&mut random, key), beside.as_deref());
        }
        for _ in 0..1000 {
            let bytes = body(&mut random, key);
            let beside = beside(&mut random, key);
            let got = documents.judged(key, &bytes, beside.as_deref());
            carried = [0, 1].map(|i| carried[i] + usize::from(got[i]));
        }
        // Each kind is carried often, and declined where the document has no layer of it.
        let rgb = key != *b"grdm";
        let cmyk = ![*b"expA", *b"vibA", *b"blwh"].contains(&key);
        if carried.map(|n| n > 100) != [rgb, cmyk] {
            missing.push((String::from_utf8_lossy(&key).into_owned(), carried));
        }
    }
    assert!(missing.is_empty(), "{missing:?}");
    for key in [*b"clrL", *b"CgEd", *b"xxxx", *b"levL", [0; 4]] {
        assert_eq!(documents.judged(key, &[0; 300], None), [false; 2]);
    }
}

/// Small bodies of a kind, one of them of each form it has.
fn small(random: &mut Random, key: [u8; 4], count: usize) -> Vec<Vec<u8>> {
    let mut bodies: Vec<Vec<u8>> = (0..40).map(|_| body(random, key)).collect();
    bodies.sort_by_key(Vec::len);
    bodies.truncate(count);
    bodies
}

#[test]
fn records_read_the_same_cut_at_every_length() {
    let documents = Documents::new();
    let mut random = Random(41102);
    for key in KEYS {
        let count = if key == *b"curv" { 120 } else { 40 };
        for _ in 0..count {
            let bytes = body(&mut random, key);
            let beside = beside(&mut random, key);
            for end in 0..=bytes.len() {
                documents.same(key, &bytes[..end], beside.as_deref());
            }
            for end in 0..beside.as_ref().map_or(0, Vec::len) {
                documents.same(key, &bytes, beside.as_ref().map(|b| &b[..end]));
            }
        }
    }
}

#[test]
fn records_read_the_same_with_every_byte_at_every_value() {
    let documents = Documents::new();
    let mut random = Random(41103);
    for key in KEYS {
        for mut bytes in small(&mut random, key, 4) {
            for at in 0..bytes.len() {
                let was = bytes[at];
                for v in 0..=255 {
                    bytes[at] = v;
                    documents.same(key, &bytes, None);
                }
                bytes[at] = was;
            }
        }
    }
    for _ in 0..4 {
        let brit = body(&mut random, *b"brit");
        let mut bytes = companion(&mut random);
        for at in 0..bytes.len() {
            let was = bytes[at];
            for v in 0..=255 {
                bytes[at] = v;
                documents.same(*b"brit", &brit, Some(&bytes));
            }
            bytes[at] = was;
        }
    }
}

#[test]
fn records_read_the_same_spoilt() {
    let documents = Documents::new();
    let mut random = Random(41104);
    for key in KEYS {
        for _ in 0..30_000 {
            let mut bytes = body(&mut random, key);
            let mut beside = beside(&mut random, key);
            spoil(&mut random, &mut bytes);
            if let Some(beside) = &mut beside {
                spoil(&mut random, beside);
            }
            documents.same(key, &bytes, beside.as_deref());
        }
    }
}

/// Every word of a `levl`, `hue2`, `mixr`, `selc`, `blnc`, `brit`, `thrs` and `post` record over all its values, which are all there
/// are of them.
#[test]
fn every_word_of_a_fixed_record_reads_the_same() {
    let documents = Documents::new();
    let words =
        |values: &[u16]| -> Vec<u8> { values.iter().flat_map(|v| v.to_be_bytes()).collect() };
    let mut levels = vec![2];
    (0..29).for_each(|_| levels.extend([0, 255, 0, 255, 100]));
    let mut selective = vec![1, 1];
    selective.extend([0; 40]);
    let mut hue = vec![2, 0];
    hue.extend([0; 48]);
    let mut mixer = vec![1, 0];
    mixer.extend([0; 20]);
    let cases: [(&[u8; 4], Vec<u16>, &[usize]); 8] = [
        (b"levl", levels, &[1, 2, 3, 4, 5, 6, 10, 21, 26]),
        (b"hue2", hue, &[2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14]),
        (b"mixr", mixer, &[2, 5, 6, 20]),
        (b"selc", selective, &[6, 41]),
        (b"blnc", vec![0; 10], &[0, 8, 9]),
        (b"brit", vec![0; 4], &[0, 1]),
        (b"thrs", vec![0; 2], &[0]),
        (b"post", vec![0; 2], &[0]),
    ];
    for (key, record, places) in cases {
        for &at in places {
            let mut record = record.clone();
            for v in 0..=65535 {
                record[at] = v;
                documents.same(*key, &words(&record), None);
            }
        }
    }
}

/// A photo filter's colours: every code of each component in each space, and Labs over the whole cube.
#[test]
fn photo_filter_colours_read_the_same() {
    let documents = Documents::new();
    let filter = |space: u16, c: [u16; 4]| -> Vec<u8> {
        let head = [2, space].into_iter().chain(c).flat_map(u16::to_be_bytes);
        head.chain([0, 0, 0, 25, 1, 0, 0, 0]).collect()
    };
    for space in [0, 2, 7] {
        for v in (0..=65535).step_by(3) {
            documents.same(*b"phfl", &filter(space, [v; 4]), None);
        }
    }
    let mut random = Random(41105);
    for _ in 0..60_000 {
        let lab = [
            random.below(10001) as i16,
            random.below(25601) as i16 - 12800,
            random.below(25601) as i16 - 12800,
            0,
        ];
        documents.same(*b"phfl", &filter(7, lab.map(|v| v as u16)), None);
    }
}

/// A block's key and body, and a `brit`'s `CgEd`.
type Block = ([u8; 4], Vec<u8>, Option<Vec<u8>>);

/// The adjustment blocks of every file among the fixtures, in the order they lie, with the `CgEd` that follows a `brit`.
fn fixture_records() -> Vec<Block> {
    let mut folders = vec![std::path::PathBuf::from("tests/fixtures")];
    let mut out: Vec<Block> = Vec::new();
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            let kind = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            if !["psd", "psb", "tif", "tiff"].contains(&kind) {
                continue;
            }
            let bytes = std::fs::read(&path).unwrap();
            for at in 0..bytes.len().saturating_sub(12) {
                // A little-endian TIFF's blocks are turned about.
                let little = &bytes[at..at + 4] == b"MIB8";
                if !little && &bytes[at..at + 4] != b"8BIM" {
                    continue;
                }
                let mut key: [u8; 4] = bytes[at + 4..at + 8].try_into().unwrap();
                let mut length: [u8; 4] = bytes[at + 8..at + 12].try_into().unwrap();
                if little {
                    key.reverse();
                    length.reverse();
                }
                let end = at + 12 + u32::from_be_bytes(length) as usize;
                let Some(found) = bytes.get(at + 12..end) else {
                    continue;
                };
                if key == *b"CgEd" {
                    if let Some(last) = out.last_mut().filter(|last| last.0 == *b"brit") {
                        last.2 = Some(found.to_vec());
                    }
                } else if KEYS.contains(&key) {
                    out.push((key, found.to_vec(), None));
                }
            }
        }
    }
    out
}

#[test]
fn every_fixture_s_record_reads_the_same_whole_cut_and_spoilt() {
    let documents = Documents::new();
    let mut random = Random(41106);
    let mut kinds = std::collections::BTreeSet::new();
    let mut carried = 0;
    for (key, bytes, beside) in fixture_records() {
        let beside = beside.as_deref();
        let got = documents.judged(key, &bytes, beside);
        documents.same(key, &bytes, beside);
        if got.contains(&true) {
            carried += 1;
            kinds.insert(key);
        }
        for end in 0..bytes.len().min(700) {
            documents.same(key, &bytes[..end], beside);
        }
        for _ in 0..200 {
            let mut bytes = bytes.clone();
            spoil(&mut random, &mut bytes);
            documents.same(key, &bytes, beside);
        }
    }
    println!("{carried} fixture records, {} kinds", kinds.len());
    assert!(carried > 50 && kinds.len() > 12, "{carried} {kinds:?}");
}

// -------------------------------------------------------------- the writer --

fn meta(op: &str, params: &Value) -> String {
    json!({"type": "adjust", "op": op, "params": params}).to_string()
}

/// Writes a layer each way, holds the port's record to the oracle's, and reads what was written back; says which were written.
fn written(documents: &Documents, text: &str) -> [bool; 2] {
    let rgb = live::encode(text);
    assert_eq!(rgb, record(oracle::encode(text)), "{text}");
    let cmyk = live::encode_cmyk(text);
    assert_eq!(cmyk, record(oracle::encode_cmyk(text)), "{text}");
    for (key, _, body, _, companion) in [&rgb, &cmyk].into_iter().flatten() {
        assert!(body.len().is_multiple_of(2));
        documents.same(*key, body, companion.as_ref().map(|(_, b)| &b[..]));
    }
    [rgb.is_some(), cmyk.is_some()]
}

#[test]
fn layers_write_the_same_records() {
    let documents = Documents::new();
    let mut random = Random(41107);
    for op in OPS {
        for cmyk in [false, true] {
            let (mut made, mut parsed) = (0, 0);
            for n in 0..10_000 {
                let params = Value::Object(params(&mut random, op, cmyk));
                let text = meta(op, &params);
                made += usize::from(written(&documents, &text)[usize::from(cmyk)]);
                if n < 500 {
                    parsed += usize::from(live::parses(&text));
                }
            }
            let none = ["color_lookup", "sepia", ""].contains(&op)
                || !cmyk && op == "gradient_map"
                || cmyk && ["exposure", "vibrance", "black_and_white"].contains(&op);
            assert_eq!(made > 2500, !none, "{op} {cmyk}: {made}");
            assert!(none || cmyk || parsed > 100, "{op}: {parsed}");
        }
    }
}

/// What a layer's text may be beside its params.
#[test]
fn odd_metas_write_the_same() {
    let documents = Documents::new();
    let texts = [
        "",
        "null",
        "[]",
        "{}",
        r#"{"type":"adjust"}"#,
        r#"{"type":"adjust","op":3}"#,
        r#"{"type":"adjust","op":"invert"}"#,
        r#"{"type":"adjust","op":"invert","params":null}"#,
        r#"{"type":"adjust","op":"invert","params":[]}"#,
        r#"{"type":"fill","op":"invert","params":{}}"#,
        r#"{"op":"invert","params":{}}"#,
        r#"{"op":"levels","params":{"c":{"black":1}}}"#,
        r#"{"type":"adjust","op":"levels","params":{"r":null}}"#,
        r#"{"type":"adjust","op":"levels","params":{"black":0.9,"black":0.1}}"#,
        r#"{"type":"adjust","op":"hue_saturation","params":{"bands":{"reds":{"center":1e308,"inner":-1e308,"falloff":-1e308}}}}"#,
        r#"{"type":"adjust","op":"hue_saturation","params":{"bands":{"blues":{"center":-1e308,"inner":1e308,"falloff":1e308}}}}"#,
    ];
    for text in texts {
        written(&documents, text);
    }
    for op in OPS {
        written(&documents, &format!(r#"{{"type":"adjust","op":"{op}"}}"#));
        written(&documents, &meta(op, &json!({})));
    }
    // A curve longer than its count can say.
    let long: Vec<Value> = (0..65538).map(|i| json!([i % 256, i % 251])).collect();
    for key in ["rgb", "r", "cmyk", "k"] {
        written(&documents, &meta("curves", &json!({ key: long })));
    }
    // A Channel Mixer's hidden rows, each value about its default.
    for row in ["red", "green", "blue", "gray"] {
        for key in ["r", "g", "b", "constant"] {
            for step in -410..=410 {
                let v = f64::from(step) / 200.0;
                for monochrome in [false, true] {
                    let params = json!({"monochrome": monochrome, row: {key: v}});
                    written(&documents, &meta("channel_mixer", &params));
                }
            }
        }
    }
}

// ------------------------------------------------------- what others call too --

#[test]
fn a_levels_stage_is_the_same() {
    let mut random = Random(41108);
    let same = |record: [u16; 5]| {
        let want: serde_json::Map<String, Value> = oracle::levels_stage(record)
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect();
        let want = Value::Object(want).to_string();
        assert_eq!(live::levels_stage(record), want);
    };
    for v in 0..=65535 {
        same([v, v, 0, 255, v]);
        same([0, 255, v, 255, 100]);
        same([0, 255, 0, v, 100]);
    }
    for _ in 0..50_000 {
        same(std::array::from_fn(|_| random.next() as u16));
    }
}

#[test]
fn colours_are_spelt_the_same() {
    let mut random = Random(41109);
    let same = |text: &str| {
        let got = live::parse_color(text);
        assert_eq!(got, readers::parse_color(text), "{text:?}");
        got.is_some()
    };
    for v in 0..=255 {
        for color in [[v, 0, 255], [7, v, 130], [99, 255, v]] {
            let text = live::color_hex(color);
            assert_eq!(text, readers::color_hex(color));
            assert!(same(&text) && same(&text.to_uppercase()));
        }
        // Each byte in the place of a digit.
        for at in 1..7 {
            let mut text = b"#a0B1c2".to_vec();
            text[at] = v;
            if let Ok(text) = std::str::from_utf8(&text) {
                same(text);
            }
        }
    }
    let pool: Vec<char> = "0123456789abcdefABCDEF#+- gG\0é✓😀".chars().collect();
    let mut found = 0;
    for _ in 0..400_000 {
        let length = random.below(12);
        let mut text: String = "#".repeat(usize::from(random.below(9) != 0));
        let digits = if random.below(2) == 0 { 22 } else { pool.len() };
        text.extend((0..length).map(|_| pool[random.below(digits)]));
        found += usize::from(same(&text));
    }
    assert!(found > 20_000);
    same(&"#".repeat(100_000));
}
