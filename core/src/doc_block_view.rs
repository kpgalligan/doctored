//! The view of a document's block: every Rust value of it, each `Arc` the one that was told (`doc_block`).
//!
//! Each record is taken apart whole, so a new one's field does not go unread.

use std::mem::size_of;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use crate::blend::BlendMode;
use crate::block::{Block, Kind};
use crate::composite_walk::{Facts, CLIPPED, GROUP, VISIBLE};
use crate::doc::{DocumentView, GrayRaster, Layer, LayerKind, LayerRaster};
use crate::doc_background::{BackgroundMark, BackgroundRole};
use crate::doc_block::*;
use crate::doc_channel::Channel;
use crate::doc_comps::LayerComp;
use crate::doc_evaluation::ByteTransfer;
use crate::doc_gen_variations::GeneratedBinding8;
use crate::doc_guide::{Guide, GuideOrientation};
use crate::doc_mask::{MaskCaches, MaskProperties};
use crate::doc_path::{DocPaths, PathEntry};
use crate::doc_sampler::ColorSampler;
use crate::doc_vector_mask::VectorMaskRecord;
use crate::icc::IccProfile;
use crate::metadata::{Metadata, Resolution};
use crate::retained_source::RetainedSource8;
use crate::spot_channel::SpotInk;
use crate::style::{GlobalLight, LayerStyle};
use crate::warp::WarpBinding8;

/// What a place for an `Arc<T>` holds.
fn object<T: Send + Sync + 'static>(held: &Perhaps) -> Option<Arc<T>> {
    held.as_ref().map(|held| held.shared())
}

/// What a place for a `T` in an `Arc` of its own holds.
fn value<T: Clone + Send + Sync + 'static>(held: &Perhaps) -> Option<T> {
    held.as_ref().map(|held| held.value::<T>().clone())
}

fn packet(held: &Perhaps) -> Option<Arc<[u8]>> {
    held.as_ref().map(|held| held.shared_bytes())
}

/// A description, told as the bytes of its `Arc<str>` ([`told_layer`](crate::doc_block_seal)).
fn text_of(bytes: Arc<[u8]>) -> Arc<str> {
    assert!(std::str::from_utf8(&bytes).is_ok(), "a description is text");
    // SAFETY: they are UTF-8, and a `str` lies in its allocation as its bytes do, which the conversion the other way relies on.
    unsafe { Arc::from_raw(Arc::into_raw(bytes) as *const str) }
}

/// The names of a document as its strings had them.
struct Names<'a> {
    /// The rooms not come to yet, in the names' order.
    rooms: &'a [Room],
}

impl Names<'_> {
    fn next(&mut self, at: usize, name: &Perhaps) -> String {
        let text = name.as_ref().map_or("", |name| name.name());
        let (room, rest) = match self.rooms {
            [first, rest @ ..] if first.at == at as u64 => (first.room as usize, rest),
            all => (text.len(), all),
        };
        self.rooms = rest;
        let mut string = String::with_capacity(room);
        string.push_str(text);
        string
    }
}

fn layer_of(at: usize, layer: &Block, names: &mut Names<'_>) -> Layer {
    layer.check(Kind::Layer);
    // SAFETY: a layer's body is a `LayerBody`, which `document_seal` is told and Blood copies whole.
    let LayerBody { parts, record } = unsafe { layer.body::<LayerBody>(Kind::Layer) };
    let LayerParts {
        pixels,
        mask,
        name,
        meta,
        style,
        retained_source,
        warp,
        generated,
        mask_caches,
    } = parts;
    let LayerRecord {
        facts:
            Facts {
                offset,
                opacity,
                blend,
                depth,
                flags,
            },
        id,
        reference,
        locks,
        link,
        label,
        mask_offset,
        mask_density,
        mask_feather,
        mask_outside,
    } = record;
    let has = |bit: u32| flags & bit != 0;
    let kind = if has(GROUP) {
        LayerKind::Group
    } else {
        LayerKind::Raster
    };
    let values = (
        (*mask_offset).into(),
        has(MASK_LINKED),
        *mask_density,
        *mask_feather,
        *mask_outside as u8,
    );
    Layer {
        id: *id,
        retained_source: value::<RetainedSource8>(retained_source),
        warp: value::<WarpBinding8>(warp),
        generated: value::<GeneratedBinding8>(generated),
        pixels: LayerRaster::of_block(pixels),
        offset: (*offset).into(),
        name: names.next(at, name),
        opacity: *opacity,
        blend: BlendMode::from_c(*blend).expect("a layer's blend mode"),
        visible: has(VISIBLE),
        mask: mask.as_ref().map(|mask| GrayRaster::of_block(mask)),
        mask_enabled: has(MASK_ENABLED),
        mask_properties: MaskProperties::from_told(values, mask_caches.shared::<MaskCaches>()),
        meta: packet(meta).map(text_of),
        clipped: has(CLIPPED),
        style: object::<LayerStyle>(style),
        kind,
        depth: *depth as u16,
        locks: *locks,
        link: *link,
        open: has(OPEN),
        label: *label as u8,
        reference: (*reference).into(),
    }
}

fn channel_of(at: usize, channel: &Block, names: &mut Names<'_>) -> Channel {
    channel.check(Kind::Channel);
    // SAFETY: a channel's body is a `ChannelBody`, as a layer's its own.
    let ChannelBody {
        data,
        name,
        id,
        ink_lab,
        overlay_opacity,
        overlay_color,
        ink_solidity,
        flags,
        unused: _,
    } = unsafe { channel.body::<ChannelBody>(Kind::Channel) };
    Channel {
        id: *id,
        name: names.next(at, name),
        data: GrayRaster::of_block(data),
        overlay_color: *overlay_color,
        overlay_opacity: *overlay_opacity,
        color_indicates_selected: flags & INDICATES_SELECTED != 0,
        spot: (flags & SPOT != 0).then(|| SpotInk::from_told((*ink_lab, *ink_solidity))),
    }
}

/// `list` with `room`.
fn listed<T>(room: u64, list: impl Iterator<Item = T>) -> Vec<T> {
    let mut out = Vec::with_capacity(room as usize);
    out.extend(list);
    out
}

/// The view of a document's block.
pub(crate) fn view_of(document: &Block) -> DocumentView {
    VIEWED.fetch_add(1, Ordering::Relaxed);
    let DocumentRecord {
        size: [width, height],
        layers,
        channels,
        guides,
        samplers,
        rooms,
        background_role,
        background_layer,
        ruler_origin,
        light: [angle, altitude],
        resolution: [x, y],
        list_room: [layers_room, channels_room, guides_room, samplers_room],
    } = document_record(document);
    let layers = *layers as usize;
    let places = document.places(Kind::Document);
    assert_eq!(places.len(), DOCUMENT_PARTS + layers + *channels as usize);
    let (_, entries) = places.split_at(DOCUMENT_PARTS);
    let held = |i: usize| entries[i].as_ref().expect("a layer in every place");
    let (guides, samplers) = (*guides as usize, *samplers as usize);
    let guides_at = size_of::<DocumentRecord>();
    let samplers_at = guides_at + guides * size_of::<GuideRecord>();
    let rooms_at = samplers_at + samplers * size_of::<SamplerRecord>();
    // SAFETY: the record is followed by as many of each as it says, and a body starts with its parts (`sealed`).
    let (rooms, guides, samplers, parts) = unsafe {
        (
            document.records(Kind::Document, rooms_at, *rooms as usize),
            document.records(Kind::Document, guides_at, guides),
            document.records(Kind::Document, samplers_at, samplers),
            document.body::<DocumentParts>(Kind::Document),
        )
    };
    let DocumentParts {
        profile,
        linear_light,
        comps,
        paths,
        vector_masks,
        exif,
        xmp,
        iptc,
    } = parts;
    let mut names = Names { rooms };
    let layer = |i| layer_of(i, held(i), &mut names);
    let layers_of = listed(*layers_room, (0..layers).map(layer));
    let channel = |i| channel_of(i, held(i), &mut names);
    let channels_of = listed(*channels_room, (layers..entries.len()).map(channel));
    let guide = |guide: &GuideRecord| {
        let GuideRecord {
            id,
            position,
            orientation,
            unused: _,
        } = *guide;
        let orientation = GuideOrientation::from_c(orientation as i32);
        Guide {
            id,
            orientation: orientation.expect("a guide's orientation"),
            position,
        }
    };
    let sampler = |sampler: &SamplerRecord| {
        let SamplerRecord {
            x,
            y,
            sample_size,
            unused: _,
        } = *sampler;
        let sample_size = sample_size as u8;
        ColorSampler { x, y, sample_size }
    };
    let role = BackgroundRole::from_code(*background_role);
    DocumentView {
        width: *width,
        height: *height,
        layers: layers_of,
        global_light: GlobalLight {
            angle: *angle,
            altitude: *altitude,
        },
        channels: channels_of,
        guides: listed(*guides_room, guides.iter().map(guide)),
        ruler_origin: (*ruler_origin).into(),
        color_samplers: listed(*samplers_room, samplers.iter().map(sampler)),
        paths: DocPaths {
            entries: paths.shared::<Vec<PathEntry>>(),
            vector_masks: vector_masks.shared::<Vec<VectorMaskRecord>>(),
        },
        profile: profile.shared::<IccProfile>(),
        metadata: Metadata {
            exif: packet(exif),
            xmp: packet(xmp),
            iptc: packet(iptc),
        },
        resolution: Resolution { x: *x, y: *y },
        linear_light: object::<ByteTransfer>(linear_light),
        comps: value::<Vec<LayerComp>>(comps).unwrap_or_default(),
        background: role.map(|role| BackgroundMark {
            layer: *background_layer,
            role,
        }),
    }
}
