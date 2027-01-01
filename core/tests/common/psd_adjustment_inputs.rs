//! Adjustment records and adjustment layers for `blood_psd_adjustments.rs`: bodies of every kind, whole and odd, and params of every op
//! over each one's range, its edges and past them.

use serde_json::{json, Map, Value};

use crate::psd_descriptor_fixture as descriptor;
use crate::random_bits::Random;

/// The kinds a record may name, the last one a CMYK file's alone.
pub const KEYS: [[u8; 4]; 15] = [
    *b"nvrt", *b"thrs", *b"post", *b"levl", *b"curv", *b"blnc", *b"hue2", *b"phfl", *b"expA",
    *b"vibA", *b"blwh", *b"mixr", *b"brit", *b"selc", *b"grdm",
];

/// The ops a layer may have a record for, and three that have none.
pub const OPS: [&str; 18] = [
    "invert",
    "threshold",
    "posterize",
    "levels",
    "curves",
    "color_balance",
    "hue_saturation",
    "photo_filter",
    "exposure",
    "vibrance",
    "black_and_white",
    "channel_mixer",
    "bcs",
    "selective_color",
    "gradient_map",
    "color_lookup",
    "sepia",
    "",
];

const WHEEL: [&str; 6] = ["reds", "yellows", "greens", "cyans", "blues", "magentas"];

fn pick<T: Copy>(random: &mut Random, of: &[T]) -> T {
    of[random.below(of.len())]
}

/// One time in `n`.
fn rare(random: &mut Random, n: usize) -> bool {
    random.below(n) == 0
}

// --------------------------------------------------------------- the bodies --

fn words(values: impl IntoIterator<Item = u16>) -> Vec<u8> {
    values.into_iter().flat_map(u16::to_be_bytes).collect()
}

/// A word in `0..=top`, sometimes the next one past it, and sometimes any.
fn word(random: &mut Random, top: u16) -> u16 {
    match random.below(40) {
        0 => random.next() as u16,
        1 => top.wrapping_add(1),
        2..=5 => top,
        6..=9 => 0,
        _ => random.below(usize::from(top) + 1) as u16,
    }
}

/// The same of a signed word within `limit`.
fn signed(random: &mut Random, limit: i16) -> u16 {
    let v = match random.below(400) {
        0 => random.next() as i16,
        1 => limit + 1,
        2 => -limit - 1,
        3..=30 => limit,
        31..=60 => -limit,
        61..=100 => 0,
        _ => random.below(2 * limit as usize + 1) as i16 - limit,
    };
    v as u16
}

fn version(random: &mut Random, right: u16) -> u16 {
    if rare(random, 30) {
        random.below(6) as u16
    } else {
        right
    }
}

fn levels(random: &mut Random) -> Vec<u8> {
    let mut out = vec![version(random, 2)];
    for _ in 0..29 {
        let floor = random.below(254) as u16;
        let ceil = floor + 1 + random.below(usize::from(255 - floor)) as u16;
        out.extend(match random.below(12) {
            0..=3 => [0, 255, 0, 255, 100],
            4 if rare(random, 3) => std::array::from_fn(|_| random.next() as u16),
            5 if rare(random, 4) => [ceil, floor, 0, 255, 100],
            6 if rare(random, 4) => [floor, ceil, 0, 255, pick(random, &[9, 1000])],
            7 => [0, 255, 0, 255, pick(random, &[10, 99, 101, 999])],
            8 => [0, 255, word(random, 255), word(random, 255), 100],
            _ => {
                let gamma = 10 + random.below(990) as u16;
                [floor, ceil, word(random, 255), word(random, 255), gamma]
            }
        });
    }
    let mut body = words(out);
    if rare(random, 2) {
        body.extend(b"Lvls\0\x03\0\x3E");
    }
    body
}

fn curves(random: &mut Random) -> Vec<u8> {
    let is_map = match random.below(30) {
        0 => random.next() as u8,
        1..=6 => 1,
        _ => 0,
    };
    let mut out = vec![is_map];
    let right = pick(random, &[1, 4]);
    out.extend(version(random, right).to_be_bytes());
    let bits = if rare(random, 30) {
        1 << random.below(32)
    } else {
        random.below(32) as u32 & if rare(random, 2) { 31 } else { 15 }
    };
    out.extend(bits.to_be_bytes());
    for bit in 0..5 {
        if bits & (1 << bit) == 0 {
            continue;
        }
        if is_map == 1 {
            out.extend((0..256).map(|_| random.next() as u8));
            continue;
        }
        let count = match random.below(24) {
            0 => random.below(20),
            1 => 65535,
            2..=6 => 2,
            7 => 16,
            _ => 2 + random.below(15),
        };
        out.extend((count as u16).to_be_bytes());
        let mut points: Vec<[u16; 2]> = (0..count.min(20))
            .map(|_| [word(random, 255), word(random, 255)])
            .collect();
        match random.below(5) {
            // Out of order and repeated, as they fell.
            0 => {}
            1 => points[count.min(20).saturating_sub(1)..].fill([255, 255]),
            2 if count == 2 => points = vec![[0, 0], [255, 255]],
            _ => {
                points.sort_unstable();
                points.dedup();
                while points.len() < count.min(20) {
                    points.push([255, 255]);
                }
            }
        }
        for [input, output] in points {
            out.extend(words([output, input]));
        }
    }
    if rare(random, 2) {
        out.extend(b"\0Crv \0\x04");
    }
    out
}

fn filter(random: &mut Random) -> Vec<u8> {
    let mut out = vec![version(random, 2), pick(random, &[0, 0, 2, 2, 7, 7, 7, 1])];
    let lab = [random.below(10001) as u16, signed(random, 12800)];
    let free = rare(random, 2);
    if free {
        out.extend((0..4).map(|_| word(random, 65535)));
    } else {
        out.extend([lab[0], lab[1], signed(random, 12800), 0]);
    }
    let density = match random.below(8) {
        0 => random.next() as u32,
        1 => 100,
        2 => 101,
        _ => random.below(100) as u32,
    };
    let mut body = words(out);
    body.extend(density.to_be_bytes());
    body.extend([pick(random, &[0, 1, 1, 255]), 0, 0, 0]);
    body
}

fn exposure(random: &mut Random) -> Vec<u8> {
    let mut body = version(random, 1).to_be_bytes().to_vec();
    for (low, high) in [(-20.0, 20.0), (-0.5, 0.5), (0.01, 9.99)] {
        let v: f32 = match random.below(24) {
            0 => pick(random, &crate::random_bits::EDGES),
            1 => f32::from_bits(random.next() as u32),
            2 => low,
            3 => high,
            _ => low + random.unit() * (high - low),
        };
        body.extend(v.to_be_bytes());
    }
    body.extend([0, 0]);
    body
}

/// An item under `key`: nearly always a long's, and else one of another type.
fn long(random: &mut Random, key: &[u8], limit: i32) -> Vec<u8> {
    let v = match random.below(60) {
        0 => return foreign(random, key),
        1 => random.next() as i32,
        2 => limit + 1,
        3..=7 => limit,
        8..=12 => -limit,
        13 => i32::MIN,
        _ => random.below(2 * limit as usize + 1) as i32 - limit,
    };
    descriptor::long(key, v)
}

fn flag(random: &mut Random, key: &[u8]) -> Vec<u8> {
    if rare(random, 40) {
        return foreign(random, key);
    }
    descriptor::boolean(key, pick(random, &[0, 1, 1, 7]))
}

fn double(random: &mut Random) -> f64 {
    match random.below(20) {
        0 => f64::NAN,
        1 => f64::INFINITY,
        2 => f64::NEG_INFINITY,
        3 => f64::from_bits(random.next()),
        4 => -0.5,
        5 => 255.5,
        6 => 1e300,
        7 => random.below(256) as f64 + 0.5,
        8 => random.below(256) as f64 + 0.499_999_999_999_9,
        _ => random.below(256) as f64,
    }
}

/// An item of a type its key does not have, or that no reader reads.
fn foreign(random: &mut Random, key: &[u8]) -> Vec<u8> {
    match random.below(9) {
        0 => descriptor::doub(key, double(random)),
        1 => descriptor::text(key, "Ünits"),
        2 => descriptor::long(key, 5),
        3 => descriptor::boolean(key, 1),
        4 => descriptor::tdta(key, b"abc"),
        5 => descriptor::long_list(key, &[1, 2]),
        6 => descriptor::untf(key, b"#Prc", 4.0),
        7 => descriptor::item(key, b"obj ", &[0, 0, 0, 0]),
        _ => descriptor::objc(key, b"null", &[]),
    }
}

/// A `null` descriptor of `items`, some dropped, doubled or turned about, and others among them.
fn described(random: &mut Random, mut items: Vec<Vec<u8>>) -> Vec<u8> {
    for _ in 0..random.below(3) {
        let at = random.below(items.len());
        match random.below(6) {
            0 if items.len() > 1 => drop(items.remove(at)),
            1 => items.push(items[at].clone()),
            2 => items.swap(0, at),
            3 if rare(random, 4) => items.insert(at, foreign(random, b"Extr")),
            _ => {}
        }
    }
    let version = if rare(random, 40) { 15 } else { 16 };
    let class: &[u8] = if rare(random, 20) { b"other" } else { b"null" };
    descriptor::body(version, class, &items)
}

fn black_and_white(random: &mut Random) -> Vec<u8> {
    let keys: [&[u8]; 6] = [b"Rd  ", b"Yllw", b"Grn ", b"Cyn ", b"Bl  ", b"Mgnt"];
    let mut items: Vec<Vec<u8>> = keys.iter().map(|key| long(random, key, 200)).collect();
    items.push(flag(random, b"useTint"));
    let tint = match random.below(20) {
        0 => foreign(random, b"tintColor"),
        1 => descriptor::objc(b"tintColor", b"CMYC", &[]),
        2 => descriptor::objc(b"tintColor", b"RGBC", &[descriptor::doub(b"Rd  ", 3.0)]),
        3 => {
            let keys: [&[u8]; 3] = [b"Rd  ", b"Grn ", b"Bl  "];
            let items: Vec<_> = keys.iter().map(|key| foreign(random, key)).collect();
            descriptor::objc(b"tintColor", b"RGBC", &items)
        }
        // The keys a style's colour may have instead.
        4 => {
            let keys: [&[u8]; 3] = [b"redFloat", b"greenFloat", b"blueFloat"];
            let items = keys.map(|key| descriptor::doub(key, 0.5));
            descriptor::objc(b"tintColor", b"RGBC", &items)
        }
        _ => descriptor::rgbc(b"tintColor", double(random), double(random), double(random)),
    };
    items.push(tint);
    items.push(descriptor::long(b"bwPresetKind", 1));
    items.push(descriptor::text(b"blackAndWhitePresetFileName", ""));
    described(random, items)
}

/// A `CgEd` body.
pub fn companion(random: &mut Random) -> Vec<u8> {
    let items = vec![
        descriptor::long(b"Vrsn", 1),
        long(random, b"Brgh", 150),
        long(random, b"Cntr", 75),
        descriptor::long(b"means", 127),
        descriptor::boolean(b"Lab ", 0),
        flag(random, b"useLegacy"),
        descriptor::boolean(b"Auto", 0),
    ];
    described(random, items)
}

fn gradient(random: &mut Random) -> Vec<u8> {
    let right = pick(random, &[3, 3, 3, 1]);
    let version = version(random, right);
    let mut out = words([version]);
    out.extend([random.below(2) as u8, pick(random, &[0, 1, 9])]);
    if version == 3 {
        out.extend(pick(random, &[b"Gcls", b"Gcls", b"Gcls", b"Perc"]));
    }
    let units: Vec<u16> = (0..random.below(9)).map(|_| random.next() as u16).collect();
    out.extend((units.len() as u32).to_be_bytes());
    out.extend(words(units));
    let count = match random.below(20) {
        0 => random.below(40),
        1 => 32,
        _ => 2 + random.below(5),
    };
    // Three maps in four have every midpoint at 50.
    let level = !rare(random, 4);
    let midpoint = |random: &mut Random| -> u32 {
        match random.below(30) {
            0 => random.next() as u32,
            1 => 4,
            2 => 96,
            3 => 5,
            4 => 95,
            _ if level => 50,
            _ => 5 + random.below(91) as u32,
        }
    };
    let mut locations: Vec<u32> = (0..count).map(|_| random.below(4097) as u32).collect();
    if !rare(random, 4) {
        locations.sort_unstable();
    }
    if rare(random, 40) {
        locations.fill(4097);
    }
    out.extend((count as u16).to_be_bytes());
    for &location in &locations {
        out.extend(location.to_be_bytes());
        out.extend(midpoint(random).to_be_bytes());
        out.extend(words([if rare(random, 90) { 0 } else { 2 }]));
        out.extend(words((0..4).map(|_| word(random, 65535))));
        out.extend(words([u16::from(rare(random, 90))]));
    }
    let clear = rare(random, 2);
    let (matched, at) = match random.below(8) {
        0 => (false, (0..random.below(5)).map(|i| i as u32 * 7).collect()),
        1 | 2 => (true, vec![0, 4096]),
        _ => (true, locations),
    };
    out.extend((at.len() as u16).to_be_bytes());
    for location in at {
        out.extend(location.to_be_bytes());
        out.extend(midpoint(random).to_be_bytes());
        out.extend(words([if clear && matched || rare(random, 20) {
            word(random, 255)
        } else {
            255
        }]));
    }
    let smooth = match random.below(8) {
        0 => word(random, 4096),
        1 | 2 => 4096,
        3 => random.below(4097) as u16,
        _ => 0,
    };
    out.extend(words([2, smooth, 32, 0, 1, 2, 0]));
    if rare(random, 8) {
        out.truncate(out.len() - 10 - random.below(4));
    }
    out
}

/// A record's body of the kind `key`, most of them such as a file holds.
pub fn body(random: &mut Random, key: [u8; 4]) -> Vec<u8> {
    match &key {
        b"nvrt" => vec![0; random.below(5)],
        b"thrs" => words([word(random, 255), 0]),
        b"post" => words([word(random, 64), 0]),
        b"blnc" => {
            let mut out = words((0..9).map(|_| signed(random, 100)));
            out.extend([random.below(3) as u8, 0]);
            out
        }
        b"levl" => levels(random),
        b"curv" => curves(random),
        b"hue2" => {
            let mut out = vec![version(random, 2), pick(random, &[0, 256, 512])];
            out.extend([0, 1].map(|i| signed(random, 360 - 180 * i)));
            out.extend((0..4).map(|_| signed(random, 100)));
            for _ in 0..6 {
                let b = random.below(360);
                let c = b + random.below(120);
                let (a, d) = (b + 360 - random.below(90), c + random.below(90));
                let any = rare(random, 30);
                out.extend([a, b, c, d].map(|degree| {
                    if any {
                        random.next() as u16
                    } else {
                        (degree % 360) as u16
                    }
                }));
                out.extend([180, 100, 100].map(|limit| signed(random, limit)));
            }
            words(out)
        }
        b"phfl" => filter(random),
        b"expA" => exposure(random),
        b"vibA" => {
            let items = vec![long(random, b"vibrance", 100), long(random, b"Strt", 100)];
            described(random, items)
        }
        b"blwh" => black_and_white(random),
        b"mixr" => {
            let monochrome = pick(random, &[0, 0, 1, 256]);
            let mut out = vec![version(random, 1), monochrome];
            let rgb = rare(random, 2);
            for record in 0..4 {
                let read = if monochrome == 0 { 3 } else { 1 };
                out.extend((0..5).map(|field| {
                    if rgb && (field == 3 || record >= read) && !rare(random, 200) {
                        0
                    } else {
                        signed(random, 200)
                    }
                }));
            }
            words(out)
        }
        b"brit" => words([signed(random, 100), signed(random, 100), 127, 0]),
        b"selc" => {
            let mut out = vec![version(random, 1), pick(random, &[0, 0, 1, 1, 1, 2])];
            out.extend([0; 4]);
            for _ in 0..9 {
                let none = rare(random, 3);
                out.extend((0..4).map(|_| if none { 0 } else { signed(random, 100) }));
            }
            words(out)
        }
        _ => gradient(random),
    }
}

// --------------------------------------------------------------- the params --

/// A number in a range, at its edges, at half a code or a hundredth of it, as JSON's own integers, and rarely past it.
fn number(random: &mut Random, low: f64, high: f64) -> Value {
    let inside = |v: f64| v.clamp(low, high);
    match random.below(300) {
        0 => return json!(pick(random, &[1e308, -1e308, 5e-324, 1e10, -1e10, 300.5])),
        1 => return json!(pick(random, &[u64::MAX, 1 << 53, 9_007_199_254_740_993])),
        2 => return json!(pick(random, &[i64::MIN, -1, -200])),
        3 => return json!(high + 0.004),
        4 => return json!(low - 0.006),
        _ => {}
    }
    match random.below(60) {
        0..=4 => json!(inside(0.0)),
        5..=9 => json!(low),
        10..=14 => json!(high),
        15 => json!(-0.0),
        16..=20 => json!(inside((random.below(256) as f64 + 0.5) / 255.0)),
        21..=27 => json!(inside((random.below(20001) as f64 - 10000.0) / 200.0)),
        28..=34 => json!(inside((random.below(401) as f64 - 200.0) / 100.0)),
        35..=38 => json!(inside(random.below(256) as f64) as i64),
        39..=43 => json!(inside(f64::from(
            (random.below(2001) as f32 - 1000.0) / 1000.0
        ))),
        _ => {
            let unit = (random.next() >> 11) as f64 / (1u64 << 53) as f64;
            json!(low + unit * (high - low))
        }
    }
}

/// A value of a type a key does not have.
fn wrong(random: &mut Random) -> Value {
    match random.below(9) {
        0 => Value::Null,
        1 => json!(true),
        2 => json!("relative"),
        3 => json!([]),
        4 => json!([1, 2, 3, 4]),
        5 => json!({}),
        6 => json!({"c": "x"}),
        7 => json!([[0, 0], [1]]),
        _ => json!(0.25),
    }
}

/// Puts `value` under `key`, now and then another type's, or nothing.
fn put(random: &mut Random, object: &mut Map<String, Value>, key: &str, value: Value) {
    match random.below(300) {
        0 => drop(object.insert(key.into(), wrong(random))),
        1..=40 => {}
        _ => drop(object.insert(key.into(), value)),
    }
}

fn numbers(random: &mut Random, keys: &[&str], low: f64, high: f64) -> Value {
    let mut object = Map::new();
    for key in keys {
        let value = number(random, low, high);
        put(random, &mut object, key, value);
    }
    Value::Object(object)
}

fn color(random: &mut Random) -> Value {
    let bits = random.next();
    json!(match random.below(40) {
        0 => "#aé123".into(),
        1 => "#+1+2+3".into(),
        2 => "red".into(),
        3 => format!("{:06x}", bits & 0xFF_FFFF),
        4 => format!("#{:05x}", bits & 0xF_FFFF),
        5 => String::new(),
        6..=9 => format!("#{:08X}", bits & 0xFFFF_FFFF),
        10..=13 => format!("#{:06X}", bits & 0xFF_FFFF),
        _ => format!("#{:06x}", bits & 0xFF_FFFF),
    })
}

fn stage(random: &mut Random) -> Map<String, Value> {
    let mut object = Map::new();
    let (black, white) = (number(random, 0.0, 0.5), number(random, 0.5, 1.0));
    let values = [
        ("black", black),
        ("white", white),
        ("gamma", number(random, 0.1, 9.99)),
        ("output_black", number(random, 0.0, 1.0)),
        ("output_white", number(random, 0.0, 1.0)),
    ];
    for (key, value) in values {
        put(random, &mut object, key, value);
    }
    object
}

fn points(random: &mut Random) -> Value {
    let count = match random.below(60) {
        0 => 0,
        1 => 1,
        2 => 17,
        3 if rare(random, 20) => 65536 + random.below(4),
        _ => 2 + random.below(15),
    };
    let mut list: Vec<Value> = (0..count)
        .map(|_| {
            let input = number(random, 0.0, 255.0);
            match random.below(400) {
                0 => wrong(random),
                1 => json!([input]),
                2 => json!([input, 1, 2]),
                _ => json!([input, number(random, 0.0, 255.0)]),
            }
        })
        .collect();
    if !rare(random, 4) {
        list.sort_by(|a, b| {
            let key = |v: &Value| v[0].as_f64().unwrap_or(0.0);
            key(a).total_cmp(&key(b))
        });
    }
    Value::Array(list)
}

fn map(random: &mut Random) -> Value {
    let count = if rare(random, 20) { 255 } else { 256 };
    let odd = rare(random, 12);
    let list: Vec<Value> = (0..count)
        .map(|_| match random.below(200) {
            0 if odd => json!(0.5),
            1 if odd => json!(256),
            2 if odd => json!(-1),
            3 if odd => Value::Null,
            4 => json!(7.0),
            5 => json!(-0.0),
            _ => json!(random.below(256)),
        })
        .collect();
    Value::Array(list)
}

fn gradient_params(random: &mut Random) -> Value {
    let count = match random.below(30) {
        0 => random.below(40),
        1 => 32,
        _ => 2 + random.below(6),
    };
    let clear = rare(random, 2);
    let stops: Vec<Value> = (0..count)
        .map(|_| {
            let mut stop = Map::new();
            let position = number(random, 0.0, 1.0);
            put(random, &mut stop, "position", position);
            let mut ink: Vec<Value> = (0..4).map(|_| number(random, 0.0, 1.0)).collect();
            if rare(random, 200) {
                ink.pop();
            }
            if !rare(random, 200) {
                stop.insert("ink".into(), Value::Array(ink));
            }
            if clear {
                let opacity = number(random, 0.0, 1.0);
                put(random, &mut stop, "opacity", opacity);
            }
            for key in ["midpoint", "opacity_midpoint"] {
                if rare(random, 2) {
                    let midpoint = number(random, 0.05, 0.95);
                    put(random, &mut stop, key, midpoint);
                }
            }
            Value::Object(stop)
        })
        .collect();
    let mut gradient = Map::new();
    put(random, &mut gradient, "stops", Value::Array(stops));
    let reverse = json!(rare(random, 2));
    put(random, &mut gradient, "reverse", reverse);
    if rare(random, 2) {
        let smoothness = number(random, 0.0, 1.0);
        put(random, &mut gradient, "smoothness", smoothness);
    }
    Value::Object(gradient)
}

/// An op's params, the CMYK schema's or the RGB one's: most of them whole, and nearly all of them such as the op's parser takes.
pub fn params(random: &mut Random, op: &str, cmyk: bool) -> Map<String, Value> {
    let mut out = Map::new();
    let pairs: Vec<(&str, Value)> = match op {
        "threshold" => vec![("level", number(random, 0.0, 1.0))],
        "posterize" => {
            let levels = match random.below(4) {
                0 => number(random, 2.0, 64.0),
                _ => json!(2 + random.below(63)),
            };
            vec![("levels", levels)]
        }
        "levels" => {
            out = stage(random);
            let channels: &[&str] = if cmyk {
                &["c", "m", "y", "k"]
            } else {
                &["r", "g", "b"]
            };
            let stages = channels
                .iter()
                .map(|key| (*key, Value::Object(stage(random))));
            stages.collect()
        }
        "curves" => {
            let (keys, mapped): (&[&str], bool) = match (cmyk, random.below(4)) {
                (true, _) => (&["cmyk", "c", "m", "y", "k"], false),
                (false, 0) => (&["rgb_map", "r_map", "g_map", "b_map"], true),
                (false, _) => (&["rgb", "r", "g", "b"], false),
            };
            let mut pairs = Vec::new();
            for key in keys {
                if !rare(random, 3) {
                    let curve = if mapped { map(random) } else { points(random) };
                    pairs.push((*key, curve));
                }
            }
            pairs
        }
        "color_balance" => {
            let keys = ["cyan_red", "magenta_green", "yellow_blue"];
            let tone = |random: &mut Random| numbers(random, &keys, -1.0, 1.0);
            vec![
                ("shadows", tone(random)),
                ("midtones", tone(random)),
                ("highlights", tone(random)),
                ("preserve_luminosity", json!(rare(random, 2))),
            ]
        }
        "hue_saturation" => {
            let mut bands = Map::new();
            for name in WHEEL {
                let mut band = Map::new();
                for (key, low, high) in [
                    ("hue", -180.0, 180.0),
                    ("saturation", -1.0, 1.0),
                    ("lightness", -1.0, 1.0),
                    ("center", 0.0, 360.0),
                    ("inner", 0.0, 180.0),
                    ("falloff", 0.0, 180.0),
                ] {
                    let value = number(random, low, high);
                    put(random, &mut band, key, value);
                }
                put(random, &mut bands, name, Value::Object(band));
            }
            vec![
                ("hue", number(random, -180.0, 180.0)),
                ("saturation", number(random, -1.0, 1.0)),
                ("lightness", number(random, -1.0, 1.0)),
                ("bands", Value::Object(bands)),
                ("colorize", json!(rare(random, 2))),
                ("colorize_hue", number(random, 0.0, 360.0)),
                ("colorize_saturation", number(random, 0.0, 1.0)),
                ("colorize_lightness", number(random, -1.0, 1.0)),
            ]
        }
        "photo_filter" => {
            let ink: Vec<Value> = (0..4).map(|_| number(random, 0.0, 1.0)).collect();
            vec![
                if cmyk {
                    ("ink", json!(ink))
                } else {
                    ("color", color(random))
                },
                ("density", number(random, 0.01, 1.0)),
                ("preserve_luminosity", json!(rare(random, 2))),
            ]
        }
        "exposure" => vec![
            ("exposure", number(random, -20.0, 20.0)),
            ("offset", number(random, -0.5, 0.5)),
            ("gamma", number(random, 0.01, 9.99)),
        ],
        "vibrance" => vec![
            ("vibrance", number(random, -1.0, 1.0)),
            ("saturation", number(random, -1.0, 1.0)),
        ],
        "black_and_white" => {
            let mut pairs: Vec<(&str, Value)> = WHEEL
                .iter()
                .map(|key| (*key, number(random, -2.0, 3.0)))
                .collect();
            pairs.push(("tint", json!(rare(random, 2))));
            pairs.push(("tint_color", color(random)));
            pairs
        }
        "channel_mixer" => {
            let (rows, keys): (&[&str], &[&str]) = if cmyk {
                (
                    &["cyan", "magenta", "yellow", "black", "gray"],
                    &["c", "m", "y", "k", "constant"],
                )
            } else {
                (
                    &["red", "green", "blue", "gray"],
                    &["r", "g", "b", "constant"],
                )
            };
            let mut pairs: Vec<(&str, Value)> = Vec::new();
            for row in rows {
                if !rare(random, 3) {
                    // Inside the range but rarely: one number past it is the end of the record.
                    let mut values = numbers(random, keys, -2.0, 2.0);
                    for value in values.as_object_mut().into_iter().flatten() {
                        let wide = value.1.as_f64().is_some_and(|v| v.abs() > 2.0);
                        if wide && !rare(random, 20) {
                            *value.1 = json!(0.125);
                        }
                    }
                    pairs.push((row, values));
                }
            }
            pairs.push(("monochrome", json!(rare(random, 2))));
            pairs
        }
        "bcs" => {
            let saturation = if rare(random, 8) {
                number(random, -1.0, 1.0)
            } else {
                json!(0)
            };
            vec![
                ("brightness", number(random, -1.0, 1.0)),
                ("contrast", number(random, -1.0, 1.0)),
                ("saturation", saturation),
                ("legacy", json!(rare(random, 2))),
            ]
        }
        "selective_color" => {
            let bands = [
                "reds", "yellows", "greens", "cyans", "blues", "magentas", "whites", "neutrals",
                "blacks",
            ];
            let mut pairs: Vec<(&str, Value)> = bands
                .iter()
                .map(|band| (*band, numbers(random, &["c", "m", "y", "k"], -1.0, 1.0)))
                .collect();
            let method = if rare(random, 30) {
                "other"
            } else if rare(random, 2) {
                "relative"
            } else {
                "absolute"
            };
            pairs.push(("method", json!(method)));
            pairs
        }
        "gradient_map" => {
            let mut pairs = vec![
                ("gradient", gradient_params(random)),
                ("dither", json!(rare(random, 2))),
            ];
            if !rare(random, 3) {
                let method = if rare(random, 9) { "linear" } else { "classic" };
                pairs.push(("method", json!(method)));
            }
            pairs
        }
        _ => vec![],
    };
    for (key, value) in pairs {
        put(random, &mut out, key, value);
    }
    if rare(random, 30) {
        out.insert("unread ✓".into(), json!({"deep": [[[wrong(random)]], "é"]}));
    }
    out
}
