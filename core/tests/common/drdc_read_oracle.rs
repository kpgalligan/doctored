//! The byte native file's reader as it was before Phase 4.8 (`core/src/drdc_read.rs`, with `drdc.rs`'s `expected_mask_dims`), up to the
//! first plane's decode, over `native_stream_oracle`'s reader and plain values. A file with retained sources or live vector masks is
//! not read to its end ([`BEYOND`]): what those ask of a document is the live code's, and the comparison of two builds holds them. No
//! file of `blood_drdc_read.rs` holds what a word about a style or a description claims, so each such word is refused.

use std::io::Cursor;

use doctored_core::blood::probe_drdc_read::{Comps, Offered, Paths, WarpRead};
use doctored_core::gen_variations::GeneratedVariations;
use doctored_core::icc::IccProfile;
use doctored_core::job_control::DrJobControl;
use image::codecs::png::PngDecoder;
use image::ImageDecoder;

use crate::drdc_capacity_oracle as capacity;
use crate::drdc_inputs::{is_tag, style_kept};
use crate::drdc_oracle::{sane_origin, sane_position};
use crate::native_readers_oracle as tables;
use crate::native_stream_oracle::{Payload, Reader};
use crate::native_tables_oracle as small;
use crate::warp_field_oracle::{valid_mask, validate_structure, MAX_GROUP_DEPTH};

/// Where this reader stops: no sentence of the format.
pub const BEYOND: &str = "beyond the oracle";

const MAX_DRDC_NAME_LEN: u32 = 64 * 1024;
const MAX_DRDC_PNG_LEN: u32 = 1024 * 1024 * 1024;
const MAX_DRDC_META_LEN: u32 = 16 * 1024 * 1024;
const MAX_DRDC_BLOB_LEN: u32 = 16 * 1024 * 1024;
const MAX_DRDC_DECODED_BYTES: u64 = 1_600_000_000;
const MAX_GUIDES: usize = 1024;
const LOCK_ALL: u32 = 7;
const DRDC_VERSION: u32 = 89;
const LEGACY_DRDC_VERSION: u32 = 10;
const NORMAL: i32 = 0;
const PASS_THROUGH: i32 = 27;

#[derive(Clone, Debug, PartialEq)]
pub struct LayerRead {
    pub name: String,
    pub offset: (i32, i32),
    pub opacity: u32,
    pub blend: i32,
    pub visible: bool,
    pub size: (u32, u32),
    /// The mask's size and its samples.
    pub mask: Option<((u32, u32), Vec<u8>)>,
    pub mask_enabled: bool,
    pub mask_offset: (i32, i32),
    pub linked: bool,
    pub density: u32,
    pub feather: u32,
    pub outside: u8,
    pub meta: Option<String>,
    pub clipped: bool,
    /// Whether the style says anything.
    pub styled: bool,
    pub group: bool,
    pub depth: u16,
    pub locks: u32,
    pub link: u32,
    pub open: bool,
    pub label: u8,
    pub reference: (i32, i32),
    /// The file's own identity, when it has them.
    pub id: Option<u64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChannelRead {
    pub name: String,
    pub color: [u8; 3],
    pub opacity: u32,
    pub selected: bool,
    pub ink: Option<([u64; 3], u8)>,
}

/// Everything a file says before its planes decode.
#[derive(Clone, Debug)]
pub struct FileRead {
    pub size: (u32, u32),
    /// The global light as stored, for a file that has one.
    pub light: Option<(f32, f32)>,
    pub layers: Vec<LayerRead>,
    pub channels: Vec<ChannelRead>,
    pub resolution: [u32; 2],
    /// The profile's bytes when they are an RGB profile's.
    pub profile: Option<Vec<u8>>,
    pub packets: [Option<Vec<u8>>; 3],
    pub origin: [u64; 2],
    /// As the file has them, those that are no number left out.
    pub guides: Vec<(u8, u64)>,
    pub linear: bool,
    pub samplers: Vec<[u32; 3]>,
    pub paths: Paths,
    pub comps: Option<Comps>,
    pub warps: Vec<WarpRead>,
    pub variations: Vec<(usize, GeneratedVariations)>,
    pub background: Option<(usize, u32)>,
}

fn sane_opacity(opacity: f32) -> f32 {
    if opacity.is_finite() {
        opacity.clamp(0.0, 1.0)
    } else {
        1.0
    }
}

fn sane_ppi(v: f32) -> f32 {
    if v.is_finite() && v > 0.0 {
        ((f64::from(v.clamp(1.0, 30_000.0)) * 1e4).round() / 1e4) as f32
    } else {
        72.0
    }
}

fn expected_mask_dims(group: bool, pixels: (u32, u32), width: u32, height: u32) -> (u32, u32) {
    match group {
        false => pixels,
        true => (width, height),
    }
}

/// Reads a slot; the cap error names it, and the cap is checked BEFORE a byte is taken.
fn take_opt_bytes(r: &mut Reader<'_>, what: &str, cap: u32) -> Result<Option<Vec<u8>>, String> {
    if r.u8()? == 0 {
        return Ok(None);
    }
    let len = r.u32()?;
    capacity::slot_length(len as usize, cap, what)?;
    Ok(Some(r.take(len as usize)?.to_vec()))
}

fn take_opt_string(r: &mut Reader<'_>, what: &str) -> Result<Option<String>, String> {
    Ok(
        take_opt_bytes(r, &format!("layer {what}"), MAX_DRDC_META_LEN)?
            .map(|b| String::from_utf8_lossy(&b).into_owned()),
    )
}

fn bytes_of<'a>(payload: &Payload<'a>) -> &'a [u8] {
    match payload {
        Payload::Bytes(bytes) => bytes,
        Payload::File { .. } => unreachable!("this oracle reads bytes in memory"),
    }
}

fn png_dimensions(png: &Payload<'_>, what: &str) -> Result<(u32, u32), String> {
    let decoder = PngDecoder::with_limits(Cursor::new(bytes_of(png)), image::Limits::default())
        .map_err(|e| format!("failed to inspect {what}: {e}"))?;
    capacity::decoded_bytes(decoder.total_bytes())?;
    Ok(decoder.dimensions())
}

/// A word with no table whose claim holds of nothing here, and its refusal.
fn nothing_claims(has: bool, refusal: &str) -> Result<(), String> {
    match has {
        true => Err(refusal.into()),
        false => Ok(()),
    }
}

pub fn parse(bytes: &[u8]) -> Result<FileRead, String> {
    let (mut r, job) = (Reader::new(bytes), DrJobControl::default());
    let magic = r.take(4)?;
    if magic != b"DRDC" && magic != b"RZDC" {
        return Err("not a DRDC document".to_string());
    }
    let mut word = r.u32()?;
    let has_ids = word == 45;
    if has_ids {
        word = r.u32()?;
    }
    // Each conditional word in turn: here it is, and the next is read, or the same one is asked of the next. A `bare` one may
    // stand without the identity wrapper.
    macro_rules! words {
        ($($name:ident = $word:literal $($bare:ident)?;)*) => {
            $(
                let $name = word == $word && (has_ids $(|| stringify!($bare) == "bare")?);
                if $name {
                    word = r.u32()?;
                }
            )*
        };
    }
    words! {
        has_ops = 116;
        has_samples = 115;
        has_clipping_path = 114;
        has_background = 113;
        has_spot = 112;
        has_method = 111;
        has_align = 105;
        has_midpoint = 104;
        has_smooth = 103;
        has_large = 102;
        has_multichannel = 101;
        has_wide = 100;
        has_glow_gradient = 99;
        has_texture = 98;
        has_noise = 97;
        has_contour = 96;
        has_stroke_pattern = 95;
        has_options = 94;
        has_angle = 93;
        has_variations = 92;
        has_reference = 91;
        has_pattern = 90;
        has_stacked = 89;
        has_raw_locals = 79;
        has_paths = 74;
        float_contents = 73;
        float_masters = 72;
        has_looks = 71;
        has_stack = 69;
    }
    let has_contents = has_ids && word == 65;
    if (has_stack || float_contents) && !has_contents {
        return Err("invalid native smart object contents word".into());
    }
    if has_contents {
        word = r.u32()?;
    }
    words! {
        has_curve_maps = 63;
        has_levels = 61;
        has_samplers = 59;
        has_refusals = 56;
        has_warp = 53;
        has_projective = 51;
        has_knockout = 49;
        has_comps = 43 bare;
        has_label = 41 bare;
        has_evaluation = 38 bare;
        has_outside = 28 bare;
    }
    let version = word;
    if has_outside && !matches!(version, 10 | 14 | 16 | 18 | 21 | 23) {
        return Err("invalid native mask outside byte body version".into());
    }
    if version == 0 || version > DRDC_VERSION {
        return Err(format!("unsupported DRDC version {version}"));
    }
    let holds_sources = matches!(version, 14 | 16 | 18 | 21 | 23);
    if version > LEGACY_DRDC_VERSION && !holds_sources {
        return Err(format!("unsupported DRDC version {version} in the RGBA8 reader; use the preserving high-depth document reader (no RGBA8 fallback)"));
    }
    let has_mask_and_meta = version >= 2;
    let has_clipped = version >= 3;
    let has_style = version >= 4;
    let has_channels = version >= 5;
    let has_document_tail = version >= 6;
    let has_groups = version >= 7;
    let has_guides = version >= 8;
    let width = r.u32()?;
    let height = r.u32()?;
    capacity::canvas_size(width, height)?;
    let count = capacity::layer_count(r.u32()? as usize)?;
    let light = if version >= 4 {
        Some((r.f32()?, r.f32()?))
    } else {
        None
    };
    let mut layers = Vec::with_capacity(count as usize);
    let mut total_pixels: u64 = 0;
    let mut total_mask_pixels: u64 = 0;
    for _ in 0..count {
        let name_len = r.u32()?;
        if name_len > MAX_DRDC_NAME_LEN {
            return Err(format!("layer name length {name_len} out of range"));
        }
        let name = String::from_utf8_lossy(r.take(name_len as usize)?).into_owned();
        let off_x = r.i32()?;
        let off_y = r.i32()?;
        let opacity = sane_opacity(r.f32()?);
        let blend_raw = r.u32()?;
        let blend = i32::try_from(blend_raw)
            .ok()
            .filter(|mode| (0..=PASS_THROUGH).contains(mode))
            .unwrap_or(NORMAL);
        let visible = r.u8()? != 0;
        let png_len = r.u32()?;
        if png_len > MAX_DRDC_PNG_LEN {
            return Err(format!("layer PNG length {png_len} out of range"));
        }
        let png = r.take_payload(u64::from(png_len))?;
        let (lw, lh) = png_dimensions(&png, "layer pixels")?;
        total_pixels = total_pixels.saturating_add(u64::from(lw) * u64::from(lh));
        capacity::layer_pixels(total_pixels)?;
        let mut mask_raw: Option<Payload<'_>> = None;
        let mut independent_mask_dims = None;
        let mut mask_enabled = true;
        let mut meta = None;
        let layer_px = u64::from(lw) * u64::from(lh);
        let canvas_px = u64::from(width) * u64::from(height);
        if has_mask_and_meta {
            let present = r.u8()? != 0;
            mask_enabled = r.u8()? != 0;
            if present {
                let mask_len = r.u32()?;
                if version >= 10 {
                    let dims = (r.u32()?, r.u32()?);
                    capacity::mask_dimensions(dims)?;
                    if u64::from(dims.0) * u64::from(dims.1) != u64::from(mask_len) {
                        return Err(
                            "layer mask length does not match independent dimensions".to_string()
                        );
                    }
                    independent_mask_dims = Some(dims);
                } else if u64::from(mask_len) != layer_px && u64::from(mask_len) != canvas_px {
                    return Err(format!(
                        "layer mask length {mask_len} does not match the layer's {layer_px} pixels"
                    ));
                }
                total_mask_pixels = total_mask_pixels.saturating_add(u64::from(mask_len));
                if version >= 10 {
                    capacity::mask_pixels(total_mask_pixels)?;
                }
                mask_raw = Some(r.take_payload(u64::from(mask_len))?);
            }
            meta = take_opt_string(&mut r, "meta")?;
        }
        let clipped = has_clipped && r.u8()? != 0;
        let style = if has_style {
            take_opt_string(&mut r, "style")?
        } else {
            None
        };
        let (locks, link, depth, group, open) = if has_groups {
            let locks = r.u32()? & LOCK_ALL;
            let link = r.u32()?;
            let depth = r.u16()?;
            if depth > MAX_GROUP_DEPTH {
                return Err(format!(
                    "layer nesting deeper than {MAX_GROUP_DEPTH} levels ({depth})"
                ));
            }
            let group = match r.u8()? {
                0 => false,
                1 => true,
                other => return Err(format!("unsupported layer kind {other}")),
            };
            (locks, link, depth, group, r.u8()? != 0)
        } else {
            (0, 0, 0, false, true)
        };
        let (mw, mh) = independent_mask_dims
            .unwrap_or_else(|| expected_mask_dims(group, (lw, lh), width, height));
        let (mut mask_offset, mut linked) = ((off_x, off_y), true);
        let (mut density, mut feather) = (1.0_f32, 0.0_f32);
        if version >= 10 && mask_raw.is_some() {
            mask_offset = (r.i32()?, r.i32()?);
            linked = match r.u8()? {
                0 => false,
                1 => true,
                _ => return Err("invalid mask link flag".to_string()),
            };
            density = r.f32()?;
            feather = r.f32()?;
            if !valid_mask(density, feather, 0, (mw, mh)) {
                return Err("invalid mask properties or feather extent".to_string());
            }
        }
        let mask = match mask_raw {
            None => None,
            Some(raw) => {
                let expected = u64::from(mw) * u64::from(mh);
                if raw.len() != expected {
                    let n = raw.len();
                    return Err(match group {
                        false => format!(
                            "layer mask length {n} does not match the layer's {expected} pixels"
                        ),
                        true => format!(
                            "layer mask length {n} does not match the canvas's {expected} pixels"
                        ),
                    });
                }
                Some(((mw, mh), bytes_of(&raw).to_vec()))
            }
        };
        layers.push(LayerRead {
            name,
            offset: (off_x, off_y),
            opacity: opacity.to_bits(),
            blend,
            visible,
            size: (lw, lh),
            mask,
            mask_enabled,
            mask_offset,
            linked,
            density: density.to_bits(),
            feather: feather.to_bits(),
            outside: 0,
            meta,
            clipped,
            styled: style.as_deref().is_some_and(style_kept),
            group,
            depth,
            locks,
            link,
            open,
            label: 0,
            reference: (0, 0),
            id: None,
        });
    }
    let structure: Vec<_> = layers.iter().map(|l| (l.depth, l.group)).collect();
    if !validate_structure(&structure) {
        return Err("malformed layer group structure".to_string());
    }
    let canvas = u64::from(width) * u64::from(height);
    let counted = layers.iter().filter(|l| {
        l.group
            && (l.blend != PASS_THROUGH
                || f32::from_bits(l.opacity) < 1.0
                || (l.mask.is_some() && l.mask_enabled)
                || l.styled
                || l.clipped)
    });
    capacity::group_pixels(counted.fold(0u64, |acc, _| acc.saturating_add(canvas)))?;
    nothing_claims(has_knockout, "invalid native knockout word")?;
    nothing_claims(has_levels, "invalid native levels word")?;
    nothing_claims(has_curve_maps, "invalid native curves word")?;
    nothing_claims(has_looks, "invalid native look word")?;
    let mut channels = Vec::new();
    if has_channels {
        let count = capacity::channel_count(r.u32()? as usize, width, height)?;
        channels = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let name_len = r.u32()?;
            if name_len > MAX_DRDC_NAME_LEN {
                return Err(format!("channel name length {name_len} out of range"));
            }
            let name = String::from_utf8_lossy(r.take(name_len as usize)?).into_owned();
            let color = [r.u8()?, r.u8()?, r.u8()?];
            let opacity = sane_opacity(r.f32()?);
            let selected = r.u8()? != 0;
            let png_len = r.u32()?;
            if png_len > MAX_DRDC_PNG_LEN {
                return Err(format!("channel PNG length {png_len} out of range"));
            }
            let png = r.take_payload(u64::from(png_len))?;
            let (cw, ch) = png_dimensions(&png, "channel plane")?;
            if (cw, ch) != (width, height) {
                return Err(format!(
                    "channel plane {cw}x{ch} does not match the {width}x{height} canvas"
                ));
            }
            channels.push(ChannelRead {
                name,
                color,
                opacity: opacity.to_bits(),
                selected,
                ink: None,
            });
        }
    }
    let (resolution, profile, packets) = if has_document_tail {
        let resolution = [r.f32()?, r.f32()?].map(sane_ppi);
        let icc = take_opt_bytes(&mut r, "ICC profile", MAX_DRDC_BLOB_LEN)?;
        let exif = take_opt_bytes(&mut r, "EXIF packet", MAX_DRDC_BLOB_LEN)?;
        let xmp = take_opt_bytes(&mut r, "XMP packet", MAX_DRDC_BLOB_LEN)?;
        let iptc = take_opt_bytes(&mut r, "IPTC packet", MAX_DRDC_BLOB_LEN)?;
        let rgb = icc.clone().filter(|b| IccProfile::parse(b).is_some());
        if holds_sources && icc.is_some() && rgb.is_none() {
            return Err("invalid embedded-source document RGB profile".to_string());
        }
        (resolution, rgb, [exif, xmp, iptc])
    } else {
        ([72.0; 2], None, [None, None, None])
    };
    let (origin, guides) = if has_guides {
        let origin = sane_origin((r.f64()?, r.f64()?), width, height);
        let count = r.u32()?;
        if count as usize > MAX_GUIDES {
            return Err(format!("invalid guide count {count}"));
        }
        let mut list = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let raw = r.u8()?;
            let extent = match raw {
                0 => f64::from(height),
                1 => f64::from(width),
                _ => return Err(format!("unsupported guide orientation {raw}")),
            };
            if let Some(position) = sane_position(r.f64()?, extent) {
                list.push((raw, position.to_bits()));
            }
        }
        (origin, list)
    } else {
        ((0.0, 0.0), Vec::new())
    };
    if holds_sources {
        return Err(BEYOND.into());
    }
    nothing_claims(float_masters, "invalid native float master word")?;
    nothing_claims(has_raw_locals, "invalid native RAW locals word")?;
    if has_outside {
        for index in small::mask_outside::parse(&mut r, layers.len(), &job)? {
            let layer = &mut layers[index];
            if layer.mask.is_none() {
                return Err("native mask outside reference has no mask".into());
            }
            layer.outside = 255;
        }
        if !has_evaluation && !has_label && !has_comps && !has_ids && r.remaining() != 0 {
            return Err("native mask outside has trailing bytes".into());
        }
    }
    if has_evaluation {
        small::evaluation::parse(&mut r)?;
        if !has_label && !has_comps && !has_ids && r.remaining() != 0 {
            return Err("native evaluation has trailing bytes".into());
        }
        // Whether a profile of the file's own encodes linear light is its tables' to say.
        if (profile.as_deref()).is_some_and(|bytes| bytes != &IccProfile::srgb().bytes()[..]) {
            return Err(BEYOND.into());
        }
    }
    if has_label {
        for (index, code) in small::label::parse(&mut r, layers.len(), &job)? {
            layers[index].label = code;
        }
        if !has_comps && !has_ids && r.remaining() != 0 {
            return Err("native layer labels have trailing bytes".into());
        }
    }
    let comps = if has_comps {
        Some(tables::comps(&mut r, layers.len(), has_ids, &job)?)
    } else {
        None
    };
    if has_projective {
        let mut none = small::source_transform::Sources {
            assets: Vec::new(),
            bindings: Vec::new(),
        };
        small::source_transform::parse(&mut r, &mut none, layers.len())?;
    }
    let warps = if has_warp {
        let fallbacks: Vec<_> = (layers.iter())
            .map(|l| {
                let pixels = (!l.group).then_some((l.offset, l.size));
                let mask = l.mask.as_ref();
                let mask = mask.map(|(size, _)| ((l.mask_offset, *size), l.linked, l.outside));
                Some((pixels, mask))
            })
            .collect();
        let (entries, originals) = tables::warps(&mut r, 1, MAX_DRDC_DECODED_BYTES, &fallbacks)?;
        capacity::warp_decoded_capacity(
            originals,
            total_pixels.saturating_mul(4),
            total_mask_pixels,
            canvas * channels.len() as u64,
            0,
        )?;
        entries
    } else {
        Vec::new()
    };
    if has_refusals {
        small::source_refusal::parse(&mut r, &mut [])?;
    }
    let samplers = if has_samplers {
        small::sampler::parse(&mut r, width, height)?
    } else {
        Vec::new()
    };
    if has_contents {
        return Err(BEYOND.into());
    }
    let paths = if has_paths {
        tables::paths(&mut r, layers.len(), 1)?
    } else {
        Default::default()
    };
    nothing_claims(has_clipping_path, "invalid native clipping path word")?;
    nothing_claims(has_ops, "invalid native subpath operations word")?;
    let variations = if has_variations {
        let offered: Vec<Option<Offered>> = (layers.iter())
            .map(|l| {
                let mask = l.mask.as_ref().map(|(size, _)| (*size, l.mask_offset));
                let tagged = l.meta.as_deref().is_some_and(is_tag);
                (!l.group).then_some((l.size, tagged, mask))
            })
            .collect();
        tables::variations(&mut r, false, &offered)?
    } else {
        Vec::new()
    };
    if has_reference {
        for (index, reference) in small::reference::parse(&mut r, layers.len(), &job)? {
            layers[index].reference = reference;
        }
    }
    if has_spot {
        for (index, ink) in small::spot_channel::parse(&mut r, channels.len(), &job)? {
            channels[index].ink = Some((ink.lab().map(f64::to_bits), ink.solidity()));
        }
    }
    let background = if has_background {
        Some(small::background::parse(&mut r, layers.len())?)
    } else {
        None
    };
    if !paths.1.is_empty() {
        return Err(BEYOND.into());
    }
    if has_ids {
        let ids = small::identity::parse(&mut r, layers.len(), &job)?;
        for (layer, id) in layers.iter_mut().zip(ids) {
            layer.id = Some(id);
        }
        if r.remaining() != 0 {
            return Err("native layer ids have trailing bytes".into());
        }
    }
    if comps.is_some() && !has_ids && r.remaining() != 0 {
        return Err("native layer comps have trailing bytes".into());
    }
    for (has, what) in [
        (has_stacked, "stacked effects"),
        (has_pattern, "pattern overlay"),
        (has_angle, "pattern overlay angle"),
        (has_options, "gradient options"),
        (has_stroke_pattern, "pattern stroke"),
        (has_contour, "contour"),
        (has_noise, "noise"),
        (has_texture, "texture"),
        (has_glow_gradient, "glow gradient"),
        (has_wide, "wide colour"),
        (has_multichannel, "multichannel blend if"),
        (has_large, "large artwork description"),
        (has_smooth, "gradient smoothness"),
        (has_midpoint, "gradient midpoint"),
        (has_align, "gradient fill alignment"),
        (has_method, "gradient map method"),
        (has_samples, "pattern samples"),
    ] {
        nothing_claims(has, &format!("invalid native {what} word"))?;
    }
    Ok(FileRead {
        size: (width, height),
        light,
        layers,
        channels,
        resolution: resolution.map(f32::to_bits),
        profile,
        packets,
        origin: [origin.0.to_bits(), origin.1.to_bits()],
        guides,
        linear: has_evaluation,
        samplers,
        paths,
        comps,
        warps,
        variations,
        background,
    })
}
