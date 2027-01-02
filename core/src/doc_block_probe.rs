//! The byte document's two forms for the tests: which a document has, one made of the other, and the first field that differs.
//! The app never calls one.

use std::sync::atomic::Ordering;
use std::sync::Arc;

use super::{DrDocument, SEALED, VIEWED};
use crate::block::probe::Weak;
use crate::blood;
use crate::composite_walk::{Entry, Facts};
use crate::doc::{DocumentView, Layer};
use crate::doc_background::{BackgroundMark, BackgroundRole};
use crate::doc_channel::Channel;
use crate::doc_path::DocPaths;
use crate::doc_sampler::ColorSampler;
use crate::metadata::{Metadata, Resolution};
use crate::style::GlobalLight;
use crate::style_composite::Cut;

/// How many documents the process sealed, and how many views it made of a block.
pub fn made() -> (u64, u64) {
    let of = |count: &std::sync::atomic::AtomicU64| count.load(Ordering::SeqCst);
    (of(&SEALED), of(&VIEWED))
}

impl DrDocument {
    /// Whether it has a view, and a block.
    pub fn p_forms(&self) -> (bool, bool) {
        (self.view.get().is_some(), self.block.get().is_some())
    }

    /// A document that has only this one's block.
    pub fn p_through(&self) -> DrDocument {
        DrDocument::of_block(self.block().clone())
    }

    /// [`Self::p_through`] of a document that Blood read and made again, no layer shared.
    pub fn p_copied(&self) -> DrDocument {
        let made = self.made(blood::document_copied);
        made.expect("it always makes one")
    }

    /// A weak handle of the block, which it must have.
    pub fn p_weak(&self) -> Weak {
        Weak::of(self.block.get().expect("no block"))
    }

    /// Whether Blood reads each layer as the walk is told it.
    pub fn p_entries_agree(&self) -> bool {
        let n = self.layers.len();
        let bits = |facts: &Facts| {
            let Facts {
                offset,
                opacity,
                blend,
                depth,
                flags,
            } = *facts;
            (offset, opacity.to_bits(), blend, depth, flags)
        };
        let agree = |cut: Cut<'_>, out: bool| {
            let blank = || Facts {
                offset: [0; 2],
                opacity: 0.0,
                blend: 0,
                depth: 0,
                flags: 0,
            };
            let (mut pixels, mut facts) = (vec![0; n], Vec::new());
            facts.resize_with(n, blank);
            blood::document_entries(self.block().number(), out, &mut pixels, &mut facts);
            let told = Entry::all(&self.layers, cut);
            let same = |(i, entry): (usize, &Entry)| {
                pixels[i] == entry.pixels && bits(&facts[i]) == bits(&entry.facts)
            };
            told.iter().enumerate().all(same)
        };
        agree(Cut::NONE, false) && agree(Cut::new(&vec![true; n]), true)
    }

    /// The fields a test can't reach by the C functions at every value: the samplers, their room and the background's mark.
    pub fn p_set_private(
        &mut self,
        samplers: &[(u32, u32, u8)],
        room: usize,
        mark: Option<(u64, bool)>,
    ) {
        self.color_samplers = Vec::with_capacity(room);
        let sampler = |&(x, y, sample_size): &(u32, u32, u8)| ColorSampler { x, y, sample_size };
        self.color_samplers.extend(samplers.iter().map(sampler));
        self.background = mark.map(|(layer, ordinary)| {
            let role = if ordinary {
                BackgroundRole::Ordinary
            } else {
                BackgroundRole::Background
            };
            BackgroundMark { layer, role }
        });
    }

    /// Which of the lists a test can't see are not empty: paths, vector masks, comps, linear light, samplers, mark.
    pub fn p_private(&self) -> [bool; 6] {
        [
            !self.paths.entries.is_empty(),
            !self.paths.vector_masks.is_empty(),
            !self.comps.is_empty(),
            self.linear_light.is_some(),
            !self.color_samplers.is_empty(),
            self.background.is_some(),
        ]
    }

    /// The first field of `self` that `other` has otherwise: a number by its bits, a shared value by its address, a list's and
    /// a name's room with it (but for the comps', which nobody counts).
    pub fn p_differs(&self, other: &DrDocument) -> Option<String> {
        differs(self, other)
    }
}

/// Names the first pair that is not equal.
macro_rules! equal {
    ($at:expr, $($name:literal: $a:expr, $b:expr;)*) => {
        $(if $a != $b {
            return Some(format!("{}{}", $at, $name));
        })*
    };
}

fn shared<T: ?Sized>(a: &Option<Arc<T>>) -> Option<(usize, usize)> {
    a.as_ref()
        .map(|a| (Arc::as_ptr(a).cast::<()>() as usize, size_of_val(&**a)))
}

fn differs(a: &DocumentView, b: &DocumentView) -> Option<String> {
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
    } = a;
    let guide = |g: &crate::doc_guide::Guide| (g.id, g.orientation, g.position.to_bits());
    let lists = |v: &DocumentView| (v.layers.len(), v.channels.len(), v.guides.len());
    equal!("",
        "width": *width, b.width;
        "height": *height, b.height;
        "lists": lists(a), lists(b);
        "layers' room": layers.capacity(), b.layers.capacity();
        "light's angle": angle.to_bits(), b.global_light.angle.to_bits();
        "light's altitude": altitude.to_bits(), b.global_light.altitude.to_bits();
        "channels' room": channels.capacity(), b.channels.capacity();
        "guides": guides.iter().map(guide).collect::<Vec<_>>(), b.guides.iter().map(guide).collect::<Vec<_>>();
        "guides' room": guides.capacity(), b.guides.capacity();
        "ruler's x": ruler_origin.0.to_bits(), b.ruler_origin.0.to_bits();
        "ruler's y": ruler_origin.1.to_bits(), b.ruler_origin.1.to_bits();
        "samplers": *color_samplers, b.color_samplers;
        "samplers' room": color_samplers.capacity(), b.color_samplers.capacity();
        "paths": Arc::as_ptr(entries), Arc::as_ptr(&b.paths.entries);
        "vector masks": Arc::as_ptr(vector_masks), Arc::as_ptr(&b.paths.vector_masks);
        "profile": Arc::as_ptr(profile), Arc::as_ptr(&b.profile);
        "exif": shared(exif), shared(&b.metadata.exif);
        "xmp": shared(xmp), shared(&b.metadata.xmp);
        "iptc": shared(iptc), shared(&b.metadata.iptc);
        "resolution's x": x.to_bits(), b.resolution.x.to_bits();
        "resolution's y": y.to_bits(), b.resolution.y.to_bits();
        "linear light": shared(linear_light), shared(&b.linear_light);
        "comps": format!("{comps:?}"), format!("{:?}", b.comps);
        "background": *background, b.background;
    );
    for (i, (a, b)) in layers.iter().zip(&b.layers).enumerate() {
        if let Some(found) = layer_differs(a, b) {
            return Some(format!("layer {i}'s {found}"));
        }
    }
    for (i, (a, b)) in channels.iter().zip(&b.channels).enumerate() {
        if let Some(found) = channel_differs(a, b) {
            return Some(format!("channel {i}'s {found}"));
        }
    }
    None
}

fn layer_differs(a: &Layer, b: &Layer) -> Option<String> {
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
    } = a;
    // Every part of a source, a warp and its variations: what is shared by its address, the rest by what it says.
    let source = |s: &Option<crate::retained_source::RetainedSource8>| {
        s.as_ref().map(|s| {
            let crate::retained_source::RetainedSource8 {
                asset,
                link,
                transform,
                filter,
                rendered,
                rendered_offset,
                rendered_profile,
            } = s;
            (
                (Arc::as_ptr(asset), shared(link), format!("{transform:?}")),
                (format!("{filter:?}"), rendered.storage_identity()),
                (*rendered_offset, Arc::as_ptr(rendered_profile)),
            )
        })
    };
    let identity = |mask: &Option<crate::doc::GrayRaster>| {
        mask.as_ref()
            .map(crate::gray_raster::GrayRaster::storage_identity)
    };
    let warped = |w: &Option<crate::warp::WarpBinding8>| {
        w.as_ref().map(|w| {
            let crate::warp::WarpBinding {
                field,
                target,
                source_pixels,
                source_offset,
                source_mask,
                source_mask_offset,
                rendered_pixels,
                rendered_offset,
                rendered_mask,
                rendered_mask_offset,
                profile,
                linked_mask,
                mask_outside,
            } = w;
            let pixels = |p: &Option<crate::doc::LayerRaster>| {
                p.as_ref().map(crate::doc::LayerRaster::storage_identity)
            };
            (
                (
                    Arc::as_ptr(field),
                    format!("{target:?}"),
                    pixels(source_pixels),
                    *source_offset,
                ),
                (
                    identity(source_mask),
                    *source_mask_offset,
                    pixels(rendered_pixels),
                    *rendered_offset,
                ),
                (
                    identity(rendered_mask),
                    *rendered_mask_offset,
                    Arc::as_ptr(profile),
                ),
                (*linked_mask, *mask_outside),
            )
        })
    };
    let made = |g: &Option<crate::doc_gen_variations::GeneratedBinding8>| {
        g.as_ref().map(|g| {
            let crate::doc_gen_variations::GeneratedBinding8 {
                table,
                rendered,
                rendered_offset,
                profile,
            } = g;
            (
                (Arc::as_ptr(table), rendered.storage_identity()),
                (*rendered_offset, Arc::as_ptr(profile)),
            )
        })
    };
    let (values, caches) = mask_properties.told();
    let (b_values, b_caches) = b.mask_properties.told();
    equal!("",
        "id": *id, b.id;
        "source": source(retained_source), source(&b.retained_source);
        "warp": warped(warp), warped(&b.warp);
        "variations": made(generated), made(&b.generated);
        "pixels": pixels.storage_identity(), b.pixels.storage_identity();
        "offset": *offset, b.offset;
        "name": *name, b.name;
        "name's room": name.capacity(), b.name.capacity();
        "opacity": opacity.to_bits(), b.opacity.to_bits();
        "blend": *blend, b.blend;
        "visible": *visible, b.visible;
        "mask": identity(mask), identity(&b.mask);
        "mask enabled": *mask_enabled, b.mask_enabled;
        "mask's offset": values.0, b_values.0;
        "mask linked": values.1, b_values.1;
        "mask's density": values.2.to_bits(), b_values.2.to_bits();
        "mask's feather": values.3.to_bits(), b_values.3.to_bits();
        "mask's outside": values.4, b_values.4;
        "mask's memos": Arc::as_ptr(caches), Arc::as_ptr(b_caches);
        "meta": shared(meta), shared(&b.meta);
        "clipped": *clipped, b.clipped;
        "style": shared(style), shared(&b.style);
        "kind": *kind, b.kind;
        "depth": *depth, b.depth;
        "locks": *locks, b.locks;
        "link": *link, b.link;
        "open": *open, b.open;
        "label": *label, b.label;
        "reference": *reference, b.reference;
    );
    None
}

fn channel_differs(a: &Channel, b: &Channel) -> Option<String> {
    let Channel {
        id,
        name,
        data,
        overlay_color,
        overlay_opacity,
        color_indicates_selected,
        spot,
    } = a;
    let ink = |c: &Option<crate::spot_channel::SpotInk>| {
        c.as_ref().map(|ink| {
            let (lab, solidity) = ink.told();
            (lab.map(f64::to_bits), solidity)
        })
    };
    equal!("",
        "id": *id, b.id;
        "name": *name, b.name;
        "name's room": name.capacity(), b.name.capacity();
        "plane": data.storage_identity(), b.data.storage_identity();
        "overlay": *overlay_color, b.overlay_color;
        "overlay's opacity": overlay_opacity.to_bits(), b.overlay_opacity.to_bits();
        "indicates": *color_indicates_selected, b.color_indicates_selected;
        "ink": ink(spot), ink(&b.spot);
    );
    None
}
