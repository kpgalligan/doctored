//! Layer effects as Photoshop's descriptors, and styles to write, for the tests that hold the PSD styles' Blood codec to the Rust it
//! replaced (`blood_psd_styles.rs`, `blood_psd_fills.rs`, `blood_asl.rs`).

use std::sync::Arc;

use doctored_core::blood::probe_psd::BlendMode;
use doctored_core::blood::probe_psd_styles::{self as live, Conversion, Float, FxColours, Gray};
use doctored_core::icc::IccProfile;
use doctored_core::style::{
    BevelDirection, BevelEmboss, BevelStyle, BevelTechnique, BevelTexture, BlendIf, BlendIfChannel,
    BlendIfRange, ColorOverlay, Contour, ContourCurve, ContourPoint, ContourPreset, DropShadow,
    Effect, GlowFill, GlowSource, GradientFill, GradientOverlay, GradientStop, GradientStyle,
    InnerGlow, InnerShadow, Knockout, LayerStyle, OuterGlow, Pattern, PatternFill, PatternOverlay,
    PatternSource, PatternTile, Satin, Stroke, StrokeFill, StrokePosition,
};
use doctored_core::TileSamples;

use crate::psd_descriptor_oracle::{Descriptor, Item, RefItem};
use crate::random_bits::{Random, EDGES};

pub type Items = Vec<(Vec<u8>, Item)>;

// -------------------------------------------------------------- the colours --

/// The conversions a file's colours may take, out of its space or into it.
pub struct Spaces {
    conversions: Vec<Option<Conversion>>,
    grays: Vec<Gray>,
    floats: Vec<Float>,
}

impl Spaces {
    /// sRGB, two matrix profiles and a LUT one.
    pub fn new(into: bool) -> Self {
        let lut = lut_profile();
        let profiles = [
            IccProfile::srgb(),
            IccProfile::display_p3(),
            IccProfile::adobe_rgb(),
            lut,
        ];
        let conversions = profiles.iter().map(|p| live::conversion(p, into)).collect();
        Spaces {
            conversions,
            grays: [0, 2, 4].map(live::gray).into(),
            floats: profiles[..3].iter().map(|p| live::float(p)).collect(),
        }
    }

    /// The colours of `mode`: an 8-bit RGB file's, a 16-bit one's, a CMYK, a gray, a Lab or a 32-bit one's.
    pub fn colours(&self, random: &mut Random, mode: usize) -> FxColours<'_> {
        let conversion = self.conversions[random.below(self.conversions.len())].as_ref();
        match mode {
            0 => FxColours::Rgb(conversion),
            1 => FxColours::Rgb16(conversion),
            2 => FxColours::Cmyk,
            3 => FxColours::Gray(&self.grays[random.below(self.grays.len())]),
            4 => FxColours::Lab,
            _ => FxColours::Float(&self.floats[random.below(self.floats.len())]),
        }
    }
}

/// The colour mode of a test's round: a Lab file's rarely, since each of its colours makes its conversion anew.
pub fn mode_of(round: usize) -> usize {
    [0, 1, 2, 3, 5, 0, 1, 2, 3, 5, 0, 1, 2, 3, 5, 4][round % 16]
}

/// An RGB profile of tables both ways.
fn lut_profile() -> Arc<IccProfile> {
    use crate::icc_lut_builders::{build, tag_desc, tag_mft2};
    let to = |c: &[f64]| vec![c[0].powf(1.2), 0.5 + 0.2 * (c[1] - c[0]), 0.45 + 0.1 * c[2]];
    let back = |c: &[f64]| vec![c[0], c[1], 1.0 - c[2]];
    let tags = [
        (b"desc", tag_desc("Tables")),
        (b"A2B0", tag_mft2(3, 3, 9, &to)),
        (b"B2A0", tag_mft2(3, 3, 9, &back)),
    ];
    let bytes = build([2, 0, 0, 0], b"spac", b"RGB ", b"Lab ", &tags);
    Arc::new(IccProfile::parse(&bytes).expect("a profile"))
}

// ----------------------------------------------------------- what is read --

/// Descriptors of effects: one value in `odd` is missing, doubled, of another type or none its key takes.
pub struct Reads {
    pub random: Random,
    pub odd: usize,
    /// The file's colour mode, as [`Spaces::colours`] numbers it.
    pub mode: usize,
}

fn object(class: &[u8], items: Items) -> Item {
    Item::Object(Descriptor {
        class: class.to_vec(),
        items,
    })
}

pub const BLENDS: [&[u8]; 28] = [
    b"Nrml",
    b"Dslv",
    b"Drkn",
    b"Mltp",
    b"CBrn",
    b"linearBurn",
    b"darkerColor",
    b"Lghn",
    b"Scrn",
    b"CDdg",
    b"linearDodge",
    b"lighterColor",
    b"Ovrl",
    b"SftL",
    b"HrdL",
    b"vividLight",
    b"linearLight",
    b"pinLight",
    b"hardMix",
    b"Dfrn",
    b"Xclu",
    b"blendSubtraction",
    b"blendDivide",
    b"H   ",
    b"Strt",
    b"Clr ",
    b"Lmns",
    b"passThrough",
];

/// The patterns of [`table`], by name and id, and one it has not.
const NAMES: [&str; 6] = ["Tile", "Deep", "Checkerboard", "Broken", "", "Nowhere"];

impl Reads {
    pub fn new(seed: u64, odd: usize, mode: usize) -> Self {
        Reads {
            random: Random(seed),
            odd,
            mode,
        }
    }

    pub fn flag(&mut self) -> bool {
        self.random.below(2) == 0
    }

    fn is_odd(&mut self) -> bool {
        self.odd > 0 && self.random.below(self.odd) == 0
    }

    /// In `lo..=hi`, whole or not, or one of a double's edges.
    pub fn number(&mut self, lo: f64, hi: f64) -> f64 {
        const ODD: [f64; 12] = [
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            -0.0,
            0.0,
            1e300,
            -1e300,
            9.3e18,
            5e-324,
            -1.0,
            0.1 + 0.2,
            1e9,
        ];
        if self.is_odd() {
            return ODD[self.random.below(ODD.len())];
        }
        let unit = (self.random.next() >> 11) as f64 / (1u64 << 53) as f64;
        let v = lo + (hi - lo) * unit;
        if self.flag() {
            v.round()
        } else {
            v
        }
    }

    /// A value of any type.
    fn any(&mut self) -> Item {
        match self.random.below(9) {
            0 => Item::Long(self.random.next() as i32),
            1 => Item::Double(self.number(-10.0, 300.0)),
            2 => Item::Bool(self.flag()),
            3 => Item::Text("text".into()),
            4 => object(b"null", Vec::new()),
            5 => Item::Unit(*b"#Prc", self.number(0.0, 200.0)),
            6 => Item::Enum(b"BlnM".to_vec(), b"Odd ".to_vec()),
            7 => Item::List(vec![Item::Bool(true)]),
            _ => Item::Other,
        }
    }

    /// Puts `item` under `key`, or what is odd in its place.
    pub fn put(&mut self, items: &mut Items, key: &[u8], item: Item) {
        if !self.is_odd() {
            items.push((key.to_vec(), item));
            return;
        }
        match self.random.below(4) {
            0 => {}
            1 => {
                items.push((key.to_vec(), item));
                let more = self.any();
                items.push((key.to_vec(), more));
            }
            2 => {
                let first = self.any();
                items.push((key.to_vec(), first));
                items.push((key.to_vec(), item));
            }
            _ => {
                let other = self.any();
                items.push((key.to_vec(), other));
            }
        }
    }

    pub fn put_flag(&mut self, items: &mut Items, key: &[u8]) {
        let flag = Item::Bool(self.flag());
        self.put(items, key, flag);
    }

    pub fn put_unit(&mut self, items: &mut Items, key: &[u8], (lo, hi): (f64, f64)) {
        let unit = [*b"#Prc", *b"#Pxl", *b"#Ang", *b"#Rlt"][self.random.below(4)];
        let item = Item::Unit(unit, self.number(lo, hi));
        self.put(items, key, item);
    }

    pub fn put_id(&mut self, items: &mut Items, key: &[u8], ids: &[&[u8]]) {
        let id = if self.is_odd() {
            b"Unkn".to_vec()
        } else {
            ids[self.random.below(ids.len())].to_vec()
        };
        self.put(items, key, Item::Enum(b"Type".to_vec(), id));
    }

    pub fn put_blend(&mut self, items: &mut Items, key: &[u8]) {
        // The last is a group's alone, which an effect declines.
        let known = BLENDS.len() - usize::from(!self.is_odd());
        self.put_id(items, key, &BLENDS[..known]);
    }

    fn colour(&mut self) -> Item {
        let own = self.random.below(4) != 0;
        let (class, keys, hi): (&[u8], &[&[u8]], f64) = match self.mode {
            2 if own => (b"CMYC", &[b"Cyn ", b"Mgnt", b"Ylw ", b"Blck"], 100.0),
            3 if own => (b"Grsc", &[b"Gry "], 100.0),
            4 if own => (b"LbCl", &[b"Lmnc", b"A   ", b"B   "], 100.0),
            _ if self.random.below(4) == 0 => {
                (b"RGBC", &[b"redFloat", b"greenFloat", b"blueFloat"], 1.0)
            }
            _ => (b"RGBC", &[b"Rd  ", b"Grn ", b"Bl  "], 255.0),
        };
        let class = if self.is_odd() { b"HSBC" } else { class };
        let mut items = Vec::new();
        for key in keys {
            let value = Item::Double(self.number(0.0, hi));
            self.put(&mut items, key, value);
        }
        object(class, items)
    }

    pub fn put_colour(&mut self, items: &mut Items, key: &[u8]) {
        let colour = self.colour();
        self.put(items, key, colour);
    }

    /// A `Grdn`.
    fn grdn(&mut self) -> Item {
        let count = if self.is_odd() {
            [0, 1, 32, 33][self.random.below(4)]
        } else {
            2 + self.random.below(4)
        };
        let (mut colours, mut transparency) = (Vec::new(), Vec::new());
        for _ in 0..count {
            let at = Item::Long(match self.random.below(4) {
                0 => [0, 4096, 2048][self.random.below(3)],
                1 if self.is_odd() => self.random.next() as i32,
                _ => self.random.below(4097) as i32,
            });
            let Item::Long(place) = at else {
                unreachable!()
            };
            let mut stop = Vec::new();
            self.put_colour(&mut stop, b"Clr ");
            self.put(&mut stop, b"Lctn", at);
            let middle = [50, 50, 0, 100, 25, 73, -4][self.random.below(7)];
            if self.flag() {
                self.put(&mut stop, b"Mdpn", Item::Long(middle));
            }
            let stop = object(b"Clrt", stop);
            colours.push(if self.is_odd() { self.any() } else { stop });
            let mut stop = Vec::new();
            self.put_unit(&mut stop, b"Opct", (0.0, 100.0));
            self.put(&mut stop, b"Lctn", Item::Long(place));
            if self.flag() {
                self.put(&mut stop, b"Mdpn", Item::Long(100 - middle));
            }
            let stop = object(b"TrnS", stop);
            transparency.push(if self.is_odd() { self.any() } else { stop });
        }
        if self.is_odd() {
            transparency.pop();
        }
        let mut items = Vec::new();
        self.put_id(&mut items, b"GrdF", &[b"CstS"]);
        let smooth = [4096.0, 4096.0, 0.0, 2048.0, 1000.5][self.random.below(5)];
        self.put(&mut items, b"Intr", Item::Double(smooth));
        self.put(&mut items, b"Clrs", Item::List(colours));
        self.put(&mut items, b"Trns", Item::List(transparency));
        object(b"Grdn", items)
    }

    /// A gradient's `Grad` and the keys of its box.
    pub fn put_gradient(&mut self, items: &mut Items) {
        let grdn = self.grdn();
        self.put(items, b"Grad", grdn);
        self.put_unit(items, b"Angl", (-180.0, 180.0));
        self.put_id(
            items,
            b"Type",
            &[b"Lnr ", b"Rdl ", b"Angl", b"Rflc", b"Dmnd", b"shapeburst"],
        );
        self.put_flag(items, b"Rvrs");
        self.put_flag(items, b"Algn");
        self.put_unit(items, b"Scl ", (1.0, 400.0));
        self.put_flag(items, b"Dthr");
        if self.flag() {
            let mut offset = Vec::new();
            for key in [b"Hrzn", b"Vrtc"] {
                let whole = self.random.below(3) != 0;
                self.put_unit(
                    &mut offset,
                    key,
                    if whole { (0.0, 0.0) } else { (-150.0, 150.0) },
                );
            }
            self.put(items, b"Ofst", object(b"Pnt ", offset));
        }
    }

    fn contour(&mut self) -> Item {
        const PLAIN: [&str; 10] = [
            "Linear",
            "Cone",
            "Cone - Inverted",
            "Gaussian",
            "Half Round",
            "Ring",
            "Ring - Double",
            "Rolling Slope - Descending",
            "Rounded Steps",
            "Sawtooth 1",
        ];
        const KEYED: [&str; 8] = [
            "$$$/Contours/Defaults/DoubleRing=Ring - Double",
            "$$$/Contours/Defaults/ConeInverted=Kegel - Invertiert",
            "$$$/Contours/Defaults/Nothing=Cone",
            "$$$/Contours/Defaults/Sawtooth1",
            "$$$/Contours/Defaults/=",
            "$$$/Contours/Defaults/Gaussian=a=b",
            "DoubleRing",
            "$$$/Contours/Defaults/Mine=Mine",
        ];
        let mut items = Vec::new();
        let name = match self.random.below(4) {
            0 => KEYED[self.random.below(KEYED.len())],
            1 => ["Custom", "", "Курва\u{1F300}"][self.random.below(3)],
            _ => PLAIN[self.random.below(PLAIN.len())],
        };
        self.put(&mut items, b"Nm  ", Item::Text(name.into()));
        let count = if self.is_odd() {
            [0, 1, 17, 16][self.random.below(4)]
        } else {
            2 + self.random.below(5)
        };
        let still = self.is_odd();
        let mut points = Vec::new();
        for _ in 0..count {
            let mut p = Vec::new();
            let x = if still {
                [-3.0, 0.0, -0.0][self.random.below(3)]
            } else {
                self.number(0.0, 255.0)
            };
            self.put(&mut p, b"Hrzn", Item::Double(x));
            let y = Item::Double(self.number(0.0, 255.0));
            self.put(&mut p, b"Vrtc", y);
            if self.flag() {
                self.put_flag(&mut p, b"Cnty");
            }
            let point = object(b"CrPt", p);
            points.push(if self.is_odd() { self.any() } else { point });
        }
        self.put(&mut items, b"Crv ", Item::List(points));
        object(b"ShpC", items)
    }

    fn put_contour(&mut self, items: &mut Items, key: &[u8], smooth: &[u8]) {
        let contour = self.contour();
        self.put(items, key, contour);
        self.put_flag(items, smooth);
    }

    /// A pattern fill's keys.
    pub fn put_pattern(&mut self, items: &mut Items, link: &[u8]) {
        let most = if self.is_odd() { 6 } else { 3 };
        let (name, id) = (
            NAMES[self.random.below(most)],
            NAMES[self.random.below(most)],
        );
        let mut named = Vec::new();
        self.put(&mut named, b"Nm  ", Item::Text(name.into()));
        let id = match self.random.below(3) {
            0 => String::new(),
            1 => live::pattern_id(&Pattern::preset("checkerboard").unwrap()),
            _ => id.to_lowercase(),
        };
        self.put(&mut named, b"Idnt", Item::Text(id));
        self.put(items, b"Ptrn", object(b"Ptrn", named));
        if self.flag() {
            let angle = self.number(-360.0, 360.0);
            let plain = self.flag();
            let angle = if plain {
                Item::Double(angle)
            } else {
                Item::Unit(*b"#Ang", angle)
            };
            self.put(items, b"Angl", angle);
        }
        self.put_unit(items, b"Scl ", (1.0, 1000.0));
        if self.flag() {
            self.put_flag(items, link);
        }
        if self.flag() {
            let mut phase = Vec::new();
            for key in [b"Hrzn", b"Vrtc"] {
                let at = self.number(-50.0, 50.0);
                let at = if self.flag() {
                    Item::Double(at)
                } else {
                    Item::Unit(*b"#Pxl", at)
                };
                self.put(&mut phase, key, at);
            }
            self.put(items, b"phase", object(b"Pnt ", phase));
        }
    }

    /// An effect object of the class or key `key`.
    pub fn effect(&mut self, key: &[u8]) -> Item {
        let mut o = Vec::new();
        self.put_flag(&mut o, b"enab");
        if key != b"ebbl" {
            self.put_blend(&mut o, b"Md  ");
            self.put_unit(&mut o, b"Opct", (0.0, 100.0));
        }
        if !matches!(key, b"GrFl" | b"ebbl" | b"patternFill") {
            self.put_colour(&mut o, b"Clr ");
        }
        match key {
            b"DrSh" | b"IrSh" => {
                self.put_flag(&mut o, b"uglg");
                self.put_unit(&mut o, b"lagl", (-180.0, 180.0));
                self.put_unit(&mut o, b"Dstn", (0.0, 300.0));
                self.put_unit(&mut o, b"Ckmt", (0.0, 100.0));
                self.put_unit(&mut o, b"blur", (0.0, 250.0));
                self.put_unit(&mut o, b"Nose", (0.0, 100.0));
                self.put_flag(&mut o, b"layerConceals");
                self.put_contour(&mut o, b"TrnS", b"AntA");
            }
            b"OrGl" | b"IrGl" => {
                if self.flag() {
                    self.put_gradient(&mut o);
                }
                for key in [b"ShdN", b"Ckmt", b"Nose", b"Inpr"] {
                    self.put_unit(&mut o, key, (0.0, 100.0));
                }
                self.put_unit(&mut o, b"blur", (0.0, 250.0));
                self.put_id(&mut o, b"glwS", &[b"SrcE", b"SrcC"]);
                self.put_contour(&mut o, b"TrnS", b"AntA");
            }
            b"ebbl" => {
                for (mode, colour, opacity) in
                    [(b"hglM", b"hglC", b"hglO"), (b"sdwM", b"sdwC", b"sdwO")]
                {
                    self.put_blend(&mut o, mode);
                    self.put_colour(&mut o, colour);
                    self.put_unit(&mut o, opacity, (0.0, 100.0));
                }
                let stroke = self.is_odd();
                let styles: &[&[u8]] = if stroke {
                    &[b"strokeEmboss"]
                } else {
                    &[b"OtrB", b"InrB", b"Embs", b"PlEb"]
                };
                self.put_id(&mut o, b"bvlS", styles);
                self.put_id(&mut o, b"bvlD", &[b"In  ", b"Out "]);
                self.put_id(&mut o, b"bvlT", &[b"SfBL", b"PrBL", b"Slmt"]);
                self.put_flag(&mut o, b"uglg");
                self.put_unit(&mut o, b"lagl", (-180.0, 180.0));
                self.put_unit(&mut o, b"Lald", (0.0, 90.0));
                self.put_unit(&mut o, b"srgR", (1.0, 1000.0));
                self.put_unit(&mut o, b"blur", (0.0, 250.0));
                self.put_unit(&mut o, b"Sftn", (0.0, 16.0));
                self.put_contour(&mut o, b"TrnS", b"antialiasGloss");
                self.put_flag(&mut o, b"useShape");
                self.put_contour(&mut o, b"MpgS", b"AntA");
                self.put_unit(&mut o, b"Inpr", (1.0, 100.0));
                if self.flag() {
                    self.put_flag(&mut o, b"useTexture");
                    self.put_pattern(&mut o, b"Algn");
                    self.put_unit(&mut o, b"textureDepth", (-1000.0, 1000.0));
                    self.put_flag(&mut o, b"InvT");
                }
            }
            b"ChFX" => {
                self.put_unit(&mut o, b"lagl", (-180.0, 180.0));
                self.put_unit(&mut o, b"Dstn", (1.0, 250.0));
                self.put_unit(&mut o, b"blur", (0.0, 250.0));
                self.put_flag(&mut o, b"Invr");
                self.put_contour(&mut o, b"MpgS", b"AntA");
            }
            b"GrFl" => self.put_gradient(&mut o),
            b"FrFX" => {
                self.put_id(&mut o, b"Styl", &[b"OutF", b"InsF", b"CtrF"]);
                self.put_id(&mut o, b"PntT", &[b"SClr", b"GrFl", b"Ptrn"]);
                self.put_unit(&mut o, b"Sz  ", (1.0, 250.0));
                // A `GrFl` and a `Ptrn` share two keys, so a stroke holds the one or the other.
                match self.random.below(3) {
                    0 => self.put_gradient(&mut o),
                    _ => self.put_pattern(&mut o, b"Lnkd"),
                }
            }
            b"patternFill" => self.put_pattern(&mut o, b"Algn"),
            _ => {}
        }
        object(key, o)
    }

    /// The items of an effects descriptor: some of the classes, and the repeating kinds alone or as lists.
    pub fn effects(&mut self) -> Items {
        const CLASSES: [(&[u8], Option<&[u8]>); 10] = [
            (b"DrSh", Some(b"dropShadowMulti")),
            (b"IrSh", Some(b"innerShadowMulti")),
            (b"OrGl", None),
            (b"IrGl", None),
            (b"ebbl", None),
            (b"ChFX", None),
            (b"SoFi", Some(b"solidFillMulti")),
            (b"GrFl", Some(b"gradientFillMulti")),
            (b"FrFX", Some(b"frameFXMulti")),
            (b"patternFill", None),
        ];
        let mut items = Vec::new();
        let scale = [100.0, 100.0, 50.0, 250.0, 0.0][self.random.below(5)];
        self.put(&mut items, b"Scl ", Item::Unit(*b"#Prc", scale));
        let on = !self.is_odd();
        self.put(&mut items, b"masterFXSwitch", Item::Bool(on));
        for (key, multi) in CLASSES {
            if self.random.below(4) != 0 {
                continue;
            }
            if let Some(multi) = multi.filter(|_| self.random.below(3) == 0) {
                let count = if self.is_odd() {
                    [0, 10, 11][self.random.below(3)]
                } else {
                    1 + self.random.below(3)
                };
                let mut list = Vec::new();
                for _ in 0..count {
                    let effect = self.effect(key);
                    list.push(if self.is_odd() { self.any() } else { effect });
                }
                self.put(&mut items, multi, Item::List(list));
                if self.flag() {
                    continue;
                }
            }
            let effect = self.effect(key);
            self.put(&mut items, key, effect);
        }
        if self.is_odd() {
            let odd = self.any();
            items.push((b"Odd ".to_vec(), odd));
        }
        items
    }

    /// An `.asl` style's `blendOptions`.
    pub fn blend_options(&mut self) -> Items {
        let mut o = Vec::new();
        for key in [&b"Opct"[..], b"fillOpacity"] {
            if self.flag() {
                self.put_unit(&mut o, key, (0.0, 120.0));
            }
        }
        if self.flag() {
            self.put_blend(&mut o, b"Md  ");
        }
        if self.flag() {
            self.put_flag(&mut o, b"blendInterior");
        }
        if self.flag() {
            self.put_id(
                &mut o,
                b"knockout",
                &[
                    b"None",
                    b"none",
                    b"knockoutNone",
                    b"shallow",
                    b"knockoutShallow",
                    b"deep",
                    b"knockoutDeep",
                ],
            );
        }
        for key in [
            &b"blendClipped"[..],
            b"transparencyShapesLayer",
            b"layerMaskAsGlobalMask",
            b"vectorMaskAsGlobalMask",
        ] {
            if self.flag() {
                self.put_flag(&mut o, key);
            }
        }
        if self.flag() {
            let list = (0..3 - usize::from(self.is_odd())).map(|_| Item::Long(1));
            let list = Item::List(list.collect());
            self.put(&mut o, b"channelRestrictions", list);
        }
        if self.flag() {
            let blnd = self.blnd();
            self.put(&mut o, b"Blnd", blnd);
        }
        if self.is_odd() {
            let odd = self.any();
            o.push((b"odd key ".to_vec(), odd));
        }
        o
    }

    fn blnd(&mut self) -> Item {
        let mut channels = [&b"Gry "[..], b"Rd  ", b"Grn ", b"Bl  ", b"Cyn "];
        for i in 0..4 {
            channels.swap(i, i + self.random.below(4 - i));
        }
        let mut list = Vec::new();
        for i in 0..self.random.below(5) {
            let channel = if self.is_odd() {
                channels[self.random.below(5)]
            } else {
                channels[i]
            };
            let named = RefItem::Enumerated {
                class: b"Chnl".to_vec(),
                kind: b"Chnl".to_vec(),
                value: channel.to_vec(),
            };
            let named = match self.random.below(5) {
                0 => vec![RefItem::Other, named],
                1 if self.is_odd() => vec![RefItem::Other],
                _ => vec![named],
            };
            let mut entry = Vec::new();
            self.put(&mut entry, b"Chnl", Item::Reference(named));
            let full = self.random.below(4) == 0;
            for keys in [
                [b"SrcB", b"Srcl", b"SrcW", b"Srcm"],
                [b"DstB", b"Dstl", b"DstW", b"Dstt"],
            ] {
                let mut ramp: [i32; 4] = std::array::from_fn(|_| self.random.below(256) as i32);
                if !self.is_odd() {
                    ramp.sort_unstable();
                }
                if full {
                    ramp = [0, 0, 255, 255];
                }
                if self.is_odd() {
                    ramp[3] = [256, -1, i32::MAX][self.random.below(3)];
                }
                for (key, v) in keys.iter().zip(ramp) {
                    self.put(&mut entry, *key, Item::Long(v));
                }
            }
            let entry = object(b"Blnd", entry);
            list.push(if self.is_odd() { self.any() } else { entry });
        }
        Item::List(list)
    }
}

/// An effects body: `u32 0`, then the descriptor.
pub fn framed(items: Items) -> Vec<u8> {
    let d = Descriptor {
        class: b"null".to_vec(),
        items,
    };
    [&[0; 4][..], &crate::psd_descriptor_oracle::write(&d)].concat()
}

/// A file's pattern bodies: a plain tile and one of 16 bits under ids of their own, a preset, and one whose mode is not read.
pub fn table() -> Vec<Vec<u8>> {
    let tile = |name: &str, samples| {
        let rgba: Vec<u8> = (0..3 * 2 * 4).map(|v| (v * 9) as u8).collect();
        Pattern {
            source: PatternSource::Custom { name: name.into() },
            tile: Arc::new(PatternTile {
                width: 3,
                height: 2,
                rgba: rgba.into(),
                samples,
            }),
        }
    };
    let codes: Vec<u16> = (0..3 * 2 * 4).map(|v| v * 2501 + 7).collect();
    let deep = tile("Deep", Some(Arc::new(TileSamples::Rgb16(codes))));
    let fills = [
        tile("Tile", None),
        deep,
        Pattern::preset("checkerboard").unwrap(),
    ];
    let fills = fills.map(|pattern| PatternFill {
        pattern,
        ..PatternFill::default()
    });
    let fills: Vec<&PatternFill> = fills.iter().collect();
    let none: [&LayerStyle; 0] = [];
    let eight = crate::psd_patterns_oracle::tail_blocks_with(none, &fills[..1], false);
    let sixteen = crate::psd_patterns_oracle::tail_blocks_with(none, &fills, true);
    let mut broken = crate::psd_patterns_oracle::tail_blocks_with(none, &fills[..1], false)
        .remove(0)
        .1;
    // Its mode, past its length and its version, and its name.
    broken[11] = 4;
    let named = "Broken".encode_utf16().flat_map(u16::to_be_bytes);
    let mut record = broken[4..16].to_vec();
    record.extend([0, 0, 0, 6]);
    record.extend(named);
    record.extend([6]);
    record.extend(b"broken");
    let mut body = (record.len() as u32).to_be_bytes().to_vec();
    body.extend(record);
    body.resize(body.len().next_multiple_of(4), 0);
    vec![eight[0].1.clone(), sixteen[0].1.clone(), body]
}

// -------------------------------------------------------- what is written --

/// A number of a style: in `lo..=hi`, to four decimals or not, or any f32.
fn setting(random: &mut Random, lo: f32, hi: f32) -> f32 {
    match random.below(12) {
        0 => EDGES[random.below(EDGES.len() - 4)],
        1 | 2 => lo + (hi - lo) * random.unit(),
        3 => lo,
        4 => hi,
        _ => ((lo + (hi - lo) * random.unit()) * 1e4).round() / 1e4,
    }
}

fn flag(random: &mut Random) -> bool {
    random.below(2) == 0
}

pub fn mode(random: &mut Random) -> BlendMode {
    BlendMode::from_c(random.below(28) as i32).unwrap()
}

type Slot = ([u8; 3], Option<[f32; 4]>, Option<[f32; 3]>);

fn slot(random: &mut Random) -> Slot {
    let color = std::array::from_fn(|_| random.next() as u8);
    let ink = flag(random).then(|| std::array::from_fn(|_| setting(random, 0.0, 1.0)));
    let linear = (random.below(3) == 0).then(|| {
        std::array::from_fn(|_| match random.below(3) {
            0 => setting(random, -0.5, 1.5),
            1 => setting(random, 0.0, 1.0),
            _ => (random.below(256) as f32 / 255.0).powi(2),
        })
    });
    (color, ink, linear)
}

fn contour(random: &mut Random) -> Contour {
    if random.below(3) != 0 {
        return Contour::Preset(ContourPreset::ALL[random.below(10)]);
    }
    let count = 2 + random.below(15);
    let points: Vec<ContourPoint> = (0..count)
        .map(|i| ContourPoint {
            x: (i * 16) as f32 + random.unit() * 15.0,
            y: setting(random, 0.0, 255.0),
            corner: flag(random),
        })
        .collect();
    Contour::Custom(ContourCurve::new(&points).unwrap())
}

pub fn gradient(random: &mut Random) -> GradientFill {
    let count = 2 + random.below(5);
    let stops = (0..count)
        .map(|i| {
            let (color, ink, _) = slot(random);
            GradientStop {
                position: if flag(random) {
                    i as f32 / (count - 1) as f32
                } else {
                    setting(random, 0.0, 1.0)
                },
                color,
                opacity: setting(random, 0.0, 1.0),
                ink,
                midpoint: setting(random, 0.05, 0.95),
                opacity_midpoint: setting(random, 0.05, 0.95),
            }
        })
        .collect();
    GradientFill {
        stops,
        style: [
            GradientStyle::Linear,
            GradientStyle::Radial,
            GradientStyle::Angle,
            GradientStyle::Reflected,
            GradientStyle::Diamond,
            GradientStyle::ShapeBurst,
        ][random.below(6)],
        angle: setting(random, -180.0, 180.0),
        scale: setting(random, 0.1, 1.5),
        reverse: flag(random),
        align_with_layer: flag(random),
        dither: flag(random),
        smoothness: setting(random, 0.0, 1.0),
    }
}

/// A tile: opaque or not, with native samples of each kind or none.
pub fn pattern(random: &mut Random) -> Pattern {
    if random.below(4) == 0 {
        return Pattern::preset(live::PRESETS[random.below(4)].0).unwrap();
    }
    let (width, height) = (1 + random.below(7) as u32, 1 + random.below(5) as u32);
    let texels = (width * height) as usize;
    let opaque = flag(random);
    let rgba: Vec<u8> = (0..4 * texels)
        .map(|i| {
            if opaque && i % 4 == 3 {
                255
            } else {
                random.next() as u8
            }
        })
        .collect();
    let code = |random: &mut Random, i: usize| {
        if opaque && i % 4 == 3 {
            u16::MAX
        } else {
            random.next() as u16
        }
    };
    let samples = match random.below(5) {
        0 | 1 => Some(TileSamples::Rgb16(
            (0..4 * texels).map(|i| code(random, i)).collect(),
        )),
        2 => Some(TileSamples::Rgb32(
            (0..4 * texels).map(|_| random.unit()).collect(),
        )),
        3 => Some(TileSamples::Cmyk16(
            (0..5 * texels).map(|_| random.next() as u16).collect(),
        )),
        _ => None,
    };
    let name = ["Tile", "", "Плитка \u{1F9F1}", "a\0b"][random.below(4)];
    Pattern {
        source: PatternSource::Custom { name: name.into() },
        tile: Arc::new(PatternTile {
            width,
            height,
            rgba: rgba.into(),
            samples: samples.map(Arc::new),
        }),
    }
}

pub fn pattern_fill(random: &mut Random) -> PatternFill {
    PatternFill {
        pattern: pattern(random),
        angle: setting(random, -180.0, 180.0),
        scale: setting(random, 0.01, 10.0),
        link_with_layer: flag(random),
        phase: [setting(random, -99.0, 99.0), setting(random, -99.0, 99.0)],
        anchor: flag(random).then(|| [random.next() as i32, random.below(50) as i32 - 25]),
    }
}

/// An effect of `kind`'s place in [`doctored_core::style::EffectKind`]'s order.
pub fn effect(random: &mut Random, kind: usize) -> Effect {
    let (enabled, blend) = (random.below(4) != 0, mode(random));
    let (color, ink, linear) = slot(random);
    let opacity = setting(random, 0.0, 1.0);
    let size = setting(random, 0.0, 250.0);
    let fill_type = [GlowFill::Color, GlowFill::Gradient][random.below(2)];
    match kind {
        0 => Effect::DropShadow(DropShadow {
            enabled,
            blend,
            color,
            ink,
            linear,
            opacity,
            angle: setting(random, -180.0, 180.0),
            use_global_light: flag(random),
            distance: setting(random, 0.0, 300.0),
            spread: setting(random, 0.0, 1.0),
            size,
            layer_knocks_out: flag(random),
            contour: contour(random),
            anti_aliased: flag(random),
            noise: setting(random, 0.0, 1.0),
        }),
        1 => Effect::OuterGlow(OuterGlow {
            enabled,
            blend,
            color,
            ink,
            linear,
            opacity,
            spread: setting(random, 0.0, 1.0),
            size,
            contour: contour(random),
            anti_aliased: flag(random),
            range: setting(random, 0.01, 1.0),
            noise: setting(random, 0.0, 1.0),
            fill_type,
            gradient: gradient(random),
            jitter: setting(random, 0.0, 1.0),
        }),
        2 => Effect::Stroke(Stroke {
            enabled,
            blend,
            opacity,
            size: if random.below(8) == 0 {
                [0.5, 1.0, 0.999_999_94][random.below(3)]
            } else {
                1.0 + size.abs()
            },
            position: [
                StrokePosition::Outside,
                StrokePosition::Inside,
                StrokePosition::Center,
            ][random.below(3)],
            fill_type: [StrokeFill::Color, StrokeFill::Gradient, StrokeFill::Pattern]
                [random.below(3)],
            color,
            ink,
            linear,
            gradient: gradient(random),
            pattern_fill: pattern_fill(random),
        }),
        3 => Effect::PatternOverlay(PatternOverlay {
            enabled,
            blend,
            opacity,
            fill: pattern_fill(random),
        }),
        4 => Effect::GradientOverlay(GradientOverlay {
            enabled,
            blend,
            opacity,
            gradient: gradient(random),
        }),
        5 => Effect::ColorOverlay(ColorOverlay {
            enabled,
            blend,
            color,
            ink,
            linear,
            opacity,
        }),
        6 => Effect::Satin(Satin {
            enabled,
            blend,
            color,
            ink,
            linear,
            opacity,
            angle: setting(random, -180.0, 180.0),
            distance: if random.below(8) == 0 {
                [0.5, 1.0, 250.0, 250.1, f32::NAN][random.below(5)]
            } else {
                1.0 + 249.0 * random.unit()
            },
            size,
            invert: flag(random),
            contour: contour(random),
            anti_aliased: flag(random),
        }),
        7 => Effect::InnerGlow(InnerGlow {
            enabled,
            blend,
            color,
            ink,
            linear,
            opacity,
            choke: setting(random, 0.0, 1.0),
            size,
            source: [GlowSource::Edge, GlowSource::Center][random.below(2)],
            contour: contour(random),
            anti_aliased: flag(random),
            range: setting(random, 0.01, 1.0),
            noise: setting(random, 0.0, 1.0),
            fill_type,
            gradient: gradient(random),
            jitter: setting(random, 0.0, 1.0),
        }),
        8 => Effect::InnerShadow(InnerShadow {
            enabled,
            blend,
            color,
            ink,
            linear,
            opacity,
            angle: setting(random, -180.0, 180.0),
            use_global_light: flag(random),
            distance: setting(random, 0.0, 300.0),
            choke: setting(random, 0.0, 1.0),
            size,
            contour: contour(random),
            anti_aliased: flag(random),
            noise: setting(random, 0.0, 1.0),
        }),
        _ => {
            let (shadow_color, shadow_ink, shadow_linear) = slot(random);
            Effect::BevelEmboss(BevelEmboss {
                enabled,
                style: [
                    BevelStyle::OuterBevel,
                    BevelStyle::InnerBevel,
                    BevelStyle::Emboss,
                    BevelStyle::PillowEmboss,
                ][random.below(4)],
                technique: [
                    BevelTechnique::Smooth,
                    BevelTechnique::ChiselHard,
                    BevelTechnique::ChiselSoft,
                ][random.below(3)],
                depth: setting(random, 0.01, 10.0),
                direction: [BevelDirection::Up, BevelDirection::Down][random.below(2)],
                size,
                soften: setting(random, 0.0, 16.0),
                angle: setting(random, -180.0, 180.0),
                use_global_light: flag(random),
                altitude: setting(random, 0.0, 90.0),
                highlight_blend: blend,
                highlight_color: color,
                highlight_ink: ink,
                highlight_linear: linear,
                highlight_opacity: opacity,
                shadow_blend: mode(random),
                shadow_color,
                shadow_ink,
                shadow_linear,
                shadow_opacity: setting(random, 0.0, 1.0),
                gloss_contour: contour(random),
                gloss_anti_aliased: flag(random),
                contour_enabled: flag(random),
                contour: contour(random),
                contour_anti_aliased: flag(random),
                contour_range: setting(random, 0.01, 1.0),
                texture_enabled: flag(random),
                texture: BevelTexture {
                    fill: pattern_fill(random),
                    depth: setting(random, -10.0, 10.0),
                    invert: flag(random),
                },
            })
        }
    }
}

/// A Blend If over some of the first `channels` channels.
pub fn blend_if(random: &mut Random, channels: usize) -> BlendIf {
    const CHANNELS: [BlendIfChannel; 8] = [
        BlendIfChannel::Gray,
        BlendIfChannel::Red,
        BlendIfChannel::Green,
        BlendIfChannel::Blue,
        BlendIfChannel::Cyan,
        BlendIfChannel::Magenta,
        BlendIfChannel::Yellow,
        BlendIfChannel::Black,
    ];
    let mut ranges: Vec<BlendIfRange> = CHANNELS[..channels]
        .iter()
        .map(|&channel| BlendIfRange {
            channel,
            this_layer: std::array::from_fn(|_| random.next() as u8),
            underlying: if flag(random) {
                [0, 0, 255, 255]
            } else {
                std::array::from_fn(|_| random.next() as u8)
            },
        })
        .collect();
    while ranges.len() > 1 && random.below(3) != 0 {
        ranges.remove(random.below(ranges.len()));
    }
    BlendIf::from_ranges(ranges[0], &ranges[1..]).unwrap()
}

/// A style of some effects, its repeating kinds stacked at times, and its blending options.
pub fn style(random: &mut Random) -> LayerStyle {
    let mut effects = Vec::new();
    for kind in 0..10 {
        let most = if matches!(kind, 0 | 2 | 4 | 5 | 8) {
            3
        } else {
            1
        };
        if random.below(4) == 0 {
            for _ in 0..1 + random.below(most) {
                effects.push(effect(random, kind));
            }
        }
    }
    let of = [4, 8][usize::from(random.below(6) == 0)];
    let mut style = LayerStyle::default();
    style.effects = effects;
    if flag(random) {
        style.fill_opacity = setting(random, 0.0, 1.0);
    }
    style.blend_if = flag(random).then(|| blend_if(random, of));
    style.knockout = [Knockout::None, Knockout::Shallow, Knockout::Deep][random.below(3)];
    style.blend_interior_as_group = flag(random);
    style
}
