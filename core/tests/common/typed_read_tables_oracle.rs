//! The typed native file's reader as it was before Phase 4.19 (`core/src/precision_native_read.rs`), past the records: its tables in
//! their order, what each was attached to, what the words claimed, and the admission, up to the first plane's decode. What a word with
//! no table claims of a style, a description or a comp is asked of the live code, whose it still is.

use std::io::Cursor;
use std::sync::Arc;

use doctored_core::blood::probe_drdc_read::{tag_refusal, Fallback, MaskRead, Offered};
use doctored_core::blood::probe_native::Input;
use doctored_core::blood::probe_typed_read::{self as live, ChannelRead, FileRead, RecordRead};
use doctored_core::doc_comps::LayerComp;
use doctored_core::job_control::DrJobControl;
use doctored_core::style::{BlendIf, BlendIfRange, LayerStyle};
use image::codecs::png::PngDecoder;
use image::ImageDecoder;

use crate::native_readers_oracle as tables;
use crate::native_sources_oracle::{self as sources, PendingSources};
use crate::native_stream_oracle::{NativeFile, Payload, Reader};
use crate::native_tables_oracle as small;
use crate::precision_png_oracle::{native_png_band_scratch, native_png_decode_scratch, png_header};
use crate::typed_plan_oracle::{admit, reopen_scratch, scalar_capacity};
use crate::typed_read_oracle::{
    any_pending, body, Body, Pending, Pixels, Plan, MAX_TOTAL_MASK_PIXELS,
};
use crate::typed_tables_oracle as typed;
use crate::warp_field_oracle::valid_mask;

const MAX_DECODED_BYTES: u64 = 8 * 1024 * 1024 * 1024;
const BOOKKEEPING_BYTES: u64 = 1024 * 1024;

/// Each word that is checked both ways against what the file holds, with its refusals, the second empty where a table made it.
const CLAIMS: [(u32, &str, &str); 26] = [
    (
        50,
        "invalid native knockout word",
        "native knockout styles require DRDC 50",
    ),
    (
        62,
        "invalid native levels word",
        "native per-channel levels require DRDC 62",
    ),
    (
        64,
        "invalid native curves word",
        "native curve maps require DRDC 64",
    ),
    (67, "invalid native float master word", ""),
    (
        71,
        "invalid native look word",
        "Color Lookup abstract looks require DRDC 71",
    ),
    (
        79,
        "invalid native RAW locals word",
        "RAW sources with more than four local masks or over 512 MiB of resources require DRDC 79",
    ),
    (
        89,
        "invalid native stacked effects word",
        "native stacked layer effects require DRDC 89",
    ),
    (
        90,
        "invalid native pattern overlay word",
        "native pattern overlays require DRDC 90",
    ),
    (
        93,
        "invalid native pattern overlay angle word",
        "native pattern overlay angles require DRDC 93",
    ),
    (
        94,
        "invalid native gradient options word",
        "native shape burst and dithered gradients require DRDC 94",
    ),
    (
        95,
        "invalid native pattern stroke word",
        "native pattern strokes require DRDC 95",
    ),
    (
        96,
        "invalid native contour word",
        "native layer style contours require DRDC 96",
    ),
    (
        97,
        "invalid native noise word",
        "native layer style noise requires DRDC 97",
    ),
    (
        98,
        "invalid native texture word",
        "native bevel texture requires DRDC 98",
    ),
    (
        99,
        "invalid native glow gradient word",
        "native gradient glow requires DRDC 99",
    ),
    (
        100,
        "invalid native wide colour word",
        "native wide style colour requires DRDC 100",
    ),
    (
        101,
        "invalid native multichannel blend if word",
        "native multichannel blend if requires DRDC 101",
    ),
    (102, "invalid native large artwork description word", ""),
    (
        103,
        "invalid native gradient smoothness word",
        "native gradient smoothness requires DRDC 103",
    ),
    (
        104,
        "invalid native gradient midpoint word",
        "native gradient midpoints require DRDC 104",
    ),
    (
        105,
        "invalid native gradient fill alignment word",
        "native gradient fill alignment requires DRDC 105",
    ),
    (
        111,
        "invalid native gradient map method word",
        "native gradient map method requires DRDC 111",
    ),
    (
        114,
        "invalid native clipping path word",
        "native clipping path requires DRDC 114",
    ),
    (
        115,
        "invalid native pattern samples word",
        "native pattern samples require DRDC 115",
    ),
    (
        116,
        "invalid native subpath operations word",
        "native subpath operations require DRDC 116",
    ),
    // The style's own, which the CMYK words' ladder asks.
    (
        88,
        "invalid native CMYK stacked effects word",
        "a CMYK stacked layer effect requires DRDC 88",
    ),
];

fn claim(word: u32, has: bool, carried: bool) -> Result<(), String> {
    let (_, invalid, missing) = CLAIMS.iter().find(|c| c.0 == word).expect("a word");
    match (has, carried) {
        (true, false) => Err((*invalid).into()),
        (false, true) if !missing.is_empty() => Err((*missing).into()),
        _ => Ok(()),
    }
}

/// Every record of the tree in postorder, as each of the reader's attach walks went.
fn walk<'a>(
    nodes: &mut [Pending<'a>],
    index: &mut usize,
    visit: &mut dyn FnMut(usize, &mut Pending<'a>) -> Result<(), String>,
) -> Result<(), String> {
    for node in nodes {
        if let Pixels::Group { children, .. } = &mut node.pixels {
            walk(children, index, visit)?;
        }
        visit(*index, node)?;
        *index += 1;
    }
    Ok(())
}

/// What each record offers, by its postorder index.
fn listed<'a, T>(nodes: &[Pending<'a>], of: &dyn Fn(&Pending<'a>) -> T, out: &mut Vec<T>) {
    for node in nodes {
        if let Pixels::Group { children, .. } = &node.pixels {
            listed(children, of, out);
        }
        out.push(of(node));
    }
}

/// Whether any adjustment's description in the tree carries what `word` claims; a CMYK record's only with `cmyk`.
fn described(nodes: &[Pending<'_>], word: u32, cmyk: bool) -> bool {
    any_pending(nodes, &|node| match node.pixels {
        Pixels::Adjustment { description } => live::text_carries(word, description),
        Pixels::CmykAdjustment { description } => cmyk && live::text_carries(word, description),
        _ => false,
    })
}

fn all(payload: &Payload<'_>) -> Result<Vec<u8>, String> {
    payload.head(payload.len() as usize)
}

/// `native_sources_assets`' `inspect_pixels`.
fn inspect_pixels(held: &PendingSources<'_>, total: &mut u64) -> Result<(u64, u64), String> {
    let (mut banded, mut whole) = (0, 0);
    for asset in &held.assets {
        sources::source_plane_capacity(asset.dimensions, asset.depth, total, MAX_DECODED_BYTES)?;
        if asset.depth == 32 {
            continue;
        }
        if asset.depth == 16 {
            if png_header(&asset.png.head(33)?, true)?.0 != asset.dimensions {
                return Err("embedded source dimensions differ from its PNG".into());
            }
        } else {
            let png = Cursor::new(all(&asset.png)?);
            let decoder = PngDecoder::with_limits(png, image::Limits::default())
                .map_err(|e| format!("failed to inspect embedded source PNG: {e}"))?;
            if decoder.dimensions() != asset.dimensions
                || decoder.color_type() != image::ColorType::Rgba8
            {
                return Err(
                    "embedded source must preserve its declared RGBA8 dimensions and depth".into(),
                );
            }
        }
        let decode = native_png_decode_scratch(asset.dimensions)?;
        whole = whole.max(decode);
        banded = banded.max(if asset.depth == 16 {
            native_png_band_scratch(asset.dimensions)?
        } else {
            decode
        });
    }
    Ok((banded, whole))
}

fn preflight_sources(
    held: &PendingSources<'_>,
    pending: &[Pending<'_>],
    plan: &mut Plan,
) -> Result<(), String> {
    let mut layers = Vec::new();
    let extent = |node: &Pending<'_>| match node.pixels {
        Pixels::Raster { dimensions, .. } => Some((dimensions, node.offset)),
        _ => None,
    };
    listed(pending, &extent, &mut layers);
    let (band, whole) = inspect_pixels(held, &mut plan.decoded)?;
    plan.band_scratch = plan.band_scratch.max(band);
    plan.decode_scratch = plan.decode_scratch.max(whole);
    for binding in &held.bindings {
        let (fallback, offset) =
            layers[binding.layer].ok_or("embedded source requires a raster fallback")?;
        let source = held.assets[binding.asset].dimensions;
        sources::validate_binding(binding, source, fallback, offset)?;
    }
    Ok(())
}

/// `vector_mask_common::table_mask_agrees`.
fn mask_agrees(mask: &MaskRead, slot: Option<(u32, u32)>) -> bool {
    let shaped = mask.anchors != 0;
    if slot.is_some() != (mask.raster.is_some() || shaped) {
        return false;
    }
    let on = mask.flags[0] && shaped;
    mask.raster.as_ref().is_none_or(|raster| {
        let valid = |size| {
            let [density, feather] = raster.numbers.map(f32::from_bits);
            valid_mask(density, feather, raster.outside, size)
        };
        raster.plane.is_none() != on && (raster.plane.is_some() || slot.is_some_and(valid))
    })
}

/// A file, and what its last admission reserves.
pub type Parsed = Result<(FileRead, u64), String>;

/// The reader of `input` under a limit, beside `other` bytes, and its positional reads.
pub fn parse(input: Input<'_>, limit: u64, other: u64, job: &DrJobControl) -> (Parsed, u64) {
    match input {
        Input::Bytes(bytes) => (within(Reader::new(bytes), bytes, limit, other, job), 0),
        Input::Typed { path, limit, .. } => {
            let bytes = std::fs::read(path).expect("the file is the test's own");
            match NativeFile::open(path, limit, other) {
                Err(why) => (Err(why), 0),
                Ok(file) => {
                    let made = within(Reader::over_file(&file), &bytes, limit, other, job);
                    (made, file.reads.get())
                }
            }
        }
        Input::Byte { .. } => unreachable!("a typed file is read by the typed reader"),
    }
}

/// `bytes` are the whole file's, which only what the paths' JSON says is asked of.
fn within(
    mut reader: Reader<'_>,
    bytes: &[u8],
    limit: u64,
    other: u64,
    job: &DrJobControl,
) -> Parsed {
    job.checkpoint()?;
    admit(reader.held_bytes(), BOOKKEEPING_BYTES, other, limit)?;
    job.checkpoint()?;
    let reader = &mut reader;
    let Body {
        words,
        mut plan,
        dimensions,
        declared,
        profile,
        resolution,
        metadata,
        mut pending,
        channels,
        source_version,
    } = body(reader, job)?;
    let has = |word: u32| words.contains(&word);
    let (float, version) = (plan.float, plan.version);
    let has_cmyk = plan.cmyk;
    let cmyk_word = (words.iter().copied()).find(|word| (82..=88).contains(word));
    let cmyk_word = cmyk_word.unwrap_or(0);
    let mut held = if matches!(source_version, 15 | 17 | 19 | 22 | 24) {
        PendingSources::parse(reader, declared, source_version, has(67), has(78))?
    } else {
        PendingSources::default()
    };
    claim(67, has(67), held.float_master_pixels() != 0)?;
    if has(78) && !held.float_raw_master_present() {
        return Err("invalid native float RAW master word".into());
    }
    let (pool, most) = held.raw_locals_claim();
    claim(79, has(79), pool > 512 << 20 || most > 4)?;
    let descriptions = if matches!(version, 20 | 22 | 24) {
        let cap = if has(102) { 16 << 20 } else { 64 << 10 };
        typed::artwork::parse(reader, declared, cap)?
    } else {
        Vec::new()
    };
    let text = |word: u32| (descriptions.iter()).any(|(_, text)| live::text_carries(word, text));
    claim(102, has(102), text(102))?;
    claim(105, has(105), text(105))?;
    let mut rasters = Vec::new();
    let raster = |node: &Pending<'_>| matches!(node.pixels, Pixels::Raster { .. });
    listed(&pending, &raster, &mut rasters);
    for &(index, _) in &descriptions {
        if !rasters.get(index).copied().unwrap_or(false)
            || held.bindings.iter().any(|b| b.layer == index)
        {
            return Err("artwork description requires an ordinary raster fallback".into());
        }
    }
    if has_cmyk {
        if !descriptions.is_empty() && cmyk_word < 87 {
            return Err("a CMYK text, shape or fill layer requires DRDC 87".into());
        }
        if cmyk_word == 87 && descriptions.is_empty() {
            return Err("invalid native CMYK description word".into());
        }
    }
    plan.names += (descriptions.iter())
        .map(|(_, s)| s.len() as u64)
        .sum::<u64>();
    let settings = if has(25) {
        typed::channel::parse(reader, channels.len(), job)?
    } else {
        Vec::new()
    };
    plan.names += (settings.iter())
        .map(|(_, text)| text.len() as u64 * 4)
        .sum::<u64>();
    let blending =
        (words.iter().copied()).find(|word| matches!(word, 26 | 27 | 30 | 31 | 33 | 34 | 37));
    if let Some(outer) = blending {
        let modes = typed::blend::parse(reader, declared, outer, job)?;
        walk(&mut pending, &mut 0, &mut |index, node| {
            if let Some((_, mode)) = modes.iter().find(|(i, _)| *i == index) {
                let admitted = matches!(
                    node.pixels,
                    Pixels::Raster { .. }
                        | Pixels::Group {
                            pass_through: false,
                            ..
                        }
                ) || (matches!(
                    node.pixels,
                    Pixels::Adjustment { .. } | Pixels::CmykAdjustment { .. }
                ) && outer == 37);
                if !admitted {
                    return Err("native blend requires a raster or isolated group".into());
                }
                node.blend_mode = mode.to_c();
            }
            Ok(())
        })?;
    }
    if has(29) {
        let indices = small::mask_outside::parse(reader, declared, job)?;
        walk(&mut pending, &mut 0, &mut |index, node| {
            if indices.binary_search(&index).is_ok() {
                node.mask
                    .as_mut()
                    .ok_or("native mask outside reference has no mask")?
                    .properties
                    .outside_coverage = 255;
            }
            Ok(())
        })?;
    }
    if has(32) {
        let indices = typed::clip::parse(reader, declared, job)?;
        walk(&mut pending, &mut 0, &mut |index, node| {
            node.clipped = indices.binary_search(&index).is_ok();
            Ok(())
        })?;
    }
    if has(35) {
        let entries = typed::blend_if::parse(reader, declared, has(101), job)?;
        let plate = |(_, b): &(usize, BlendIf)| b.ranges().any(|r| r.channel.is_cmyk());
        if !has_cmyk && entries.iter().any(plate) {
            return Err("invalid native blend-if channel".into());
        }
        walk(&mut pending, &mut 0, &mut |index, node| {
            if let Some((_, blend_if)) = entries.iter().find(|(i, _)| *i == index) {
                node.blend_if = Some(*blend_if);
            }
            Ok(())
        })?;
    }
    if has(36) {
        let entries = typed::style::parse(reader, declared, has(115), job)?;
        walk(&mut pending, &mut 0, &mut |index, node| {
            if let Some((_, style)) = entries.iter().find(|(i, _)| *i == index) {
                let plane = match &node.pixels {
                    Pixels::Raster { dimensions, .. } => *dimensions,
                    _ => dimensions,
                };
                let pad = u64::from(live::style_numbers(style).0) * 2;
                let side = |v: u32| u64::from(v) + pad;
                if side(plane.0) * side(plane.1) > 100_000_000 {
                    return Err("typed layer style plane exceeds the pixel limit".into());
                }
                node.style = Some(style.clone());
            }
            Ok(())
        })?;
    }
    let styled = |node: &Pending<'_>, test: &dyn Fn(&LayerStyle) -> bool| {
        node.style.as_deref().is_some_and(test)
    };
    if has_cmyk {
        if !channels.is_empty() && cmyk_word < 85 {
            return Err("a CMYK alpha channel or vector mask requires DRDC 85".into());
        }
        let structured = any_pending(&pending, &|node| {
            matches!(node.pixels, Pixels::Group { .. })
                || node.clipped
                || node.blend_mode != 0
                || node.style.is_some()
        });
        let effects = any_pending(&pending, &|node| {
            node.blend_if.is_some()
                || styled(node, &|s| live::style_numbers(s).1.iter().any(|&on| on))
        });
        if effects && cmyk_word < 86 {
            return Err("a CMYK layer style requires DRDC 86".into());
        }
        if cmyk_word == 86 && !effects {
            return Err("invalid native CMYK effects word".into());
        }
        if structured && cmyk_word < 84 {
            return Err(
                "a CMYK layer group, clipping mask, blend mode or fill opacity requires DRDC 84"
                    .into(),
            );
        }
        if cmyk_word == 84 && !structured {
            return Err("invalid native CMYK structure word".into());
        }
        if cmyk_word == 83
            && !any_pending(&pending, &|node| {
                node.mask.is_some() || matches!(node.pixels, Pixels::CmykAdjustment { .. })
            })
        {
            return Err("invalid native CMYK edit word".into());
        }
    }
    let keyed = any_pending(&pending, &|node| {
        styled(node, &|s| live::style_numbers(s).1[1])
    });
    claim(50, has(50), keyed)?;
    for word in [62, 64, 71] {
        claim(word, has(word), described(&pending, word, false))?;
    }
    claim(111, has(111), described(&pending, 111, true))?;
    if has(39) {
        small::evaluation::parse(reader)?;
    }
    let tone_map = if float {
        Some(typed::float::parse(reader)?)
    } else {
        None
    };
    if has(42) {
        let entries = small::label::parse(reader, declared, job)?;
        walk(&mut pending, &mut 0, &mut |index, node| {
            if let Some(&(_, code)) = entries.iter().find(|(i, _)| *i == index) {
                node.label = code;
            }
            Ok(())
        })?;
    }
    let comps: Vec<LayerComp> = if has(44) {
        tables::comps(reader, declared, has(46), job)?.0
    } else {
        Vec::new()
    };
    let carried = |word: u32| {
        any_pending(&pending, &|node| {
            styled(node, &|s| live::style_carries(word, s))
        }) || live::comps_carry(word, &comps)
    };
    if has_cmyk {
        claim(88, cmyk_word == 88, carried(88))?;
    } else {
        claim(89, has(89), carried(89))?;
    }
    for word in [90, 115, 93, 103, 104, 94, 95, 96, 97, 98, 99, 100] {
        claim(word, has(word), carried(word) || text(word))?;
    }
    let multichannel = any_pending(&pending, &|node| {
        node.blend_if.is_some_and(|b| b.is_multichannel())
    });
    claim(101, has(101), multichannel || carried(101))?;
    if has(47) {
        let entries = typed::lock::parse(reader, declared, job)?;
        walk(&mut pending, &mut 0, &mut |index, node| {
            if let Some(&(locks, link)) = entries.get(index) {
                node.locks = locks;
                node.link = link;
            }
            Ok(())
        })?;
    }
    let (origin, mut guides) = if has(48) {
        typed::guide::parse(reader, dimensions.0, dimensions.1, job)?
    } else {
        ((0.0, 0.0), Vec::new())
    };
    if has(52) {
        let bindings = held
            .bindings
            .iter()
            .map(|b| small::source_transform::Binding {
                layer: b.layer,
                asset: b.asset,
                transform: b.transform,
            });
        let mut maps = small::source_transform::Sources {
            assets: held.assets.iter().map(|a| a.dimensions).collect(),
            bindings: bindings.collect(),
        };
        small::source_transform::parse(reader, &mut maps, declared)?;
        for (binding, map) in held.bindings.iter_mut().zip(maps.bindings) {
            binding.transform = map.transform;
        }
    }
    let mut warped = Vec::new();
    if has(54) {
        if float {
            return Err("warp is unavailable at 32-bit float".into());
        }
        let mut fallbacks: Vec<Option<Fallback>> = Vec::new();
        let fallback = |node: &Pending<'_>| {
            let pixels = match node.pixels {
                Pixels::Raster { dimensions, .. } => Some((node.offset, dimensions)),
                _ => None,
            };
            let mask = node.mask.as_ref().map(|m| {
                let p = &m.properties;
                ((p.offset, m.dimensions), p.linked, p.outside_coverage)
            });
            Some((pixels, mask))
        };
        listed(&pending, &fallback, &mut fallbacks);
        // Records that are declared and not there show nothing.
        fallbacks.resize(declared, None);
        let (entries, originals) = tables::warps(reader, 2, MAX_DECODED_BYTES, &fallbacks)?;
        warped.extend(entries.iter().map(|e| e.layer));
        plan.decoded += originals;
        if plan.decoded > MAX_DECODED_BYTES {
            return Err("WARP originals and fallback exceed native capacity".into());
        }
    }
    preflight_sources(&held, &pending, &mut plan)?;
    if has(55) {
        let entries = typed::group_open::parse(reader, declared, job)?;
        walk(&mut pending, &mut 0, &mut |index, node| {
            if entries.binary_search(&index).is_ok() {
                if !matches!(node.pixels, Pixels::Group { .. }) {
                    return Err("invalid native group open index".into());
                }
                node.open = false;
            }
            Ok(())
        })?;
    }
    if has(57) {
        let mut refusals = vec![None; held.assets.len()];
        small::source_refusal::parse(reader, &mut refusals)?;
        for (asset, refusal) in held.assets.iter_mut().zip(refusals) {
            asset.profile_refusal = refusal;
        }
    }
    let light = if has(58) {
        typed::light::parse(reader)?
    } else {
        doctored_core::style::GlobalLight::default()
    };
    let samplers = if has(60) {
        small::sampler::parse(reader, dimensions.0, dimensions.1)?
    } else {
        Vec::new()
    };
    if has(66) {
        let (assets, float) =
            sources::skip_contents_table(reader, held.assets.len(), has(68), has(70))?;
        if has(68) && !float {
            return Err("invalid native smart object contents word".into());
        }
        held.drop_assets(&assets);
    }
    if has(70) {
        sources::skip_stack_mode_table(reader, declared)?;
    }
    let (paths, masks) = if has(75) {
        let rest = &bytes[bytes.len() - reader.remaining()..];
        let read = tables::paths(reader, declared, 2)?;
        let length = rest[8..12].try_into().expect("a length");
        let text = &rest[12..][..u32::from_le_bytes(length) as usize];
        let [clipping, ops] = live::paths_carry(text, declared);
        claim(114, has(114), clipping)?;
        claim(116, has(116), ops)?;
        read
    } else {
        claim(114, has(114), false)?;
        claim(116, has(116), false)?;
        Default::default()
    };
    for mask in &masks {
        if let Some((size, _)) = mask.raster.as_ref().and_then(|r| r.plane.as_ref()) {
            plan.mask_pixels += scalar_capacity(*size, &mut plan.decoded)?;
            if plan.mask_pixels > MAX_TOTAL_MASK_PIXELS {
                return Err("typed native mask pixel count exceeds its limit".into());
            }
        }
    }
    let mut stored = Vec::new();
    let size = |node: &Pending<'_>| node.mask.as_ref().map(|mask| mask.dimensions);
    listed(&pending, &size, &mut stored);
    for mask in &masks {
        if !mask_agrees(mask, stored.get(mask.layer).copied().flatten()) {
            return Err("invalid native path table vector mask section".into());
        }
    }
    if has_cmyk {
        let carried = !channels.is_empty() || !masks.is_empty();
        if carried && cmyk_word < 85 {
            return Err("a CMYK alpha channel or vector mask requires DRDC 85".into());
        }
        if cmyk_word == 85 && !carried {
            return Err("invalid native CMYK channel word".into());
        }
    }
    let variations = if has(92) {
        let mut offered: Vec<Option<Offered>> = Vec::new();
        let candidate = |node: &Pending<'_>| match node.pixels {
            Pixels::Raster { dimensions, .. } => {
                let mask = (node.mask.as_ref()).map(|m| (m.dimensions, m.properties.offset));
                Some((dimensions, false, mask))
            }
            _ => None,
        };
        listed(&pending, &candidate, &mut offered);
        offered.resize(declared, None);
        for &(index, text) in &descriptions {
            if let Some(Some(candidate)) = offered.get_mut(index) {
                candidate.1 = tag_refusal(text).is_none();
            }
        }
        tables::variations(reader, has_cmyk, &offered)?
    } else {
        Vec::new()
    };
    if has(91) {
        let entries = small::reference::parse(reader, declared, job)?;
        walk(&mut pending, &mut 0, &mut |index, node| {
            if let Some(&(_, point)) = entries.iter().find(|(i, _)| *i == index) {
                node.reference = point;
            }
            Ok(())
        })?;
    }
    let inks = if has(112) {
        small::spot_channel::parse(reader, channels.len(), job)?
    } else {
        Vec::new()
    };
    let background = if has(113) {
        Some(small::background::parse(reader, declared)?)
    } else {
        None
    };
    let (mut mode, mut more) = (None, Vec::new());
    if has_cmyk {
        let (depth, profile) = typed::cmyk::parse(reader)?;
        live::cmyk_profile(&profile, depth)?;
        mode = Some((cmyk_word, depth, profile));
    }
    if has(106) || has(109) || has(110) {
        let duotone = "native Duotone document storage must be 8 or 16 bits";
        if has(109) && float {
            return Err(duotone.into());
        }
        let (depth, gray) = typed::gray::parse(reader)?;
        let twin = live::gray_twin(&gray, depth);
        if let Err(why) = &twin {
            return Err(why.clone());
        }
        if float != (depth == 32) {
            return Err("native Gray depth does not match the document's storage".into());
        }
        if twin? != profile {
            return Err("native Gray document profile is not its Gray profile's twin".into());
        }
        if has(109) {
            let inks = typed::duotone::parse(reader)?;
            more = (inks.0.iter())
                .map(|(name, ..)| name.clone().into_bytes())
                .collect();
        }
        let word = [110, 109, 106].into_iter().find(|&word| has(word));
        mode = word.map(|word| (word, depth, gray));
    }
    if has(107) {
        let depth = typed::lab::parse(reader)?;
        if float {
            return Err("native Lab document storage must be 16-bit".into());
        }
        if profile != live::lab_twin() {
            return Err("native Lab document profile is not the Lab twin".into());
        }
        mode = Some((107, depth, Vec::new()));
    }
    let mut planes = 0;
    if has(108) {
        if float {
            return Err("native Indexed Color document storage must be 16-bit".into());
        }
        let (palette, transparent, _, indices) = typed::indexed::parse(reader)?;
        planes = indices.len() as u64;
        mode = Some((108, 0, Vec::new()));
        more = vec![
            palette.as_flattened().to_vec(),
            transparent.into_iter().collect(),
            indices,
        ];
    }
    if has(110) {
        if float {
            return Err("native Bitmap document storage must be 16-bit".into());
        }
        let (_, packed) = typed::bitmap::parse(reader)?;
        planes = packed.len() as u64;
        more = vec![packed];
    }
    let ids = if has(46) {
        Some(small::identity::parse(reader, declared, job)?)
    } else {
        None
    };
    if plan.records != declared || reader.remaining() != 0 {
        return Err("high-depth native count mismatch or trailing bytes".into());
    }
    let pictures = (variations.iter()).flat_map(|(_, t)| t.items.iter());
    let pictures: u64 = pictures.map(|v| (v.png.len() + v.tag.len()) as u64).sum();
    let retained = plan.decoded
        + pictures
        + held.nonpixel_retained_bound()
        + plan.names
        + planes
        + 4 * profile.len() as u64
        + (metadata.iter().flatten())
            .map(|p| p.len() as u64)
            .sum::<u64>()
        + BOOKKEEPING_BYTES;
    let scratch = reopen_scratch(
        retained,
        reader.held_bytes(),
        plan.band_scratch,
        plan.decode_scratch,
        float,
        plan.float_raster_pixels + held.float_master_pixels(),
        has_cmyk,
    )?;
    admit(retained, scratch, other, limit)?;
    job.checkpoint()?;
    job.checkpoint()?;
    // What the document then holds.
    let mut records = Vec::new();
    for node in &pending {
        flat(node, float, &mut records)?;
    }
    for (index, text) in &descriptions {
        records[*index].description = Some(text.to_string());
    }
    for index in warped {
        records[index].warped = true;
    }
    for (index, _) in &variations {
        records[*index].pictured = true;
    }
    for binding in held.bindings.iter().filter(|b| !b.dropped) {
        let id = held.assets[binding.asset].id.to_string();
        records[binding.layer].source = live::settled(binding.transform).map(|map| (id, map));
    }
    for (record, id) in records.iter_mut().zip(ids.iter().flatten()) {
        record.id = *id;
    }
    guides.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    guides.dedup();
    let samples = |data: &Payload<'_>| -> Result<Vec<u16>, String> {
        let bytes = all(data)?;
        Ok((bytes.as_chunks::<2>().0.iter())
            .map(|b| u16::from_le_bytes(*b))
            .collect())
    };
    let mut read = Vec::new();
    for (index, (name, data)) in channels.iter().enumerate() {
        let mut channel = ChannelRead {
            name: name.to_string(),
            samples: samples(data)?,
            ..live::plain_channel()
        };
        if let Some((m, text)) = settings.get(index) {
            (channel.color, channel.opacity) = (m.overlay_color, m.overlay_opacity.to_bits());
            channel.selected = m.color_indicates_selected;
            channel.provenance = (!text.is_empty()).then(|| text.to_string());
        }
        let ink = inks.iter().find(|(i, _)| *i == index);
        channel.ink = ink.map(|(_, ink)| (ink.lab().map(f64::to_bits), ink.solidity()));
        read.push(channel);
    }
    let file = FileRead {
        size: dimensions,
        profile: profile.to_vec(),
        resolution: [resolution.x.to_bits(), resolution.y.to_bits()],
        packets: metadata.map(|packet| packet.map(<[u8]>::to_vec)),
        records,
        channels: read,
        linear: has(39),
        tone_map: tone_map.map(|(operator, white)| match operator {
            0 => (0, 0),
            _ => (1, white.to_bits()),
        }),
        comps: comps.iter().map(live::comp).collect(),
        origin: [origin.0.to_bits(), origin.1.to_bits()],
        guides: guides.iter().map(|&(o, at)| (o, at.to_bits())).collect(),
        light: [light.angle, light.altitude].map(f32::to_bits),
        samplers,
        paths,
        vector_masks: masks.len(),
        background,
        mode,
        more,
    };
    Ok((file, retained + scratch))
}

fn flat(node: &Pending<'_>, float: bool, out: &mut Vec<RecordRead>) -> Result<(), String> {
    let mut record = RecordRead {
        name: node.name.into(),
        opacity: node.opacity.to_bits(),
        visible: node.visible,
        offset: node.offset,
        blend: node.blend_mode,
        clipped: node.clipped,
        style: node.style.as_ref().map(|s: &Arc<LayerStyle>| s.to_json()),
        label: node.label,
        locks: node.locks,
        link: node.link,
        open: node.open,
        reference: node.reference,
        ..RecordRead::default()
    };
    let bytes = |r: BlendIfRange| {
        let mut bytes = [r.channel as u8; 9];
        bytes[1..5].copy_from_slice(&r.this_layer);
        bytes[5..].copy_from_slice(&r.underlying);
        bytes
    };
    record.blend_if = (node.blend_if.as_ref()).map(|b| b.ranges().map(bytes).collect());
    if let Some(mask) = &node.mask {
        let (p, data) = (&mask.properties, all(&mask.data)?);
        let samples = data.as_chunks::<2>().0.iter();
        record.mask = Some((
            p.offset,
            mask.dimensions,
            [mask.enabled, p.linked],
            [p.density.to_bits(), p.feather.to_bits()],
            p.outside_coverage,
            samples.map(|b| u16::from_le_bytes(*b)).collect(),
        ));
    }
    match &node.pixels {
        Pixels::Raster { dimensions, png } => {
            record.size = *dimensions;
            let data = all(png)?;
            record.pixels = if float {
                (data.as_chunks::<4>().0.iter())
                    .map(|b| u32::from_le_bytes(*b))
                    .collect()
            } else if data.starts_with(b"\x89PNG") {
                let image = image::load_from_memory(&data).map_or_else(
                    |_| Default::default(),
                    |image| image.into_rgba16().into_raw(),
                );
                image.into_iter().map(u32::from).collect()
            } else {
                (data.as_chunks::<2>().0.iter())
                    .map(|b| u16::from_le_bytes(*b).into())
                    .collect()
            };
        }
        Pixels::Adjustment { description } | Pixels::CmykAdjustment { description } => {
            (record.kind, record.adjustment) = (3, Some(description.to_string()));
        }
        Pixels::Group {
            children,
            pass_through,
        } => {
            record.kind = 1 + u32::from(*pass_through);
            record.children = children.len();
            for child in children {
                flat(child, float, out)?;
            }
        }
    }
    out.push(record);
    Ok(())
}
