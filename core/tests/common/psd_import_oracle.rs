//! What the PSD importers of `core/src/psd.rs`, `core/src/psd_import.rs`, `core/src/psd_import16.rs` and
//! `core/src/psd_import_{float,gray,gray32,lab,cmyk}.rs` decided and computed themselves before Blood took it
//! (`blood/psd_import_{rules,tree,plans,planes}.blood`, `blood/blend_offered.blood` and `sanitize` of `blood/float_document.blood`), over plain
//! parts: the parity tests' oracle.

use std::collections::HashMap;

use doctored_core::blood::probe_psd::BlendMode;
use doctored_core::style::{BlendIf, BlendIfChannel, LayerStyle};

use crate::lab_encode_oracle::{storage_code, LabFileEncoding, LAB_WHITE};
use crate::psd_container_oracle::{Container, TIFF_COMPOSITE};
use crate::psd_framing_replaced_oracle::LayeredContainer;
use crate::psd_layer_pixels_oracle::{peak_forecast, plane_bytes, LayerPixels, PeakInputs};
use crate::psd_raster_masks_oracle::MaskBudget;

const MAX_GROUP_DEPTH: u16 = 10;
const FLOAT_RANGE_MAX: f32 = 65504.0;

// -------------------------------------------------------- the blend modes --

/// PSD -> DrDocument layer blend mapping, also shared by the admitted folder
/// key mapping. PassThrough on a raster layer becomes Normal. The argument
/// is `PsdLayer::blend_mode`'s: 0 PassThrough, 1 Normal, 2 Dissolve, 3 Darken,
/// 4 Multiply, 5 ColorBurn, 6 LinearBurn, 7 DarkerColor, 8 Lighten,
/// 9 Screen, 10 ColorDodge, 11 LinearDodge, 12 LighterColor, 13 Overlay,
/// 14 SoftLight, 15 HardLight, 16 VividLight, 17 LinearLight, 18 PinLight,
/// 19 HardMix, 20 Difference, 21 Exclusion, 22 Subtract, 23 Divide, 24 Hue,
/// 25 Saturation, 26 Color, 27 Luminosity.
pub fn map_psd_blend(mode: i32) -> BlendMode {
    match mode {
        2 => BlendMode::Dissolve,
        3 => BlendMode::Darken,
        4 => BlendMode::Multiply,
        5 => BlendMode::ColorBurn,
        6 => BlendMode::LinearBurn,
        7 => BlendMode::DarkerColor,
        8 => BlendMode::Lighten,
        9 => BlendMode::Screen,
        10 => BlendMode::ColorDodge,
        11 => BlendMode::Addition, // LinearDodge
        12 => BlendMode::LighterColor,
        13 => BlendMode::Overlay,
        14 => BlendMode::SoftLight,
        15 => BlendMode::HardLight,
        16 => BlendMode::VividLight,
        17 => BlendMode::LinearLight,
        18 => BlendMode::PinLight,
        19 => BlendMode::HardMix,
        20 => BlendMode::Difference,
        21 => BlendMode::Exclusion,
        22 => BlendMode::Subtract,
        23 => BlendMode::Divide,
        24 => BlendMode::Hue,
        25 => BlendMode::Saturation,
        26 => BlendMode::Color,
        27 => BlendMode::Luminosity,
        _ => BlendMode::Normal,
    }
}

const COLOR_MODES: [BlendMode; 27] = [
    BlendMode::Normal,
    BlendMode::Multiply,
    BlendMode::Screen,
    BlendMode::Overlay,
    BlendMode::SoftLight,
    BlendMode::HardLight,
    BlendMode::Darken,
    BlendMode::Lighten,
    BlendMode::Difference,
    BlendMode::Exclusion,
    BlendMode::ColorDodge,
    BlendMode::ColorBurn,
    BlendMode::Addition,
    BlendMode::LinearBurn,
    BlendMode::Subtract,
    BlendMode::VividLight,
    BlendMode::LinearLight,
    BlendMode::PinLight,
    BlendMode::Divide,
    BlendMode::Hue,
    BlendMode::Saturation,
    BlendMode::Color,
    BlendMode::Luminosity,
    BlendMode::Dissolve,
    BlendMode::DarkerColor,
    BlendMode::LighterColor,
    BlendMode::HardMix,
];

/// The typed equivalent of one PSD blend key, or `None` when the native typed
/// model has no representation for it (`precision_layer_blend`'s frozen set).
/// Pass Through exists only on a folder.
pub fn typed_blend(mode: BlendMode, group: bool) -> Option<BlendMode> {
    match mode {
        BlendMode::PassThrough => group.then_some(BlendMode::PassThrough),
        mode if COLOR_MODES.contains(&mode) => Some(mode),
        _ => None,
    }
}

const GRAY_BLEND_MODES: &[BlendMode] = &[
    BlendMode::Normal,
    BlendMode::Dissolve,
    BlendMode::Darken,
    BlendMode::Multiply,
    BlendMode::ColorBurn,
    BlendMode::LinearBurn,
    BlendMode::Lighten,
    BlendMode::Screen,
    BlendMode::ColorDodge,
    BlendMode::Addition,
    BlendMode::Overlay,
    BlendMode::SoftLight,
    BlendMode::HardLight,
    BlendMode::VividLight,
    BlendMode::LinearLight,
    BlendMode::PinLight,
    BlendMode::HardMix,
    BlendMode::Difference,
    BlendMode::Exclusion,
    BlendMode::Subtract,
    BlendMode::Divide,
];

const LAB_BLEND_MODES: &[BlendMode] = &[
    BlendMode::Normal,
    BlendMode::Dissolve,
    BlendMode::Multiply,
    BlendMode::LinearBurn,
    BlendMode::DarkerColor,
    BlendMode::Screen,
    BlendMode::Addition,
    BlendMode::LighterColor,
    BlendMode::Overlay,
    BlendMode::SoftLight,
    BlendMode::HardLight,
    BlendMode::VividLight,
    BlendMode::LinearLight,
    BlendMode::PinLight,
    BlendMode::HardMix,
    BlendMode::Hue,
    BlendMode::Saturation,
    BlendMode::Color,
    BlendMode::Luminosity,
];

const LAB_NOT_OFFERED: &[BlendMode] = &[
    BlendMode::Darken,
    BlendMode::ColorBurn,
    BlendMode::Lighten,
    BlendMode::ColorDodge,
    BlendMode::Difference,
    BlendMode::Exclusion,
    BlendMode::Subtract,
    BlendMode::Divide,
];

pub fn admitted_blend(mode: BlendMode) -> bool {
    matches!(
        mode,
        BlendMode::Normal
            | BlendMode::Multiply
            | BlendMode::Darken
            | BlendMode::Lighten
            | BlendMode::Difference
            | BlendMode::Dissolve
            | BlendMode::DarkerColor
            | BlendMode::Addition
            | BlendMode::LighterColor
            | BlendMode::Subtract
            | BlendMode::Hue
            | BlendMode::Saturation
            | BlendMode::Color
            | BlendMode::Luminosity
            | BlendMode::LinearBurn
            | BlendMode::LinearLight
            | BlendMode::PinLight
            | BlendMode::Divide
    )
}

/// Whether a Gray document refuses the mode (`gray_document::blend_refusal`).
pub fn gray_refuses(mode: BlendMode, float: bool) -> bool {
    if mode == BlendMode::PassThrough {
        return false;
    }
    !GRAY_BLEND_MODES.contains(&mode) || (float && !admitted_blend(mode))
}

/// `title` is `cmyk_document::mode_name`.
pub fn lab_refusal(mode: BlendMode, title: fn(BlendMode) -> &'static str) -> Option<String> {
    if mode == BlendMode::PassThrough || LAB_BLEND_MODES.contains(&mode) {
        return None;
    }
    let name = title(mode);
    Some(if LAB_NOT_OFFERED.contains(&mode) {
        format!("The {name} blend mode is unavailable in a Lab Color document.")
    } else {
        format!(
            "The {name} blend mode is unavailable in a Lab Color document; Doctored does not \
             yet composite it in Lab."
        )
    })
}

// -------------------------------------------------------------- the tree --

/// One node of a PSD's layer tree: a raster layer at its flat `layers()`
/// index, or a group by its id.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Node {
    Layer(usize),
    Group(u32),
}

/// The PSD's tree, rebuilt from `parent_id()` alone: each parent's children in
/// BOTTOM-FIRST order, which is the order our stack wants.
///
/// The ordering key is each node's position in the reader's TOP-DOWN
/// `layers()` list — a layer is at its own flat index, and a group's folder
/// row sits immediately above its contents, so a group takes the flat index
/// its descendants begin at, with groups before the layer at the same index
/// and nested groups outermost first (ids are assigned in top-down OPEN
/// order, so the outer folder gets the smaller id). Reversing that key gives
/// bottom-first.
pub struct PsdTree {
    children: HashMap<Option<u32>, Vec<Node>>,
}

/// One node with its TOP-DOWN sort key: `(position, groups-first, group id)`.
type Keyed = (usize, u8, u32, Node);

impl PsdTree {
    /// Of each layer's folder, and the folders with the one each is in and where its contents begin.
    pub fn build(layers: &[Option<u32>], groups: &HashMap<u32, (Option<u32>, usize)>) -> Self {
        let mut keyed: HashMap<Option<u32>, Vec<Keyed>> = HashMap::new();
        for (i, &parent) in layers.iter().enumerate() {
            keyed
                .entry(parent)
                .or_default()
                // 1 = "after a group at the same index": the folder row comes
                // first in top-down order.
                .push((i, 1, 0, Node::Layer(i)));
        }
        for (&id, &(parent, start)) in groups {
            keyed
                .entry(parent)
                .or_default()
                .push((start, 0, id, Node::Group(id)));
        }
        let children = keyed
            .into_iter()
            .map(|(parent, mut nodes)| {
                nodes.sort_by_key(|&(start, group_last, id, _)| (start, group_last, id));
                // Top-down -> bottom-first.
                nodes.reverse();
                (parent, nodes.into_iter().map(|(_, _, _, n)| n).collect())
            })
            .collect();
        PsdTree { children }
    }

    /// Walks `parent`'s children bottom-first, emitting each node — a group's
    /// descendants first, then the group's own record, which is exactly
    /// `doc_group`'s layout. A group that would push its children past
    /// [`MAX_GROUP_DEPTH`] is DISSOLVED: its children take the cap's depth as
    /// siblings and its folder row is dropped, so the invariant holds and only
    /// the container is lost. A dissolved folder's lock bits (`group_locks`)
    /// are not lost with it: `out`'s third argument is the OR of every
    /// dissolved ancestor's bits, which the caller adds to each node's own.
    /// A kept group is never inside a dissolved one, so only layers
    /// ever receive a nonzero value.
    pub fn emit(
        &self,
        parent: Option<u32>,
        depth: u16,
        dissolved_locks: u32,
        group_locks: &impl Fn(u32) -> u32,
        out: &mut impl FnMut(Node, u16, u32),
    ) {
        let Some(nodes) = self.children.get(&parent) else {
            return;
        };
        for &node in nodes {
            match node {
                Node::Layer(_) => out(node, depth.min(MAX_GROUP_DEPTH), dissolved_locks),
                Node::Group(id) if depth >= MAX_GROUP_DEPTH => self.emit(
                    Some(id),
                    MAX_GROUP_DEPTH,
                    dissolved_locks | group_locks(id),
                    group_locks,
                    out,
                ),
                Node::Group(id) => {
                    self.emit(Some(id), depth + 1, dissolved_locks, group_locks, out);
                    out(node, depth, dissolved_locks);
                }
            }
        }
    }
}

/// The report's walk of the folders past the nesting limit: the ids it finds dissolved, in order.
pub fn dissolved(groups: &HashMap<u32, (Option<u32>, usize)>) -> Vec<u32> {
    let mut ids: Vec<u32> = groups.keys().copied().collect();
    ids.sort_unstable();
    ids.retain(|id| {
        let mut parent = groups[id].0;
        let mut ancestors = 0;
        while let Some(parent_id) = parent {
            ancestors += 1;
            if ancestors >= MAX_GROUP_DEPTH as usize {
                break;
            }
            parent = groups.get(&parent_id).and_then(|g| g.0);
        }
        ancestors >= MAX_GROUP_DEPTH as usize
    });
    ids
}

// ------------------------------------------------------------ the Blend If --

/// `style` after Blend If's Gray-channel rule (module doc): slot 1 (read as
/// Red) is the Gray range when slot 0 holds none, and a copy of it is
/// dropped.
pub fn gray_copied(style: &LayerStyle) -> LayerStyle {
    let Some(blend_if) = style.blend_if else {
        return style.clone();
    };
    let gray = blend_if
        .ranges()
        .find(|range| range.channel == BlendIfChannel::Gray && !range.is_identity());
    let kept: Vec<_> = blend_if
        .ranges()
        .filter(|range| !range.is_identity())
        .filter_map(|range| match (range.channel, gray) {
            (BlendIfChannel::Red, None) => Some(doctored_core::style::BlendIfRange {
                channel: BlendIfChannel::Gray,
                ..range
            }),
            (BlendIfChannel::Red, Some(gray))
                if gray.this_layer == range.this_layer && gray.underlying == range.underlying =>
            {
                None
            }
            _ => Some(range),
        })
        .collect();
    let mut out = style.clone();
    out.blend_if = match kept.split_first() {
        Some((first, rest)) => BlendIf::from_ranges(*first, rest).ok(),
        None => None,
    };
    out
}

/// `style` after Blend If's copy rule (module doc): a Gray range that is
/// the identity or equal to the Lightness (Red) range is dropped.
pub fn lab_copied(style: &LayerStyle) -> LayerStyle {
    let Some(blend_if) = style.blend_if else {
        return style.clone();
    };
    let lightness = blend_if
        .ranges()
        .find(|range| range.channel == BlendIfChannel::Red && !range.is_identity());
    let kept: Vec<_> = blend_if
        .ranges()
        .filter(|range| !range.is_identity())
        .filter(|range| {
            range.channel != BlendIfChannel::Gray
                || !lightness.is_some_and(|l| {
                    l.this_layer == range.this_layer && l.underlying == range.underlying
                })
        })
        .collect();
    let mut out = style.clone();
    out.blend_if = match kept.split_first() {
        Some((first, rest)) => BlendIf::from_ranges(*first, rest).ok(),
        None => None,
    };
    out
}

// ------------------------------------------------------------- the planes --

/// One raster record's straight RGBA32 samples: every colour and alpha plane
/// as big-endian f32, hidden RGB kept, an absent alpha 1.0.
pub fn decode32(raw: &LayerPixels<'_>) -> Result<Vec<[f32; 4]>, String> {
    let (width, height) = raw.dimensions()?;
    let mut out = vec![[0.0f32, 0.0, 0.0, 1.0]; width as usize * height as usize];
    for channel in &raw.channels {
        if channel.kind < -1 {
            continue;
        }
        let component = if channel.kind == -1 {
            3
        } else {
            channel.kind as usize
        };
        let plane = plane_bytes(
            channel.bytes,
            width as usize * 4,
            height as usize,
            4,
            raw.large,
        )?;
        for (pixel, sample) in out.iter_mut().zip(plane.as_chunks::<4>().0) {
            pixel[component] = f32::from_be_bytes([sample[0], sample[1], sample[2], sample[3]]);
        }
    }
    Ok(out)
}

/// One gray raster record's straight samples as RGBA32 with R = G = B:
/// channel 0 is the gray plane, `-1` the transparency (big-endian f32 each),
/// and a record with none is opaque. Every other channel (a mask) is skipped.
pub fn decode_gray32(raw: &LayerPixels<'_>) -> Result<Vec<[f32; 4]>, String> {
    let (width, height) = raw.dimensions()?;
    let mut out = vec![[0.0f32, 0.0, 0.0, 1.0]; width as usize * height as usize];
    for channel in &raw.channels {
        if !matches!(channel.kind, -1 | 0) {
            continue;
        }
        let plane = plane_bytes(
            channel.bytes,
            width as usize * 4,
            height as usize,
            4,
            raw.large,
        )?;
        for (pixel, sample) in out.iter_mut().zip(plane.as_chunks::<4>().0) {
            let value = f32::from_be_bytes([sample[0], sample[1], sample[2], sample[3]]);
            if channel.kind == 0 {
                pixel[..3].fill(value);
            } else {
                pixel[3] = value;
            }
        }
    }
    Ok(out)
}

/// The stored composite of a 32-bit RGB file as straight RGBA32: its colour
/// planes and verified merged alpha through the shared plane walk, the white
/// matte removed as `(m − (1 − a)) / a`, a zero alpha's colour the canonical
/// 0, no merged alpha opaque. Not sanitised here: the open does that once. A
/// 32-bit Grayscale file (colour mode 1, #1 phase 3c) has one colour plane,
/// which fills R = G = B, and its merged alpha at plane 1.
pub fn composite32(container: &Container<'_>) -> Result<Vec<[f32; 4]>, String> {
    if container.kind == LayeredContainer::Tiff {
        return Err(TIFF_COMPOSITE.into());
    }
    if let Some(reason) = container.support_refusal() {
        return Err(reason);
    }
    if container.depth != 32 {
        return Err("this PSD is not 32-bit".into());
    }
    let base: usize = if container.color == 1 { 1 } else { 3 };
    let alpha = container.merged_alpha && usize::from(container.channels) > base;
    let kept = base + usize::from(alpha);
    let pixels = container.width as usize * container.height as usize;
    let planes = container.composite_planes(kept, 4)?;
    if planes.len() != kept * pixels * 4 {
        return Err("PSD composite plane length mismatch".into());
    }
    let mut image = vec![[0.0f32, 0.0, 0.0, 1.0]; pixels];
    for (plane_index, plane) in planes.chunks_exact(pixels * 4).enumerate() {
        // Gray: plane 0 is every colour component, plane 1 the alpha.
        let components = match (base, plane_index) {
            (1, 0) => 0..3,
            (1, _) => 3..4,
            (_, c) => c..c + 1,
        };
        for (pixel, sample) in image.iter_mut().zip(plane.as_chunks::<4>().0) {
            let value = f32::from_be_bytes([sample[0], sample[1], sample[2], sample[3]]);
            pixel[components.clone()].fill(value);
        }
    }
    if alpha {
        for pixel in &mut image {
            let a = pixel[3];
            if a == 1.0 {
                continue;
            }
            if a <= 0.0 || a.is_nan() {
                pixel[..3].fill(0.0);
                continue;
            }
            let a = f64::from(a);
            for color in &mut pixel[..3] {
                *color = ((f64::from(*color) - (1.0 - a)) / a) as f32;
            }
        }
    }
    Ok(image)
}

/// The colour planes of a Lab file.
const LAB_PLANES: usize = 3;

/// The LAYERED and stored-composite admission of a Lab file: the container's
/// side limit, colour mode 9, 8 or 16 bits and the three colour channels.
/// A layered Lab TIFF is admitted (its records are the layers); only its
/// stored composite is the ordinary TIFF open's.
pub fn lab_admission(c: &Container<'_>) -> Result<(), String> {
    let side = c.kind.max_side();
    if c.width > side || c.height > side {
        return Err(format!(
            "{} canvas exceeds the format's {side}-pixel dimension limit",
            c.kind.name()
        ));
    }
    if c.color != 9 {
        return Err(format!("a {} file is not Lab Color", c.color_name()));
    }
    if !matches!(c.depth, 8 | 16) {
        return Err(format!(
            "{}-bit Lab file cannot be opened: a Lab Color document is 8 or 16 bits per channel",
            c.depth
        ));
    }
    if usize::from(c.channels) < LAB_PLANES {
        return Err("Lab file has too few colour channels".into());
    }
    Ok(())
}

/// A Lab file's saved composite as the document's straight codes: the three
/// planes through `storage_code`'s PSD arm and the verified merged alpha
/// (an 8-bit code ×257). Merged transparency was stored against Lab white,
/// linearly in the codes, so it is unmatted against [`LAB_WHITE`] (widened
/// arithmetic, nearest rounding, saturation); alpha 0 is canonical white-less
/// `[0, 32896, 32896, 0]`.
pub fn lab_composite(c: &Container<'_>) -> Result<Vec<[u16; 4]>, String> {
    if c.kind == LayeredContainer::Tiff {
        return Err(TIFF_COMPOSITE.into());
    }
    lab_admission(c)?;
    let bytes = c.sample_bytes() as usize;
    let alpha = c.merged_alpha && usize::from(c.channels) > LAB_PLANES;
    let kept = LAB_PLANES + usize::from(alpha);
    let pixels = c.width as usize * c.height as usize;
    let planes = c.composite_planes(kept, bytes)?;
    if planes.len() != kept * pixels * bytes {
        return Err("PSD composite plane length mismatch".into());
    }
    let mut out = vec![[0u16, 0, 0, 65535]; pixels];
    for (component, plane) in planes.chunks_exact(pixels * bytes).enumerate() {
        for (pixel, sample) in out.iter_mut().zip(plane.chunks_exact(bytes)) {
            let v = if bytes == 2 {
                u16::from_be_bytes([sample[0], sample[1]])
            } else {
                u16::from(sample[0])
            };
            pixel[component] = if component == LAB_PLANES {
                if bytes == 2 {
                    v
                } else {
                    v * 257
                }
            } else {
                storage_code(LabFileEncoding::Psd, c.depth, component, v)
            };
        }
    }
    if alpha {
        for pixel in &mut out {
            let a = i64::from(pixel[3]);
            match a {
                0 => *pixel = [0, LAB_WHITE[1], LAB_WHITE[2], 0],
                65535 => {}
                _ => {
                    for (code, white) in pixel[..3].iter_mut().zip(LAB_WHITE) {
                        let numerator =
                            (i64::from(*code) * 65535 - i64::from(white) * (65535 - a)).max(0);
                        *code = ((numerator + a / 2) / a).min(65535) as u16;
                    }
                }
            }
        }
    }
    Ok(out)
}

/// A Lab raster's straight samples as the document's codes: the L, a, b
/// planes through `storage_code`'s PSD arm, channel `-1` the transparency
/// (an 8-bit code ×257), a record with none opaque. `validate` has already
/// required channels 0 to 2.
pub fn decode_lab(raw: &LayerPixels<'_>, sample_bytes: usize) -> Result<Vec<[u16; 4]>, String> {
    if sample_bytes == 2 {
        let mut samples = raw.decode16()?;
        for pixel in &mut samples {
            for (component, code) in pixel[..3].iter_mut().enumerate() {
                *code = storage_code(LabFileEncoding::Psd, 16, component, *code);
            }
        }
        return Ok(samples);
    }
    Ok(raw
        .decode(3)?
        .pixels()
        .map(|p| {
            let [l, a, b, alpha] = p.0;
            [
                storage_code(LabFileEncoding::Psd, 8, 0, u16::from(l)),
                storage_code(LabFileEncoding::Psd, 8, 1, u16::from(a)),
                storage_code(LabFileEncoding::Psd, 8, 2, u16::from(b)),
                u16::from(alpha) * 257,
            ]
        })
        .collect())
}

/// Whether any of `alphas` is below `full`: a saved composite's merged alpha
/// holds a translucent sample. An incomparable (NaN) float counts as below.
pub fn below_full<T: Copy + PartialOrd>(mut alphas: impl Iterator<Item = T>, full: T) -> bool {
    alphas.any(|a| {
        a.partial_cmp(&full)
            .is_none_or(|order| order == std::cmp::Ordering::Less)
    })
}

/// Whether a CMYK file's saved composite declares merged alpha and holds a
/// sample below full in it. Only a negative layer count declares it
/// (`Container::merged_alpha`): a positive-count file's fifth plane is a
/// spot or alpha channel, never read here. The plane is stored as the alpha
/// itself, opaque = the depth's maximum (not inverted as the inks are;
/// `psd_export_cmyk`'s `cmyk_composite_planes` writes it so). The kept planes
/// are decoded and freed here, before any composite decode the caller makes.
pub fn merged_alpha_translucent(container: &Container<'_>) -> Result<bool, String> {
    if !(container.merged_alpha && container.channels > 4) {
        return Ok(false);
    }
    let bytes = container.sample_bytes() as usize;
    let pixels = container.width as usize * container.height as usize;
    let planes = container.composite_planes(5, bytes)?;
    if planes.len() != 5 * pixels * bytes {
        return Err("PSD composite plane length mismatch".into());
    }
    let alpha = &planes[4 * pixels * bytes..];
    Ok(if bytes == 2 {
        alpha
            .as_chunks::<2>()
            .0
            .iter()
            .any(|s| u16::from_be_bytes([s[0], s[1]]) < u16::MAX)
    } else {
        alpha.iter().any(|&a| a < u8::MAX)
    })
}

/// `channels` is the file's samples per pixel; the alpha sample is the
/// second of two or the fourth of four, and 1/3 samples have none.
pub fn sanitize(samples: &mut [f32], channels: usize) -> (u64, u64) {
    let (mut non_finite, mut clamped) = (0_u64, 0_u64);
    let alpha_slot = match channels {
        2 => Some(1),
        4 => Some(3),
        _ => None,
    };
    for (index, value) in samples.iter_mut().enumerate() {
        if value.is_nan() {
            *value = 0.0;
            non_finite += 1;
        } else if value.is_infinite() {
            *value = if *value > 0.0 {
                FLOAT_RANGE_MAX
            } else {
                -FLOAT_RANGE_MAX
            };
            non_finite += 1;
        }
        let is_alpha = alpha_slot.is_some_and(|slot| index % channels == slot);
        let bounded = if is_alpha {
            (*value).clamp(0.0, 1.0)
        } else {
            (*value).clamp(-FLOAT_RANGE_MAX, FLOAT_RANGE_MAX)
        };
        if bounded != *value {
            *value = bounded;
            clamped += 1;
        }
    }
    (non_finite, clamped)
}

// -------------------------------------------------------------- the plans --

/// A record as the plans count it: its rectangle, its channels' largest bytes, and whether it is omitted or the canvas.
pub struct Counted {
    pub bounds: [i32; 4],
    pub encoded: u64,
    pub omitted: bool,
    pub canvas: bool,
    pub large: bool,
}

/// What a plan is asked of.
pub struct Asked {
    pub canvas: (u32, u32),
    pub source_bytes: u64,
    pub metadata_bytes: u64,
    pub groups: u64,
    pub sample_bytes: u64,
    pub spot_bytes: u64,
    pub fill_bytes: u64,
    pub fills: bool,
}

/// `layered_counts`, its masks counted already: `(raster pixels, largest plane, largest encoded channel)`.
pub fn layered_counts(
    of: &Asked,
    layers: &[Counted],
    masks: MaskBudget,
) -> Result<(u64, u64, u64), String> {
    let canvas_pixels = u64::from(of.canvas.0) * u64::from(of.canvas.1);
    let (mut pixels, mut largest, mut encoded) = (0u64, masks.largest, masks.encoded);
    for layer in layers {
        if layer.omitted {
            continue;
        }
        if layer.canvas {
            pixels = pixels.saturating_add(canvas_pixels);
            largest = largest.max(canvas_pixels);
            continue;
        }
        let rectangle = LayerPixels {
            bounds: layer.bounds,
            channels: Vec::new(),
            large: layer.large,
        };
        let (w, h) = rectangle.dimensions()?;
        let count = u64::from(w) * u64::from(h);
        pixels = pixels.saturating_add(count);
        largest = largest.max(count);
        encoded = encoded.max(layer.encoded);
    }
    Ok((pixels, largest, encoded))
}

/// `psd_import16::budget` (2 bytes a sample) and `psd_import_float::layered_plan32` (4, which keeps no spot channel).
pub fn layered_plan(
    of: &Asked,
    layers: &[Counted],
    masks: MaskBudget,
    sample_bytes: u64,
) -> Result<(u64, u64), String> {
    let (pixels, largest, encoded) = layered_counts(of, layers, masks)?;
    let canvas_pixels = u64::from(of.canvas.0) * u64::from(of.canvas.1);
    let retained = pixels
        .saturating_mul(4 * sample_bytes)
        .saturating_add(masks.pixels.saturating_mul(2))
        .saturating_add(of.spot_bytes);
    let scratch = peak_forecast(PeakInputs {
        source_bytes: of.source_bytes,
        metadata_bytes: of.metadata_bytes,
        pixels: pixels.saturating_add(of.groups),
        mask_pixels: masks.pixels,
        largest,
        encoded,
        canvas_pixels,
        sample_bytes,
        planes: 4,
    })
    .saturating_add(of.fill_bytes);
    Ok((retained, scratch))
}

/// `psd_import_cmyk::layered_plan`.
pub fn cmyk_plan(of: &Asked, layers: &[Counted], masks: MaskBudget) -> Result<(u64, u64), String> {
    let (pixels, largest, encoded) = layered_counts(of, layers, masks)?;
    let canvas_pixels = u64::from(of.canvas.0) * u64::from(of.canvas.1);
    if canvas_pixels == 0 || canvas_pixels > 100_000_000 {
        return Err("precision prototype dimensions exceed the supported pixel limit".into());
    }
    let retained = pixels
        .saturating_mul(10)
        .saturating_add(masks.pixels.saturating_mul(2))
        .saturating_add(of.spot_bytes);
    let fill_scratch = if of.fills {
        canvas_pixels
            .saturating_mul(10)
            .saturating_add(of.fill_bytes)
    } else {
        0
    };
    let scratch = peak_forecast(PeakInputs {
        source_bytes: of.source_bytes,
        metadata_bytes: of.metadata_bytes,
        pixels: pixels.saturating_add(of.groups),
        mask_pixels: masks.pixels,
        largest,
        encoded,
        canvas_pixels,
        sample_bytes: of.sample_bytes,
        planes: 5,
    })
    .saturating_add(canvas_pixels.saturating_mul(27))
    .saturating_add(fill_scratch);
    Ok((retained, scratch))
}

/// `composite_plan` (2 bytes a sample) and `composite_plan32` (4).
pub fn composite_plan(canvas: (u32, u32), source_bytes: u64, sample_bytes: u64) -> (u64, u64) {
    let canvas_pixels = u64::from(canvas.0) * u64::from(canvas.1);
    (
        canvas_pixels.saturating_mul(4 * sample_bytes),
        peak_forecast(PeakInputs {
            source_bytes,
            metadata_bytes: 0,
            pixels: canvas_pixels,
            mask_pixels: 0,
            largest: canvas_pixels,
            encoded: 0,
            canvas_pixels,
            sample_bytes,
            planes: 4,
        }),
    )
}
