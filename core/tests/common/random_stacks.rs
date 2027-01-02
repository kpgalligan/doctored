//! Random byte documents for the compositor's tests: every layer kind in every place, built through the C functions the app calls. A seed is a document,
//! the same one in any build.

use std::ffi::{CStr, CString};
use std::ptr;

use doctored_core::doc::DrDocument;
use doctored_core::ffi::*;
use doctored_core::ffi_doc::*;
use doctored_core::ffi_evaluation::dr_doc_set_evaluation;
use doctored_core::ffi_group::dr_doc_group_layers;
use doctored_core::ffi_mask::{dr_doc_set_mask, dr_doc_set_mask_properties};
use doctored_core::ffi_style::{dr_doc_set_global_light, dr_doc_set_layer_style};
use doctored_core::DrImage;

/// What a document may hold beside plain layers.
pub const MASKS: u32 = 1;
pub const ADJUSTMENTS: u32 = 2;
pub const STYLES: u32 = 4;
pub const GROUPS: u32 = 8;
pub const LINEAR: u32 = 16;
/// Canvases over a tile's edge.
pub const LARGE: u32 = 32;

/// A style may be a knockout.
pub const KNOCKOUTS: u32 = 64;
/// Most entries have a style, of more effects, the kinds that repeat repeated, and more often a knockout or interior effects as a group.
pub const HEAVY: u32 = 128;

/// Xorshift64*.
pub struct Draw(pub u64);

impl Draw {
    pub fn n(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 16
    }
    pub fn to(&mut self, n: u64) -> u64 {
        self.n() % n
    }
    /// True `pct` times in a hundred.
    pub fn p(&mut self, pct: u64) -> bool {
        self.to(100) < pct
    }
    pub fn f(&mut self) -> f64 {
        self.to(1 << 30) as f64 / (1u64 << 30) as f64
    }
    /// From `a` to `b`, to three places.
    pub fn r(&mut self, a: f64, b: f64) -> f64 {
        let v = a + (b - a) * self.f();
        (v * 1000.0).round() / 1000.0
    }
}

fn pixels(r: &mut Draw, w: u32, h: u32) -> Vec<u8> {
    let style = r.to(6);
    let flat = [
        r.n() as u8,
        r.n() as u8,
        r.n() as u8,
        [0, 1, 127, 254, 255][r.to(5) as usize],
    ];
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let v = r.n();
            let a = match style {
                0 => 255,
                1 => (v >> 24) as u8,
                2 => {
                    if (x / 7 + y / 5) % 2 == 0 {
                        255
                    } else {
                        0
                    }
                }
                3 => ((x * 9 + y * 5) % 256) as u8,
                4 => [0, 255, 1, 128][(v >> 30) as usize % 4],
                _ => 0,
            };
            if style == 5 {
                out.extend_from_slice(&flat)
            } else {
                out.extend_from_slice(&[v as u8, (v >> 8) as u8, (v >> 16) as u8, a])
            }
        }
    }
    out
}
fn coverage(r: &mut Draw, w: u32, h: u32) -> Vec<u8> {
    let s = r.to(6);
    (0..w * h)
        .map(|i| match s {
            0 => 255,
            1 => 0,
            2 => r.n() as u8,
            3 => (i * 7) as u8,
            4 => [0, 255][(i / 5 % 2) as usize],
            _ => [0, 1, 254, 255][r.to(4) as usize],
        })
        .collect()
}
fn hex(r: &mut Draw) -> String {
    format!("\"#{:06x}\"", r.to(1 << 24))
}
const MODES: [&str; 27] = [
    "normal",
    "dissolve",
    "darken",
    "multiply",
    "color_burn",
    "linear_burn",
    "darker_color",
    "lighten",
    "screen",
    "color_dodge",
    "linear_dodge",
    "lighter_color",
    "overlay",
    "soft_light",
    "hard_light",
    "vivid_light",
    "linear_light",
    "pin_light",
    "hard_mix",
    "difference",
    "exclusion",
    "subtract",
    "divide",
    "hue",
    "saturation",
    "color",
    "luminosity",
];
fn mode(r: &mut Draw) -> &'static str {
    MODES[r.to(27) as usize]
}
fn gradient(r: &mut Draw, style: bool) -> String {
    let n = 2 + r.to(3);
    let mut at: Vec<f64> = (0..n).map(|_| r.r(0.0, 1.0)).collect();
    at.sort_by(f64::total_cmp);
    if r.p(60) {
        at[0] = 0.0;
        at[n as usize - 1] = 1.0;
    }
    let stops: Vec<String> = at
        .iter()
        .map(|a| {
            format!(
                "{{\"position\":{a},\"color\":{},\"opacity\":{}}}",
                hex(r),
                if r.p(60) { 1.0 } else { r.r(0.0, 1.0) }
            )
        })
        .collect();
    let more = if style {
        format!(
            ",\"style\":\"{}\",\"angle\":{},\"scale\":{},\"align_with_layer\":{},\"dither\":{}",
            ["linear", "radial", "angle", "reflected", "diamond"][r.to(5) as usize],
            r.r(-180.0, 180.0),
            r.r(0.1, 1.5),
            r.p(50),
            r.p(30)
        )
    } else {
        String::new()
    };
    format!(
        "{{\"stops\":[{}],\"reverse\":{}{more}}}",
        stops.join(","),
        r.p(30)
    )
}
fn b64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    b.chunks(3)
        .map(|c| {
            let v = (c[0] as u32) << 16
                | (*c.get(1).unwrap_or(&0) as u32) << 8
                | *c.get(2).unwrap_or(&0) as u32;
            (0..4)
                .map(|i| {
                    if i <= c.len() {
                        T[(v >> (18 - 6 * i) & 63) as usize] as char
                    } else {
                        '='
                    }
                })
                .collect::<String>()
        })
        .collect()
}
/// How many adjustments [`op`] knows.
pub const OPS: usize = 25;

/// A description of adjustment `which`, its parameters drawn.
pub fn op(r: &mut Draw, which: usize) -> String {
    let s = |r: &mut Draw| r.r(-1.0, 1.0);
    let body = match which {
        0 => format!("\"bcs\",\"brightness\":{},\"contrast\":{},\"saturation\":{}", s(r), s(r), s(r)),
        1 => format!("\"bcs\",\"legacy\":false,\"brightness\":{},\"contrast\":{},\"saturation\":{}", s(r), s(r), s(r)),
        2 => format!("\"levels\",\"black\":{},\"white\":{},\"gamma\":{},\"output_black\":{},\"output_white\":{},\"r\":{{\"gamma\":{}}}", r.r(0.0, 0.4), r.r(0.5, 1.0), r.r(0.1, 4.0), r.r(0.0, 1.0), r.r(0.0, 1.0), r.r(0.2, 3.0)),
        3 => format!("\"hue_rotate\",\"degrees\":{}", r.r(-400.0, 400.0)),
        4 => format!("\"threshold\",\"level\":{}", r.r(0.0, 1.0)),
        5 => format!("\"posterize\",\"levels\":{}", 2 + r.to(63)),
        6 => format!("\"curves\",\"rgb\":[[0,{}],[{},{}],[255,{}]],\"g\":[[0,0],[255,{}]]", r.to(256), 1 + r.to(254), r.to(256), r.to(256), r.to(256)),
        7 => "\"invert\"".into(), 8 => "\"grayscale\"".into(), 9 => "\"sepia\"".into(),
        10 => format!("\"exposure\",\"exposure\":{},\"offset\":{},\"gamma\":{}", r.r(-4.0, 4.0), r.r(-0.5, 0.5), r.r(0.2, 4.0)),
        11 => format!("\"vibrance\",\"vibrance\":{},\"saturation\":{}", s(r), s(r)),
        12 => format!("\"hue_saturation\",\"hue\":{},\"saturation\":{},\"lightness\":{},\"colorize\":{},\"bands\":{{\"reds\":{{\"hue\":{},\"saturation\":{}}},\"blues\":{{\"lightness\":{}}}}}", r.r(-180.0, 180.0), s(r), s(r), r.p(25), r.r(-180.0, 180.0), s(r), s(r)),
        13 => format!("\"color_balance\",\"shadows\":{{\"cyan_red\":{}}},\"midtones\":{{\"magenta_green\":{}}},\"highlights\":{{\"yellow_blue\":{}}},\"preserve_luminosity\":{}", s(r), s(r), s(r), r.p(50)),
        14 => format!("\"black_and_white\",\"reds\":{},\"blues\":{},\"cyans\":{},\"tint\":{},\"tint_color\":{}", r.r(-2.0, 3.0), r.r(-2.0, 3.0), r.r(-2.0, 3.0), r.p(50), hex(r)),
        15 => format!("\"photo_filter\",\"color\":{},\"density\":{},\"preserve_luminosity\":{}", hex(r), r.r(0.0, 1.0), r.p(50)),
        16 => format!("\"channel_mixer\",\"monochrome\":{},\"red\":{{\"r\":{},\"g\":{},\"b\":{},\"constant\":{}}},\"gray\":{{\"r\":{}}}", r.p(40), r.r(-2.0, 2.0), s(r), s(r), s(r), s(r)),
        17 => format!("\"selective_color\",\"method\":\"{}\",\"reds\":{{\"c\":{},\"k\":{}}},\"neutrals\":{{\"m\":{}}},\"whites\":{{\"y\":{}}},\"blacks\":{{\"k\":{}}}", ["relative", "absolute"][r.to(2) as usize], s(r), s(r), s(r), s(r), s(r)),
        18 => format!("\"shadows_highlights\",\"shadows\":{{\"amount\":{},\"tone\":{}}},\"highlights\":{{\"amount\":{}}},\"radius\":{},\"color\":{},\"midtone_contrast\":{}", if r.p(15) { 0.0 } else { r.r(0.0, 1.0) }, r.r(0.01, 1.0), if r.p(40) { 0.0 } else { r.r(0.0, 1.0) }, r.r(0.0, 60.0), s(r), s(r)),
        19 => format!("\"white_balance\",\"temperature\":{},\"tint\":{}", r.r(1667.0, 25000.0), r.r(-150.0, 150.0)),
        20 => format!("\"gradient_map\",\"gradient\":{},\"dither\":{}{}", gradient(r, false), r.p(60), ["", ",\"method\":\"classic\"", ",\"method\":\"perceptual\""][r.to(3) as usize]),
        21 => { let three = r.p(60); let n = 2 + r.to(4) as usize; let count = if three { n * n * n } else { n } * 3; let mut t = Vec::new(); for _ in 0..count { t.extend_from_slice(&(r.r(-0.1, 1.1) as f32).to_le_bytes()); } format!("\"color_lookup\",\"kind\":\"{}\",\"size\":{n},\"table\":\"{}\",\"strength\":{}", if three { "3d" } else { "1d" }, b64(&t), r.r(0.0, 1.0)) }
        22 => format!("\"replace_color\",\"colors\":[{},{}],\"fuzziness\":{},\"hue\":{},\"saturation\":{},\"lightness\":{}", hex(r), hex(r), r.r(0.0, 200.0), r.r(-180.0, 180.0), s(r), s(r)),
        23 => format!("\"{}\",\"evaluation\":\"document_v2\",\"{}\":{}", "exposure", "exposure", r.r(-3.0, 3.0)),
        _ => format!("\"white_balance\",\"evaluation\":\"document_v2\",\"temperature\":{}", r.r(2000.0, 20000.0)),
    };
    let (name, rest) = body.split_once(',').unwrap_or((&body, ""));
    format!("{{\"type\":\"adjust\",\"op\":{name},\"params\":{{{rest}}}}}")
}
fn ramp(r: &mut Draw) -> String {
    let mut v: Vec<u64> = (0..4).map(|_| r.to(256)).collect();
    if r.p(40) {
        v[0] = 0;
        v[1] = 0;
    }
    if r.p(40) {
        v[2] = 255;
        v[3] = 255;
    }
    v.sort();
    format!("{v:?}")
}
fn effect(r: &mut Draw, big: f64) -> String {
    let blend = format!(
        "\"blend\":\"{}\",\"opacity\":{}",
        if r.p(50) { mode(r) } else { "normal" },
        if r.p(40) { 1.0 } else { r.r(0.0, 1.0) }
    );
    let size = if r.p(25) { 0.0 } else { r.r(0.0, big).round() };
    let dist = r.r(0.0, big);
    let angle = r.r(-180.0, 180.0);
    let global = r.p(40);
    let color = hex(r);
    match r.to(11) {
        0 => format!("{{\"type\":\"drop_shadow\",{blend},\"color\":{color},\"angle\":{angle},\"use_global_light\":{global},\"distance\":{dist},\"size\":{size},\"spread\":{},\"layer_knocks_out\":{}}}", r.r(0.0, 1.0), r.p(70)),
        1 | 10 => format!("{{\"type\":\"inner_shadow\",{blend},\"color\":{color},\"angle\":{angle},\"use_global_light\":{global},\"distance\":{dist},\"size\":{size},\"choke\":{}}}", r.r(0.0, 1.0)),
        2 => format!("{{\"type\":\"outer_glow\",{blend},\"color\":{color},\"size\":{size},\"spread\":{}}}", r.r(0.0, 1.0)),
        3 => format!("{{\"type\":\"inner_glow\",{blend},\"color\":{color},\"size\":{size},\"choke\":{},\"source\":\"{}\"}}", r.r(0.0, 1.0), ["edge", "center"][r.to(2) as usize]),
        4 | 9 => format!("{{\"type\":\"stroke\",{blend},\"color\":{color},\"size\":{size},\"position\":\"{}\",\"fill_type\":\"{}\",\"gradient\":{}}}", ["outside", "inside", "center"][r.to(3) as usize], ["color", "gradient", "pattern"][r.to(3) as usize], gradient(r, true)),
        5 => format!("{{\"type\":\"color_overlay\",{blend},\"color\":{color}}}"),
        6 => format!("{{\"type\":\"gradient_overlay\",{blend},\"gradient\":{}}}", gradient(r, true)),
        7 => format!("{{\"type\":\"pattern_overlay\",{blend},\"pattern\":{{\"preset\":\"{}\"}},\"scale\":{},\"angle\":{angle}}}", ["checkerboard", "stripes", "dots", "grid"][r.to(4) as usize], r.r(0.1, 3.0)),
        _ => if r.p(50) { format!("{{\"type\":\"satin\",{blend},\"color\":{color},\"angle\":{angle},\"distance\":{dist},\"size\":{size},\"invert\":{global}}}") } else { format!("{{\"type\":\"bevel_emboss\",\"style\":\"{}\",\"size\":{size},\"angle\":{angle},\"use_global_light\":{global},\"highlight_blend\":\"{}\",\"shadow_color\":{color}}}", ["outer_bevel", "inner_bevel", "emboss", "pillow_emboss"][r.to(4) as usize], mode(r)) },
    }
}
/// The effects a style may have more than one of.
const REPEAT: [&str; 5] = [
    "drop_shadow",
    "inner_shadow",
    "stroke",
    "color_overlay",
    "gradient_overlay",
];

/// A layer style's JSON, its effects up to `big` pixels wide.
fn style(r: &mut Draw, big: f64, knocks: bool, heavy: bool) -> String {
    let n = match (r.p(if heavy { 12 } else { 30 }), heavy) {
        (true, _) => 0,
        (false, true) => 1 + r.to(7),
        (false, false) => 1 + r.to(4),
    };
    // One effect of a type: most may not repeat, and a refused style is none.
    let mut fx: Vec<String> = Vec::new();
    for _ in 0..n {
        let made = effect(r, big);
        let kind = |s: &str| s.split(',').next().unwrap_or_default().to_string();
        let again = heavy && REPEAT.iter().any(|k| kind(&made).contains(k));
        if again || fx.iter().all(|held| kind(held) != kind(&made)) {
            fx.push(made);
        }
    }
    let bi = if r.p(40) {
        let extra = if r.p(30) {
            format!(
                ",\"extra\":[{{\"channel\":\"blue\",\"this_layer\":{},\"underlying\":{}}}]",
                ramp(r),
                ramp(r)
            )
        } else {
            String::new()
        };
        format!(
            "{{\"channel\":\"{}\",\"this_layer\":{},\"underlying\":{}{extra}}}",
            ["gray", "red", "green"][r.to(3) as usize],
            ramp(r),
            ramp(r)
        )
    } else {
        "null".into()
    };
    let fill = if r.p(40) {
        1.0
    } else if r.p(20) {
        0.0
    } else {
        r.r(0.0, 1.0)
    };
    let knockout = if heavy && knocks {
        ["none", "shallow", "deep"][r.to(3) as usize]
    } else {
        ["none", "none", "none", "shallow", "deep"][r.to(if knocks { 5 } else { 1 }) as usize]
    };
    let grouped = r.p(if heavy { 50 } else { 25 });
    format!(
        "{{\"version\":1,\"fill_opacity\":{fill},\"blend_if\":{bi},\"knockout\":\"{knockout}\",\"blend_interior_as_group\":{grouped},\"effects\":[{}]}}",
        fx.join(",")
    )
}
fn opacity(r: &mut Draw) -> f32 {
    match r.to(8) {
        0 => 0.0,
        1 => 1.0 / 255.0,
        2 => 0.5,
        3 => 254.0 / 255.0,
        4 | 5 => 1.0,
        6 => 0.0019,
        _ => r.f() as f32,
    }
}

/// A document the C functions own.
pub struct Document(pub *mut DrDocument);

impl Drop for Document {
    fn drop(&mut self) {
        unsafe { dr_doc_free(self.0) }
    }
}

impl std::ops::Deref for Document {
    type Target = DrDocument;
    fn deref(&self) -> &DrDocument {
        // SAFETY: never NULL: it starts as a document, and `set` keeps the old one where an edit refuses.
        unsafe { &*self.0 }
    }
}

impl Document {
    /// Takes what an edit made in place of the document it was made of; false where it made nothing.
    pub fn set(&mut self, made: *mut DrDocument) -> bool {
        if made.is_null() {
            return false;
        }
        unsafe { dr_doc_free(self.0) };
        self.0 = made;
        true
    }
}

/// An image the C functions own, for one call.
fn lent<T>((w, h): (u32, u32), px: &[u8], with: impl FnOnce(*const DrImage) -> T) -> T {
    assert_eq!(px.len(), (w * h * 4) as usize);
    let image = unsafe { dr_image_from_rgba(px.as_ptr(), w, h) };
    let out = with(image);
    unsafe { dr_image_free(image) };
    out
}

/// Document `seed` of the kinds `what`.
pub fn document(seed: u64, what: u32) -> Document {
    let mut r = Draw(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let r = &mut r;
    for _ in 0..4 {
        r.n();
    }
    let has = |kind: u32| what & kind != 0;
    let side = |r: &mut Draw| {
        if has(LARGE) {
            200 + r.to(400) as u32
        } else if r.p(4) {
            1
        } else {
            1 + r.to(40) as u32
        }
    };
    let (w, h) = (side(r), side(r));
    let canvas = if r.p(70) { (w, h) } else { (side(r), side(r)) };
    let px = pixels(r, canvas.0, canvas.1);
    let mut d = Document(lent(canvas, &px, |i| unsafe { dr_doc_from_image(i) }));
    let name = CString::new("l").unwrap();
    for _ in 0..1 + r.to(7) {
        let size = if r.p(40) { canvas } else { (side(r), side(r)) };
        let px = pixels(r, size.0, size.1);
        let top = d.layers.len() - 1;
        // Off the canvas on each side.
        let at = |r: &mut Draw, side: u32| r.to(2 * u64::from(side) + 1) as i32 - side as i32;
        let (x, y) = if r.p(40) {
            (0, 0)
        } else {
            (at(r, canvas.0), at(r, canvas.1))
        };
        let made = lent(size, &px, |i| unsafe {
            dr_doc_add_image_layer_at(d.0, top, i, name.as_ptr(), x, y)
        });
        d.set(made);
    }
    if has(GROUPS) {
        // Now and then deeper than a stack may nest, which is refused.
        let deep = if r.p(5) { 11 } else { r.to(4) };
        for _ in 0..deep {
            let n = d.layers.len();
            let first = r.to(n as u64) as usize;
            let last = (first + r.to(3) as usize).min(n - 1);
            let idx: Vec<usize> = (first..=last).collect();
            let (mut group, mut lists, mut counts) = (0, [[0usize; 64]; 2], [0usize; 2]);
            let [cleared, moved] = &mut lists;
            let [cleared_len, moved_len] = &mut counts;
            let made = unsafe {
                dr_doc_group_layers(
                    d.0,
                    idx.as_ptr(),
                    idx.len(),
                    name.as_ptr(),
                    &mut group,
                    cleared.as_mut_ptr(),
                    cleared_len,
                    moved.as_mut_ptr(),
                    moved_len,
                    64,
                )
            };
            d.set(made);
        }
    }
    for k in 0..d.layers.len() {
        dress(r, &mut d, k, canvas, what);
    }
    unsafe {
        if r.p(50) {
            let (angle, altitude) = (r.r(-180.0, 180.0), r.r(0.0, 90.0));
            let made = dr_doc_set_global_light(d.0, angle as f32, altitude as f32);
            d.set(made);
        }
        if has(LINEAR) {
            let mut err = ptr::null_mut();
            let made = dr_doc_set_evaluation(d.0, 1, &mut err);
            d.set(made);
        }
    }
    d
}

/// Entry `k`'s blend, opacity, flags, mask, description and style.
fn dress(r: &mut Draw, d: &mut Document, k: usize, canvas: (u32, u32), what: u32) {
    let has = |kind: u32| what & kind != 0;
    let side = |r: &mut Draw| 1 + r.to(if has(LARGE) { 600 } else { 40 }) as u32;
    unsafe {
        if r.p(70) {
            let made = dr_doc_with_layer_blend_mode(d.0, k, r.to(28) as i32);
            d.set(made);
        }
        if r.p(60) {
            let made = dr_doc_with_layer_opacity(d.0, k, opacity(r));
            d.set(made);
        }
        if r.p(12) {
            let made = dr_doc_with_layer_visible(d.0, k, false);
            d.set(made);
        }
        if r.p(35) {
            let made = dr_doc_with_layer_clipped(d.0, k, true);
            d.set(made);
        }
        if has(ADJUSTMENTS) && r.p(35) {
            let which = r.to(OPS as u64) as usize;
            let meta = CString::new(op(r, which)).unwrap();
            let made = dr_doc_with_layer_meta(d.0, k, meta.as_ptr());
            d.set(made);
        }
        if has(MASKS) && r.p(40) {
            let (w, h) = if r.p(50) { canvas } else { (side(r), side(r)) };
            let c = coverage(r, w, h);
            let (x, y) = if r.p(50) {
                (0, 0)
            } else {
                (r.to(60) as i32 - 30, r.to(60) as i32 - 30)
            };
            let outside = if r.p(50) { 255 } else { 0 };
            let made = dr_doc_set_mask(d.0, k, c.as_ptr(), w, h, x, y, r.p(50), outside);
            if !d.set(made) {
                // A group's mask is the canvas's.
                let (w, h) = canvas;
                let c = coverage(&mut Draw((r.0 ^ k as u64) | 1), w, h);
                let made = dr_doc_adding_layer_mask(d.0, k, 2, c.as_ptr(), w, h);
                d.set(made);
            }
            if r.p(40) {
                let density = if r.p(50) { 1.0 } else { r.f() as f32 };
                let feather = if r.p(50) { 0.0 } else { r.r(0.0, 9.0) as f32 };
                let made = dr_doc_set_mask_properties(d.0, k, true, density, feather);
                d.set(made);
            }
            if r.p(10) {
                let made = dr_doc_with_layer_mask_enabled(d.0, k, false);
                d.set(made);
            }
        }
        if has(STYLES) && r.p(if has(HEAVY) { 85 } else { 45 }) {
            let big = if has(LARGE) { 30.0 } else { 9.0 };
            let style = style(r, big, has(KNOCKOUTS), has(HEAVY));
            let (json, mut err) = (CString::new(style).unwrap(), ptr::null_mut());
            let made = dr_doc_set_layer_style(d.0, k, json.as_ptr(), &mut err);
            if !err.is_null() {
                let why = CStr::from_ptr(err).to_string_lossy().into_owned();
                dr_string_free(err);
                panic!("{why}");
            }
            d.set(made);
        }
    }
}
