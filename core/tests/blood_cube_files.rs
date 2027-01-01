//! The `.cube` parser, the stored table, its lookup and base64 (`blood/cube_file.blood`, `blood/adjust_lut.blood`, `blood/base64.blood`) against the Rust they
//! replaced: a field's number over every spelling, files whole, cut at every length and spoilt, and every sample as bits.

use std::io::Write;

use doctored_core::blood::probe_small_files as live;
use serde_json::{Map, Value};

use crate::adjust_lut_oracle as old;
use crate::random_bits::{bits, Random};

// --------------------------------------------------------------- a number --

/// The decimal digits of `mantissa * 2^exponent`, whole.
fn exact(mantissa: u64, exponent: i32) -> String {
    // Little-endian decimal digits, times 2 for each positive power, times 5 for each negative one, whose point then moves.
    let mut digits: Vec<u8> = mantissa
        .to_string()
        .bytes()
        .rev()
        .map(|d| d - b'0')
        .collect();
    let times = if exponent < 0 { 5 } else { 2 };
    for _ in 0..exponent.unsigned_abs() {
        let mut carry = 0;
        for d in &mut digits {
            let n = *d * times + carry;
            (*d, carry) = (n % 10, n / 10);
        }
        if carry > 0 {
            digits.push(carry);
        }
    }
    let places = if exponent < 0 {
        exponent.unsigned_abs() as usize
    } else {
        0
    };
    while digits.len() <= places {
        digits.push(0);
    }
    let mut text: String = digits.iter().rev().map(|d| (b'0' + d) as char).collect();
    if places > 0 {
        text.insert(text.len() - places, '.');
    }
    text
}

fn same_number(text: &str) {
    let want = text.parse::<f64>().ok().map(f64::to_bits);
    let got = live::cube_number(text.as_bytes()).map(f64::to_bits);
    let nan = |v: Option<u64>| v.is_some_and(|v| f64::from_bits(v).is_nan());
    assert!(
        got == want || (nan(got) && nan(want)),
        "{text}: {got:x?} for {want:x?}"
    );
}

/// A number the way a person or a program may spell it, and nearly one.
fn spelling(r: &mut Random) -> String {
    let v = match r.below(5) {
        0 => f64::from_bits(r.next()),
        1 => f64::from(f32::from_bits(r.next() as u32)),
        2 => f64::from(r.unit()),
        3 => f64::from_bits(r.next() >> 12 >> r.below(52)),
        _ => (r.next() >> r.below(64)) as f64,
    };
    match r.below(10) {
        0 => format!("{v:?}"),
        1 => format!("{v}"),
        2 => format!("{v:e}"),
        3 => format!("{v:+.*}", r.below(30)),
        4 => format!("{v:.*E}", r.below(40)),
        5 => format!(
            "{}{}",
            ["", "+", "-", "00"][r.below(4)],
            r.next() >> r.below(60)
        ),
        6 => {
            let (a, b) = (r.next() >> r.below(64), r.next() >> r.below(64));
            format!(
                "{a}.{b}{}",
                ["", "e7", "E-7", "e+300", "e-320", "e"][r.below(6)]
            )
        }
        7 => {
            let digits = 1 + r.below(60);
            let text: String = (0..digits)
                .map(|_| (b'0' + r.below(10) as u8) as char)
                .collect();
            let at = r.below(digits + 1);
            format!(
                "{}.{}e{}",
                &text[..at],
                &text[at..],
                r.below(700) as i32 - 350
            )
        }
        8 => {
            let word = [
                "inf", "infinity", "nan", "INF", "NaN", "Infinity", "infinit", "in", "nano",
            ];
            format!(
                "{}{}",
                ["", "+", "-", "--"][r.below(4)],
                word[r.below(word.len())]
            )
        }
        _ => {
            const ALPHABET: &[u8] = b"0123456789012345678900000..eE+--_xinfa ,";
            (0..r.below(24))
                .map(|_| ALPHABET[r.below(ALPHABET.len())] as char)
                .collect()
        }
    }
}

#[test]
fn a_field_is_the_number_rust_reads() {
    for text in [
        "", "+", "-", ".", "+.", "-.", "e", "e5", ".e5", "1e", "1e+", "1e-", "1.", ".1", "+.5", "-5.", "1_000", "0x10", "1e5.0", "١", "1 ", " 1",
        "1e400", "-1e400", "1e-400", "0e999999999999999999999", "1e99999999999999999999", "1e-99999999999999999999", "00000000000000000000001", "-0", "-0.0e-9",
        "4.9406564584124654e-324", "2.4703282292062327e-324", "2.4703282292062328e-324", "2.2250738585072011e-308", "2.2250738585072014e-308",
        "1.7976931348623157e308", "1.7976931348623158e308", "1.7976931348623159e308", "179769313486231580793728971405303415079934132710037826936173778980444968292764750946649017977587207096330286416692887910946555547851940402630657488671505820681908902000708383676273854845817711531764475730270069855571366959622842914819860834936475292719074168444365510704342711559699508093042880",
        "9007199254740993", "9007199254740993.0", "9007199254740992.99999999999999999999999999999999999999", "9007199254740993.00000000000000000000000000000000000001",
    ] {
        same_number(text);
    }
    let mut r = Random(417);
    // Where two numbers meet, and a digit to either side of it.
    for _ in 0..3_000 {
        let v = match r.below(3) {
            0 => r.next() >> 12 >> r.below(52),
            1 => (1000 + r.below(46) as u64) << 52 | r.next() >> 12,
            _ => r.next() & 0x7FEF_FFFF_FFFF_FFFF,
        };
        let (exponent, mantissa) = ((v >> 52) as i32, v & 0xF_FFFF_FFFF_FFFF);
        let (mantissa, exponent) = if exponent == 0 {
            (mantissa, -1074)
        } else {
            (mantissa | 1 << 52, exponent - 1075)
        };
        let half = exact(2 * mantissa + 1, exponent - 1);
        same_number(&half);
        let point = if half.contains('.') { "" } else { "." };
        same_number(&format!("{half}{point}{}1", "0".repeat(r.below(900))));
        let below = half.trim_end_matches('0');
        if let Some(last) = below.bytes().last().filter(u8::is_ascii_digit) {
            let (head, zeros) = (&below[..below.len() - 1], &half[below.len()..]);
            let tail = if half.contains('.') {
                format!("{}9999", (last - 1) as char)
            } else {
                format!("{}{}", (last - 1) as char, zeros.replace('0', "9"))
            };
            same_number(&format!("{head}{tail}"));
        }
        // And as a mantissa and an exponent.
        let digits: String = half.chars().filter(char::is_ascii_digit).collect();
        let digits = digits.trim_start_matches('0');
        let scale = half.len() - half.find('.').map_or(half.len(), |at| at + 1);
        same_number(&format!("{digits}e-{scale}"));
    }
    let rounds = std::env::var("DR_NUMBER_ROUNDS").map_or(2_000_000, |v| v.parse().unwrap());
    for _ in 0..rounds {
        same_number(&spelling(&mut r));
    }
}

// ---------------------------------------------------------------- a file --

fn same_file(text: &str) -> bool {
    let want = old::cube_params(text);
    let got = live::cube(text);
    assert_eq!(got, want, "{:?}", &text[..text.len().min(600)]);
    got.is_ok()
}

/// A row of numbers.
fn row(r: &mut Random) -> String {
    let n: [f32; 3] = [r.unit(), r.unit() * 3.0 - 1.0, r.unit() * 1e-3];
    format!("{} {} {}", n[0], n[1], n[2])
}

/// A whole file with every construct.
fn cube(r: &mut Random) -> String {
    let end = ["\n", "\r\n", "  \n", "\t# note\n", "#\n"][r.below(5)];
    let space = [" ", "\t", "  ", "\u{a0}", " \u{2003} ", "\u{b}"][r.below(6)];
    let mut out = String::from(["", "\u{feff}", "# made\n", "\n\n"][r.below(4)]);
    if r.below(2) == 0 {
        let titles = [
            "\"Look\"",
            "Look",
            "\"",
            "\"\"",
            "",
            "\"a \u{1F3A8} b\" ",
            "\"open",
            "close\"",
            "\"x\" \"y\"",
        ];
        out += &format!("TITLE{space}{}{end}", titles[r.below(titles.len())]);
    }
    let cube = r.below(3) > 0;
    let n = 2 + r.below(2);
    let before = r.below(2) == 0;
    let size = format!(
        "LUT_{}D_SIZE{space}{n}{}{end}",
        if cube { 3 } else { 1 },
        ["", ".0", " 9"][r.below(3)]
    );
    if before {
        out += &size;
    }
    match r.below(5) {
        0 => out += &format!("DOMAIN_MIN{space}-0.1 0{space}0{end}DOMAIN_MAX 1.5 2 1e3{end}"),
        1 => {
            out += &format!(
                "LUT_{}D_INPUT_RANGE{space}-1.25 7.0000004{end}",
                1 + 2 * r.below(2)
            )
        }
        2 => {
            out += &format!(
                "DOMAIN_MAX 1 1 {}{end}",
                ["0", "3.4e38", "3.5e38", "1e303", "0.0000004", "-1"][r.below(6)]
            )
        }
        3 => {
            out += &format!(
                "DOMAIN_MIN {} 0 0{end}",
                ["-3.5e38", "-1.8e303", "-1e-7", "0.9999999"][r.below(4)]
            )
        }
        _ => {}
    }
    if !before {
        out += &size;
    }
    let rows = if cube { n * n * n } else { n };
    for _ in 0..rows + [0, 0, 0, 1][r.below(4)] {
        out += &format!("{}{end}", row(r).replace(' ', space));
    }
    if r.below(3) == 0 {
        out.truncate(out.trim_end().len());
    }
    out
}

#[test]
fn a_file_reads_as_it_did() {
    let mut r = Random(4171);
    let mut read = 0;
    for _ in 0..20_000 {
        read += usize::from(same_file(&cube(&mut r)));
    }
    assert!(read > 5_000, "{read}");
    for _ in 0..60 {
        let text = cube(&mut r);
        for at in (0..=text.len()).filter(|&at| text.is_char_boundary(at)) {
            same_file(&text[..at]);
        }
    }
    const WORDS: [&str; 26] = [
        "LUT_1D_SIZE",
        "LUT_3D_SIZE",
        "TITLE",
        "DOMAIN_MIN",
        "DOMAIN_MAX",
        "LUT_3D_INPUT_RANGE",
        "nan",
        "inf",
        "1e39",
        "-",
        "#",
        "\n",
        "\r",
        " ",
        "\"",
        "0",
        "1",
        "65536",
        "65537",
        "64",
        "65",
        "2.5",
        "-2",
        "1e99",
        "\u{feff}",
        "\u{85}",
    ];
    for _ in 0..200_000 {
        let mut text: Vec<char> = cube(&mut r).chars().collect();
        for _ in 0..1 + r.below(3) {
            let at = r.below(text.len() + 1);
            match r.below(4) {
                0 if at < text.len() => text[at] = char::from(r.below(127) as u8),
                1 => {
                    let word = WORDS[r.below(WORDS.len())].chars();
                    text.splice(at..at, word);
                }
                2 => {
                    let to = (at + r.below(12)).min(text.len());
                    text.drain(at..to);
                }
                _ => {
                    let word = WORDS[r.below(WORDS.len())].chars();
                    let to = (at + r.below(6)).min(text.len());
                    text.splice(at..to, word);
                }
            }
        }
        same_file(&text.into_iter().collect::<String>());
    }
    // A title of more characters than are kept, by one and not, each of any width.
    for c in ["a", "é", "€", "\u{1F3A8}"] {
        for n in [127, 128, 129, 400] {
            same_file(&format!(
                "TITLE \"{}\"\nLUT_1D_SIZE 2\n0 0 0\n1 1 1\n",
                c.repeat(n)
            ));
        }
    }
}

#[test]
fn every_size_is_kept_resampled_or_refused() {
    let mut r = Random(4172);
    let mut file = |head: &str, n: usize, rows: usize| {
        let mut text = format!("{head} {n}\n");
        for _ in 0..rows {
            text += &row(&mut r);
            text.push('\n');
        }
        same_file(&text)
    };
    for n in [2, 3, 17, 32, 33, 34, 40, 63, 64] {
        assert!(file("LUT_3D_SIZE", n, n * n * n), "{n}");
        assert!(!file("LUT_3D_SIZE", n, n * n * n - 1), "{n}");
    }
    for n in [2, 3, 1023, 1024, 1025, 4096, 65535, 65536] {
        assert!(file("LUT_1D_SIZE", n, n), "{n}");
        assert!(!file("LUT_1D_SIZE", n, n + 1), "{n}");
    }
    for (head, n) in [
        ("LUT_3D_SIZE", 65),
        ("LUT_1D_SIZE", 65537),
        ("LUT_3D_SIZE", 1),
        ("LUT_1D_SIZE", 0),
    ] {
        assert!(!file(head, n, 1));
    }
}

#[test]
fn a_file_on_disk_answers_as_it_did() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path().join("look.cube");
    let path = at.to_str().unwrap();
    let missing = live::cube_file(path);
    assert_eq!(missing, old::parse_cube_file(path));
    assert!(missing.unwrap_err().starts_with("failed to read "));
    let mut r = Random(4173);
    for _ in 0..200 {
        let mut bytes = cube(&mut r).into_bytes();
        if r.below(2) == 0 {
            let place = r.below(bytes.len());
            bytes[place] = r.next() as u8;
        }
        std::fs::write(&at, &bytes).unwrap();
        assert_eq!(
            live::cube_file(path),
            old::parse_cube_file(path),
            "{bytes:?}"
        );
    }
    let most = 64 * 1024 * 1024;
    let mut file = std::fs::File::create(&at).unwrap();
    file.write_all(b"LUT_1D_SIZE 2\n").unwrap();
    for length in [most + 1, most] {
        file.set_len(length).unwrap();
        let got = live::cube_file(path);
        assert!(
            got == old::parse_cube_file(path) && got.is_err(),
            "{length}"
        );
    }
}

// ---------------------------------------------------------- the stored form --

#[test]
fn base64_is_the_same_both_ways() {
    let mut r = Random(4174);
    for len in (0..=100).chain([4095, 4096, 4097, 431_244]) {
        let bytes: Vec<u8> = (0..len).map(|_| r.next() as u8).collect();
        let (text, want) = (live::base64_encode(&bytes), old::base64_encode(&bytes));
        assert_eq!((&text, text.capacity()), (&want, want.capacity()));
        assert_eq!(live::base64_decode(&text).as_ref(), Some(&bytes));
    }
    let mut read = 0;
    for _ in 0..300_000 {
        let bytes: Vec<u8> = (0..r.below(12)).map(|_| r.next() as u8).collect();
        let mut text: Vec<char> = live::base64_encode(&bytes).chars().collect();
        for _ in 0..r.below(4) {
            let at = r.below(text.len() + 1);
            let c = b"= \n\t\r\x0b\x0cAZaz09+/-_=="[r.below(19)] as char;
            match r.below(3) {
                0 => text.insert(at, c),
                1 if at < text.len() => text[at] = if r.below(9) == 0 { 'é' } else { c },
                _ if at < text.len() => drop(text.remove(at)),
                _ => {}
            }
        }
        let text: String = text.into_iter().collect();
        let (got, want) = (live::base64_decode(&text), old::base64_decode(&text));
        let room = |v: &Option<Vec<u8>>| v.as_ref().map(Vec::capacity);
        assert_eq!((&got, room(&got)), (&want, room(&want)), "{text:?}");
        read += usize::from(got.is_some());
    }
    assert!(read > 30_000, "{read}");
}

/// A table's params, now and then ones a layer may not have.
fn params(r: &mut Random) -> Map<String, Value> {
    let cube = r.below(2) == 0;
    let n = if cube { 2 + r.below(4) } else { 2 + r.below(9) };
    let entries = 3 * if cube { n * n * n } else { n };
    let scale = [1.0, 1.0, 4.0, 1e38, 1e-3][r.below(5)];
    let mut table: Vec<f32> = (0..entries)
        .map(|_| (r.unit() * 1.5 - 0.25) * scale)
        .collect();
    if r.below(4) == 0 {
        let at = r.below(entries);
        table[at] = crate::random_bits::EDGES[r.below(31)];
    }
    if !cube && n == 2 && r.below(2) == 0 {
        table = vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
    }
    let bytes: Vec<u8> = table.iter().flat_map(|v| v.to_le_bytes()).collect();
    let mut out = Map::new();
    out.insert("kind".into(), if cube { "3d" } else { "1d" }.into());
    out.insert("size".into(), (n + usize::from(r.below(20) == 0)).into());
    let mut text = old::base64_encode(&bytes);
    if r.below(20) == 0 {
        text.truncate(text.len() - 1 - r.below(5));
    }
    out.insert("table".into(), text.into());
    if r.below(2) == 0 {
        out.insert("strength".into(), [0.0, 0.25, 0.7, 1.0][r.below(4)].into());
    }
    if r.below(2) == 0 {
        let low = (0..3)
            .map(|_| f64::from(r.unit()) - 0.5)
            .collect::<Vec<_>>();
        let high = low
            .iter()
            .map(|v| v + [0.0, 1e-30, 0.75, 1.0, 3e38][r.below(5).max(r.below(5))]);
        out.insert("domain_max".into(), high.collect::<Vec<_>>().into());
        out.insert("domain_min".into(), low.into());
    }
    out
}

#[test]
fn a_look_up_is_the_same_bits() {
    let mut r = Random(4175);
    let (mut read, mut refused) = (0, 0);
    for _ in 0..20_000 {
        let params = params(&mut r);
        let (got, want) = (live::Lut::parse(&params), old::CubeLut::parse(&params));
        assert_eq!(got.is_some(), want.is_some(), "{params:?}");
        let (Some(got), Some(want)) = (got, want) else {
            continue;
        };
        read += 1;
        refused += usize::from(got.precision().is_err());
        assert_eq!(got.precision(), want.validate_precision());
        assert_eq!(got.is_identity(), want.is_identity());
        for _ in 0..40 {
            let mut rgb = r.components::<3>();
            if r.below(3) == 0 {
                rgb[1] = rgb[0];
            }
            assert_eq!(
                bits(got.apply(rgb)),
                bits(want.apply(rgb)),
                "{params:?} {rgb:?}"
            );
        }
    }
    assert!(read > 10_000 && refused > 300, "{read} {refused}");
}

#[test]
fn a_built_tables_params_are_the_same_text() {
    let mut r = Random(4176);
    for (title, size) in [("", 2), ("A look", 9), (&*"é".repeat(200), 33)] {
        let table: Vec<f32> = (0..3 * size * size * size)
            .map(|_| r.unit() * 2.0 - 0.5)
            .collect();
        assert_eq!(
            Ok(live::lookup_params(title, size, 64, &table)),
            old::lookup_params_json(title, size, 64, &table)
        );
    }
}
