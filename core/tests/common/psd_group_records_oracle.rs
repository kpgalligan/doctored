//! `core/src/psd_group_records.rs`' walk as it was before Blood took it (`blood/psd_group_records.blood`): the parity tests' oracle. What a
//! record's blocks hold is not decoded.

use doctored_core::blood::probe_psd::BlendMode;
use doctored_core::blood::probe_psd_styles as live;

use crate::psd_feature_markers_oracle::FeatureMarkers;
use crate::psd_framing_replaced_oracle::LONG_LENGTH_KEYS;
use crate::psd_layer_pixels_oracle::{Channel, LayerPixels};
use crate::psd_pattern_fill_oracle::reference_of;
use crate::psd_raster_masks_oracle::{MaskRecord, VectorMaskRole};

const MAX_DRDC_LAYERS: u32 = 1024;
// A native row can require both a folder and a closing record. Bound parser
// metadata/work independently of pixel sizes, before invoking the decoder.
const MAX_RECORDS: usize = MAX_DRDC_LAYERS as usize * 2;
const MAX_EXTRA_BYTES: usize = 64 * 1024 * 1024;
const MAX_BLOCKS: usize = 65_536;
// Keep the existing explicit >10-level dissolution, but bound the recursive
// legacy tree emitter's call stack even for adversarial nesting.
const MAX_RECORD_DEPTH: usize = 128;

/// A folder's or a layer's state.
#[derive(Clone, Copy)]
pub struct Group<'a> {
    pub opacity: f32,
    pub blend: BlendMode,
    pub visible: bool,
    pub open: bool,
    pub parent: Option<u32>,
    pub mask: MaskRecord<'a>,
    pub clipped: bool,
    pub scene: bool,
    pub features: FeatureMarkers,
    pub label: u8,
    pub reference: (i32, i32),
    pub shmd: Option<&'a [u8]>,
    pub vmsk: Option<&'a [u8]>,
    pub bake: Option<&'a [u8]>,
}

pub struct BottomRecord {
    pub background: bool,
}

/// What the walk answers: the folders and the layers top-down.
pub struct Walk<'a> {
    pub groups: Vec<Record<'a>>,
    pub layers: Vec<Record<'a>>,
    pub divider_features: FeatureMarkers,
    pub bottom: Option<BottomRecord>,
    metadata: Vec<&'a [u8]>,
}

pub struct Record<'a> {
    pub pixels: LayerPixels<'a>,
    pub lengths: Vec<(i16, usize)>,
    pub divider: u32,
    pub group: Group<'a>,
    pub mask_body: &'a [u8],
    pub advanced_mask: bool,
    /// What the record's `vmsk` makes of its mask channels.
    pub vector_role: VectorMaskRole,
    /// The FIRST adjustment/fill block's key and body, verbatim.
    pub adjustment_block: Option<([u8; 4], &'a [u8])>,
    /// The FIRST `CgEd` body, verbatim: the descriptor Photoshop writes beside
    /// a `brit` record (`psd_adjustment_extra`).
    pub companion_block: Option<&'a [u8]>,
    /// The record is a fill's the walk decodes (`fill_candidate`).
    pub fill_record: bool,
    /// The record's blending-ranges section and the FIRST `lfx2`/`iOpa`
    /// bodies, verbatim: the three constructs `psd_layer_effects` decodes.
    pub ranges: &'a [u8],
    pub effects_block: Option<&'a [u8]>,
    /// The FIRST `lmfx` body, verbatim: Photoshop's stacked instances.
    pub stacked_block: Option<&'a [u8]>,
    pub fill_block: Option<&'a [u8]>,
    /// The FIRST `knko` / `infx` bodies, verbatim.
    pub knockout_block: Option<&'a [u8]>,
    pub interior_block: Option<&'a [u8]>,
    /// The FIRST `fxrp` body, verbatim: a linked pattern overlay's reference
    /// point (`psd_pattern_fill`).
    pub reference_block: Option<&'a [u8]>,
    /// The record's flags byte, which a fill's form reads (bit 4).
    pub flags: u8,
}

struct Cursor<'a> {
    bytes: &'a [u8],
    offset: usize,
}
impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }
    fn take(&mut self, count: usize) -> Result<&'a [u8], String> {
        let end = self
            .offset
            .checked_add(count)
            .ok_or("PSD record size overflow")?;
        let value = self
            .bytes
            .get(self.offset..end)
            .ok_or("truncated PSD layer record")?;
        self.offset = end;
        Ok(value)
    }
    fn byte(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn word(&mut self) -> Result<u16, String> {
        Ok(u16::from_be_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn long(&mut self) -> Result<u32, String> {
        Ok(u32::from_be_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn long_long(&mut self) -> Result<u64, String> {
        Ok(u64::from_be_bytes(self.take(8)?.try_into().unwrap()))
    }
    fn section(&mut self) -> Result<&'a [u8], String> {
        let count = self.long()? as usize;
        self.take(count)
    }
    fn remaining(&self) -> usize {
        self.bytes.len() - self.offset
    }
}

fn long_length(key: &[u8]) -> bool {
    LONG_LENGTH_KEYS.iter().any(|long| key == *long)
}

fn is_key(key: [u8; 4]) -> bool {
    matches!(&key, b"PtFl" | b"SoCo" | b"GdFl")
}

impl<'a> Walk<'a> {
    pub fn read(
        info: &'a [u8],
        sample_bytes: u64,
        (canvas, path_anchors): ((u32, u32), usize),
        large: bool,
        color: u16,
    ) -> Result<Self, String> {
        let top_channel: i16 = if color == 4 { 3 } else { 2 };
        let mut out = Self {
            groups: Vec::new(),
            layers: Vec::new(),
            divider_features: FeatureMarkers::default(),
            bottom: None,
            metadata: Vec::new(),
        };
        if info.is_empty() {
            return Ok(out);
        }
        let mut cursor = Cursor::new(info);
        let count = (cursor.word()? as i16).unsigned_abs() as usize;
        if count > MAX_RECORDS {
            return Err(format!(
                "PSD has too many layer records (max {MAX_RECORDS})"
            ));
        }
        let mut records = Vec::with_capacity(count);
        let (mut extra_bytes, mut blocks) = (0usize, 0usize);
        let mut total_pixels = 0u64;
        // The anchors of the vector masks carried so far, which share the
        // document's cap with the file's paths (`psd_paths::MaskRoom`).
        let mut carried_anchors = path_anchors;
        for _ in 0..count {
            let bounds = [
                cursor.long()? as i32,
                cursor.long()? as i32,
                cursor.long()? as i32,
                cursor.long()? as i32,
            ];
            let mut lengths = Vec::new();
            let channels = cursor.word()? as usize;
            if channels > 56 {
                return Err("PSD layer has too many channels (max 56)".into());
            }
            for _ in 0..channels {
                let kind = cursor.word()? as i16;
                if !(-3..=top_channel).contains(&kind) || lengths.iter().any(|(id, _)| *id == kind)
                {
                    return Err("PSD layer has an unknown or duplicate channel ID".into());
                }
                let length = if large {
                    usize::try_from(cursor.long_long()?).map_err(|_| "PSD record size overflow")?
                } else {
                    cursor.long()? as usize
                };
                if length < 2 {
                    return Err("PSD layer channel length omits compression bytes".into());
                }
                lengths.push((kind, length));
            }
            let metadata_start = cursor.offset;
            if cursor.take(4)? != b"8BIM" {
                return Err("invalid PSD layer blend signature".into());
            }
            let base_blend: [u8; 4] = cursor.take(4)?.try_into().unwrap();
            let opacity_byte = cursor.byte()?;
            let opacity = f32::from(opacity_byte) / 255.0;
            let clipped = cursor.byte()? != 0;
            // Retain the established import convention: bit 1 set is hidden.
            let flags = cursor.byte()?;
            let visible = flags & 2 == 0;
            cursor.byte()?;
            let extra = cursor.section()?;
            extra_bytes = extra_bytes
                .checked_add(extra.len())
                .ok_or("PSD metadata size overflow")?;
            if extra_bytes > MAX_EXTRA_BYTES {
                return Err("PSD layer metadata exceeds the 64 MiB limit".into());
            }
            let mut extra = Cursor::new(extra);
            let mask_body = extra.section()?;
            let mut advanced_mask = false;
            let mut features = FeatureMarkers::default();
            let ranges = extra.section()?;
            features.ranges(ranges);
            let name_len = extra.byte()? as usize;
            extra.take(((name_len + 4) & !3) - 1)?;
            let (mut divider, mut sub_blend, mut scene) = (None, None, false);
            let mut label = 0u8;
            let mut adjustment_block = None;
            let (mut effects_block, mut fill_block) = (None, None);
            let mut stacked_block = None;
            let (mut knockout_block, mut interior_block) = (None, None);
            let mut reference_block = None;
            let mut shmd = None;
            let (mut vmsk, mut vstk) = (None, None);
            let mut companion_block = None;
            while extra.remaining() > 0 {
                blocks += 1;
                if blocks > MAX_BLOCKS {
                    return Err("PSD layer metadata exceeds the 65536-block limit".into());
                }
                if !matches!(extra.take(4)?, b"8BIM" | b"8B64") {
                    return Err("invalid PSD additional layer signature".into());
                }
                let key = extra.take(4)?;
                if large && long_length(key) {
                    return Err(format!(
                        "a PSB layer record holds a 64-bit-length block ({}), which the layer decoder does not read",
                        String::from_utf8_lossy(key)
                    ));
                }
                let body = extra.section()?;
                // `psd_layer_records` consumes the declared length verbatim. Adobe
                // requires an even byte count; do not let an odd block shift
                // its next record away from this bounded walk's interpretation.
                if !body.len().is_multiple_of(2) {
                    return Err("unsupported odd PSD additional layer block length".into());
                }
                let first_adjustment = features.adjustment_key().is_none();
                features.block(key, body);
                if first_adjustment {
                    if let Some(key) = features.adjustment_key() {
                        adjustment_block = Some((key, body));
                    }
                }
                if key == b"CgEd" && companion_block.is_none() {
                    companion_block = Some(body);
                }
                // A group's effects are `lfxs` in Photoshop's files, the
                // `lfx2` body under a section key; the first of either is
                // the record's.
                if (key == b"lfx2" || key == b"lfxs") && effects_block.is_none() {
                    effects_block = Some(body);
                }
                if key == b"lmfx" && stacked_block.is_none() {
                    stacked_block = Some(body);
                }
                if key == b"iOpa" && fill_block.is_none() {
                    fill_block = Some(body);
                }
                if key == b"knko" && knockout_block.is_none() {
                    knockout_block = Some(body);
                }
                if key == b"infx" && interior_block.is_none() {
                    interior_block = Some(body);
                }
                if key == b"shmd" && shmd.is_none() {
                    shmd = Some(body);
                }
                if key == b"vmsk" && vmsk.is_none() {
                    vmsk = Some(body);
                }
                if key == b"vstk" && vstk.is_none() {
                    vstk = Some(body);
                }
                if key == b"fxrp" && reference_block.is_none() {
                    reference_block = Some(body);
                }
                if key == b"lclr" && label == 0 {
                    // Photoshop's sheet colour: u16 big-endian code then six
                    // reserved bytes. A body of any other length, or a code
                    // this build cannot name, stays 0 — a swatch is cosmetic,
                    // and losing a whole document over one would be absurd.
                    // `doc_label`'s codes ARE these codes, so nothing maps.
                    if body.len() == 8 {
                        let code = u16::from_be_bytes(body[..2].try_into().unwrap());
                        if code <= u16::from(doctored_core::doc_label::MAX_LABEL) {
                            label = code as u8;
                        }
                    }
                }
                // A `vmsk` is weighed once the record is read
                // (`vector_mask_usable`); the others are never carried.
                advanced_mask |= matches!(key, b"vsms" | b"lmgm" | b"vmgm");
                if key == b"luni" {
                    // The decoder trusts the internal UTF-16 count, then seeks
                    // back to the block end. Bound that count so a name cannot
                    // borrow samples or metadata from subsequent records.
                    let mut name = Cursor::new(body);
                    let units = name.long()? as usize;
                    let length = units
                        .checked_mul(2)
                        .ok_or("PSD Unicode name length overflow")?;
                    if length > name.remaining() {
                        return Err("PSD Unicode name exceeds its layer block".into());
                    }
                }
                if key == b"lsdk" {
                    return Err(
                        "PSD nested section-divider records are unsupported by the layer decoder"
                            .into(),
                    );
                }
                if key != b"lsct" {
                    continue;
                }
                if divider.is_some() {
                    return Err("duplicate PSD section-divider record".into());
                }
                if !matches!(body.len(), 4 | 12 | 16) {
                    return Err("unsupported PSD section-divider length".into());
                }
                let mut body = Cursor::new(body);
                let kind = body.long()?;
                if kind > 3 {
                    return Err("unknown PSD section-divider type".into());
                }
                divider = Some(kind);
                if body.remaining() >= 8 {
                    if body.take(4)? != b"8BIM" {
                        return Err("invalid PSD section-divider blend signature".into());
                    }
                    sub_blend = Some(body.take(4)?.try_into().unwrap());
                }
                if body.remaining() == 4 {
                    scene = body.long()? != 0;
                }
            }
            let divider = divider.unwrap_or(0);
            // A vector mask Doctored carries leaves the record's mask to it;
            // any other `vmsk` drops the mask with its sentence, as before.
            let carried = vmsk.filter(|body| {
                let Some(anchors) = vector_mask_usable(
                    body,
                    vstk,
                    (color, sample_bytes),
                    adjustment_block.map(|(key, _)| key),
                    mask_body,
                    &lengths,
                    canvas,
                ) else {
                    return false;
                };
                let held = carried_anchors.saturating_add(anchors);
                let fits = held <= 65_536;
                if fits {
                    carried_anchors = held;
                }
                fits
            });
            // A vector mask the import does not carry leaves, on a raster
            // record, the mask Photoshop rendered from it; any other drops
            // the mask with its sentence, as before.
            let vector_role = match (vmsk, carried) {
                (_, Some(_)) => VectorMaskRole::Carried,
                (Some(_), None)
                    if adjustment_block.is_none() && rendered_mask(mask_body, &lengths) =>
                {
                    VectorMaskRole::Rendered
                }
                (Some(body), None)
                    if adjustment_block.is_none()
                        && divider == 0
                        && mask_body.is_empty()
                        && !lengths.iter().any(|(id, _)| matches!(id, -2 | -3))
                        && crate::psd_vector_mask_bake_oracle::bakes(body, canvas) =>
                {
                    VectorMaskRole::Baked
                }
                (Some(_), None) => {
                    advanced_mask = true;
                    VectorMaskRole::None
                }
                (None, None) => VectorMaskRole::None,
            };
            let bake = vmsk.filter(|_| vector_role == VectorMaskRole::Baked);
            let vmsk = carried;
            let pixels = LayerPixels {
                bounds,
                channels: Vec::new(),
                large,
            };
            // Adobe's bit4 ("pixel data irrelevant") is set on every one of
            // Photoshop's own adjustment records, which have no pixels at all;
            // reading it there as a loss would report an alternative
            // appearance that does not exist. Only a record with a rectangle
            // can declare its pixels irrelevant.
            features.flags(flags, divider == 0 && !pixels.is_empty());
            let blend = if matches!(divider, 1 | 2) {
                // The optional lsct key overrides the record key. Without it,
                // use the explicit ordinary record blend, never infer Pass Through.
                blend(sub_blend.unwrap_or(base_blend))?
            } else {
                BlendMode::Normal
            };
            let fill_record = adjustment_block
                .is_some_and(|(key, _)| fill_candidate(divider, key, advanced_mask));
            total_pixels += if divider == 0 && (pixels.is_empty() || fill_record) {
                // A pixel-less adjustment/fill or empty record has no
                // rectangle to charge here; what it becomes (nothing, or one
                // canvas-sized transparent raster) is charged by `admit`.
                // Neither has a Pattern or Solid Color Fill with pixels: it
                // becomes a canvas raster, or a raster of its rectangle when
                // its `PtFl`/`SoCo` does not decode, and `admit` charges whichever
                // (`GroupRecords::canvas_raster`).
                0
            } else if divider == 0 {
                let (w, h) = pixels.dimensions()?;
                u64::from(w) * u64::from(h)
            } else if matches!(divider, 1 | 2) {
                1
            } else {
                0
            };
            if total_pixels > 400_000_000 {
                return Err("PSD aggregate layer pixels exceed the 400 MP native limit".into());
            }
            let metadata = &cursor.bytes[metadata_start..cursor.offset];
            out.metadata.push(metadata);
            records.push(Record {
                pixels,
                lengths,
                divider,
                mask_body,
                advanced_mask,
                vector_role,
                adjustment_block,
                companion_block,
                ranges,
                effects_block,
                stacked_block,
                fill_block,
                knockout_block,
                interior_block,
                reference_block,
                flags,
                fill_record,
                group: Group {
                    opacity,
                    blend,
                    visible,
                    open: divider == 1,
                    parent: None,
                    mask: MaskRecord::Absent,
                    clipped,
                    scene,
                    features,
                    label,
                    reference: reference_point(reference_block),
                    shmd,
                    vmsk,
                    bake,
                },
            });
        }
        for record in &mut records {
            for &(kind, length) in &record.lengths {
                let bytes = cursor.take(length)?;
                // Raw, RLE, ZIP (2) and ZIP-with-prediction (3), at both
                // depths.
                let admitted = u16::from_be_bytes(bytes[..2].try_into().unwrap()) <= 3;
                if kind >= -1 && !admitted {
                    return Err("PSD layer channel uses unsupported compression; only Raw, RLE and ZIP are supported".into());
                }
                record.pixels.channels.push(Channel { kind, bytes });
            }
            record.group.mask = MaskRecord::classify(
                record.mask_body,
                &record.pixels.channels,
                record.advanced_mask,
                large,
                record.vector_role,
            )?;
        }
        // Layer info permits padding to round its size up. Adobe's table says
        // "rounded up to an even byte count", but Photoshop 2025 rounds the
        // 8-bit section to a MULTIPLE OF 4 (its own files carry two trailing
        // zero bytes here), so admit up to three pad bytes and no more.
        if cursor.remaining() > 3 {
            return Err("PSD layer information has unclaimed record/channel bytes".into());
        }
        out.bottom = bottom_record(&records);
        if out.bottom.as_ref().is_some_and(|b| b.background) {
            records[0].group.features.background();
        }
        let mut stack = Vec::new();
        for mut record in records.into_iter().rev() {
            match record.divider {
                1 | 2 => {
                    if stack.len() >= MAX_RECORD_DEPTH {
                        return Err("PSD group nesting exceeds the 128-level parsing limit".into());
                    }
                    let mut group = record.group;
                    if stack.len() >= doctored_core::doc_group::MAX_GROUP_DEPTH as usize
                        && group.mask.present()
                    {
                        group.mask = MaskRecord::Dropped(
                            "the masked folder is dissolved beyond the 10-level nesting limit",
                        );
                    }
                    group.parent = stack.last().copied();
                    record.group = group;
                    out.groups.push(record);
                    stack.push(out.groups.len() as u32);
                }
                3 => {
                    out.divider_features.merge(record.group.features);
                    if record.group.mask.present() {
                        return Err(
                            "PSD bounding divider has an unsupported mask record/channel".into(),
                        );
                    }
                    stack
                        .pop()
                        .ok_or("PSD group has an unmatched closing divider")?;
                }
                _ => {
                    record.group.parent = stack.last().copied();
                    out.layers.push(record);
                }
            }
        }
        if !stack.is_empty() {
            return Err("PSD group is missing its closing divider".into());
        }
        if out.groups.len() + out.layers.len() > MAX_DRDC_LAYERS as usize {
            return Err(format!(
                "PSD import exceeds the {MAX_DRDC_LAYERS}-row native layer limit"
            ));
        }
        Ok(out)
    }

    /// Keep the existing decoder's names/properties/tree interpretation while
    /// removing all original channel data. Its signed-bound conversion and u16
    /// row count cannot corrupt raw-channel framing. Each admitted record keeps
    /// its ordinal and exact metadata bytes; channels=0, rectangle=0. The tiny
    /// RGB canvas/composite belong only to this metadata view, never the document.
    pub fn metadata_psd(&self) -> Vec<u8> {
        let info_len =
            2 + self.metadata.len() * 18 + self.metadata.iter().map(|m| m.len()).sum::<usize>();
        let padded = info_len + info_len % 2;
        let mut bytes = Vec::with_capacity(51 + padded);
        bytes.extend_from_slice(b"8BPS\0\x01\0\0\0\0\0\0");
        bytes.extend_from_slice(&3u16.to_be_bytes());
        bytes.extend_from_slice(&1u32.to_be_bytes());
        bytes.extend_from_slice(&1u32.to_be_bytes());
        bytes.extend_from_slice(&8u16.to_be_bytes());
        bytes.extend_from_slice(&3u16.to_be_bytes());
        bytes.extend_from_slice(&[0; 8]);
        bytes.extend_from_slice(&((padded + 8) as u32).to_be_bytes());
        bytes.extend_from_slice(&(padded as u32).to_be_bytes());
        bytes.extend_from_slice(&(self.metadata.len() as i16).to_be_bytes());
        for metadata in &self.metadata {
            bytes.extend_from_slice(&[0; 18]);
            bytes.extend_from_slice(metadata);
        }
        if info_len != padded {
            bytes.push(0);
        }
        bytes.extend_from_slice(&[0; 9]); // global mask length, raw RGB composite
        bytes
    }
}

/// The anchors of a record's `vmsk` when it is a vector mask Doctored
/// carries (`psd_paths`), before the document's anchor cap is weighed: a
/// Grayscale (a Duotone file's included), RGB, CMYK or Lab file at any
/// depth its open reads, a body whose path Doctored holds exactly on the
/// file's `canvas` (`psd_paths::vmsk_shape`), mask channels beside it in a
/// form the import reads ([`beside_vector_mask`]), no ENABLED vector stroke
/// (`vstk`), whose
/// shape layer's pixels show a stroke a fill under the path would not, and
/// — on a record whose first adjustment key `adjustment` is a fill's — a
/// fill the file's open imports as a fill layer ([`fill_imported`]): carried
/// over any other, the path would leave a shape layer neither its fill nor
/// the pixels it stores. `None` for every other `vmsk`.
fn vector_mask_usable(
    body: &[u8],
    vstk: Option<&[u8]>,
    (color, sample_bytes): (u16, u64),
    adjustment: Option<[u8; 4]>,
    mask_body: &[u8],
    lengths: &[(i16, usize)],
    canvas: (u32, u32),
) -> Option<usize> {
    let stroked = vstk.is_some_and(|body| {
        crate::psd_descriptor_oracle::read(body)
            .ok()
            .and_then(|d| d.bool(b"strokeEnabled").ok().flatten())
            .is_none_or(|enabled| enabled)
    });
    let usable = matches!(color, 1 | 3 | 4 | 9)
        && adjustment.is_none_or(|key| !is_key(key) || fill_imported(color, sample_bytes, key))
        && beside_vector_mask(mask_body, lengths)
        && !stroked;
    if !usable {
        return None;
    }
    let (shape, _) = crate::psd_paths_oracle::vmsk_shape(body, canvas)?;
    Some(shape.anchor_count())
}

/// Whether a record's mask channels sit beside its `vmsk` in a form the
/// import reads (`psd_raster_masks::VectorMaskRole`): none at all, or
/// Photoshop's `-2` rendered from the path (a 20-byte body, flag bit 3),
/// with the user's own `-3` and the 36-byte body when the layer has both.
fn beside_vector_mask(mask_body: &[u8], lengths: &[(i16, usize)]) -> bool {
    let real = lengths.iter().any(|(id, _)| *id == -3);
    if !lengths.iter().any(|(id, _)| *id == -2) {
        return !real && mask_body.is_empty();
    }
    // A lone `-2` is the rendering or, unrendered, the user's own mask.
    if real {
        rendered_mask(mask_body, lengths) && mask_body.len() == 36
    } else {
        mask_body.len() == 20
    }
}

/// Whether a record's `-2` is a mask Photoshop rendered from its vector mask
/// (mask flag bit 3 on a body of at least 20 bytes).
fn rendered_mask(mask_body: &[u8], lengths: &[(i16, usize)]) -> bool {
    lengths.iter().any(|(id, _)| *id == -2) && mask_body.len() >= 20 && mask_body[17] & 8 != 0
}

/// Whether the layered open of a `color` file at `sample_bytes` imports a
/// fill record keyed `key` as a fill layer: RGB at 8 and 16 bits and CMYK
/// every kind, 32-bit RGB a Solid Color fill (`psd_import_float`, which
/// refuses the layered choice over a Gradient or Pattern fill); a Grayscale
/// or Lab open, at any depth, imports none (`psd_import_gray::dropped`,
/// `psd_import_lab::dropped`).
fn fill_imported(color: u16, sample_bytes: u64, key: [u8; 4]) -> bool {
    match (color, sample_bytes) {
        (3, 1 | 2) | (4, _) => true,
        (3, _) => &key == b"SoCo",
        _ => false,
    }
}

/// A layer record whose first adjustment key `key` is a Pattern Fill, a
/// Solid Color Fill or a Gradient Fill, RGB or CMYK:
/// the walk decodes it
/// in every form (`psd_fill_layer::Form`) and its pixel precheck defers it
/// to `admit`'s canvas-raster charge. A record with an advanced mask
/// (`advanced`: a `vmsk` Doctored does not carry, a `vsms`, or
/// `lmgm`/`vmgm`) is not one: a fill there would cover the canvas, so it
/// keeps its pixels and marker losses (a pixel-less one is omitted), as
/// before. Photoshop's SHAPE layer — a fill under a CARRIED `vmsk`
/// (`vector_mask_usable`) — is one: it imports as the fill layer under its
/// vector mask (`psd_paths`), or as its pixels when its fill does not decode.
fn fill_candidate(divider: u32, key: [u8; 4], advanced: bool) -> bool {
    divider == 0 && !advanced && is_key(key)
}

/// A record's reference point from its first `fxrp` body (`Group::reference`):
/// each coordinate rounded and clamped to i32; (0, 0) when absent, malformed
/// or not finite.
fn reference_point(body: Option<&[u8]>) -> (i32, i32) {
    let clamp = |v: f64| v.round().clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32;
    body.and_then(reference_of)
        .filter(|(x, y)| x.is_finite() && y.is_finite())
        .map_or((0, 0), |(x, y)| (clamp(x), clamp(y)))
}

/// FILE record 0 as the Background mark reads it, or `None` when there is
/// no record 0 or it is not an ordinary layer record. Framed metadata only.
fn bottom_record(records: &[Record<'_>]) -> Option<BottomRecord> {
    let first = records.first()?;
    if first.divider != 0 {
        return None;
    }
    // A true Photoshop Background has a rectangle and ONLY the colour
    // channels: no id `-1` at all. Every ordinary bottom layer has one.
    let background = !first.pixels.is_empty() && !first.lengths.iter().any(|(id, _)| *id == -1);
    Some(BottomRecord { background })
}

const PSD_BLEND_KEYS: [[u8; 4]; 27] = [
    *b"norm", *b"diss", *b"dark", *b"mul ", *b"idiv", *b"lbrn", *b"dkCl", *b"lite", *b"scrn",
    *b"div ", *b"lddg", *b"lgCl", *b"over", *b"sLit", *b"hLit", *b"vLit", *b"lLit", *b"pLit",
    *b"hMix", *b"diff", *b"smud", *b"fsub", *b"fdiv", *b"hue ", *b"sat ", *b"colr", *b"lum ",
];

/// Share the existing layer-mode conversion, whose numbers the key table is in
/// the order of.
fn blend(key: [u8; 4]) -> Result<BlendMode, String> {
    if &key == b"pass" {
        return Ok(BlendMode::PassThrough);
    }
    PSD_BLEND_KEYS
        .iter()
        .position(|candidate| *candidate == key)
        .map(|index| live::map_psd_blend(index as i32 + 1))
        .ok_or_else(|| format!("unsupported PSD group blend key {:02x?}", key))
}
