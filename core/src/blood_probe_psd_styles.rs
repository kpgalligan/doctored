//! A PSD's styles, patterns and fill records, for `core/tests/blood_psd_{styles,patterns,fills,libraries}.rs`: each codec as the core has
//! it, under plain types, and the parts of the core the replaced Rust called, which stay Rust.

use std::sync::Arc;

use serde_json::{Map, Value};

use crate::blend::BlendMode;
use crate::gray_document::{GrayDepth, GrayPolicy};
use crate::icc::IccProfile;
use crate::pattern_tile::PatternTile;
use crate::psd_fill_layer::{self, CarriedFill, Exported, FillKind};
use crate::psd_gradient_fill::GradientCarry;
use crate::psd_layer_effects::{self as effects, RecordStyle, StyleBody};
use crate::psd_layer_effects_fx as fx;
use crate::psd_patterns::{self, PatternTable};
use crate::style::{
    BlendIf, BlendIfChannel, Effect, GlobalLight, GradientFill, Knockout, LayerStyle, Pattern,
    PatternFill, Strictness,
};
use crate::style_float::FloatStyle;

// -------------------------------------------------------- what stays Rust --

/// A conversion between sRGB and a document's space, either way.
pub struct Conversion(crate::authored_color::AuthoredColors);

impl Conversion {
    pub fn color(&self, rgb: [u8; 3]) -> [u8; 3] {
        self.0.color(rgb)
    }
}

/// The conversion into `profile`'s space, or out of it; `None` when the numbers stay.
pub fn conversion(profile: &IccProfile, into: bool) -> Option<Conversion> {
    use crate::authored_color::AuthoredColors;
    if into {
        AuthoredColors::into_document(profile).map(Conversion)
    } else {
        AuthoredColors::out_of_document(profile).map(Conversion)
    }
}

/// A gray file's profile, by its place among the built-in gray spaces.
pub struct Gray(GrayPolicy);

pub fn gray(space: usize) -> Gray {
    let space = crate::gray_working::GrayWorkingSpace::ALL[space];
    Gray(GrayPolicy::for_space(space, GrayDepth::Sixteen).unwrap())
}

/// A 32-bit document's conversion.
pub struct Float(FloatStyle);

pub fn float(profile: &IccProfile) -> Float {
    Float(FloatStyle::for_profile(profile).unwrap())
}

/// [`fx::FxColours`] under this module's types.
#[derive(Clone, Copy)]
pub enum FxColours<'a> {
    Rgb(Option<&'a Conversion>),
    Rgb16(Option<&'a Conversion>),
    Cmyk,
    Gray(&'a Gray),
    Lab,
    Float(&'a Float),
}

impl<'a> FxColours<'a> {
    pub(crate) fn live(self) -> fx::FxColours<'a> {
        match self {
            FxColours::Rgb(c) => fx::FxColours::Rgb(c.map(|c| &c.0)),
            FxColours::Rgb16(c) => fx::FxColours::Rgb16(c.map(|c| &c.0)),
            FxColours::Cmyk => fx::FxColours::Cmyk,
            FxColours::Gray(policy) => fx::FxColours::Gray(&policy.0),
            FxColours::Lab => fx::FxColours::Lab,
            FxColours::Float(style) => fx::FxColours::Float(&style.0),
        }
    }
}

pub fn wide_into(colors: Option<&Conversion>, linear: [f32; 3], deep: bool) -> [f32; 3] {
    crate::authored_color::wide_into(colors.map(|c| &c.0), linear, deep)
}

pub fn wide_out(colors: Option<&Conversion>, numbers: [f32; 3]) -> [f32; 3] {
    crate::authored_color::wide_out(colors.map(|c| &c.0), numbers)
}

pub fn hex_equivalent(linear: [f32; 3]) -> Option<[u8; 3]> {
    crate::authored_color::hex_equivalent(linear)
}

pub fn srgb_linear(numbers: [f32; 3]) -> [f32; 3] {
    crate::authored_color::srgb_linear(numbers)
}

pub fn srgb_numbers(linear: [f32; 3]) -> [f32; 3] {
    crate::authored_color::srgb_numbers(linear)
}

pub fn grsc_colour(policy: &Gray, k: f64) -> ([u8; 3], Option<[f32; 3]>) {
    crate::gray_style::grsc_colour(&policy.0, k)
}

pub fn grsc_k_percent(policy: &Gray, rgb: [u8; 3], linear: Option<[f32; 3]>) -> f64 {
    crate::gray_style::grsc_k_percent(&policy.0, rgb, linear)
}

pub fn lbcl_srgb(lab: [f64; 3]) -> [u8; 3] {
    crate::psd_import_lab::lbcl_srgb(lab)
}

pub fn srgb_lbcl(rgb: [u8; 3]) -> [f64; 3] {
    crate::psd_export_lab::srgb_lbcl(rgb)
}

pub fn descriptor_numbers(style: &Float, color: [u8; 3], wide: Option<[f32; 3]>) -> [f32; 3] {
    let unit = crate::style_render::unit_color(color);
    style.0.descriptor_numbers(unit, wide)
}

pub fn map_psd_blend(mode: i32) -> BlendMode {
    crate::psd::map_psd_blend(mode)
}

pub fn opacity_code(opacity: f32) -> u8 {
    crate::opacity_byte::code(opacity)
}

/// A style of its JSON, parsed strictly.
pub fn style_from(value: &Value) -> Result<LayerStyle, String> {
    LayerStyle::from_value(value, Strictness::Strict)
}

pub fn preset_style(json: &str) -> Result<LayerStyle, String> {
    crate::style_presets::preset_style(json)
}

pub fn blend_if_value(blend_if: &BlendIf) -> Value {
    crate::style_json_write::blend_if_value(blend_if)
}

pub fn number(v: f32) -> Value {
    crate::style_json_write::number(v)
}

pub fn pattern_value(pattern: &Pattern) -> Value {
    crate::style_pattern_fill::pattern_value(pattern)
}

pub fn placed_fill(effect: &Effect) -> Option<&PatternFill> {
    crate::style_pattern_fill::placed_fill(effect)
}

pub fn parse_fill(o: &Map<String, Value>) -> Result<PatternFill, String> {
    crate::style_pattern_fill::parse_fill(o, "pattern_fill", Strictness::Strict)
}

pub fn put_pattern_fill(o: &mut Map<String, Value>, fill: &PatternFill) {
    crate::style_json_write::put_pattern_fill(o, fill);
}

pub fn gradient(holder: &Map<String, Value>) -> Result<GradientFill, String> {
    crate::style_json::gradient(holder, "", "gradient", Strictness::Strict)
}

pub const PRESETS: [(&str, &str); 4] = crate::pattern_presets::PRESETS;

// ------------------------------------------------------------- the styles --

/// A file's patterns.
pub struct Table(PatternTable);

/// The patterns of a file's `Patt`, `Pat2` and `Pat3` bodies, one after another.
pub fn read_tables(bodies: &[&[u8]]) -> Table {
    let mut table = PatternTable::default();
    for body in bodies {
        table.extend(psd_patterns::read_table(body));
    }
    Table(table)
}

impl Table {
    /// Each entry's id, its name and its tile, or why it was not read.
    pub fn entries(&self) -> Vec<(String, String, Result<PatternTile, String>)> {
        let (mut words, mut bytes) = (self.0.names.words.iter(), &self.0.names.bytes[..]);
        let mut piece = || {
            let (piece, rest) = bytes.split_at(*words.next().unwrap() as usize);
            bytes = rest;
            String::from_utf8(piece.to_vec()).unwrap()
        };
        let count = self.0.names.words.len() / 3;
        (0..count)
            .map(|place| {
                let (id, name, why) = (piece(), piece(), piece());
                (id, name, self.0.tile(place).cloned().ok_or(why))
            })
            .collect()
    }
}

/// A record's constructs, in `psd_layer_effects::RecordStyle`'s order.
#[derive(Clone, Copy, Default)]
pub struct Record<'a> {
    pub effects: Option<&'a [u8]>,
    pub fill: Option<&'a [u8]>,
    pub ranges: &'a [u8],
    pub stacked: Option<&'a [u8]>,
    pub knockout: Option<&'a [u8]>,
    pub interior: Option<&'a [u8]>,
    pub reference: Option<&'a [u8]>,
    pub top_left: (i32, i32),
}

/// A carried style, its effects' names, and whether it kept the fill, the ranges, the knockout and the interior flag.
pub type Carried = (LayerStyle, Vec<&'static str>, [bool; 4]);

/// A record's style: none, a carried one, or why it is declined.
pub fn decode(
    record: Record<'_>,
    table: &Table,
    colours: FxColours<'_>,
) -> Result<Option<Carried>, String> {
    let record = RecordStyle {
        effects: record.effects,
        fill: record.fill,
        ranges: record.ranges,
        stacked: record.stacked,
        knockout: record.knockout,
        interior: record.interior,
        reference: record.reference,
        top_left: record.top_left,
        patterns: &table.0,
    };
    match effects::decode(record, colours.live()) {
        StyleBody::Absent => Ok(None),
        StyleBody::Carried(c) => Ok(Some((
            c.style,
            c.effects,
            [c.fill, c.ranges, c.knockout, c.interior],
        ))),
        StyleBody::Declined { reason } => Err(reason),
    }
}

/// A record's chain of comp settings, each state's style as the import makes it, or why it makes none.
pub type Chain = Vec<crate::psd_comp_records::ChainState<Result<Option<LayerStyle>, String>>>;

pub fn comp_chain(
    shmd: &[u8],
    colours: FxColours<'_>,
    table: &Table,
) -> Result<Option<Chain>, String> {
    let colours = colours.live();
    crate::psd_comp_records::chain(shmd, colours.mode(), &table.0, |told, fill| {
        effects::comp_style(told, fill, colours, &table.0)
    })
}

pub fn settings_unreadable(shmd: &[u8]) -> bool {
    crate::psd_comp_records::settings_unreadable(shmd)
}

pub fn bake_reason(style: &LayerStyle) -> Option<String> {
    effects::bake_reason(style)
}

pub type Block = ([u8; 4], Vec<u8>);

pub fn effect_blocks(
    style: &LayerStyle,
    light: GlobalLight,
    colours: FxColours<'_>,
    section: bool,
) -> Result<Vec<Block>, String> {
    effects::effect_blocks(style, light, colours.live(), section)
}

pub fn effect_block_bytes(style: &LayerStyle, light: GlobalLight, colours: FxColours<'_>) -> u64 {
    effects::effect_block_bytes(style, light, colours.live())
}

pub fn encode_ranges(blend_if: &BlendIf) -> [u8; 40] {
    effects::encode_ranges(blend_if)
}

pub fn encode_ranges_for(blend_if: &BlendIf, cmyk: bool) -> Vec<u8> {
    effects::encode_ranges_for(blend_if, cmyk)
}

pub fn encode_fill(fill_opacity: f32) -> Option<[u8; 4]> {
    effects::encode_fill(fill_opacity)
}

pub fn encode_fill_for(mode: BlendMode, fill_opacity: f32) -> Option<[u8; 4]> {
    effects::encode_fill_for(mode, fill_opacity)
}

pub fn knockout_blocks(style: &LayerStyle) -> Vec<Block> {
    effects::knockout_blocks(style)
}

pub fn knockout_clause(knockout: Knockout, interior: bool) -> Option<String> {
    effects::knockout_clause(knockout, interior)
}

pub fn channel_list(channels: &[BlendIfChannel]) -> String {
    effects::channel_list(channels)
}

// ----------------------------------------------------------- the patterns --

pub fn pattern_id(pattern: &Pattern) -> String {
    psd_patterns::pattern_id(pattern)
}

pub fn tail_blocks(styles: &[&LayerStyle], fills: &[&PatternFill], sixteen: bool) -> Vec<Block> {
    psd_patterns::tail_blocks_with(styles.iter().copied(), fills, sixteen)
}

pub fn tail_bytes(styles: &[&LayerStyle], fills: &[&PatternFill]) -> u64 {
    psd_patterns::tail_bytes_with(styles.iter().copied(), fills)
}

pub fn encode_tail(tail: &[Block]) -> Vec<u8> {
    psd_patterns::encode_tail(tail)
}

pub fn record_reference(
    style: Option<&LayerStyle>,
    offset: (i32, i32),
    reference: (i32, i32),
) -> Option<Block> {
    crate::psd_pattern_fill::record_reference(style, offset, reference)
}

pub fn reference_of(body: &[u8]) -> Option<(f64, f64)> {
    crate::psd_pattern_fill::reference_of(body)
}

// -------------------------------------------------------- the fill records --

/// A gradient fill's carry: its gradient, its wide colours, its inks and its losses.
#[derive(Clone, Debug, PartialEq)]
pub struct Gradient {
    pub fill: GradientFill,
    pub linear: Option<Vec<[f32; 3]>>,
    pub inks: Option<Vec<[f32; 4]>>,
    pub losses: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Fill {
    Pattern(Map<String, Value>, bool),
    Solid([f64; 3], Option<[f32; 3]>),
    SolidInk([f64; 4]),
    Gradient(Gradient),
}

/// A `PtFl`, `SoCo` or `GdFl` body.
pub fn fill_decode(
    key: [u8; 4],
    body: &[u8],
    table: &Table,
    colours: FxColours<'_>,
) -> Result<Fill, String> {
    let CarriedFill { kind, .. } = psd_fill_layer::decode(key, body, &table.0, colours.live())?;
    Ok(match kind {
        FillKind::Pattern { fill, linked } => Fill::Pattern(fill, linked),
        FillKind::Solid { color, linear } => Fill::Solid(color, linear),
        FillKind::SolidInk { ink } => Fill::SolidInk(ink),
        FillKind::Gradient(carry) => Fill::Gradient(Gradient {
            fill: carry.fill,
            linear: carry.linear,
            inks: carry.inks,
            losses: carry.losses,
        }),
    })
}

/// A fill a record is written of.
pub enum Written {
    Pattern(PatternFill),
    Solid([f64; 3], Option<[f32; 3]>),
    SolidInk([f64; 4]),
    Gradient(Gradient),
}

pub fn fill_encode(fill: Written, colours: FxColours<'_>) -> Block {
    let fill = match fill {
        Written::Pattern(fill) => Exported::Pattern(fill),
        Written::Solid(color, linear) => Exported::Solid { color, linear },
        Written::SolidInk(ink) => Exported::SolidInk(ink),
        Written::Gradient(g) => Exported::Gradient(GradientCarry {
            fill: g.fill,
            linear: g.linear,
            inks: g.inks,
            losses: g.losses,
        }),
    };
    psd_fill_layer::encode(&fill, colours.live())
}

/// A raster's size, its offset and the rectangle cut from it.
pub type Cut = ((u32, u32), (i32, i32), [i32; 4]);

pub type Planes<T, const N: usize> = ([u32; 2], [Vec<T>; N]);

pub fn planes8(samples: &[[u8; 4]], (size, offset, rect): Cut, clear: u8) -> Planes<u8, 4> {
    psd_fill_layer::planes(samples.iter().copied(), size, offset, rect, clear)
}

pub fn planes16(samples: &[[u16; 4]], (size, offset, rect): Cut, clear: u16) -> Planes<u16, 4> {
    psd_fill_layer::planes(samples.iter().copied(), size, offset, rect, clear)
}

pub fn planes_ink(samples: &[[u16; 5]], (size, offset, rect): Cut, clear: u16) -> Planes<u16, 5> {
    psd_fill_layer::planes(samples.iter().copied(), size, offset, rect, clear)
}

pub fn planes32(samples: &[[f32; 4]], (size, offset, rect): Cut, clear: f32) -> Planes<f32, 4> {
    psd_fill_layer::planes(samples.iter().copied(), size, offset, rect, clear)
}

pub fn record_rect(canvas: (u32, u32), mask: Option<([i32; 4], u8, bool)>) -> [i32; 4] {
    psd_fill_layer::record_rect(canvas, mask)
}

pub fn reference_block(reference: (i32, i32)) -> Block {
    psd_fill_layer::reference_block(reference)
}

// ---------------------------------------------------- the style libraries --

/// A style of a library: its name, its style, its mode and opacity, and what was left out.
pub type Style = (
    String,
    Option<LayerStyle>,
    Option<(BlendMode, f32)>,
    Vec<String>,
);

pub fn asl_read(bytes: &[u8]) -> Result<Vec<Style>, String> {
    let style = |s: crate::asl::AslStyle| (s.name, s.style, s.blending, s.dropped);
    Ok(crate::asl::read(bytes)?.into_iter().map(style).collect())
}

/// A preset to write: its name, its style, and its mode and opacity.
pub type Preset = (String, LayerStyle, Option<(BlendMode, f32)>);

pub fn asl_write(presets: &[Preset]) -> Result<(Vec<u8>, Vec<String>), String> {
    let presets: Vec<_> = presets
        .iter()
        .map(|(name, style, blending)| crate::asl_write::AslPreset {
            name: name.clone(),
            style: style.clone(),
            blending: *blending,
        })
        .collect();
    crate::asl_write::write(&presets)
}

/// A tile behind an `Arc`, as a pattern holds it.
pub fn shared(tile: PatternTile) -> Arc<PatternTile> {
    Arc::new(tile)
}
