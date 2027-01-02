//! The block of a document written in Rust: what `doc_block` has the layout of and `blood/document.blood` makes (`drb_document_seal`).
//!
//! Each struct is taken apart whole, so a new field does not compile until it is told.

use std::panic::catch_unwind;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use crate::block::{nursery, Block, Kind, Nursery, TRAP};
use crate::blood;
use crate::composite_walk::{Facts, CLIPPED, GROUP, VISIBLE};
use crate::doc::{DocumentView, GrayRaster, Layer, LayerKind, LayerRaster};
use crate::doc_background::BackgroundMark;
use crate::doc_block::*;
use crate::doc_channel::Channel;
use crate::doc_guide::Guide;
use crate::doc_mask::MaskCaches;
use crate::doc_path::DocPaths;
use crate::doc_sampler::ColorSampler;
use crate::metadata::{Metadata, Resolution};
use crate::pixels::RgbaImage;
use crate::spot_channel::SpotInk;
use crate::style::GlobalLight;

/// What a document is told with: the blocks made for it, kept until Blood's hold them.
#[derive(Default)]
struct Lent {
    blocks: Vec<Block>,
    rooms: Vec<Room>,
}

impl Lent {
    fn keep(&mut self, block: Option<Block>) -> u64 {
        let block = block.expect(NO_BLOCK);
        let number = block.number();
        self.blocks.push(block);
        number
    }

    fn object<T: Send + Sync + 'static>(&mut self, object: &Arc<T>) -> u64 {
        self.keep(Block::foreign(Arc::clone(object)))
    }

    fn perhaps<T: Send + Sync + 'static>(&mut self, object: &Option<Arc<T>>) -> u64 {
        object.as_ref().map_or(0, |object| self.object(object))
    }

    /// A value whose parts are `Arc`s, in an `Arc` of its own.
    fn value<T: Clone + Send + Sync + 'static>(&mut self, value: &Option<T>) -> u64 {
        let held = |value: &T| self.object(&Arc::new(value.clone()));
        value.as_ref().map_or(0, held)
    }

    fn packet(&mut self, bytes: Option<Arc<[u8]>>) -> u64 {
        bytes.map_or(0, |bytes| self.keep(Block::packet(bytes)))
    }

    /// The `at`th name.
    fn name(&mut self, at: usize, name: &String) -> u64 {
        if name.capacity() != name.len() {
            let (at, room) = (at as u64, name.capacity() as u64);
            self.rooms.push(Room { at, room });
        }
        if name.is_empty() {
            return 0;
        }
        self.keep(Block::text(name))
    }
}

fn flag(on: bool, bit: u32) -> u32 {
    if on {
        bit
    } else {
        0
    }
}

fn told_layer(at: usize, layer: &Layer, lent: &mut Lent) -> LayerTold {
    let Layer {
        id,
        retained_source,
        warp,
        generated,
        pixels,
        offset,
        name,
        opacity,
        blend,
        visible,
        mask,
        mask_enabled,
        mask_properties,
        meta,
        clipped,
        style,
        kind,
        depth,
        locks,
        link,
        open,
        label,
        reference,
    } = layer;
    let (values, mask_caches) = mask_properties.told();
    let (mask_offset, linked, mask_density, mask_feather, outside) = values;
    LayerBody {
        parts: LayerParts {
            pixels: pixels.number(),
            mask: mask.as_ref().map_or(0, GrayRaster::number),
            name: lent.name(at, name),
            meta: lent.packet(meta.clone().map(Arc::from)),
            style: lent.perhaps(style),
            retained_source: lent.value(retained_source),
            warp: lent.value(warp),
            generated: lent.value(generated),
            mask_caches: lent.object(mask_caches),
        },
        record: LayerRecord {
            facts: Facts {
                offset: (*offset).into(),
                opacity: *opacity,
                blend: blend.to_c(),
                depth: (*depth).into(),
                flags: flag(*visible, VISIBLE)
                    | flag(*clipped, CLIPPED)
                    | flag(*kind == LayerKind::Group, GROUP)
                    | flag(*mask_enabled, MASK_ENABLED)
                    | flag(linked, MASK_LINKED)
                    | flag(*open, OPEN)
                    | flag(style.is_some() && layer.renders_style().is_some(), RENDERS)
                    | crate::composite_walk::knockout(layer),
            },
            id: *id,
            reference: (*reference).into(),
            locks: *locks,
            link: *link,
            label: (*label).into(),
            mask_offset: mask_offset.into(),
            mask_density,
            mask_feather,
            mask_outside: outside.into(),
        },
    }
}

fn told_channel(at: usize, channel: &Channel, lent: &mut Lent) -> ChannelTold {
    let Channel {
        id,
        name,
        data,
        overlay_color,
        overlay_opacity,
        color_indicates_selected,
        spot,
    } = channel;
    let (ink_lab, ink_solidity) = spot.as_ref().map(SpotInk::told).unwrap_or_default();
    ChannelBody {
        data: data.number(),
        name: lent.name(at, name),
        id: *id,
        ink_lab,
        overlay_opacity: *overlay_opacity,
        overlay_color: *overlay_color,
        ink_solidity,
        flags: flag(*color_indicates_selected, INDICATES_SELECTED) | flag(spot.is_some(), SPOT),
        unused: 0,
    }
}

/// The block of a document written here.
pub(crate) fn sealed(document: &DocumentView) -> Block {
    SEALED.fetch_add(1, Ordering::Relaxed);
    let DocumentView {
        width,
        height,
        layers,
        global_light: GlobalLight { angle, altitude },
        channels,
        guides,
        ruler_origin,
        color_samplers,
        paths: DocPaths {
            entries,
            vector_masks,
        },
        profile,
        metadata: Metadata { exif, xmp, iptc },
        resolution: Resolution { x, y },
        linear_light,
        comps,
        background,
    } = document;
    let mut lent = Lent::default();
    let layer = |(i, layer)| told_layer(i, layer, &mut lent);
    let layers_told: Vec<LayerTold> = layers.iter().enumerate().map(layer).collect();
    let channel = |(i, channel)| told_channel(layers.len() + i, channel, &mut lent);
    let channels_told: Vec<ChannelTold> = channels.iter().enumerate().map(channel).collect();
    let guide = |guide: &Guide| {
        let Guide {
            id,
            orientation,
            position,
        } = *guide;
        GuideRecord {
            id,
            position,
            orientation: orientation.to_c() as u32,
            unused: 0,
        }
    };
    let guides_told: Vec<GuideRecord> = guides.iter().map(guide).collect();
    let sampler = |sampler: &ColorSampler| {
        let ColorSampler { x, y, sample_size } = *sampler;
        SamplerRecord {
            x,
            y,
            sample_size: sample_size.into(),
            unused: 0,
        }
    };
    let samplers_told: Vec<SamplerRecord> = color_samplers.iter().map(sampler).collect();
    let listed = (!comps.is_empty()).then(|| Arc::new(comps.clone()));
    let parts = DocumentParts {
        profile: lent.object(profile),
        linear_light: lent.perhaps(linear_light),
        comps: lent.perhaps(&listed),
        paths: lent.object(entries),
        vector_masks: lent.object(vector_masks),
        exif: lent.packet(exif.clone()),
        xmp: lent.packet(xmp.clone()),
        iptc: lent.packet(iptc.clone()),
    };
    let mark = background.map(|BackgroundMark { layer, role }| (role.code(), layer));
    let (background_role, background_layer) = mark.unwrap_or_default();
    let record = DocumentRecord {
        size: [*width, *height],
        layers: layers.len() as u32,
        channels: channels.len() as u32,
        guides: guides.len() as u32,
        samplers: color_samplers.len() as u32,
        rooms: lent.rooms.len() as u32,
        background_role,
        background_layer,
        ruler_origin: (*ruler_origin).into(),
        light: [*angle, *altitude],
        resolution: [*x, *y],
        list_room: [
            layers.capacity(),
            channels.capacity(),
            guides.capacity(),
            color_samplers.capacity(),
        ]
        .map(|room| room as u64),
    };
    let nursery = Nursery::new();
    let mut out = 0;
    let answer = blood::document_seal(
        nursery.number(),
        &[parts],
        &[record],
        &layers_told,
        &channels_told,
        &guides_told,
        &samplers_told,
        &lent.rooms,
        &mut out,
    );
    assert!(answer == blood::DONE, "{NO_BLOCK}");
    nursery.take(out, Kind::Document)
}

/// What of a new group is Rust's to make (`block.Blank`), each a number the call's nursery holds.
#[repr(C)]
struct Blank {
    pixels: u64,
    mask_caches: u64,
}

/// `block.blood`'s `Blocks.blank`: 0 when memory is refused, -1 where a test wants a trap.
#[no_mangle]
extern "C" fn drb_block_blank(at: u64, own: &mut Blank) -> i32 {
    // SAFETY: Blood has the number from the export's own parameter, for which the adapter passes a live nursery's.
    let nursery = unsafe { nursery(at) };
    // A raster refused is a panic, which may not cross Blood's frames.
    let pixels = || LayerRaster::new(RgbaImage::new(1, 1)).into_block();
    own.pixels = nursery.hold(|| catch_unwind(pixels).ok());
    own.mask_caches = nursery.hold(|| Block::foreign(Arc::<MaskCaches>::default()));
    match (own.pixels, own.mask_caches) {
        (0, _) | (_, 0) => 0,
        (TRAP, _) | (_, TRAP) => -1,
        _ => 1,
    }
}
