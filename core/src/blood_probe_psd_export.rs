//! A layered export's bytes, samples, rules and sentences, for `core/tests/blood_psd_export_{encode,planes,preflight}.rs`: each through the
//! core's own adapter under plain types.

use image::RgbaImage;

use crate::blend::BlendMode;
use crate::blood;
use crate::blood_host::{refusable, Lists};
use crate::doc_sampler::ColorSampler;
use crate::metadata::Resolution;
use crate::precision_image::PrecisionImage;
use crate::psd_adjustment;
use crate::psd_comp_limits::Narrowed;
use crate::psd_export_cmyk::Depth;
use crate::psd_export_encode as encode;
pub use crate::psd_export_encode::{MaskBody, Record, ResourceBlock};
use crate::psd_export_preflight as preflight;
use crate::psd_framing::LayeredContainer;
pub use crate::psd_spot::SpotPlanes;
use crate::style::{BlendIfChannel, GlobalLight, Knockout};

pub type Block = ([u8; 4], Vec<u8>);
pub type Channels = Vec<(i16, Vec<u8>)>;

// --------------------------------------------------------------- the bytes --

pub fn packbits_row(row: &[u8]) -> Vec<u8> {
    encode::packbits_row(row)
}

pub fn encode_plane(samples: &[u8], row_bytes: u32, height: u32, large: bool) -> Vec<u8> {
    encode::encode_plane(samples, row_bytes, height, large)
}

pub fn plane_worst_case(row_bytes: u64, height: u64, large: bool) -> u64 {
    encode::plane_worst_case(row_bytes, height, large)
}

pub fn resource_named(id: u16, name: &str, body: &[u8]) -> Vec<u8> {
    encode::resource_named(id, name, body)
}

pub fn image_resources(
    icc: &[u8],
    resolution: Resolution,
    light: Option<GlobalLight>,
    samplers: &[ColorSampler],
    extra: &[ResourceBlock],
) -> Vec<u8> {
    encode::image_resources(icc, resolution, light, samplers, extra)
}

/// The layer information and the length it was said to have.
pub fn layer_info(
    records: &[Record],
    large: bool,
    merged_alpha: bool,
) -> Result<(Vec<u8>, usize), String> {
    let len = encode::layer_info_len(records, large)?;
    let mut out = vec![7; 3];
    let appended = encode::layer_info_counted_into(records, large, merged_alpha, &mut out)?;
    assert_eq!((len, &out[..3]), (appended, &[7; 3][..]));
    Ok((out.split_off(3), len))
}

pub fn folder_section(record: &mut Record) {
    encode::photoshop_folder_lsct(record);
}

pub fn gray_form(records: &mut [Record]) {
    crate::psd_export_gray::photoshop_form(records);
}

/// What a file is of beside its records.
pub struct File<'a> {
    pub size: (u32, u32),
    pub depth: u16,
    pub color: u16,
    pub icc: &'a [u8],
    pub resolution: Resolution,
    pub light: Option<GlobalLight>,
    pub samplers: &'a [ColorSampler],
    pub large: bool,
    pub tail: &'a [Block],
    pub extra: &'a [ResourceBlock],
}

pub fn write_psd(
    file: &File<'_>,
    records: &[Record],
    composite: &[Vec<u8>],
    spots: &SpotPlanes,
) -> Result<Vec<u8>, String> {
    encode::write_psd(
        file.size.0,
        file.size.1,
        file.depth,
        file.color,
        file.icc,
        file.resolution,
        file.light,
        file.samplers,
        records,
        composite,
        file.large,
        file.tail,
        spots,
        file.extra,
    )
}

/// A 32-bit file, a Grayscale one when its colour is 1.
pub fn write_psd32(
    file: &File<'_>,
    records: &[Record],
    composite: &dyn Fn(&mut Vec<u8>) -> Result<(), String>,
) -> Result<Vec<u8>, String> {
    encode::write_psd32(
        file.size.0,
        file.size.1,
        file.icc,
        file.resolution,
        file.light,
        file.samplers,
        records,
        file.large,
        file.tail,
        file.color == 1,
        composite,
        file.extra,
    )
}

/// The room an 8- or 16-bit file is made with and its opening, its parts' `lens` only said: its records, their bytes, its resources, tail
/// and spot rows.
pub fn opening(
    (width, height): (u32, u32),
    [depth, color, planes]: [u32; 3],
    lens: [u64; 5],
    large: bool,
) -> (usize, Result<Vec<u8>, String>) {
    let file = encode::FileRecord::said([width, height, depth, color], planes.into(), lens, large);
    let mut capacity = 0;
    blood::psd_file_capacity(&[file], &mut capacity);
    let mut out = Vec::new();
    let layout = |fields, refusal| blood::psd_file_opening(&[file], fields, refusal);
    let made = crate::native_stream::gather(&mut out, layout, &[b"<resources>"]);
    (capacity, made.map(|()| out))
}

/// The refusal of a record whose channels hold as many bytes as `lens` say.
pub fn record_len(lens: &[u64], large: bool) -> Result<usize, String> {
    encode::said_record_len(lens, large)
}

pub fn file_fits(len: usize, large: bool) -> Result<(), String> {
    refusable(|refusal| blood::psd_file_fits(len, large, refusal)).map(|_| ())
}

// ------------------------------------------------------------- the samples --

pub fn composite8(image: &RgbaImage) -> [Vec<u8>; 4] {
    encode::composite_planes8(image)
}

/// An RGBA16 image's channels and composite of one form: 16-bit RGB, or Grayscale or Lab at a depth.
#[derive(Clone, Copy, Debug)]
pub enum Form {
    Rgb16,
    Gray { eight: bool },
    Lab { eight: bool },
}

pub fn channels(image: &PrecisionImage, form: Form, large: bool) -> Option<Channels> {
    match form {
        Form::Rgb16 => crate::psd_export16::channels16(image, large),
        Form::Gray { eight } => {
            crate::psd_export_gray::channels_gray(image, Depth { eight }, large)
        }
        Form::Lab { eight } => crate::psd_export_lab::channels_lab(image, Depth { eight }, large),
    }
}

pub fn composite(
    image: &PrecisionImage,
    (w, h): (u32, u32),
    form: Form,
) -> Result<Vec<Vec<u8>>, String> {
    match form {
        Form::Rgb16 => encode::composite_planes16(image, w, h).map(Vec::from),
        Form::Gray { eight } => {
            crate::psd_export_gray::composite_plane_gray(image, w, h, Depth { eight })
                .map(|plane| vec![plane])
        }
        Form::Lab { eight } => {
            crate::psd_export_lab::composite_planes_lab(image, w, h, Depth { eight })
        }
    }
}

pub fn flattened16(
    image: &PrecisionImage,
    (w, h): (u32, u32),
    large: bool,
) -> Result<(Channels, [Vec<u8>; 4]), String> {
    encode::flattened_planes16(image, w, h, large)
}

pub fn lab_strip_row(image: &PrecisionImage, eight: bool, y: u32) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let width = image.dimensions().0;
    crate::psd_export_lab::strip_row_lab(image, width, Depth { eight }, y, &mut out)?;
    Ok(out)
}

pub fn strip16(run: &[[u16; 4]]) -> Vec<u8> {
    let mut out = vec![0; run.len() * 8];
    blood::psd_strip16(run, &mut out);
    out
}

/// A float image's channels, or a 32-bit Grayscale one's.
pub fn channels32(image: &PrecisionImage, gray: bool) -> Option<Channels> {
    if gray {
        crate::psd_export_gray32::channels_gray32(image)
    } else {
        crate::psd_export_float::channels32(image)
    }
}

/// Its composite after `out`, a Grayscale one's, or a layered TIFF's strip.
pub fn append32(
    image: &PrecisionImage,
    (w, h): (u32, u32),
    which: usize,
    out: &mut Vec<u8>,
) -> Result<(), String> {
    match which {
        0 => crate::psd_export_float::append_composite32(image, w, h, out),
        1 => crate::psd_export_gray32::append_composite_gray32(image, w, h, out),
        _ => crate::psd_export_float::append_flat32(image, w, h, out),
    }
}

/// One component of a float run, matted or as it stands.
pub fn plane32(run: &[[f32; 4]], component: usize, matted: bool) -> Vec<u8> {
    let mut out = vec![0; run.len() * 4];
    blood::psd_plane32(run, component, matted, &mut out);
    out
}

/// A run of one plane's codes at a depth, an ink's inverted, and as 32-bit coverage.
pub fn codes(run: &[u16], eight: bool, inverted: bool) -> Vec<u8> {
    (Depth { eight }).plane(run.len(), std::iter::once(run), inverted)
}

pub fn mask32(run: &[u16]) -> Vec<u8> {
    crate::psd_export_float::mask_plane32(run.len(), std::iter::once(run))
}

/// A CMYK run's alpha and its four inks.
pub fn ink_planes(run: &[[u16; 5]], eight: bool) -> [Vec<u8>; 5] {
    [4, 0, 1, 2, 3].map(|k| {
        let mut out = vec![0; run.len() * if eight { 1 } else { 2 }];
        blood::psd_plane_ink(run, k, eight, &mut out);
        out
    })
}

/// A composited CMYK run's five planes, or its strip.
pub fn ink_composite(run: &[[f32; 5]], eight: bool, tiff: bool) -> Vec<Vec<u8>> {
    let bytes = run.len() * if eight { 1 } else { 2 };
    if tiff {
        let mut out = vec![0; 5 * bytes];
        blood::psd_strip_ink(run, eight, &mut out);
        return vec![out];
    }
    (0..5)
        .map(|k| {
            let mut out = vec![0; bytes];
            blood::psd_composite_ink(run, k, eight, &mut out);
            out
        })
        .collect()
}

// ----------------------------------------------------------- the preflight --

#[derive(Clone, Debug)]
pub struct Mask {
    pub size: (u32, u32),
    pub density: f32,
    pub feather: f32,
    pub linked: bool,
    pub vector: bool,
}

#[derive(Clone, Debug)]
pub struct Style {
    pub effects: Vec<String>,
    pub fill_opacity: f32,
    pub blend_if: Vec<BlendIfChannel>,
    pub knockout: Knockout,
    pub blend_interior: bool,
    pub masked: bool,
    pub clip_base: bool,
    pub bake: Option<String>,
    pub writes_effects: bool,
    pub block_bytes: u64,
}

/// An adjustment's record: its key, kind, what it leaves out, and its body's and its companion's lengths.
#[derive(Clone, Debug)]
pub struct Encoded {
    pub key: [u8; 4],
    pub kind: &'static str,
    pub unwritten: Option<&'static str>,
    pub body: usize,
    pub companion: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct Adjustment {
    pub op: String,
    pub encoded: Option<Encoded>,
    /// The nearest enclosing group a baked one cannot follow; `None` in a CMYK document.
    pub inside: Option<Option<String>>,
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    /// It is a group, visible, clipped, described, has a retained source, a warp, a lock and a link group.
    pub flags: [bool; 8],
    pub blend: BlendMode,
    pub opacity: f32,
    pub offset: (i32, i32),
    pub plane: (u64, u64),
    pub mask: Option<Mask>,
    pub adjustment: Option<Adjustment>,
    pub style: Option<Style>,
}

#[derive(Clone, Debug)]
pub struct Inventory {
    pub size: (u32, u32),
    pub sample_bytes: u64,
    /// CMYK, Grayscale and Lab.
    pub mode: [bool; 3],
    pub profile_bytes: u64,
    pub tail_bytes: u64,
    pub profile_name: String,
    pub resolution: Resolution,
    pub channels: usize,
    pub spots: (u64, u64),
    /// It has guides, lost sampler sizes, metadata, a light of its own and a bottom that cannot be written.
    pub has: [bool; 5],
    pub comps: [usize; 2],
    pub narrowed: [usize; 3],
    pub path_losses: Vec<String>,
    pub entries: Vec<Entry>,
}

#[derive(Debug, PartialEq)]
pub struct Report {
    pub refusal: Option<String>,
    pub losses: Vec<String>,
    pub observations: Vec<String>,
    /// Layers, groups, the worst case, the stamps' scratch and the held bytes.
    pub numbers: [u64; 5],
}

fn entry<'a>(of: &'a Entry) -> preflight::ExportEntry<'a> {
    let [group, visible, clipped, described, retained_source, warp, locked, link_group] = of.flags;
    let encoded = |e: &Encoded| psd_adjustment::Encoded {
        key: e.key,
        kind: e.kind,
        body: vec![0; e.body],
        unwritten: e.unwritten,
        companion: e.companion.map(|len| (*b"CgEd", vec![0; len])),
    };
    preflight::ExportEntry {
        name: &of.name,
        group,
        visible,
        clipped,
        blend: of.blend,
        opacity: of.opacity,
        offset: of.offset,
        plane: of.plane,
        mask: of.mask.as_ref().map(|m| preflight::ExportMask {
            width: m.size.0,
            height: m.size.1,
            density: m.density,
            feather: m.feather,
            linked: m.linked,
            vector: m.vector,
        }),
        adjustment: of.adjustment.as_ref().map(|a| preflight::ExportAdjustment {
            op: &a.op,
            encoded: a.encoded.as_ref().map(encoded),
            place: a.inside.as_ref().map(|inside| preflight::Place {
                clipped,
                inside: inside.as_deref(),
            }),
        }),
        style: of.style.clone().map(|s| preflight::ExportStyle {
            effects: s.effects,
            fill_opacity: s.fill_opacity,
            blend_if: s.blend_if,
            knockout: s.knockout,
            blend_interior: s.blend_interior,
            masked: s.masked,
            clip_base: s.clip_base,
            bake: s.bake,
            writes_effects: s.writes_effects,
            block_bytes: s.block_bytes,
        }),
        described,
        retained_source,
        warp,
        locked,
        link_group,
    }
}

/// The reopen's own limit, which a sentence names.
pub fn import_envelope_bytes() -> u64 {
    crate::psd_layer_pixels::import_envelope_bytes()
}

/// The report of a file of `container` at two limits, the file's and the reopen's.
pub fn report(
    of: &Inventory,
    container: LayeredContainer,
    layers: bool,
    [max_file_bytes, envelope]: [u64; 2],
) -> Report {
    let mut entries = preflight::Entries::default();
    entries.set_path_losses(of.path_losses.clone());
    for one in &of.entries {
        entries.push(entry(one), if of.mode[0] { 5 } else { 4 });
    }
    let inventory = preflight::ExportInventory {
        width: of.size.0,
        height: of.size.1,
        sample_bytes: of.sample_bytes,
        cmyk: of.mode[0],
        gray: of.mode[1],
        lab: of.mode[2],
        profile_bytes: of.profile_bytes,
        tail_bytes: of.tail_bytes,
        profile_name: of.profile_name.clone(),
        resolution: of.resolution,
        channels: of.channels,
        spot_channels: of.spots.0,
        spot_name_units: of.spots.1,
        has_guides: of.has[0],
        sampler_sizes_lost: of.has[1],
        comps: of.comps[0],
        comps_written: of.comps[1],
        comps_narrowed: Narrowed {
            refused: of.narrowed[0],
            rasterized: of.narrowed[1],
            keys: of.narrowed[2],
        },
        has_metadata: of.has[2],
        nondefault_global_light: of.has[3],
        background_unwritable: of.has[4],
        entries,
    };
    let mode = if layers {
        preflight::PsdExportMode::Layers
    } else {
        preflight::PsdExportMode::Flattened
    };
    let made = preflight::preflight(inventory, container, mode, max_file_bytes, envelope);
    Report {
        refusal: made.refusal,
        losses: made.losses,
        observations: made.observations,
        numbers: [
            made.layer_count as u64,
            made.group_count as u64,
            made.worst_case_bytes,
            made.bake_scratch_bytes,
            made.held_bytes,
        ],
    }
}

pub fn limitations(container: LayeredContainer, depth: Option<u16>) -> Vec<String> {
    depth.map_or_else(
        || preflight::cmyk_general_limitations(container),
        |depth| preflight::general_limitations(container, depth),
    )
}

/// The sentence a Grayscale, a 32-bit Grayscale, a Duotone or a Lab report has in place of the first, and a Lab one's second.
pub fn mode_limitation(which: u32, container: LayeredContainer) -> String {
    Lists::text(|context| blood::psd_mode_limitation(which, container as u32, context))
}

pub fn blend_key(mode: BlendMode) -> [u8; 4] {
    preflight::blend_key(mode)
}

/// Whether a file carries the spot channels of a `[Lab, Grayscale]` document: a layered one, or a flat TIFF.
pub fn spots_written(
    [lab, gray]: [bool; 2],
    sample_bytes: u64,
    container: Option<LayeredContainer>,
) -> bool {
    let file = container.map_or(preflight::SpotFile::FlatTiff, preflight::SpotFile::Layered);
    preflight::spots_written_for(lab, gray, sample_bytes, file)
}

pub fn spots_capacity(planes: usize) -> usize {
    preflight::spots_capacity(planes)
}

pub fn spot_bytes(written: u64, units: u64, row_bytes: u64, height: u64, large: bool) -> u64 {
    preflight::spot_bytes(written, units, row_bytes, height, large)
}

pub fn oversize_refusal(name: &str, width: u64, height: u64) -> String {
    crate::psd_export_rasterize::oversize_refusal(name, width, height)
}

pub fn layer_refusal(which: u32, name: &str, word: &str) -> String {
    Lists::text(|context| {
        blood::psd_layer_refusal(which, name.as_bytes(), word.as_bytes(), context)
    })
}

pub fn composite_scratch(container: LayeredContainer, size: (u32, u32), sample_bytes: u64) -> u64 {
    preflight::rgb_composite_scratch(container, size.0, size.1, sample_bytes)
}

/// The plans of one save, by mode: RGB's, a Lab PSD's and TIFF's, a Grayscale and a Duotone file's, CMYK's and a 32-bit one's. `of` is the
/// worst case, the held bytes, the stamps', the encoder's, the mode's own scratch, the canvas and the sample bytes.
pub fn plans(of: [u64; 8]) -> ([u64; 6], Result<u64, String>) {
    let plan = || preflight::PlanRecord {
        worst_case_bytes: of[0],
        held_bytes: of[1],
        bake_scratch_bytes: of[2],
        wide_bytes: of[3],
        scratch: of[4],
        width: of[5],
        height: of[6],
        sample_bytes: of[7],
    };
    let mut out = [0; 6];
    let [working, lab, lab_tiff, gray, duotone, cmyk] = &mut out;
    blood::psd_working_plan(&[plan()], working);
    blood::psd_lab_plan(&[plan()], false, lab);
    blood::psd_lab_plan(&[plan()], true, lab_tiff);
    blood::psd_gray_plan(&[plan()], false, gray);
    blood::psd_gray_plan(&[plan()], true, duotone);
    blood::psd_cmyk_plan(&[plan()], cmyk);
    let mut float = 0;
    let made = refusable(|refusal| blood::psd_float_plan(&[plan()], &mut float, refusal));
    (out, made.map(|_| float))
}

pub fn style_bytes(effects: u64, small: u64, ranges: u64, ink: bool) -> u64 {
    crate::psd_export_rasterize::style_bytes(effects, small, ranges, ink)
}
