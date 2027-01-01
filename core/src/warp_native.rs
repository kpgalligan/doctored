//! Conditional WARP table. Parse borrowed raw originals before fallback decode.
//!
//! Effective-binding guards and native writers independently ignore stale bases. Conditional native
//! words 53/54 sit inside identity45/46, with borrowed WARP preflight before fallback PNG decode
//! and the table before final LIDS; a warp-free file is pinned against stored 51/52-writer files
//! (`tests/fixtures/rz_byte_51/`, `rz_typed_52/`).
//!
//! What the table takes and all in it but the originals' samples are laid out in Blood (`blood/warp_native.blood`) as it is written.
use std::sync::Arc;

use crate::blood;
use crate::blood_host::refusable;
use crate::doc::{DrDocument, Layer, LayerKind, LayerRaster, MAX_PIXELS};
use crate::drdc::Reader;
use crate::icc::IccProfile;
use crate::native_stream::{gather, put_words};
use crate::precision_document::{PrecisionDocument, PrecisionDocumentLayer};
use crate::precision_image::PrecisionImage;
use crate::precision_mask::PrecisionPlane;
use crate::warp::{WarpBinding16, WarpBinding8, WarpField, WarpFilter, WarpTarget};
use image::{GrayImage, RgbaImage};

pub(crate) const BYTE_VERSION: u32 = 53;
pub(crate) const PRECISION_VERSION: u32 = 54;

#[derive(Clone, Copy)]
pub(crate) struct Fallback {
    pub pixels: Option<((i32, i32), (u32, u32))>,
    pub mask: Option<MaskFallback>,
}
pub(crate) type MaskFallback = ((i32, i32), (u32, u32), bool, u8);
#[derive(Clone, Copy)]
pub(crate) struct RawPlane<'a> {
    pub offset: (i32, i32),
    pub dimensions: (u32, u32),
    pub bytes: &'a [u8],
}
pub(crate) struct PendingWarp<'a> {
    pub index: usize,
    pub target: WarpTarget,
    pub field: Arc<WarpField>,
    pub linked_mask: bool,
    pub mask_outside: u8,
    pub pixels: Option<RawPlane<'a>>,
    pub mask: Option<RawPlane<'a>>,
}
fn rect(p: RawPlane<'_>) -> (i32, i32, u32, u32) {
    (p.offset.0, p.offset.1, p.dimensions.0, p.dimensions.1)
}
/// An entry by its sizes (`EntrySize` in `blood/warp_native.blood`).
#[repr(C)]
pub(crate) struct EntrySize {
    pub(crate) columns: u32,
    pub(crate) rows: u32,
    pub(crate) pixels: [u32; 2],
    pub(crate) mask: [u32; 2],
    pub(crate) held: u32,
}
fn entry_size(
    field: &WarpField,
    pixels: Option<(u32, u32)>,
    mask: Option<(u32, u32)>,
) -> EntrySize {
    EntrySize {
        columns: field.columns,
        rows: field.rows,
        pixels: pixels.unwrap_or_default().into(),
        mask: mask.unwrap_or_default().into(),
        held: u32::from(pixels.is_some()) | u32::from(mask.is_some()) << 1,
    }
}
/// The table's bytes with its version word's, and its originals'.
fn capacity(entries: &[EntrySize], sample_bytes: u64) -> Result<(u64, u64), String> {
    let mut out = [0; 2];
    refusable(|refusal| blood::warp_capacity(entries, sample_bytes, &mut out, refusal))?;
    Ok(out.into())
}
/// One raw original's header at `bytes` a pixel, or the flag of one that is absent.
pub(crate) fn put_plane(
    out: &mut Vec<u8>,
    plane: Option<((i32, i32), (u32, u32))>,
    bytes: u64,
) -> Result<(), String> {
    let (offset, size) = plane.unzip();
    let offset: [i32; 2] = offset.unwrap_or_default().into();
    let size = size.map(<[u32; 2]>::from);
    let size = size.as_ref().map_or(&[][..], |size| size);
    gather(
        out,
        |fields, _| blood::warp_plane(&offset, size, bytes, fields),
        &[],
    )
}
fn put_header(
    out: &mut Vec<u8>,
    index: usize,
    target: WarpTarget,
    field: &WarpField,
    linked: bool,
    outside: u8,
) -> Result<(), String> {
    let form = u32::from(target != WarpTarget::Pixels)
        | u32::from(field.filter != WarpFilter::Bilinear) << 1
        | u32::from(linked) << 2;
    let lattice = [field.columns, field.rows];
    let layout =
        |fields, _| blood::warp_field(index, form, outside, &lattice, &field.displacements, fields);
    gather(out, layout, &[])
}
fn begin(out: &mut Vec<u8>, count: usize) -> Result<(), String> {
    gather(out, |fields, _| blood::warp_head(count, fields), &[])
}
pub(crate) fn byte_entries(doc: &DrDocument) -> Vec<(usize, WarpBinding8)> {
    doc.layers
        .iter()
        .enumerate()
        .filter_map(|(i, l)| l.effective_warp(&doc.profile).map(|b| (i, b)))
        .collect()
}
pub(crate) fn typed_entries(doc: &PrecisionDocument) -> Vec<(usize, WarpBinding16)> {
    (0..doc.layer_count())
        .filter_map(|i| doc.layer(i)?.effective_warp(&doc.profile).map(|b| (i, b)))
        .collect()
}
pub(crate) fn typed_capacity(doc: &PrecisionDocument) -> Result<(u64, u64), String> {
    let entries = typed_entries(doc);
    if !entries.is_empty() && doc.is_float() {
        return Err("warp is unavailable at 32-bit float".into());
    }
    let sizes = entries.iter().map(|(_, b)| {
        let pixels = b.source_pixels.as_ref().map(|p| p.dimensions());
        let mask = b.source_mask.as_ref().map(|m| m.dimensions());
        entry_size(&b.field, pixels, mask)
    });
    capacity(&sizes.collect::<Vec<_>>(), 2)
}
pub(crate) fn byte_capacity(doc: &DrDocument) -> Result<(u64, u64), String> {
    let entries = byte_entries(doc);
    let sizes = entries.iter().map(|(_, b)| {
        let pixels = b.source_pixels.as_ref().map(|p| p.dimensions());
        let mask = b.source_mask.as_ref().map(|m| m.dimensions());
        entry_size(&b.field, pixels, mask)
    });
    capacity(&sizes.collect::<Vec<_>>(), 1)
}
pub(crate) fn encode_byte(doc: &DrDocument) -> Result<Vec<u8>, String> {
    let entries = byte_entries(doc);
    let mut out = Vec::new();
    begin(&mut out, entries.len())?;
    for (index, b) in entries {
        put_header(
            &mut out,
            index,
            b.target,
            &b.field,
            b.linked_mask,
            b.mask_outside,
        )?;
        // Each original's runs' bytes in plane order, no view.
        let pixels = b.source_pixels.as_ref();
        let plane = pixels.map(|p| (b.source_offset, p.dimensions()));
        put_plane(&mut out, plane, 4)?;
        for run in pixels.iter().flat_map(|p| p.runs()) {
            out.extend_from_slice(run.as_flattened());
        }
        let mask = b.source_mask.as_ref();
        let plane = mask.map(|m| (b.source_mask_offset, m.dimensions()));
        put_plane(&mut out, plane, 1)?;
        for run in mask.iter().flat_map(|m| m.runs()) {
            out.extend_from_slice(run);
        }
    }
    Ok(out)
}
pub(crate) fn encode_typed(doc: &PrecisionDocument) -> Result<Vec<u8>, String> {
    let entries = typed_entries(doc);
    let mut out = Vec::new();
    begin(&mut out, entries.len())?;
    for (index, b) in entries {
        put_header(
            &mut out,
            index,
            b.target,
            &b.field,
            b.linked_mask,
            b.mask_outside,
        )?;
        let pixels = b.source_pixels.as_ref();
        let runs = pixels
            .map(|p| p.runs_rgba16().ok_or("warp native requires RGBA16"))
            .transpose()?;
        let plane = pixels.map(|p| (b.source_offset, p.dimensions()));
        put_plane(&mut out, plane, 8)?;
        for run in runs.into_iter().flatten() {
            put_words(&mut out, run.as_flattened());
        }
        let mask = b.source_mask.as_ref();
        let plane = mask.map(|m| (b.source_mask_offset, m.dimensions()));
        put_plane(&mut out, plane, 2)?;
        for run in mask.iter().flat_map(|m| m.runs()) {
            put_words(&mut out, run);
        }
    }
    Ok(out)
}
fn read_plane<'a>(
    r: &mut Reader<'a>,
    sample_bytes: u64,
    channels: u64,
    decoded_cap: u64,
) -> Result<Option<RawPlane<'a>>, String> {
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
    Ok(Some(RawPlane {
        offset,
        dimensions,
        bytes,
    }))
}
/// Borrows the table's entries and answers the summed bytes of their original
/// planes. `decoded_cap` is the reading format's decoded cap
/// (`drdc::MAX_DRDC_DECODED_BYTES` for a byte file,
/// `precision_native::MAX_DECODED_BYTES` for a typed one): one plane and the
/// running sum each refuse past it.
pub(crate) fn parse<'a>(
    r: &mut Reader<'a>,
    declared: usize,
    sample_bytes: u64,
    decoded_cap: u64,
    fallback: impl Fn(usize) -> Option<Fallback>,
) -> Result<(Vec<PendingWarp<'a>>, u64), String> {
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
        let target = match r.u8()? {
            0 => WarpTarget::Pixels,
            1 => WarpTarget::Mask,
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
        let field = Arc::new(WarpField {
            columns,
            rows,
            displacements: Arc::new(values),
            filter,
        });
        field.validate()?;
        if field.identity() {
            return Err("WARP table cannot store an identity field".into());
        }
        let pixels = read_plane(r, sample_bytes, 4, decoded_cap)?;
        let mask = read_plane(r, sample_bytes, 1, decoded_cap)?;
        if pixels.is_some() != (target == WarpTarget::Pixels)
            || mask.is_some() != (target == WarpTarget::Mask || linked_mask)
            || target == WarpTarget::Mask && linked_mask
        {
            return Err("WARP original-plane presence contradicts target".into());
        }
        let fb = fallback(index).ok_or("WARP layer index has no fallback")?;
        if target == WarpTarget::Pixels {
            match fb.mask {
                Some((_, _, linked, outside)) => {
                    if linked != linked_mask || outside != mask_outside {
                        return Err("WARP fallback mask properties differ".into());
                    }
                }
                None if linked_mask => return Err("WARP linked fallback mask missing".into()),
                None => {}
            }
        }
        let source = if target == WarpTarget::Pixels {
            pixels.ok_or("WARP original pixels missing")?
        } else {
            mask.ok_or("WARP original mask missing")?
        };
        field.validate_for_rect(rect(source))?;
        let expected = field.bounds(rect(source))?;
        let actual = if target == WarpTarget::Pixels {
            fb.pixels.ok_or("WARP pixels require a raster fallback")?
        } else {
            let (o, d, _, _) = fb.mask.ok_or("WARP mask fallback missing")?;
            (o, d)
        };
        if actual != ((expected.0, expected.1), (expected.2, expected.3)) {
            return Err("WARP fallback extent differs from field bounds".into());
        }
        if let Some(m) = mask {
            let (offset, dims, linked, outside) = fb.mask.ok_or("WARP mask fallback missing")?;
            if outside != mask_outside || target == WarpTarget::Pixels && linked != linked_mask {
                return Err("WARP fallback mask properties differ".into());
            }
            let expected = field.bounds(rect(m))?;
            if (offset, dims) != ((expected.0, expected.1), (expected.2, expected.3)) {
                return Err("WARP linked mask extent differs from field bounds".into());
            }
        }
        total = total
            .checked_add(pixels.map_or(0, |p| p.bytes.len() as u64))
            .and_then(|n| n.checked_add(mask.map_or(0, |p| p.bytes.len() as u64)))
            .ok_or("WARP original capacity overflow")?;
        if total > decoded_cap {
            return Err("WARP originals exceed native capacity".into());
        }
        entries.push(PendingWarp {
            index,
            target,
            field,
            linked_mask,
            mask_outside,
            pixels,
            mask,
        });
    }
    Ok((entries, total))
}
pub(crate) fn attach_byte(
    entries: Vec<PendingWarp<'_>>,
    layers: &mut [Layer],
    profile: &Arc<IccProfile>,
) -> Result<(), String> {
    for e in entries {
        let layer = layers.get_mut(e.index).ok_or("WARP layer index invalid")?;
        if e.target == WarpTarget::Pixels
            && (layer.kind != LayerKind::Raster
                || layer.meta.is_some()
                || layer.retained_source.is_some())
        {
            return Err("WARP pixel target must be plain raster".into());
        }
        let pixels = e
            .pixels
            .map(|raw| {
                if raw.dimensions == layer.pixels.dimensions()
                    && layer.pixels.equals_raw(raw.dimensions, raw.bytes)
                {
                    Ok(layer.pixels.clone())
                } else {
                    RgbaImage::from_raw(raw.dimensions.0, raw.dimensions.1, raw.bytes.to_vec())
                        .map(LayerRaster::unseeded)
                        .ok_or("invalid WARP RGBA original")
                }
            })
            .transpose()?;
        let mask = e
            .mask
            .map(|p| {
                GrayImage::from_raw(p.dimensions.0, p.dimensions.1, p.bytes.to_vec())
                    .map(crate::doc::GrayRaster::new)
                    .ok_or("invalid WARP mask original")
            })
            .transpose()?;
        let mask = if let Some((raw, m)) = e.mask.zip(mask) {
            Some(
                if layer
                    .mask
                    .as_ref()
                    .is_some_and(|v| v.dimensions() == raw.dimensions && v.same_bytes(&m))
                {
                    layer.mask.clone().ok_or("WARP mask absent")?
                } else {
                    m
                },
            )
        } else {
            None
        };
        layer.warp = Some(WarpBinding8 {
            field: e.field,
            target: e.target,
            source_pixels: pixels,
            source_offset: e.pixels.map_or((0, 0), |p| p.offset),
            source_mask: mask,
            source_mask_offset: e.mask.map_or((0, 0), |p| p.offset),
            rendered_pixels: if e.target == WarpTarget::Pixels {
                Some(layer.pixels.clone())
            } else {
                None
            },
            rendered_offset: if e.target == WarpTarget::Pixels {
                layer.offset
            } else {
                (0, 0)
            },
            rendered_mask: if e.mask.is_some() {
                layer.mask.clone()
            } else {
                None
            },
            rendered_mask_offset: if e.mask.is_some() {
                layer.mask_properties.offset
            } else {
                (0, 0)
            },
            profile: profile.clone(),
            linked_mask: e.linked_mask,
            mask_outside: e.mask_outside,
        });
    }
    Ok(())
}
pub(crate) fn attach_typed(
    entries: Vec<PendingWarp<'_>>,
    layers: &mut Vec<PrecisionDocumentLayer>,
    profile: &Arc<IccProfile>,
) -> Result<(), String> {
    let mut flat = crate::precision_structure_ops::flatten(layers);
    for e in entries {
        let layer = &mut flat
            .get_mut(e.index)
            .ok_or("WARP layer index invalid")?
            .layer;
        if e.target == WarpTarget::Pixels
            && (layer.source().is_none()
                || layer.description.is_some()
                || layer.retained_source.is_some())
        {
            return Err("WARP pixel target must be plain raster".into());
        }
        let pixels = e
            .pixels
            .map(|p| {
                let raw = p
                    .bytes
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .map(|b| {
                        [
                            u16::from_le_bytes([b[0], b[1]]),
                            u16::from_le_bytes([b[2], b[3]]),
                            u16::from_le_bytes([b[4], b[5]]),
                            u16::from_le_bytes([b[6], b[7]]),
                        ]
                    })
                    .collect();
                PrecisionImage::from_rgba16_decoded(
                    p.dimensions.0,
                    p.dimensions.1,
                    raw,
                    profile.clone(),
                    None,
                )
            })
            .transpose()?;
        let mask = e
            .mask
            .map(|p| {
                PrecisionPlane::adopt(
                    p.dimensions.0,
                    p.dimensions.1,
                    p.bytes
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|b| u16::from_le_bytes([b[0], b[1]]))
                        .collect(),
                )
            })
            .transpose()?;
        let pixels = if let Some((raw, p)) = e.pixels.zip(pixels) {
            Some(
                if layer
                    .source()
                    .is_some_and(|v| v.dimensions() == raw.dimensions && v.same_samples(&p))
                {
                    layer.source().ok_or("WARP pixels absent")?.clone()
                } else {
                    p
                },
            )
        } else {
            None
        };
        let mask = if let Some((raw, m)) = e.mask.zip(mask) {
            Some(
                if layer.mask.as_ref().is_some_and(|v| {
                    v.plane.dimensions() == raw.dimensions
                        && v.plane
                            .equals(&m, crate::job_control::JobContext::NONE)
                            .unwrap_or(false)
                }) {
                    layer.mask.as_ref().ok_or("WARP mask absent")?.plane.clone()
                } else {
                    m
                },
            )
        } else {
            None
        };
        layer.warp = Some(WarpBinding16 {
            field: e.field,
            target: e.target,
            source_pixels: pixels,
            source_offset: e.pixels.map_or((0, 0), |p| p.offset),
            source_mask: mask,
            source_mask_offset: e.mask.map_or((0, 0), |p| p.offset),
            rendered_pixels: if e.target == WarpTarget::Pixels {
                layer.source().cloned()
            } else {
                None
            },
            rendered_offset: if e.target == WarpTarget::Pixels {
                layer.offset()
            } else {
                (0, 0)
            },
            rendered_mask: if e.mask.is_some() {
                layer.mask.as_ref().map(|m| m.plane.clone())
            } else {
                None
            },
            rendered_mask_offset: if e.mask.is_some() {
                layer.mask.as_ref().map_or((0, 0), |m| m.properties.offset)
            } else {
                (0, 0)
            },
            profile: profile.clone(),
            linked_mask: e.linked_mask,
            mask_outside: e.mask_outside,
        });
    }
    *layers = crate::precision_structure_ops::rebuild(flat)?;
    Ok(())
}
