//! Conditional WARP table. Parse borrowed raw originals before fallback decode.
//!
//! Effective-binding guards and native writers independently ignore stale bases. Conditional native
//! words 53/54 sit inside identity45/46, with borrowed WARP preflight before fallback PNG decode
//! and the table before final LIDS; a warp-free file is pinned against stored 51/52-writer files
//! (`tests/fixtures/rz_byte_51/`, `rz_typed_52/`).
//!
//! What the table takes and all in it but the originals' samples are laid out, read and checked in Blood (`blood/warp_native.blood`).
use std::sync::Arc;

use crate::blood;
use crate::blood_host::refusable;
use crate::doc::{DrDocument, Layer, LayerKind, LayerRaster};
use crate::drdc::Reader;
use crate::icc::IccProfile;
use crate::native_stream::{gather, put_words};
use crate::pixels::{GrayImage, RgbaImage};
use crate::precision_document::{PrecisionDocument, PrecisionDocumentLayer};
use crate::precision_image::PrecisionImage;
use crate::precision_mask::PrecisionPlane;
use crate::warp::{WarpBinding16, WarpBinding8, WarpField, WarpFilter, WarpTarget};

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
/// A [`Fallback`] as Blood takes it (`Fallback` in `blood/warp_native.blood`, which has the flags of `held`).
#[repr(C)]
pub(crate) struct FallbackRecord {
    pub(crate) pixels_at: [i32; 2],
    pub(crate) pixels: [u32; 2],
    pub(crate) mask_at: [i32; 2],
    pub(crate) mask: [u32; 2],
    pub(crate) held: u32,
    pub(crate) outside: u32,
}
impl FallbackRecord {
    fn of(fallback: Option<Fallback>) -> Self {
        let (pixels, mask) = fallback.map_or((None, None), |f| (f.pixels, f.mask));
        let (pixels_at, size) = pixels.unwrap_or_default();
        let (mask_at, mask_size, linked, outside) = mask.unwrap_or_default();
        Self {
            pixels_at: pixels_at.into(),
            pixels: size.into(),
            mask_at: mask_at.into(),
            mask: mask_size.into(),
            held: u32::from(fallback.is_some())
                | u32::from(pixels.is_some()) << 1
                | u32::from(mask.is_some()) << 2
                | u32::from(linked) << 3,
            outside: outside.into(),
        }
    }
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
    let mut count = 0;
    r.lend(|context, cursor, [], refusal| {
        blood::warp_open(context, cursor, declared, &mut count, refusal)
    })?;
    let fallbacks: Vec<_> = (0..declared)
        .map(|index| FallbackRecord::of(fallback(index)))
        .collect();
    let mut entries = Vec::with_capacity(count as usize);
    let (mut least, mut total) = (0, 0);
    for _ in 0..count {
        let (takes, [entry]) = r.lend(|context, cursor, [entry], refusal| {
            blood::warp_read_entry(
                context,
                cursor,
                least,
                sample_bytes,
                decoded_cap,
                &fallbacks,
                &mut total,
                entry,
                refusal,
            )
        })?;
        let (head, planes) = entry.counts.split_at(6);
        let &[index, form, outside, columns, rows, held] = head else {
            return Err("invalid WARP entry".into());
        };
        let plane = |which: usize| {
            let &[x, y, width, height, samples] = &planes.as_chunks::<5>().0[which];
            (held >> which & 1 != 0).then(|| RawPlane {
                offset: (x as u32 as i32, y as u32 as i32),
                dimensions: (width as u32, height as u32),
                bytes: takes[samples],
            })
        };
        least = index + 1;
        entries.push(PendingWarp {
            index,
            target: match form & 1 {
                0 => WarpTarget::Pixels,
                _ => WarpTarget::Mask,
            },
            linked_mask: form & 4 != 0,
            mask_outside: outside as u8,
            pixels: plane(0),
            mask: plane(1),
            field: Arc::new(WarpField {
                columns: columns as u32,
                rows: rows as u32,
                displacements: Arc::new(entry.points),
                filter: match form & 2 {
                    0 => WarpFilter::Bilinear,
                    _ => WarpFilter::Bicubic,
                },
            }),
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
