//! The byte native file's layout as it was before Phase 4.7 (`core/src/drdc.rs`), a record at a time over plain values: each piece is
//! what the writer's loop pushed between two of its puts. With it `doc_guide.rs`'s sanitizers.

use doctored_core::blood::probe_drdc::{LayerFacts, LayerPieces};

const MAX_DRDC_NAME_LEN: u32 = 64 * 1024;
const MAX_DRDC_META_LEN: u32 = 16 * 1024 * 1024;
const MAX_DRDC_BLOB_LEN: u32 = 16 * 1024 * 1024;
const MAX_GUIDES: usize = 1024;
const LOCK_ALL: u32 = 7;
const PASS_THROUGH: u32 = 27;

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

fn q4_f64(v: f64) -> f64 {
    (v * 1e4).round() / 1e4
}

fn slot_length(len: usize, cap: u32, what: &str) -> Result<u32, String> {
    u32::try_from(len)
        .ok()
        .filter(|&n| n <= cap)
        .ok_or_else(|| format!("{what} too large: length {len} out of range (max {cap})"))
}

/// The file up to its first layer. The writer asked each word's own predicate, in this order.
pub fn head(
    carried: &[u32],
    version: u32,
    size: [u32; 2],
    layers: usize,
    light: [f32; 2],
) -> Vec<u8> {
    let mut buf = Vec::new();
    buf.extend_from_slice(b"DRDC");
    buf.extend_from_slice(&45u32.to_le_bytes());
    for word in [
        116, // subpath_ops_native
        115, // pattern_samples_native
        114, // clipping_path_native
        113, // background_native
        112, // spot_channel_native
        111, // gradient_map_method_native
        105, // fill_align_native
        104, // gradient_midpoint_native
        103, // gradient_smoothness_native
        102, // large_description_native
        101, // blend_if_channels_native
        100, // wide_color_native
        99,  // glow_gradient_native
        98,  // texture_native
        97,  // noise_native
        96,  // contour_native
        95,  // stroke_pattern_native
        94,  // gradient_options_native
        93,  // pattern_angle_native
        92,  // generated_native
        91,  // reference_native
        90,  // style_pattern
        89,  // style_instances
        79,  // raw_locals_native
        74,  // path_native
        72,  // float_native
        71,  // look_native
        63,  // curves_native
        61,  // levels_native
        59,  // sampler_native
        56,  // source_refusal_native
        53,  // warp_native
        51,  // source_transform_native
        49,  // style_knockout
        43,  // comps_native
        41,  // label_native
        38,  // evaluation_native
        28,  // mask_outside_native
    ] {
        if carried.contains(&word) {
            buf.extend_from_slice(&word.to_le_bytes());
        }
    }
    buf.extend_from_slice(&version.to_le_bytes());
    buf.extend_from_slice(&size[0].to_le_bytes());
    buf.extend_from_slice(&size[1].to_le_bytes());
    buf.extend_from_slice(&(layers as u32).to_le_bytes());
    buf.extend_from_slice(&light[0].to_le_bytes());
    buf.extend_from_slice(&light[1].to_le_bytes());
    buf
}

/// Writes a NAME slot — u32 byte length + UTF-8 bytes — truncating an
/// over-long name on a UTF-8 character boundary rather than failing the save.
/// The ONE implementation, shared by the layer loop and the channel loop.
fn put_name(buf: &mut Vec<u8>, name: &str) {
    let mut name = name;
    if name.len() > MAX_DRDC_NAME_LEN as usize {
        let mut end = MAX_DRDC_NAME_LEN as usize;
        while !name.is_char_boundary(end) {
            end -= 1;
        }
        name = &name[..end];
    }
    let bytes = name.as_bytes();
    buf.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    buf.extend_from_slice(bytes);
}

fn put_opt_bytes(
    buf: &mut Vec<u8>,
    value: Option<usize>,
    what: &str,
    cap: u32,
) -> Result<(), String> {
    buf.push(u8::from(value.is_some()));
    if let Some(b) = value {
        let len = slot_length(b, cap, what)?;
        buf.extend_from_slice(&len.to_le_bytes());
    }
    Ok(())
}

pub fn layer(
    layer: &LayerFacts,
    name: &str,
    meta: Option<usize>,
    style: Option<usize>,
) -> LayerPieces {
    let [visible, masked, mask_enabled, clipped, group, open, linked, _] = layer.flags;
    let mut buf = Vec::new();
    put_name(&mut buf, name);
    buf.extend_from_slice(&layer.offset.0.to_le_bytes());
    buf.extend_from_slice(&layer.offset.1.to_le_bytes());
    buf.extend_from_slice(&layer.opacity.to_le_bytes());
    buf.extend_from_slice(&layer.blend.to_le_bytes());
    buf.push(u8::from(visible));
    let start = std::mem::take(&mut buf);
    buf.push(u8::from(masked));
    buf.push(u8::from(mask_enabled));
    let mut mask = Ok(());
    if masked {
        let (w, h) = layer.mask;
        match u32::try_from(u64::from(w) * u64::from(h)) {
            Err(_) => mask = Err("layer mask too large".to_string()),
            Ok(mask_len) => {
                buf.extend_from_slice(&mask_len.to_le_bytes());
                buf.extend_from_slice(&w.to_le_bytes());
                buf.extend_from_slice(&h.to_le_bytes());
            }
        }
    }
    let mask = mask.map(|()| std::mem::take(&mut buf));
    buf.clear();
    let meta = put_opt_bytes(&mut buf, meta, "layer meta", MAX_DRDC_META_LEN)
        .map(|()| std::mem::take(&mut buf));
    buf.clear();
    buf.push(u8::from(clipped));
    let style = put_opt_bytes(&mut buf, style, "layer style", MAX_DRDC_META_LEN)
        .map(|()| std::mem::take(&mut buf));
    buf.clear();
    buf.extend_from_slice(&(layer.locks & LOCK_ALL).to_le_bytes());
    buf.extend_from_slice(&layer.link.to_le_bytes());
    buf.extend_from_slice(&layer.depth.to_le_bytes());
    buf.push(match group {
        false => 0,
        true => 1,
    });
    buf.push(u8::from(open));
    if masked {
        buf.extend_from_slice(&layer.mask_offset.0.to_le_bytes());
        buf.extend_from_slice(&layer.mask_offset.1.to_le_bytes());
        buf.push(u8::from(linked));
        buf.extend_from_slice(&layer.density.to_le_bytes());
        buf.extend_from_slice(&layer.feather.to_le_bytes());
    }
    (start, mask, meta, style, buf)
}

pub fn group_pixels(layers: &[LayerFacts], width: u32, height: u32) -> u64 {
    let canvas = u64::from(width) * u64::from(height);
    layers
        .iter()
        .filter(|l| {
            let [_, masked, mask_enabled, clipped, group, _, _, styled] = l.flags;
            group
                && (l.blend != PASS_THROUGH
                    || sane_opacity(l.opacity) < 1.0
                    || (masked && mask_enabled)
                    || styled
                    || clipped)
        })
        .fold(0u64, |acc, _| acc.saturating_add(canvas))
}

pub fn channel_list(count: usize, [width, height]: [u32; 2]) -> Result<Vec<u8>, String> {
    if count > 256 {
        return Err(format!(
            "invalid channel count {count}: too many channels (max 256)"
        ));
    }
    if count as u64 * u64::from(width) * u64::from(height) > 900_000_000 {
        return Err(
            "total channel pixels exceed 900000000; remove saved channels or reduce image size"
                .into(),
        );
    }
    Ok((count as u32).to_le_bytes().to_vec())
}

pub fn channel(
    name: &str,
    color: [u8; 3],
    opacity: f32,
    selected: bool,
    [cw, ch]: [u32; 2],
    [width, height]: [u32; 2],
) -> Result<Vec<u8>, String> {
    if (cw, ch) != (width, height) {
        return Err(format!(
            "channel plane {cw}x{ch} does not match the {width}x{height} canvas"
        ));
    }
    let mut buf = Vec::new();
    put_name(&mut buf, name);
    buf.extend_from_slice(&color);
    buf.extend_from_slice(&sane_opacity(opacity).to_le_bytes());
    buf.push(u8::from(selected));
    Ok(buf)
}

pub fn tail(ppi: [f32; 2], packets: [Option<usize>; 4]) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    buf.extend_from_slice(&sane_ppi(ppi[0]).to_le_bytes());
    buf.extend_from_slice(&sane_ppi(ppi[1]).to_le_bytes());
    let names = ["ICC profile", "EXIF packet", "XMP packet", "IPTC packet"];
    for (packet, what) in packets.into_iter().zip(names) {
        put_opt_bytes(&mut buf, packet, what, MAX_DRDC_BLOB_LEN)?;
    }
    Ok(buf)
}

pub fn guides(
    origin: [f64; 2],
    orientations: &[u8],
    positions: &[f64],
    [width, height]: [u32; 2],
) -> Result<Vec<u8>, String> {
    let origin = sane_origin(origin.into(), width, height);
    let guides: Vec<(u8, f64)> = orientations
        .iter()
        .zip(positions)
        .filter_map(|(&orientation, &position)| {
            let extent = match orientation {
                0 => f64::from(height),
                _ => f64::from(width),
            };
            Some((orientation, sane_position(position, extent)?))
        })
        .collect();
    let guide_count = u32::try_from(guides.len())
        .ok()
        .filter(|&c| c as usize <= MAX_GUIDES)
        .ok_or_else(|| format!("too many guides (max {MAX_GUIDES})"))?;
    let mut buf = Vec::new();
    buf.extend_from_slice(&origin.0.to_le_bytes());
    buf.extend_from_slice(&origin.1.to_le_bytes());
    buf.extend_from_slice(&guide_count.to_le_bytes());
    for (orientation, position) in &guides {
        buf.push(*orientation);
        buf.extend_from_slice(&position.to_le_bytes());
    }
    Ok(buf)
}

/// One stored guide position as the `.rz` reader and writer both take it:
/// `None` for a non-finite value (that guide is DROPPED), otherwise clamped
/// into `[0, extent]` and quantized.
///
/// Shared by both ends so a file this build writes reads back to the same
/// model — the writer's twin of `Resolution::sane`.
pub fn sane_position(position: f64, extent: f64) -> Option<f64> {
    position.is_finite().then(|| clamp_to(position, extent))
}

/// The ruler origin as every canvas policy and the `.rz` reader take it: a
/// non-finite component becomes 0.0 (a document is never without an origin),
/// and both are clamped into the canvas and quantized.
pub fn sane_origin(o: (f64, f64), w: u32, h: u32) -> (f64, f64) {
    (
        sane_origin_component(o.0, f64::from(w)),
        sane_origin_component(o.1, f64::from(h)),
    )
}

fn sane_origin_component(v: f64, extent: f64) -> f64 {
    if v.is_finite() {
        clamp_to(v, extent)
    } else {
        0.0
    }
}

/// Quantize, then clamp into `[0, extent]`. Quantizing first is what keeps a
/// value that lands exactly on the extent ON it rather than a rounding step
/// outside.
fn clamp_to(v: f64, extent: f64) -> f64 {
    q4_f64(v).clamp(0.0, extent)
}
