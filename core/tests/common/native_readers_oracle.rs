//! The readers of the native file's larger tables as they were before Phase 4.8: `core/src/{comps,generated,path,warp}_native.rs`, over
//! `native_stream_oracle`'s reader. What a PATH table's and a picture's tag's JSON says is asked of the live code, which decides it in
//! Rust on both sides.

use std::collections::HashSet;
use std::sync::Arc;

use doctored_core::blood::probe_drdc::{GeneratedVariations, Variation};
use doctored_core::blood::probe_drdc_read::{
    path_json, tag_refusal, Comps, Fallback, Offered, Paths, Placed, Rect, WarpRead,
};
use doctored_core::blood::probe_native::{After, Input, Read};
use doctored_core::doc_comps::{CompAppearance, CompCaptures, LayerComp, LayerCompEntry};
use doctored_core::job_control::DrJobControl;
use doctored_core::warp::{WarpField, WarpFilter};
use serde::Deserialize;

use crate::native_framing_oracle::{check_caps, check_document};
use crate::native_stream_oracle::{NativeFile, Reader};
use crate::warp_field_oracle as field;

const MAX_PIXELS: u64 = 100_000_000;

/// `work` over the reader of `input`, and the reader after it, as the probes' `over` does.
pub fn over<T>(
    input: Input<'_>,
    work: impl FnOnce(&mut Reader<'_>) -> Result<T, String>,
) -> (Read<T>, u64) {
    let run = |mut reader: Reader<'_>| {
        let made = work(&mut reader)?;
        let after = After {
            remaining: reader.remaining(),
            held: reader.held_bytes(),
        };
        Ok((made, after))
    };
    let file = match input {
        Input::Bytes(bytes) => return (run(Reader::new(bytes)), 0),
        Input::Typed { path, limit, .. } => NativeFile::open(path, limit, 0),
        Input::Byte { path, .. } => NativeFile::open_byte(path),
    };
    let file = file.unwrap();
    (run(Reader::over_file(&file)), file.reads.get())
}

// --------------------------------------------------------------------- LCMP --

const SCHEMA: u32 = 2;
const MAX_COMPS_JSON_LEN: u64 = 8 << 20;
const MAX_LAYER_COMPS: usize = 64;
const MAX_COMP_NAME_LEN: usize = 128;
const MAX_COMP_COMMENT_LEN: usize = 1024;
const MAX_DRDC_NAME_LEN: u32 = 64 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileForm {
    schema: u32,
    comps: Vec<FileComp>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileComp {
    name: String,
    comment: String,
    captures: CompCaptures,
    entries: Vec<FileEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileEntry {
    #[serde(default)]
    layer: Option<usize>,
    #[serde(default)]
    id: Option<u64>,
    name: String,
    #[serde(default)]
    visible: Option<bool>,
    #[serde(default)]
    offset: Option<[i32; 2]>,
    #[serde(default)]
    opacity: Option<f32>,
    #[serde(default)]
    blend: Option<u32>,
    #[serde(default)]
    style: Option<String>,
}

pub fn comps(
    reader: &mut Reader<'_>,
    records: usize,
    has_ids: bool,
    job: &DrJobControl,
) -> Result<Comps, String> {
    if reader.take(4)? != b"LCMP" {
        return Err("unsupported native layer comp schema".into());
    }
    let schema = reader.u32()?;
    if schema != 1 && schema != SCHEMA {
        return Err("unsupported native layer comp schema".into());
    }
    let length = u64::from(reader.u32()?);
    if length == 0 || length > MAX_COMPS_JSON_LEN {
        return Err("invalid native layer comp payload length".into());
    }
    let bytes = reader.take(length as usize)?;
    job.checkpoint()?;
    let text = std::str::from_utf8(bytes)
        .map_err(|_| "invalid native layer comp payload encoding".to_string())?;
    let form: FileForm = serde_json::from_str(text)
        .map_err(|e| format!("invalid native layer comp payload: {e}"))?;
    if form.schema != schema {
        return Err("unsupported native layer comp schema".into());
    }
    if schema == SCHEMA && !has_ids {
        return Err("native layer comps by id require a layer identity table".into());
    }
    if form.comps.is_empty() || form.comps.len() > MAX_LAYER_COMPS {
        return Err("invalid native layer comp count".into());
    }
    let mut comps = Vec::with_capacity(form.comps.len());
    let mut bindings = Vec::with_capacity(form.comps.len());
    let mut names: Vec<&str> = Vec::with_capacity(form.comps.len());
    for comp in &form.comps {
        job.checkpoint()?;
        if comp.name.trim().is_empty()
            || comp.name.len() > MAX_COMP_NAME_LEN
            || comp.comment.len() > MAX_COMP_COMMENT_LEN
        {
            return Err("invalid native layer comp name or comment".into());
        }
        if names.contains(&comp.name.as_str()) {
            return Err("duplicate native layer comp name".into());
        }
        names.push(&comp.name);
        if comp.captures.is_empty() {
            return Err("invalid native layer comp capture set".into());
        }
        let mut seen_index: Vec<usize> = Vec::new();
        let mut seen_id: Vec<u64> = Vec::new();
        let mut entries = Vec::with_capacity(comp.entries.len());
        let mut positions = Vec::with_capacity(comp.entries.len());
        for entry in &comp.entries {
            let binding = if schema == SCHEMA {
                if entry.layer.is_some() {
                    return Err("invalid native layer comp reference".into());
                }
                match entry.id.unwrap_or(0) {
                    0 => None,
                    id => {
                        if seen_id.contains(&id) {
                            return Err("invalid native layer comp reference".into());
                        }
                        seen_id.push(id);
                        Some((false, id))
                    }
                }
            } else {
                if entry.id.is_some() {
                    return Err("invalid native layer comp reference".into());
                }
                match entry.layer {
                    None => None,
                    Some(index) => {
                        if index >= records || seen_index.contains(&index) {
                            return Err("invalid native layer comp reference".into());
                        }
                        seen_index.push(index);
                        Some((true, index as u64))
                    }
                }
            };
            if entry.name.len() > MAX_DRDC_NAME_LEN as usize {
                return Err("invalid native layer comp entry name".into());
            }
            let appearance = match (entry.opacity, entry.blend) {
                (Some(opacity), Some(blend)) => {
                    if !opacity.is_finite() {
                        return Err("invalid native layer comp opacity".into());
                    }
                    Some(CompAppearance {
                        opacity,
                        blend,
                        style: entry.style.clone(),
                    })
                }
                (None, None) => {
                    if entry.style.is_some() {
                        return Err("invalid native layer comp appearance".into());
                    }
                    None
                }
                _ => return Err("invalid native layer comp appearance".into()),
            };
            positions.push(binding);
            entries.push(LayerCompEntry {
                layer_id: 0,
                layer_name: entry.name.clone(),
                visible: entry.visible,
                offset: entry.offset.map(|[x, y]| (x, y)),
                appearance,
            });
        }
        comps.push(LayerComp {
            name: comp.name.clone(),
            comment: comp.comment.clone(),
            captures: comp.captures,
            entries,
        });
        bindings.push(positions);
    }
    Ok((comps, bindings))
}

// --------------------------------------------------------------------- GVAR --

const INVALID_TABLE: &str = "invalid native generative variations table tag or schema";
const INVALID_WORD: &str = "invalid native generative variations word";
const MAX_DESCRIPTION: usize = 64 * 1024;
const MAX_VARIATIONS: usize = 24;
const MAX_VARIATION_PNG_BYTES: u64 = 80 << 20;
const RESULT_SIDES: std::ops::RangeInclusive<u32> = 1..=4096;

fn invalid(reason: &str) -> String {
    format!("invalid native generative variations table: {reason}")
}

fn inside(inner: [u32; 4], raster: (u32, u32)) -> bool {
    inner[2] > 0
        && inner[3] > 0
        && u64::from(inner[0]) + u64::from(inner[2]) <= u64::from(raster.0)
        && u64::from(inner[1]) + u64::from(inner[3]) <= u64::from(raster.1)
}

fn check_native(native: (u32, u32)) -> Result<(), String> {
    if (64..=2048).contains(&native.0) && (64..=2048).contains(&native.1) {
        Ok(())
    } else {
        Err("generative fill native size must be 64…2048 on each side".into())
    }
}

pub fn variations(
    r: &mut Reader<'_>,
    ink: bool,
    offered: &[Option<Offered>],
) -> Result<Vec<(usize, GeneratedVariations)>, String> {
    let layer_count = offered.len();
    if r.take(4)? != b"GVAR" || r.u32()? != 1 {
        return Err(INVALID_TABLE.into());
    }
    let count = r.u32()? as usize;
    if count == 0 {
        return Err(INVALID_WORD.into());
    }
    if count > layer_count {
        return Err(invalid("more entries than layers"));
    }
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(count);
    let mut total = 0u64;
    for _ in 0..count {
        let layer = r.u32()? as usize;
        if !seen.insert(layer) {
            return Err(invalid("a layer is listed twice"));
        }
        let mut word = || r.u32();
        let raster = (word()?, word()?);
        let rect = [word()?, word()?, word()?, word()?];
        let crop = [word()?, word()?, word()?, word()?];
        let native = (word()?, word()?);
        let entry_ink = r.u8()? != 0;
        let selected = r.u32()? as usize;
        let items = r.u32()? as usize;
        let (holds, tagged, mask) = (layer < layer_count)
            .then(|| offered[layer])
            .flatten()
            .ok_or_else(|| invalid("an entry names no generated raster"))?;
        if !tagged || holds != raster || mask != Some((raster, (0, 0))) {
            return Err(invalid("an entry names no generated raster"));
        }
        if entry_ink != ink {
            return Err(invalid("an entry's colour model is not the document's"));
        }
        check_native(native).map_err(|e| invalid(&e))?;
        if !inside(rect, raster) || !inside(crop, raster) {
            return Err(invalid("an entry's frame lies outside its raster"));
        }
        if items == 0 || items > MAX_VARIATIONS || selected >= items {
            return Err(invalid("an entry's count or selection is out of range"));
        }
        let mut variations = Vec::with_capacity(items);
        let mut lengths = Vec::with_capacity(items);
        for _ in 0..items {
            let size = (r.u32()?, r.u32()?);
            if !RESULT_SIDES.contains(&size.0) || !RESULT_SIDES.contains(&size.1) {
                return Err(invalid("a variation's size is out of range"));
            }
            let tag_len = r.u32()? as usize;
            if tag_len > MAX_DESCRIPTION {
                return Err(invalid("a variation's tag is too long"));
            }
            let tag = std::str::from_utf8(r.take(tag_len)?)
                .map_err(|_| invalid("a variation's tag is not UTF-8"))?;
            tag_refusal(tag).map_or(Ok(()), |e| Err(invalid(&e)))?;
            let png_len = u64::from(r.u32()?);
            if png_len > MAX_VARIATION_PNG_BYTES {
                return Err(invalid("a generative variation is over 80 MiB"));
            }
            let png = r.take(png_len as usize)?;
            if crate::gen_variations_oracle::png_size(png) != Some(size) {
                return Err(invalid("a variation's PNG does not match its size"));
            }
            lengths.push(png_len);
            variations.push(Variation {
                png: Arc::from(png),
                size,
                tag: Arc::from(tag),
            });
        }
        check_caps(&lengths).map_err(|e| invalid(&e))?;
        total = total.saturating_add(lengths.iter().sum::<u64>());
        check_document(total).map_err(|e| invalid(&e))?;
        out.push((
            layer,
            GeneratedVariations {
                raster,
                rect,
                crop,
                native,
                ink,
                selected,
                items: Arc::new(variations),
            },
        ));
    }
    Ok(out)
}

// --------------------------------------------------------------------- PATH --

const INVALID_MASKS: &str = "invalid native path table vector mask section";
const MAX_DRDC_META_LEN: u32 = 16 * 1024 * 1024;

pub fn paths(r: &mut Reader<'_>, layer_count: usize, sample_bytes: usize) -> Result<Paths, String> {
    if r.take(4)? != b"PATH" || r.u32()? != 1 {
        return Err("invalid native path table tag or schema".into());
    }
    let length = r.u32()?;
    if length == 0 || length > MAX_DRDC_META_LEN {
        return Err("invalid native path table length".into());
    }
    let ((list, mut masks), refusal) = path_json(r.take(length as usize)?, layer_count)?;
    let wrong = || INVALID_MASKS.to_string();
    // Each plane is named by exactly one raster part.
    let count = r.u32()? as usize;
    let mut named = HashSet::new();
    for index in masks.iter().filter_map(|mask| mask.named) {
        if index >= count || !named.insert(index) {
            return Err(wrong());
        }
    }
    if named.len() != count {
        return Err(wrong());
    }
    let mut planes = Vec::with_capacity(count);
    for _ in 0..count {
        let dimensions = (r.u32()?, r.u32()?);
        if !crate::native_framing_oracle::path_plane_fits(dimensions.0, dimensions.1) {
            return Err(wrong());
        }
        let bytes = dimensions.0 as usize * dimensions.1 as usize * sample_bytes;
        planes.push((dimensions, r.take(bytes)?));
    }
    for mask in &mut masks {
        if let (Some(raster), Some(index)) = (&mut mask.raster, mask.named.take()) {
            let (dimensions, bytes) = planes[index];
            let [density, feather] = raster.numbers.map(f32::from_bits);
            if !field::valid_mask(density, feather, raster.outside, dimensions) {
                return Err(wrong());
            }
            raster.plane = Some((dimensions, bytes.to_vec()));
        }
    }
    if list.is_empty() && masks.is_empty() {
        return Err("invalid native path table: the table is empty".into());
    }
    if let Some(reason) = refusal {
        return Err(format!("invalid native path table: {reason}"));
    }
    Ok((list, masks))
}

// --------------------------------------------------------------------- WARP --

type RawPlane = (Placed, Vec<u8>);

fn read_plane(
    r: &mut Reader<'_>,
    sample_bytes: u64,
    channels: u64,
    decoded_cap: u64,
) -> Result<Option<RawPlane>, String> {
    let present = r.u8()?;
    if present == 0 {
        return Ok(None);
    }
    if present != 1 {
        return Err("invalid warp plane presence flag".into());
    }
    let offset = (r.i32()?, r.i32()?);
    let dimensions = (r.u32()?, r.u32()?);
    let length = r.u64()?;
    let n = u64::from(dimensions.0)
        .checked_mul(u64::from(dimensions.1))
        .ok_or("warp original area overflow")?;
    let expected = n
        .checked_mul(sample_bytes * channels)
        .ok_or("warp original length overflow")?;
    if dimensions.0 == 0
        || dimensions.1 == 0
        || n > MAX_PIXELS
        || expected != length
        || expected > decoded_cap
        || i64::from(offset.0) + i64::from(dimensions.0) > i64::from(i32::MAX)
        || i64::from(offset.1) + i64::from(dimensions.1) > i64::from(i32::MAX)
    {
        return Err("invalid warp original plane extent or length".into());
    }
    let bytes = r.take(usize::try_from(length).map_err(|_| "warp original length overflow")?)?;
    Ok(Some(((offset, dimensions), bytes.to_vec())))
}

fn rect(((x, y), (w, h)): Placed) -> Rect {
    (x, y, w, h)
}

pub fn warps(
    r: &mut Reader<'_>,
    sample_bytes: u64,
    decoded_cap: u64,
    fallbacks: &[Option<Fallback>],
) -> Result<(Vec<WarpRead>, u64), String> {
    let declared = fallbacks.len();
    if r.take(4)? != b"WARP" || r.u32()? != 1 {
        return Err("invalid WARP table tag or schema".into());
    }
    let count = r.u32()? as usize;
    if count == 0 || count > declared {
        return Err("invalid WARP entry count".into());
    }
    let mut entries = Vec::with_capacity(count);
    let mut last = None;
    let mut total = 0u64;
    for _ in 0..count {
        let index = r.u32()? as usize;
        if index >= declared || last.is_some_and(|x| index <= x) {
            return Err("WARP indices must be unique and sorted".into());
        }
        last = Some(index);
        let of_mask = match r.u8()? {
            0 => false,
            1 => true,
            _ => return Err("invalid WARP target".into()),
        };
        let filter = match r.u8()? {
            0 => WarpFilter::Bilinear,
            1 => WarpFilter::Bicubic,
            _ => return Err("invalid WARP filter".into()),
        };
        let linked_mask = match r.u8()? {
            0 => false,
            1 => true,
            _ => return Err("invalid WARP link flag".into()),
        };
        let mask_outside = r.u8()?;
        if !matches!(mask_outside, 0 | 255) {
            return Err("invalid WARP outside coverage".into());
        }
        let columns = r.u32()?;
        let rows = r.u32()?;
        if !(2..=16).contains(&columns) || !(2..=16).contains(&rows) {
            return Err("invalid WARP lattice dimensions".into());
        }
        let mut values = Vec::with_capacity((columns * rows) as usize);
        for _ in 0..columns * rows {
            values.push([r.f64()?, r.f64()?]);
        }
        let held = WarpField {
            columns,
            rows,
            displacements: Arc::new(values),
            filter,
        };
        field::validate(&held)?;
        if field::identity(&held) {
            return Err("WARP table cannot store an identity field".into());
        }
        let pixels = read_plane(r, sample_bytes, 4, decoded_cap)?;
        let mask = read_plane(r, sample_bytes, 1, decoded_cap)?;
        if pixels.is_some() == of_mask
            || mask.is_some() != (of_mask || linked_mask)
            || of_mask && linked_mask
        {
            return Err("WARP original-plane presence contradicts target".into());
        }
        let (shown, shown_mask) = fallbacks[index].ok_or("WARP layer index has no fallback")?;
        if !of_mask {
            match shown_mask {
                Some((_, linked, outside)) => {
                    if linked != linked_mask || outside != mask_outside {
                        return Err("WARP fallback mask properties differ".into());
                    }
                }
                None if linked_mask => return Err("WARP linked fallback mask missing".into()),
                None => {}
            }
        }
        let source = if of_mask {
            mask.as_ref().ok_or("WARP original mask missing")?.0
        } else {
            pixels.as_ref().ok_or("WARP original pixels missing")?.0
        };
        field::validate_for_rect(&held, rect(source))?;
        let expected = field::bounds(&held, rect(source))?;
        let actual = if of_mask {
            shown_mask.ok_or("WARP mask fallback missing")?.0
        } else {
            shown.ok_or("WARP pixels require a raster fallback")?
        };
        if rect(actual) != expected {
            return Err("WARP fallback extent differs from field bounds".into());
        }
        if let Some((m, _)) = mask.as_ref() {
            let (placed, linked, outside) = shown_mask.ok_or("WARP mask fallback missing")?;
            if outside != mask_outside || !of_mask && linked != linked_mask {
                return Err("WARP fallback mask properties differ".into());
            }
            if rect(placed) != field::bounds(&held, rect(*m))? {
                return Err("WARP linked mask extent differs from field bounds".into());
            }
        }
        total = total
            .checked_add(pixels.as_ref().map_or(0, |p| p.1.len() as u64))
            .and_then(|n| n.checked_add(mask.as_ref().map_or(0, |p| p.1.len() as u64)))
            .ok_or("WARP original capacity overflow")?;
        if total > decoded_cap {
            return Err("WARP originals exceed native capacity".into());
        }
        entries.push(WarpRead {
            layer: index,
            form: [of_mask, filter == WarpFilter::Bicubic, linked_mask],
            outside: mask_outside,
            lattice: [columns, rows],
            displacements: (held.displacements.iter())
                .map(|d| d.map(f64::to_bits))
                .collect(),
            originals: [pixels, mask],
        });
    }
    Ok((entries, total))
}
