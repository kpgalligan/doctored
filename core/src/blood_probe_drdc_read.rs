//! The byte native file's reader, the readers of its larger tables and what they ask of a stack, a mask and a warp, for
//! `core/tests/blood_drdc_read.rs` and `blood_drdc_readers.rs`: each through its own adapter under plain types.

use super::probe_native::{over, Input, Read};
use crate::blood_host::refusable;
use crate::doc::DrDocument;
use crate::doc_comps::LayerComp;
use crate::doc_mask::MaskProperties;
use crate::gen_variations::GeneratedVariations;
use crate::job_control::{DrJobControl, JobContext};
use crate::native_sources::Master;
use crate::native_stream::NativeFile;
use crate::path_native::{TableMask, TablePlane};
use crate::warp::{WarpField, WarpFilter, WarpTarget};

// --------------------------------------------------------------- a whole file --

/// The file at `path` as the byte reader opens it, cut to `cut` bytes once it is open, and its positional reads.
pub fn open(
    path: &str,
    cut: Option<u64>,
    control: &DrJobControl,
) -> (Result<DrDocument, String>, u64) {
    let file = match NativeFile::open_byte(path) {
        Ok(file) => file,
        Err(why) => return (Err(why), 0),
    };
    if let Some(length) = cut {
        let file = std::fs::OpenOptions::new().write(true).open(path);
        file.and_then(|file| file.set_len(length))
            .expect("the file is the test's own");
    }
    let made = crate::drdc::parse_native(&file, JobContext::new(control));
    (made, file.reads())
}

/// [`rest`]'s answer.
pub type Rest = (Vec<[u32; 3]>, [usize; 2], bool, Option<(u64, u32)>);

/// What a document holds that is not its own to tell: its colour samplers, each its place and its size, how many comps and paths
/// it has, whether it is in linear light, and the layer of its Background mark with the mark's role.
pub fn rest(document: &DrDocument) -> Rest {
    let samplers = document.color_samplers.iter();
    let background = document.background.as_ref();
    (
        samplers.map(|s| [s.x, s.y, s.sample_size.into()]).collect(),
        [document.comps.len(), document.paths.entries.len()],
        document.linear_light.is_some(),
        background.map(|mark| (mark.layer, mark.role.code())),
    )
}

pub fn claim(word: u32, has: bool, carries: bool) -> Result<(), String> {
    crate::drdc::claim(word, has, carries)
}

pub fn ended(words: &[u32], word: u32, remaining: usize) -> Result<(), String> {
    refusable(|refusal| super::native_ended(words, word, remaining, refusal)).map(|_| ())
}

pub fn mask_pixels(masks: u64, parts: &[[u32; 2]]) -> Result<(), String> {
    refusable(|refusal| super::drdc_mask_pixels(masks, parts, refusal)).map(|_| ())
}

fn masters(held: &[((u32, u32), u32)]) -> Vec<Master> {
    (held.iter())
        .map(|&(size, depth)| Master::new(size, depth))
        .collect()
}

/// A WARP table's originals beside the layers' pixels and their masks', `planes` channels of the canvas and the masters, each its
/// size and its depth.
pub fn warp_capacity(
    originals: u64,
    totals: [u64; 2],
    canvas: [u32; 2],
    planes: usize,
    held: &[((u32, u32), u32)],
) -> Result<(), String> {
    let masters = masters(held);
    let sum =
        |refusal| super::drdc_warp_capacity(originals, &totals, &canvas, planes, &masters, refusal);
    refusable(sum).map(|_| ())
}

/// What a document counts for its reopen plan; `assets` as [`warp_capacity`]'s masters, `channels` the canvas's width or none.
#[derive(Clone, Debug, Default)]
pub struct Counted {
    pub total: u64,
    pub absent: Vec<u64>,
    pub written: Vec<u64>,
    pub adopted: Vec<u64>,
    pub widths: Vec<u32>,
    pub channels: Option<u32>,
    pub assets: Vec<((u32, u32), u32)>,
    pub bounds: [u64; 2],
}

pub fn reopen_plan(c: &Counted) -> Result<[u64; 3], String> {
    let (assets, mut out) = (masters(&c.assets), [0; 3]);
    refusable(|refusal| {
        super::drdc_reopen_plan(
            c.total,
            &c.absent,
            &c.written,
            &c.adopted,
            &c.widths,
            c.channels.as_slice(),
            &assets,
            &c.bounds,
            &mut out,
            refusal,
        )
    })?;
    Ok(out)
}

// ------------------------------------------------------ a stack, a mask, a warp --

/// Whether entries at these depths, each a group or not, make a stack.
pub fn structure(entries: &[(u16, bool)]) -> bool {
    let entry = |&(depth, group): &(u16, bool)| u32::from(depth) | u32::from(group) << 16;
    let (entries, mut valid): (Vec<_>, _) = (entries.iter().map(entry).collect(), false);
    super::group_structure(&entries, &mut valid);
    valid
}

/// A mask's sigma, its padded size and whether it may have these properties at `size`.
pub fn mask(
    density: f32,
    feather: f32,
    outside: u8,
    size: (u32, u32),
) -> (f32, Option<(u32, u32, u32)>, bool) {
    let mut p = MaskProperties::at((0, 0));
    p.density = density;
    p.feather = feather;
    p.outside_coverage = outside;
    (p.sigma(), p.padded_dimensions(size), p.valid(size))
}

pub type Rect = (i32, i32, u32, u32);

/// Everything a field answers of a rectangle: whether it may be one, whether it moves nothing, its faults, whether it may take the
/// rectangle, where its nodes go, and where it takes the rectangle. A field that is no lattice has no faults and no points.
#[derive(Debug, PartialEq)]
pub struct Warped {
    pub valid: Result<(), String>,
    pub identity: bool,
    pub faults: Vec<[usize; 3]>,
    pub valid_for: Result<(), String>,
    pub points: Vec<[u64; 2]>,
    pub bounds: Result<Rect, String>,
}

pub fn warped(field: &WarpField, rect: Rect) -> Warped {
    let valid = field.validate();
    let (mut faults, mut points) = (Vec::new(), Vec::new());
    if valid.is_ok() {
        let found = field.contraction_faults(rect);
        faults.extend(found.iter().map(|f| [f.column, f.row, f.component]));
        points.extend(field.points(rect).iter().map(|p| p.map(f64::to_bits)));
    }
    Warped {
        valid,
        identity: field.identity(),
        faults,
        valid_for: field.validate_for_rect(rect),
        points,
        bounds: field.bounds(rect),
    }
}

pub fn node_range(
    field: &WarpField,
    rects: &[Rect],
    node: usize,
    component: usize,
) -> Option<[f64; 2]> {
    field.node_range(rects, node, component)
}

// --------------------------------------------------------- the larger tables --

/// The comps of a file, with what each entry is bound to: none for a stale one, else whether it is an index, and the index or the id.
pub type Comps = (Vec<LayerComp>, Vec<Vec<Option<(bool, u64)>>>);

pub fn comps(
    input: Input<'_>,
    records: usize,
    has_ids: bool,
    control: &DrJobControl,
) -> (Read<Comps>, u64) {
    use crate::comps_native::CompBinding;
    over(input, 0, |reader| {
        let job = JobContext::new(control);
        let (comps, bindings) = crate::comps_native::parse(reader, records, has_ids, job)?;
        let bound = |b: &CompBinding| match *b {
            CompBinding::Stale => None,
            CompBinding::Index(index) => Some((true, index as u64)),
            CompBinding::Id(id) => Some((false, id)),
        };
        let bindings = bindings.iter().map(|b| b.iter().map(bound).collect());
        Ok((comps, bindings.collect()))
    })
}

/// What a layer offers the variations' reader: its raster, whether it holds a generated tag, and its mask's size and place.
pub type Offered = ((u32, u32), bool, Option<((u32, u32), (i32, i32))>);

pub fn variations(
    input: Input<'_>,
    ink: bool,
    offered: &[Option<Offered>],
) -> (Read<Vec<(usize, GeneratedVariations)>>, u64) {
    over(input, 0, |reader| {
        crate::generated_native::parse(reader, offered.len(), ink, |index| {
            let (raster, tagged, mask) = offered[index]?;
            Some(crate::generated_native::Candidate {
                raster,
                tagged,
                mask,
            })
        })
    })
}

/// Why a picture's tag is refused, which its JSON decides.
pub fn tag_refusal(tag: &str) -> Option<String> {
    crate::doc_gen_fill::check_tag(tag).err()
}

/// A vector mask of a PATH table: its layer, the anchors of its shape, whether it is enabled and linked, the plane its raster part
/// names while that is not read, and the part.
#[derive(Clone, Debug, PartialEq)]
pub struct MaskRead {
    pub layer: usize,
    pub anchors: usize,
    pub flags: [bool; 2],
    pub named: Option<usize>,
    pub raster: Option<RasterRead>,
}

/// A raster part: its place, whether it is linked and enabled, its density's and its feather's bits, what it covers outside itself,
/// and its plane's size and samples.
#[derive(Clone, Debug, PartialEq)]
pub struct RasterRead {
    pub offset: (i32, i32),
    pub flags: [bool; 2],
    pub numbers: [u32; 2],
    pub outside: u8,
    pub plane: Option<((u32, u32), Vec<u8>)>,
}

fn mask_read(mask: &TableMask<'_>, named: Option<usize>) -> MaskRead {
    let raster = mask.raster.as_ref().map(|r| RasterRead {
        offset: r.offset,
        flags: [r.linked, r.enabled],
        numbers: [r.density.to_bits(), r.feather.to_bits()],
        outside: r.outside,
        plane: r.plane.as_ref().map(|(size, plane)| match plane {
            TablePlane::Raw(bytes) => (*size, bytes.to_vec()),
            _ => unreachable!("a file's plane is its own bytes"),
        }),
    });
    MaskRead {
        layer: mask.layer,
        anchors: mask.shape.anchor_count(),
        flags: [mask.enabled, mask.linked],
        named,
        raster,
    }
}

/// A PATH table's paths by their names and anchors, and its masks.
pub type Paths = (Vec<(String, usize)>, Vec<MaskRead>);

/// What the table's JSON says, which Rust decides on both sides, and why its paths beside its masks' anchors are no document's list.
pub fn path_json(text: &[u8], layers: usize) -> Result<(Paths, Option<String>), String> {
    let (list, masks, anchors) = crate::path_native::from_json(text, layers)?;
    let paths = (list.iter()).map(|e| (e.name.clone(), e.shape.anchor_count()));
    let masks = (masks.iter()).map(|(mask, named)| mask_read(mask, *named));
    let refusal = crate::doc_path::list_refusal(&list, anchors);
    Ok(((paths.collect(), masks.collect()), refusal))
}

pub fn paths(input: Input<'_>, layers: usize, sample_bytes: usize) -> (Read<Paths>, u64) {
    over(input, 0, |reader| {
        let table = crate::path_native::parse(reader, layers, sample_bytes)?;
        let paths = (table.entries.iter()).map(|e| (e.name.clone(), e.shape.anchor_count()));
        let masks = table.masks.iter().map(|mask| mask_read(mask, None));
        Ok((paths.collect(), masks.collect()))
    })
}

/// A plane's place and its size.
pub type Placed = ((i32, i32), (u32, u32));
/// What a layer shows without its warp: its pixels, and its mask with whether it is linked and what it covers outside itself.
pub type Fallback = (Option<Placed>, Option<(Placed, bool, u8)>);

/// An entry of a WARP table: its layer, whether it is its mask's, bicubic and its mask linked, what the mask covers outside itself,
/// its lattice, its displacements' bits and its originals.
#[derive(Clone, Debug, PartialEq)]
pub struct WarpRead {
    pub layer: usize,
    pub form: [bool; 3],
    pub outside: u8,
    pub lattice: [u32; 2],
    pub displacements: Vec<[u64; 2]>,
    pub originals: [Option<(Placed, Vec<u8>)>; 2],
}

/// The table's entries and its originals' bytes.
pub fn warps(
    input: Input<'_>,
    sample_bytes: u64,
    cap: u64,
    fallbacks: &[Option<Fallback>],
) -> (Read<(Vec<WarpRead>, u64)>, u64) {
    use crate::warp_native::{Fallback, RawPlane};
    over(input, 0, |reader| {
        let fallback = |index: usize| {
            let (pixels, mask) = fallbacks.get(index).copied().flatten()?;
            let mask = mask.map(|((at, size), linked, outside)| (at, size, linked, outside));
            Some(Fallback { pixels, mask })
        };
        let (entries, total) =
            crate::warp_native::parse(reader, fallbacks.len(), sample_bytes, cap, fallback)?;
        let original = |p: RawPlane<'_>| ((p.offset, p.dimensions), p.bytes.to_vec());
        let entries = entries.iter().map(|e| WarpRead {
            layer: e.index,
            form: [
                e.target == WarpTarget::Mask,
                e.field.filter == WarpFilter::Bicubic,
                e.linked_mask,
            ],
            outside: e.mask_outside,
            lattice: [e.field.columns, e.field.rows],
            displacements: (e.field.displacements.iter())
                .map(|d| d.map(f64::to_bits))
                .collect(),
            originals: [e.pixels.map(original), e.mask.map(original)],
        });
        Ok((entries.collect(), total))
    })
}
