//! Conditional `PATH` table: the document's PATHS and its VECTOR
//! MASKS in `.rz`, at both depths, with one framing.
//!
//! Byte word **74** is the FIRST word inside the identity wrapper 45, ahead
//! of every other conditional word (`45 -> (74) -> (73) -> (72) -> (71) ->
//! …`), and typed word **75** the first inside 46 (`46 -> (75) -> (71) ->
//! (70) -> …`). Tables close in reverse, so `PATH` is the LAST table before
//! `LIDS`: byte `… RSPR -> CSMP -> PATH -> LIDS`, typed `… LGLT -> CSMP ->
//! PATH -> LIDS` (after the read-only `SOCT`/`SOSM` tables of an old file).
//! Both 12E-1 invariants hold — 45/46 is still the first word of every file
//! and `LIDS` the last table — so the host's version sniffer and the
//! identity peel are untouched.
//!
//! Wire format, little-endian: `PATH`, u32 schema = 1, u32 JSON length
//! (1…`drdc::MAX_DRDC_META_LEN`), that many bytes of UTF-8 JSON, a u32 plane
//! count, then per plane u32 width, u32 height and the raw coverage (one u8
//! a sample at byte depth, one little-endian u16 at high depth). The JSON is
//!
//! ```text
//! {"paths":[{"name":s,"kind":"work"|"saved", …shape}],
//!  "vector_masks":[{"layer":i,"enabled":b,"linked":b, …shape,
//!     "raster":null|{"plane":i|null,"x":i32,"y":i32,"linked":b,
//!                    "density":f,"feather":f,"outside":0|255,"enabled":b}}]}
//! ```
//!
//! with `doc_path::entry_value`'s entries (no ids) and `path_geometry`'s
//! shape keys; the clipping path's entry adds `"clipping":{"tail":hex}`,
//! which word 114 licenses (`clipping_path_native`, checked by each depth's
//! reader once this table is read), and a shape holding per-subpath
//! operations gives each subpath an `"op"`, which word 116 licenses
//! (`subpath_ops_native`, checked the same way; [`encoded_bound`] charges
//! the key per subpath only then). A vector mask names its layer by its bottom-first record
//! index, and only a LIVE one is written (`doc_vector_mask`). The layer's
//! own mask record in the file is the BAKED plane, which is what makes the
//! picture independent of this table; the table adds the shape, the flags
//! and the raster part. A raster part's `plane` indexes the planes after the
//! JSON, each plane named by exactly one raster part; `null` says the raster
//! part IS the layer's stored mask (the slot holds it verbatim, the shape
//! being disabled or empty). The table is written ONLY when the document
//! holds a path or a live vector mask, so any other document is
//! byte-for-byte the file the prior writer made.
//!
//! The reader REFUSES every broken claim — a bad tag or schema, a length of
//! 0 or past the cap, JSON that is not the shape above, an empty table, a
//! shape `PathShape::from_value` refuses, a list `doc_path::list_refusal`
//! refuses (the anchor cap counts the vector-mask shapes), a vector mask
//! naming no layer or a layer twice, a plane count or plane index that does
//! not pair up, and a plane or raster-part property outside the mask rules —
//! before a single PNG decodes. Whether a record AGREES with its layer's
//! stored mask is the depth reader's check, once the layers are known. Path
//! ids are not stored; a reopen mints fresh ones (`doc_path::normalized`).
//! The writer enforces the reader's caps, and
//! `doc_path::MAX_DOCUMENT_PATH_ANCHORS` is sized so no document's JSON
//! exceeds the length cap.
//!
//! An older BYTE build refuses a 74 file as "unsupported DRDC version 74";
//! an older TYPED build refuses a `46, 75` file with its generic "not a
//! supported … high-depth DRDC document" sentence.
//!
//! What a list and its planes take, the framing around the JSON and the checks of a plane's size are Blood's
//! (`blood/path_native.blood`), both ways; the JSON, both ways too, and the samples are here.

use std::collections::HashSet;

use serde_json::{json, Map, Value};

use crate::blood;
use crate::doc_mask::MaskProperties;
use crate::doc_path::{entries_from_value, entry_value, list_refusal, normalized, PathEntry};
use crate::drdc::Reader;
use crate::native_stream::{gather, laid, put_laid, put_words};
use crate::path_geometry::PathShape;

pub(crate) const BYTE_VERSION: u32 = 74;
pub(crate) const PRECISION_VERSION: u32 = 75;

const INVALID_MASKS: &str = "invalid native path table vector mask section";

/// A raster part's coverage, in whichever form its side holds it.
pub(crate) enum TablePlane<'a> {
    /// As a file stores it: `width * height` samples of the table's depth.
    Raw(&'a [u8]),
    /// A byte document's plane.
    Bytes(crate::gray_raster::GrayRaster),
    /// A typed document's plane.
    Words(crate::precision_mask::PrecisionPlane),
}

/// A vector mask's raster part as the table stores it.
pub(crate) struct TableRaster<'a> {
    /// Its own plane and that plane's dimensions, or `None` when the raster
    /// part is the layer's stored mask.
    pub(crate) plane: Option<((u32, u32), TablePlane<'a>)>,
    pub(crate) offset: (i32, i32),
    pub(crate) linked: bool,
    pub(crate) density: f32,
    pub(crate) feather: f32,
    pub(crate) outside: u8,
    pub(crate) enabled: bool,
}

impl TableRaster<'_> {
    /// The raster part's mask properties.
    pub(crate) fn properties(&self) -> MaskProperties {
        let mut properties = MaskProperties::at(self.offset);
        properties.linked = self.linked;
        properties.density = self.density;
        properties.feather = self.feather;
        properties.outside_coverage = self.outside;
        properties
    }
}

/// One vector mask as the table stores it.
pub(crate) struct TableMask<'a> {
    /// The layer's bottom-first record index.
    pub(crate) layer: usize,
    pub(crate) shape: PathShape,
    pub(crate) enabled: bool,
    pub(crate) linked: bool,
    pub(crate) raster: Option<TableRaster<'a>>,
}

/// What [`parse`] reads.
pub(crate) struct ParsedTable<'a> {
    pub(crate) entries: Vec<PathEntry>,
    pub(crate) masks: Vec<TableMask<'a>>,
}

impl ParsedTable<'_> {
    /// The table of a file without one.
    pub(crate) fn empty() -> Self {
        ParsedTable {
            entries: Vec::new(),
            masks: Vec::new(),
        }
    }

    /// The pixels of the raster-part planes the table carries: mask planes
    /// the reader's totals must count.
    pub(crate) fn plane_dimensions(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        self.masks
            .iter()
            .filter_map(|mask| Some(mask.raster.as_ref()?.plane.as_ref()?.0))
    }
}

/// A list and its masks by what they hold (`Outline` in `blood/path_native.blood`).
#[repr(C)]
pub(crate) struct Outline {
    pub(crate) entries: u64,
    pub(crate) masks: u64,
    pub(crate) names: u64,
    pub(crate) subpaths: u64,
    pub(crate) anchors: u64,
    pub(crate) clipping: u64,
    pub(crate) ops: u64,
}

fn outline(list: &[PathEntry], masks: &[TableMask<'_>]) -> Outline {
    let shapes = list
        .iter()
        .map(|e| &e.shape)
        .chain(masks.iter().map(|m| &m.shape));
    let (subpaths, anchors) = shapes.fold((0, 0), |(s, a), shape| {
        (
            s + shape.subpaths.len() as u64,
            a + shape.anchor_count() as u64,
        )
    });
    Outline {
        entries: list.len() as u64,
        masks: masks.len() as u64,
        names: list.iter().map(|e| e.name.len() as u64).sum(),
        subpaths,
        anchors,
        clipping: crate::clipping_path_native::carries(list).into(),
        ops: crate::subpath_ops_native::carries(list, masks).into(),
    }
}

/// The sizes of the planes `masks` carry.
fn plane_sizes(masks: &[TableMask<'_>]) -> Vec<[u32; 2]> {
    masks
        .iter()
        .filter_map(|mask| Some(mask.raster.as_ref()?.plane.as_ref()?.0.into()))
        .collect()
}

/// [`encoded_bound`] and [`transient_bound`].
fn sizes(list: &[PathEntry], masks: &[TableMask<'_>], sample_bytes: u64) -> [u64; 2] {
    let mut out = [0; 2];
    let (outline, planes) = ([outline(list, masks)], plane_sizes(masks));
    blood::path_sizes(&outline, &planes, sample_bytes, &mut out);
    out
}

/// An upper bound on the table's encoded size; 0 when there is nothing to
/// write. It depends only on counts, name lengths and plane dimensions —
/// never on a coordinate's digits — so it also bounds the table of the same
/// list after any geometry op, which is what lets a geometry plan charge the
/// current list.
pub(crate) fn encoded_bound(list: &[PathEntry], masks: &[TableMask<'_>], sample_bytes: u64) -> u64 {
    sizes(list, masks, sample_bytes)[0]
}

/// What writing or reading the table holds beside the file's own bytes; 0
/// when there is nothing to write.
pub(crate) fn transient_bound(
    list: &[PathEntry],
    masks: &[TableMask<'_>],
    sample_bytes: u64,
) -> u64 {
    sizes(list, masks, sample_bytes)[1]
}

/// One mask's JSON record; `plane` is the index its raster part's own plane
/// takes.
fn mask_value(mask: &TableMask<'_>, plane: Option<usize>) -> Value {
    let mut value = mask.shape.to_value();
    if let Value::Object(object) = &mut value {
        object.insert("layer".into(), json!(mask.layer));
        object.insert("enabled".into(), json!(mask.enabled));
        object.insert("linked".into(), json!(mask.linked));
        object.insert(
            "raster".into(),
            match &mask.raster {
                None => Value::Null,
                Some(raster) => json!({
                    "plane": plane,
                    "x": raster.offset.0,
                    "y": raster.offset.1,
                    "linked": raster.linked,
                    "density": raster.density,
                    "feather": raster.feather,
                    "outside": raster.outside,
                    "enabled": raster.enabled,
                }),
            },
        );
    }
    value
}

/// Whether `dimensions` can be a mask plane.
fn plane_fits((w, h): (u32, u32)) -> bool {
    let mut fits = false;
    blood::path_plane_fits(w, h, &mut fits);
    fits
}

/// The table, or an empty Vec when there is nothing to write. It re-checks
/// the reader's rules so the writer never emits a file its reader refuses.
/// `sample_bytes` is 1 at byte depth and 2 at high depth.
pub(crate) fn encode(
    list: &[PathEntry],
    masks: &[TableMask<'_>],
    sample_bytes: u64,
) -> Result<Vec<u8>, String> {
    if list.is_empty() && masks.is_empty() {
        return Ok(Vec::new());
    }
    let mask_anchors: usize = masks.iter().map(|m| m.shape.anchor_count()).sum();
    if let Some(reason) = list_refusal(list, mask_anchors) {
        return Err(reason);
    }
    let shapes = list
        .iter()
        .map(|e| &e.shape)
        .chain(masks.iter().map(|m| &m.shape));
    if let Some(reason) = shapes.into_iter().find_map(PathShape::refusal) {
        return Err(reason);
    }
    let paths: Vec<Value> = list.iter().map(|e| entry_value(e, false)).collect();
    let mut planes = Vec::new();
    let mut records = Vec::with_capacity(masks.len());
    for mask in masks {
        let own = mask.raster.as_ref().and_then(|r| r.plane.as_ref());
        if let Some((dimensions, _)) = own {
            let valid = mask
                .raster
                .as_ref()
                .is_some_and(|r| r.properties().valid(*dimensions));
            if !plane_fits(*dimensions) || !valid {
                return Err("a vector mask's raster part is not a valid mask".into());
            }
        }
        records.push(mask_value(mask, own.map(|_| planes.len())));
        if let Some(plane) = own {
            planes.push(plane);
        }
    }
    let text = json!({ "paths": paths, "vector_masks": records }).to_string();
    let (sizes, mut bound) = (plane_sizes(masks), 0);
    let head = laid(|fields, refusal| {
        blood::path_head(
            text.len(),
            &sizes,
            sample_bytes,
            &mut bound,
            fields,
            refusal,
        )
    })?;
    let mut output = crate::drdc_save_plan::reserved(bound)?;
    put_laid(&mut output, &head, &[text.as_bytes()])?;
    for ((w, h), plane) in planes {
        let (held, held_sample) = match plane {
            TablePlane::Raw(bytes) => (bytes.len() as u64, sample_bytes),
            TablePlane::Bytes(plane) => (plane.byte_len(), 1),
            TablePlane::Words(plane) => (plane.storage_bytes(), 2),
        };
        let layout = |fields, refusal| {
            blood::path_plane(&[*w, *h], sample_bytes, held, held_sample, fields, refusal)
        };
        gather(&mut output, layout, &[])?;
        match plane {
            TablePlane::Raw(bytes) => output.extend_from_slice(bytes),
            TablePlane::Bytes(plane) => plane.runs().for_each(|run| output.extend_from_slice(run)),
            TablePlane::Words(plane) => plane.runs().for_each(|run| put_words(&mut output, run)),
        }
    }
    Ok(output)
}

fn field<'v>(object: &'v Map<String, Value>, key: &str) -> Result<&'v Value, String> {
    object.get(key).ok_or_else(|| INVALID_MASKS.to_string())
}

fn boolean(object: &Map<String, Value>, key: &str) -> Result<bool, String> {
    field(object, key)?
        .as_bool()
        .ok_or_else(|| INVALID_MASKS.to_string())
}

fn integer(object: &Map<String, Value>, key: &str) -> Result<i64, String> {
    field(object, key)?
        .as_i64()
        .ok_or_else(|| INVALID_MASKS.to_string())
}

fn number(object: &Map<String, Value>, key: &str) -> Result<f32, String> {
    field(object, key)?
        .as_f64()
        .map(|v| v as f32)
        .filter(|v| v.is_finite())
        .ok_or_else(|| INVALID_MASKS.to_string())
}

/// One `vector_masks` record, its raster part's plane still an index.
fn mask_from_value(
    value: &Value,
    layer_count: usize,
) -> Result<(TableMask<'static>, Option<usize>), String> {
    let invalid = || INVALID_MASKS.to_string();
    let object = value.as_object().ok_or_else(invalid)?;
    let layer = usize::try_from(integer(object, "layer")?)
        .ok()
        .filter(|&layer| layer < layer_count)
        .ok_or_else(invalid)?;
    let shape = PathShape::from_value(value)
        .map_err(|reason| format!("invalid native path table: {reason}"))?;
    let mut plane = None;
    let raster = match field(object, "raster")? {
        Value::Null => None,
        Value::Object(raster) => {
            plane = match field(raster, "plane")? {
                Value::Null => None,
                index => Some(
                    index
                        .as_u64()
                        .and_then(|i| usize::try_from(i).ok())
                        .ok_or_else(invalid)?,
                ),
            };
            let offset =
                |key| i32::try_from(integer(raster, key)?).map_err(|_| INVALID_MASKS.to_string());
            let outside = u8::try_from(integer(raster, "outside")?)
                .ok()
                .filter(|v| matches!(v, 0 | 255))
                .ok_or_else(invalid)?;
            Some(TableRaster {
                plane: None,
                offset: (offset("x")?, offset("y")?),
                linked: boolean(raster, "linked")?,
                density: number(raster, "density")?,
                feather: number(raster, "feather")?,
                outside,
                enabled: boolean(raster, "enabled")?,
            })
        }
        _ => return Err(invalid()),
    };
    Ok((
        TableMask {
            layer,
            shape,
            enabled: boolean(object, "enabled")?,
            linked: boolean(object, "linked")?,
            raster,
        },
        plane,
    ))
}

/// What a table's JSON says: the paths, with no id read from it, the vector masks, each with the plane its raster part names, and
/// how many anchors the masks' shapes have.
type Described<'a> = (Vec<PathEntry>, Vec<(TableMask<'a>, Option<usize>)>, usize);

fn refused(reason: String) -> String {
    format!("invalid native path table: {reason}")
}

pub(crate) fn from_json<'a>(text: &[u8], layer_count: usize) -> Result<Described<'a>, String> {
    let value: Value =
        serde_json::from_slice(text).map_err(|e| format!("invalid native path table json: {e}"))?;
    let mut list = entries_from_value(
        value
            .get("paths")
            .ok_or_else(|| refused("no paths array".into()))?,
    )
    .map_err(refused)?;
    // An id is never read from a file, whatever the JSON holds.
    for entry in &mut list {
        entry.id = 0;
    }
    let records = value
        .get("vector_masks")
        .and_then(Value::as_array)
        .ok_or_else(|| refused("no vector_masks array".into()))?;
    let wrong = || INVALID_MASKS.to_string();
    if records.len() > layer_count {
        return Err(wrong());
    }
    let mut masks = Vec::with_capacity(records.len());
    let mut layers = HashSet::new();
    let mut anchors = 0usize;
    for record in records {
        let (mask, plane) = mask_from_value(record, layer_count)?;
        if !layers.insert(mask.layer) {
            return Err(wrong());
        }
        anchors = anchors.saturating_add(mask.shape.anchor_count());
        masks.push((mask, plane));
    }
    Ok((list, masks, anchors))
}

/// Reads the table of a document of `layer_count` records, `sample_bytes` a
/// coverage sample. Decodes no pixel and copies no plane: a raster part's
/// plane borrows the file.
pub(crate) fn parse<'a>(
    r: &mut Reader<'a>,
    layer_count: usize,
    sample_bytes: usize,
) -> Result<ParsedTable<'a>, String> {
    let mut place = 0;
    let (takes, []) = r.lend(|context, cursor, [], refusal| {
        blood::path_open(context, cursor, &mut place, refusal)
    })?;
    let (list, masks, anchors) = from_json(takes[place], layer_count)?;
    // Each plane is named by exactly one raster part.
    let named: Vec<_> = masks.iter().filter_map(|(_, plane)| *plane).collect();
    let (takes, [planes]) = r.lend(|context, cursor, [planes], refusal| {
        blood::path_planes(context, cursor, &named, sample_bytes, planes, refusal)
    })?;
    let planes = planes.counts.as_chunks::<3>().0.iter();
    let planes: Vec<_> = planes
        .map(|&[width, height, samples]| ((width as u32, height as u32), takes[samples]))
        .collect();
    let masks = masks
        .into_iter()
        .map(|(mut mask, plane)| {
            if let (Some(raster), Some(index)) = (&mut mask.raster, plane) {
                let (dimensions, bytes) = planes[index];
                if !raster.properties().valid(dimensions) {
                    return Err(INVALID_MASKS.to_string());
                }
                raster.plane = Some((dimensions, TablePlane::Raw(bytes)));
            }
            Ok(mask)
        })
        .collect::<Result<Vec<_>, String>>()?;
    if list.is_empty() && masks.is_empty() {
        return Err(refused("the table is empty".into()));
    }
    if let Some(reason) = list_refusal(&list, anchors) {
        return Err(refused(reason));
    }
    Ok(ParsedTable {
        entries: normalized(list),
        masks,
    })
}
