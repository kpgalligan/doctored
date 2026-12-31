//! The colour modes, the display encoding and the pattern tiles, for `core/tests/blood_{bitmap,indexed,duotone,display,
//! tiles}.rs`: each through its own adapter under plain types, and what an answer hides.

use std::sync::Arc;

use crate::adjust_curves::Spline;
use crate::bitmap_method::{self as bitmap, Binarizer, DiffusionRule, ErrorTap, Method};
use crate::bitmap_method::{HalftoneRule, Screen, SpotShape, ThresholdTile};
use crate::blend::BlendMode;
use crate::blood;
use crate::display_encoding::{self as display, DisplayEncoding, DisplayRule, DodgeBurnLinear};
use crate::duotone_ado;
use crate::duotone_ink::{overprint_subsets, DuotoneInk, DuotoneInks};
use crate::gray_working::GrayWorkingSpace;
use crate::icc::IccProfile;
use crate::icc_transform::{self, MatrixTrc, PrecisionToneEncoder};
use crate::indexed_act::{self, ColorTable};
use crate::indexed_dither::{self, Ordered};
use crate::indexed_edge::{self, EdgeInk, EdgeInput};
use crate::indexed_palette::{self as palette, Prepared};
use crate::indexed_palette::{ColorHistogram, Diffusion, ExactColors, Forced, NearestMap};
use crate::indexed_psd_records;

pub type Rgb = [u8; 3];

// ------------------------------------------------------------------ Bitmap --

/// A screen: its frequency, angle, shape's place and resolution, and a rule's AREA order, turn and centring.
#[derive(Clone, Copy, Debug)]
pub struct Halftone {
    pub frequency: f64,
    pub angle: f64,
    pub shape: usize,
    pub ppi: (f64, f64),
    pub area: bool,
    pub turn: f64,
    pub centred: bool,
}

const SHAPES: [SpotShape; 6] = [
    SpotShape::Round,
    SpotShape::Ellipse,
    SpotShape::Line,
    SpotShape::Square,
    SpotShape::Cross,
    SpotShape::Diamond,
];

impl Halftone {
    fn screen(&self) -> Screen {
        Screen {
            frequency: self.frequency,
            angle: self.angle,
            shape: SHAPES[self.shape],
            ppi: self.ppi,
        }
    }

    fn rule(&self) -> HalftoneRule {
        HalftoneRule {
            area: self.area,
            turn: self.turn,
            centred: self.centred,
        }
    }

    /// Row `y` under this rule, whichever ships.
    pub fn row(&self, spots: &[f64], y: u32, gray: &[u8]) -> Vec<u8> {
        let mut out = vec![9; gray.len()];
        let screen = [self.screen().record(&self.rule())];
        blood::bitmap_halftone_row(&screen, spots, y, gray, &mut out);
        out
    }

    /// The screen's sine and cosine, and the threshold's place in 0…1 at pixel (x, y).
    pub fn numbers(&self, spots: &[f64], x: usize, y: u32) -> [f64; 3] {
        let mut out = [0.0; 3];
        let screen = [self.screen().record(&self.rule())];
        blood::bitmap_halftone_numbers(&screen, spots, x, y, &mut out);
        out
    }
}

pub fn spot_order(shape: usize) -> Vec<f64> {
    bitmap::spot_order(SHAPES[shape]).expect("memory")
}

/// A Bitmap method, as shipped.
#[derive(Clone, Debug)]
pub enum BitmapMethod {
    Threshold,
    Pattern,
    Diffusion,
    Halftone(Halftone),
    Custom(u32, u32, Vec<u8>),
}

/// An image's rows through a method's own binarizer.
pub fn binarize(method: &BitmapMethod, width: u32, gray: &[u8]) -> Vec<u8> {
    let method = match method {
        BitmapMethod::Threshold => Method::Threshold,
        BitmapMethod::Pattern => Method::Pattern,
        BitmapMethod::Diffusion => Method::Diffusion,
        BitmapMethod::Halftone(halftone) => Method::Halftone(halftone.screen()),
        BitmapMethod::Custom(width, height, gray) => Method::Custom(ThresholdTile {
            width: *width,
            height: *height,
            gray: Arc::from(gray.as_slice()),
        }),
    };
    let mut binarizer = Binarizer::new(method, width).expect("memory");
    let mut out = vec![9; gray.len()];
    let rows = gray.chunks(width as usize);
    for (y, (row, out)) in rows.zip(out.chunks_mut(width as usize)).enumerate() {
        binarizer.row(y as u32, row, out);
    }
    out
}

/// An error diffusion's rule and its taps `(dx, dy, weight)`.
#[derive(Clone, Copy, Debug)]
pub struct Rule {
    pub divisor: u32,
    pub taps: &'static [(i32, u32, u32)],
    pub serpentine: bool,
    pub clamp: bool,
    pub white_at: f64,
}

/// Rows of an image under any diffusion, `line` values an error row: the bits, and the errors each row leaves.
pub fn diffuse(rule: &Rule, line: usize, width: usize, gray: &[u8]) -> (Vec<u8>, Vec<Vec<f64>>) {
    let taps: Vec<ErrorTap> = rule
        .taps
        .iter()
        .map(|&(dx, dy, weight)| ErrorTap::to(dx, dy, weight))
        .collect();
    let rule = DiffusionRule {
        divisor: rule.divisor,
        taps: Vec::leak(taps),
        serpentine: rule.serpentine,
        clamp: rule.clamp,
        white_at: rule.white_at,
    };
    let rows = rule.scratch_bytes(1) as usize / 8;
    let mut errors = bitmap::error_rows(rows, line).expect("memory");
    let (mut out, mut after) = (vec![9; gray.len()], Vec::new());
    for (y, (row, out)) in gray.chunks(width).zip(out.chunks_mut(width)).enumerate() {
        bitmap::diffuse_row(&rule, &mut errors, line, y as u32, row, out);
        after.push(errors.clone());
    }
    (out, after)
}

pub fn white_over(gray: u8, alpha: u8, background_white: bool) -> bool {
    bitmap::white_over(gray, alpha, background_white)
}

pub fn white_over_row(pixels: &[[u16; 4]], background_white: bool) -> Vec<u8> {
    let mut out = vec![9; pixels.len()];
    bitmap::white_over_row(pixels, background_white, &mut out);
    out
}

pub fn pack_row(bits: &[u8], out: &mut [u8]) {
    bitmap::pack_row(bits, out);
}

/// A packed row's pixels, each asked for by itself and all together.
pub fn whites(packed: &[u8], count: usize) -> (Vec<bool>, Vec<u8>) {
    let mut row = vec![9; count];
    bitmap::unpack_row(packed, &mut row);
    let each = (0..count).map(|x| bitmap::is_white(packed, x)).collect();
    (each, row)
}

pub fn block_average_row(
    packed: &[u8],
    (width, height): (u32, u32),
    ratio: u32,
    out_y: u32,
    count: usize,
) -> Vec<u8> {
    let mut out = vec![9; count];
    bitmap::block_average_row(packed, width, height, ratio, out_y, &mut out);
    out
}

pub fn threshold_tile(rgba: &[u8]) -> Vec<u8> {
    bitmap::threshold_tile(rgba)
}

// -------------------------------------------------------------------- Gray --

/// The space at `space`'s place in `ALL`: a luminance's gray, a gray's luminance, and the exponent.
pub fn gray_space(space: usize, v: f64) -> [f64; 3] {
    let of = GrayWorkingSpace::ALL[space];
    let mut exponent = 0.0;
    blood::gray_exponent(of as u32, &mut exponent);
    [of.gray(v), of.linear(v), exponent]
}

pub fn native_bytes(samples: &[u16]) -> Vec<u8> {
    let mut out = vec![9; samples.len() * 2];
    blood::native_bytes16(samples, &mut out);
    out
}

// ----------------------------------------------------------------- Indexed --

/// The forced sets by place: none, Black and White, Primaries, Web, and Custom's table.
pub fn forced(set: usize, table: &[Rgb]) -> Vec<Rgb> {
    forced_set(set, table).colors()
}

fn forced_set(set: usize, table: &[Rgb]) -> Forced {
    match set {
        0 => Forced::None,
        1 => Forced::BlackWhite,
        2 => Forced::Primaries,
        3 => Forced::Web,
        _ => Forced::Custom(table.to_vec()),
    }
}

pub fn cube(k: usize) -> Vec<Rgb> {
    palette::cube(k)
}

pub fn web() -> Vec<Rgb> {
    palette::web()
}

pub fn system_mac() -> Vec<Rgb> {
    palette::system_mac()
}

pub fn system_windows() -> Vec<Rgb> {
    palette::system_windows()
}

pub fn uniform(
    colors: usize,
    (set, table): (usize, &[Rgb]),
    transparent: bool,
) -> Result<Vec<Rgb>, String> {
    palette::uniform(colors, &forced_set(set, table), transparent)
}

/// `None` is a transparent pixel.
fn prepared(row: &[Option<Rgb>]) -> Vec<Prepared> {
    row.iter()
        .map(|p| p.map_or([0; 4], |[r, g, b]| [r, g, b, 1]))
        .collect()
}

/// An image's rows through the Exact collector with `budget`: what each row answered, and the palette for `finish`.
pub fn exact(
    rows: &[Vec<Option<Rgb>>],
    budget: usize,
    finish: usize,
) -> (Vec<bool>, Result<Vec<Rgb>, String>) {
    let mut exact = ExactColors::new(budget).expect("memory");
    let within = rows
        .iter()
        .map(|row| exact.push_row(&prepared(row)))
        .collect();
    (within, exact.finish(finish))
}

/// A histogram, 64 MiB, to fill again.
pub struct Histogram(ColorHistogram);

impl Histogram {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self(ColorHistogram::new().expect("memory"))
    }

    pub fn push(&mut self, row: &[Option<Rgb>]) {
        self.0.push_row(&prepared(row));
    }

    pub fn median_cut(&self, entries: usize) -> Vec<Rgb> {
        palette::median_cut(&self.0, entries).expect("memory")
    }

    pub fn adaptive(
        &self,
        colors: usize,
        (set, table): (usize, &[Rgb]),
        transparent: bool,
    ) -> Result<Vec<Rgb>, String> {
        palette::adaptive(&self.0, colors, &forced_set(set, table), transparent)
    }
}

pub fn prepare(run: &[[u16; 4]], transparency: bool, matte: Option<Rgb>) -> Vec<Option<Rgb>> {
    let mut out = vec![[9; 4]; run.len()];
    palette::prepare_run(run, transparency, matte, &mut out);
    out.iter()
        .map(|p| (!palette::is_clear(p)).then_some([p[0], p[1], p[2]]))
        .collect()
}

pub fn codes8(run: &[[u16; 4]]) -> Vec<[u8; 4]> {
    let mut out = vec![[9; 4]; run.len()];
    palette::codes8(run, &mut out);
    out
}

pub fn nearest_entry(colors: &[Rgb], transparent: Option<usize>, rgb: Rgb) -> u8 {
    palette::nearest_entry(colors, transparent, rgb)
}

/// How an image is mapped onto a palette.
#[derive(Clone, Copy, Debug)]
pub enum Dithered {
    Plain,
    /// The amount, and Preserve Exact Colors.
    Diffusion(u32, bool),
    Pattern,
    Noise,
}

/// A palette's map, 32 MiB, over many images.
pub struct Nearest(NearestMap);

impl Nearest {
    pub fn new(colors: Vec<Rgb>, transparent: Option<usize>) -> Result<Self, String> {
        NearestMap::new(colors, transparent).map(Self)
    }

    pub fn index(&mut self, rgb: Rgb) -> u8 {
        self.0.index(rgb)
    }

    /// The image's indices; under Diffusion, the error each row leaves for the next too.
    pub fn image(
        &mut self,
        how: Dithered,
        rows: &[Vec<Option<Rgb>>],
        fill: u8,
    ) -> (Vec<Vec<u8>>, Vec<Vec<[f64; 3]>>) {
        let width = rows.first().map_or(0, Vec::len);
        let mut diffusion = match how {
            Dithered::Diffusion(amount, exact) => {
                Some(Diffusion::new(width as u32, amount, exact).expect("memory"))
            }
            _ => None,
        };
        let (mut out, mut errors) = (Vec::new(), Vec::new());
        for (y, row) in rows.iter().enumerate() {
            let (row, mut line) = (prepared(row), vec![9; row.len()]);
            match (diffusion.as_mut(), how) {
                (Some(diffusion), _) => {
                    diffusion.row(&mut self.0, &row, fill, &mut line);
                    errors.push(diffusion.carried().to_vec());
                }
                (None, Dithered::Plain) => palette::plain_row(&mut self.0, &row, fill, &mut line),
                (None, how) => {
                    let kind = ordered(matches!(how, Dithered::Noise));
                    indexed_dither::ordered_row(&mut self.0, kind, y as u32, &row, fill, &mut line);
                }
            }
            out.push(line);
        }
        (out, errors)
    }
}

fn ordered(noise: bool) -> Ordered {
    if noise {
        Ordered::Noise
    } else {
        Ordered::Pattern
    }
}

pub fn dither_threshold(noise: bool, x: u32, y: u32) -> f64 {
    let mut out = 0.0;
    blood::indexed_threshold(noise, x, y, &mut out);
    out
}

/// What a re-index reads besides its rows.
#[derive(Clone, Debug)]
pub struct Reindexed<'a> {
    pub palette: &'a [Rgb],
    pub transparent: Option<u8>,
    pub size: (u32, u32),
    pub before: Option<&'a [u8]>,
    pub ink: EdgeInk,
    pub background: Rgb,
}

/// The plane after an op whose rows are `after`'s; row `refused`, if any, answers an error.
pub fn reindex(
    request: &Reindexed,
    after: &[[u8; 4]],
    refused: Option<u32>,
) -> Result<Vec<u8>, String> {
    let input = EdgeInput {
        palette: request.palette,
        transparent: request.transparent,
        width: request.size.0,
        height: request.size.1,
        before: request.before,
        ink: request.ink,
        background: request.background,
    };
    let width = request.size.0 as usize;
    indexed_edge::reindex(&input, |y, row| {
        if refused == Some(y) {
            return Err(format!("row {y} refused"));
        }
        row.copy_from_slice(&after[y as usize * width..][..width]);
        Ok(())
    })
}

pub fn clear_index(colors: &[Rgb], transparent: Option<u8>, background: Rgb) -> u8 {
    indexed_edge::clear_index(colors, transparent, background)
}

pub fn blend_target(s: Rgb, ink: Rgb, mode: BlendMode) -> Rgb {
    let mut out = [0; 3];
    blood::indexed_blend_target(&s, &ink, mode as i32, &mut out);
    out
}

pub fn takes_ink(c: Rgb, s: Rgb, ink: Rgb) -> bool {
    let mut out = false;
    blood::indexed_takes_ink(&c, &s, &ink, &mut out);
    out
}

/// A colour table: its entries and the transparent index.
pub type Table = (Vec<Rgb>, Option<u8>);

pub fn parse_act(bytes: &[u8]) -> Result<Table, String> {
    indexed_act::parse_act(bytes).map(|t| (t.colors, t.transparent))
}

pub fn encode_act((colors, transparent): Table) -> Vec<u8> {
    indexed_act::encode_act(&ColorTable {
        colors,
        transparent,
    })
}

pub fn read_table(
    mode_data: &[u8],
    count: Option<&[u8]>,
    transparent: Option<&[u8]>,
) -> Result<Table, String> {
    indexed_psd_records::read_table(mode_data, count, transparent)
        .map(|t| (t.palette, t.transparent))
}

pub fn color_mode_data(colors: &[Rgb]) -> Vec<u8> {
    indexed_psd_records::color_mode_data(colors)
}

pub fn table_bodies(len: usize, index: Option<u8>) -> [[u8; 2]; 2] {
    [
        indexed_psd_records::count_body(len),
        indexed_psd_records::transparent_body(index),
    ]
}

// ----------------------------------------------------------------- Duotone --

/// An ink's name, colour and curve.
pub type Ink = (String, [f64; 3], [Option<f64>; 13]);

/// A description and what is derived from it.
pub struct Duotone(DuotoneInks);

impl Duotone {
    pub fn new(inks: Vec<Ink>, overprints: Vec<Option<[f64; 3]>>) -> Result<Self, String> {
        let inks = inks
            .into_iter()
            .map(|(name, lab, curve)| DuotoneInk { name, lab, curve })
            .collect();
        DuotoneInks::new(inks, overprints).map(Self)
    }

    pub fn read(bytes: &[u8]) -> Result<Self, String> {
        duotone_ado::read_spec(bytes).map(Self)
    }

    pub fn write(&self) -> Vec<u8> {
        duotone_ado::write_spec(&self.0)
    }

    pub fn inks(&self) -> Vec<Ink> {
        let inks = self.0.inks().iter();
        inks.map(|ink| (ink.name.clone(), ink.lab, ink.curve))
            .collect()
    }

    pub fn overprints(&self) -> Vec<Option<[f64; 3]>> {
        self.0.overprints().to_vec()
    }

    pub fn primaries(&self) -> Vec<[f64; 3]> {
        self.0.primaries_xyz().to_vec()
    }

    pub fn overprint_colours(&self) -> Vec<[f64; 3]> {
        self.0.overprint_colours()
    }

    /// Each ink's spline: its points and second derivatives.
    pub fn splines(&self) -> Vec<(Vec<[f64; 2]>, Vec<f64>)> {
        let splines = self.0.coverages().into_iter();
        splines.map(|s: Spline| (s.points, s.m)).collect()
    }

    pub fn mix(&self, ks: &[f64], decode: &dyn Fn(f64) -> f64) -> Vec<[f64; 3]> {
        let splines = self.0.coverages();
        ks.iter()
            .map(|&k| self.0.mix_xyz(&splines, k, decode))
            .collect()
    }
}

pub fn subsets(n: usize) -> Vec<Vec<usize>> {
    overprint_subsets(n)
}

/// `lab::srgb_to_lab`, which goes through the built-in profile.
pub fn srgb_to_lab(rgb: [f32; 3]) -> Option<[f32; 3]> {
    crate::lab::srgb_to_lab(rgb)
}

// ------------------------------------------------------- Display encoding --

/// A profile's own decode, and its matrix.
#[derive(Clone)]
pub struct Model(MatrixTrc);

/// A profile's encoder.
#[derive(Clone)]
pub struct Encoder(PrecisionToneEncoder);

/// The model and the encoder of an ICC profile that has both.
pub fn curves(icc: &[u8]) -> Option<(Model, Encoder)> {
    let model = IccProfile::parse(icc)?.model()?.clone();
    let encoder = PrecisionToneEncoder::new(&model).ok()?;
    Some((Model(model), Encoder(encoder)))
}

impl Model {
    pub fn decode_rgb(&self, code: [f32; 3]) -> [f64; 3] {
        self.0.decode_rgb(code)
    }

    /// The matrix's columns.
    pub fn columns(&self) -> [[f64; 3]; 3] {
        *self.0.pcs_columns()
    }

    pub fn linear_to_pcs(&self, rgb: [f64; 3]) -> [f64; 3] {
        self.0.linear_to_pcs(rgb)
    }

    pub fn primaries(&self, native_to_d50: [[f64; 3]; 3]) -> [[f32; 2]; 4] {
        crate::float_primaries::of_model(&self.0, native_to_d50)
    }
}

impl Encoder {
    pub fn rgb(&self, linear: [f64; 3]) -> [f32; 3] {
        self.0.rgb(linear)
    }

    pub fn white_slope(&self) -> [f64; 3] {
        self.0.white_slope()
    }
}

/// A run's encoding, decoding and changed decoding, and one pixel's of each.
pub struct Display<'a>(DisplayEncoding<'a>);

impl<'a> Display<'a> {
    pub fn new(model: &'a Model, encoder: &'a Encoder) -> Result<Self, String> {
        DisplayEncoding::new(&model.0, &encoder.0).map(Self)
    }

    pub fn encode(&self, mut row: Vec<[f32; 4]>) -> Vec<[f32; 4]> {
        self.0.encode_run(&mut row);
        row
    }

    pub fn decode(&self, mut row: Vec<[f32; 4]>) -> Vec<[f32; 4]> {
        self.0.decode_run(&mut row);
        row
    }

    pub fn decode_changed(
        &self,
        linear: &[[f32; 4]],
        code: &[[f32; 4]],
        mut result: Vec<[f32; 4]>,
    ) -> Vec<[f32; 4]> {
        self.0.decode_changed_run(linear, code, &mut result);
        result
    }

    pub fn each(&self, p: [f32; 4], code: [f32; 4], result: [f32; 4]) -> [[f32; 4]; 3] {
        [
            self.0.encode(p),
            self.0.decode(p),
            self.0.decode_changed(p, code, result),
        ]
    }

    pub fn scaled(&self, rgb: [f32; 3], master: &dyn Fn([f32; 3]) -> [f32; 3]) -> [f32; 3] {
        self.0.scaled(rgb, master)
    }
}

pub fn through_display(
    scaled: bool,
    rgb: [f32; 3],
    (model, encoder): &(Model, Encoder),
    master: &dyn Fn([f32; 3]) -> [f32; 3],
) -> [f32; 3] {
    let rule = if scaled {
        DisplayRule::Scaled
    } else {
        DisplayRule::Mapped
    };
    display::through_display(rule, rgb, &encoder.0, &model.0, master)
}

/// What an f32 hides, in binary64: E and D of a magnitude, `curve` what each reads at or below white, then what the
/// Scaled form asks E of for `rgb` and its answer from `decoded`.
pub fn display_numbers(
    [magnitude, curve, slope]: [f64; 3],
    rgb: [f32; 3],
    decoded: [f64; 3],
) -> [f64; 8] {
    let mut out = [0.0; 8];
    blood::display_numbers(magnitude, curve, slope, &rgb, &decoded, &mut out);
    out
}

pub fn display_codes(encoder: &Encoder, pixels: &[[f32; 4]]) -> Vec<[u16; 4]> {
    let mut out = vec![[9; 4]; pixels.len()];
    display::display_codes(&encoder.0, pixels, &mut out);
    out
}

pub fn extended_samples(pixels: &[[f32; 4]], gain: f32) -> Vec<[u16; 4]> {
    let mut out = vec![[9; 4]; pixels.len()];
    display::extended_display_run(pixels, gain, &mut out);
    out
}

/// Dodge or Burn's exposure, range, burning and Protect Tones.
pub type Toned = (f32, u8, bool, bool);

pub struct DodgeBurn(DodgeBurnLinear);

impl DodgeBurn {
    pub fn new(
        (exposure, range, burn, protect): Toned,
        (model, encoder): &(Model, Encoder),
    ) -> Self {
        let (encoder, model) = (encoder.0.clone(), model.0.clone());
        Self(DodgeBurnLinear::new(
            exposure, range, burn, protect, encoder, model,
        ))
    }

    pub fn target(&self, rgb: [f32; 3]) -> [f64; 3] {
        self.0.target(rgb)
    }

    pub fn mixed(&self, pixel: [f32; 4], coverage: f64) -> [f32; 4] {
        self.0.mixed(pixel, coverage)
    }
}

/// The plain curve of each value, or the group moved together.
pub fn toned((exposure, range, burn, protect): Toned, mut values: Vec<f32>) -> Vec<f32> {
    if protect {
        crate::doc_retouch::protected(&mut values, exposure, range, burn);
    } else {
        for v in &mut values {
            *v = crate::doc_retouch::shaped(*v, exposure, range, burn);
        }
    }
    values
}

pub fn invert(columns: [[f64; 3]; 3]) -> Option<[[f64; 3]; 3]> {
    icc_transform::invert(columns)
}

pub fn rgb_to_xyz(primaries: &[[f32; 2]; 4]) -> Option<([[f64; 3]; 3], [f64; 3])> {
    crate::float_primaries::rgb_to_xyz(primaries)
}

/// A pattern preset's sides and texels.
pub fn preset(id: &str) -> Option<(u32, u32, Vec<u8>)> {
    crate::pattern_presets::preset_tile(id).map(|t| (t.width, t.height, t.rgba.to_vec()))
}

pub fn tile_from_linear(linear: &[[f32; 4]]) -> Vec<u8> {
    crate::pattern_define::tile_from_linear(linear)
}

pub fn samples_from_rgba16(pixels: &[[u16; 4]]) -> Option<crate::TileSamples> {
    crate::pattern_define::samples_from_rgba16(pixels)
}

pub fn samples_from_cmyk(pixels: &[[u16; 5]]) -> crate::TileSamples {
    crate::pattern_define::samples_from_cmyk(pixels)
}

/// `bytes` read back as the kind at `kind`'s place: `rgb16`, `rgb32`, `cmyk16`.
pub fn samples_from_bytes(
    kind: usize,
    bytes: &[u8],
    texels: usize,
) -> Result<crate::TileSamples, &'static str> {
    use crate::pattern_samples::SampleKind;
    let kind = [SampleKind::Rgb16, SampleKind::Rgb32, SampleKind::Cmyk16][kind];
    crate::TileSamples::from_le_bytes(kind, bytes, texels)
}
