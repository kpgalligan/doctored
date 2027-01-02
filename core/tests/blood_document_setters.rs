//! Phase 5-4b: the plain edits of a byte document (`blood/document_setters.blood`) against the Rust they replaced, at odd values and every index, in
//! long sequences with undo and on threads; and after every edit each C getter, which answers from the block, against the field of the view.

use std::ffi::{c_char, CStr};
use std::sync::atomic::{AtomicUsize, Ordering};

use doctored_core::blood::probe_setters as probe;
use doctored_core::doc::{BlendMode, DrDocument, Layer, LayerKind};
use doctored_core::doc_guide::GuideOrientation;
use doctored_core::doc_lock::EditKind;
use doctored_core::doc_sampler::ColorSampler;
use doctored_core::icc::IccProfile;
use doctored_core::metadata::{Metadata, Resolution};
use doctored_core::precision_document::PrecisionDocument;
use doctored_core::precision_image::PrecisionImage;
use doctored_core::style::GlobalLight;
use doctored_core::{
    ffi_background::*, ffi_channel::*, ffi_color::*, ffi_doc::*, ffi_evaluation::*, ffi_group::*,
    ffi_guide::*, ffi_identity::*, ffi_layer_reference::*, ffi_mask::*, ffi_path::*,
    ffi_sampler::*, ffi_style::*,
};

use crate::document_setters_oracle::{self as oracle, GuideEdit};
use crate::full_stacks::full_document;
use crate::random_stacks::{Draw, ADJUSTMENTS, GROUPS, KNOCKOUTS, LINEAR, MASKS, STYLES};

const ALL: u32 = MASKS | ADJUSTMENTS | STYLES | GROUPS | LINEAR | KNOCKOUTS;

#[derive(Clone, Debug)]
enum Op {
    Name(usize, String),
    Opacity(usize, f32),
    Blend(usize, BlendMode),
    Visible(usize, bool),
    Clipped(usize, bool),
    Open(usize, bool),
    Locks(usize, u32),
    Label(usize, u8),
    MaskEnabled(usize, bool),
    MaskProperties(usize, bool, f32, f32),
    Offset(usize, i32, i32),
    Placement(usize, i32, i32),
    MoveSet(Vec<usize>, i32, i32),
    Link(Vec<usize>),
    Unlink(Vec<usize>),
    Guide(GuideEdit),
    Origin(f64, f64),
    Samplers(Vec<ColorSampler>),
    Light(f32, f32),
    Resolution(f32, f32),
}

const KINDS: usize = 20;

impl Op {
    fn kind(&self) -> usize {
        match self {
            Op::Name(..) => 0,
            Op::Opacity(..) => 1,
            Op::Blend(..) => 2,
            Op::Visible(..) => 3,
            Op::Clipped(..) => 4,
            Op::Open(..) => 5,
            Op::Locks(..) => 6,
            Op::Label(..) => 7,
            Op::MaskEnabled(..) => 8,
            Op::MaskProperties(..) => 9,
            Op::Offset(..) => 10,
            Op::Placement(..) => 11,
            Op::MoveSet(..) => 12,
            Op::Link(..) => 13,
            Op::Unlink(..) => 14,
            Op::Guide(..) => 15,
            Op::Origin(..) => 16,
            Op::Samplers(..) => 17,
            Op::Light(..) => 18,
            Op::Resolution(..) => 19,
        }
    }
}

type Answer = Result<Option<DrDocument>, String>;

fn live(d: &DrDocument, op: &Op) -> Answer {
    Ok(match op.clone() {
        Op::Name(i, name) => d.with_layer_name(i, &name),
        Op::Opacity(i, v) => d.with_layer_opacity(i, v),
        Op::Blend(i, mode) => d.with_layer_blend_mode(i, mode),
        Op::Visible(i, on) => d.with_layer_visible(i, on),
        Op::Clipped(i, on) => d.with_layer_clipped(i, on),
        Op::Open(i, on) => d.with_layer_open(i, on),
        Op::Locks(i, v) => d.with_layer_locks(i, v),
        Op::Label(i, v) => d.with_layer_label(i, v),
        Op::MaskEnabled(i, on) => d.set_mask_enabled(i, on),
        Op::MaskProperties(i, on, a, b) => d.set_mask_properties(i, on, a, b),
        Op::Offset(i, x, y) => d.with_layer_offset(i, x, y),
        Op::Placement(i, x, y) => probe::placed(d, i, x, y),
        Op::MoveSet(set, x, y) => d.move_layers(&set, x, y),
        Op::Link(set) => d.link_layers(&set),
        Op::Unlink(set) => d.unlink_layers(&set),
        Op::Guide(GuideEdit::Add(o, v)) => d.add_guide(o, v),
        Op::Guide(GuideEdit::Move(i, v)) => d.move_guide(i, v),
        Op::Guide(GuideEdit::Remove(i)) => d.remove_guide(i),
        Op::Guide(GuideEdit::Clear) => d.clear_guides(),
        Op::Origin(x, y) => d.set_ruler_origin(x, y),
        Op::Samplers(list) => d.with_color_samplers(&list),
        Op::Light(angle, altitude) => d.set_global_light(GlobalLight { angle, altitude }),
        Op::Resolution(x, y) => return d.set_resolution(x, y),
    })
}

/// No guide has an id so high: the oracle's.
const DRAWN: u64 = 1 << 62;

fn replaced(d: &DrDocument, op: &Op) -> Answer {
    Ok(match op.clone() {
        Op::Name(i, name) => oracle::with_layer_name(d, i, &name),
        Op::Opacity(i, v) => oracle::with_layer_opacity(d, i, v),
        Op::Blend(i, mode) => oracle::with_layer_blend_mode(d, i, mode),
        Op::Visible(i, on) => oracle::with_layer_visible(d, i, on),
        Op::Clipped(i, on) => oracle::with_layer_clipped(d, i, on),
        Op::Open(i, on) => oracle::with_layer_open(d, i, on),
        Op::Locks(i, v) => oracle::with_layer_locks(d, i, v),
        Op::Label(i, v) => oracle::with_layer_label(d, i, v),
        Op::MaskEnabled(i, on) => oracle::set_mask_enabled(d, i, on),
        Op::MaskProperties(i, on, a, b) => oracle::set_mask_properties(d, i, on, a, b),
        Op::Offset(i, x, y) => oracle::with_layer_offset(d, i, x, y),
        Op::Placement(i, x, y) => oracle::with_layer_placement(d, i, x, y),
        Op::MoveSet(set, x, y) => oracle::move_layers(d, &set, x, y),
        Op::Link(set) => oracle::link_layers(d, &set),
        Op::Unlink(set) => oracle::unlink_layers(d, &set),
        Op::Guide(edit) => oracle::with_guides(d, edit, DRAWN),
        Op::Origin(x, y) => oracle::set_ruler_origin(d, x, y),
        Op::Samplers(list) => oracle::with_color_samplers(d, &list),
        Op::Light(angle, altitude) => oracle::set_global_light(d, GlobalLight { angle, altitude }),
        Op::Resolution(x, y) => return oracle::set_resolution(d, x, y),
    })
}

/// Makes what is new in both answers one: a new guide's id, and the planes a bake around a vector mask made.
fn aligned(d: &DrDocument, made: &DrDocument, of: &mut DrDocument, said: &str) {
    for i in 0..of.guides.len() {
        if of.guides[i].id == DRAWN {
            let id = made.guides[i].id;
            assert!(d.guides.iter().all(|guide| guide.id != id), "{said}");
            of.guides[i].id = id;
        }
    }
    for i in 0..of.layers.len() {
        let (new, old) = (&made.layers[i], &of.layers[i]);
        let (Some(a), Some(b)) = (&new.mask, &old.mask) else {
            continue;
        };
        if a.storage_identity() == b.storage_identity() || oracle::live_vector_mask(d, i).is_none()
        {
            continue;
        }
        assert!(
            a.dimensions() == b.dimensions() && a.same_bytes(b),
            "{said}"
        );
        assert!(new.mask_properties == old.mask_properties, "{said}");
        assert_eq!(made.vector_mask(i), of.vector_mask(i), "{said}");
    }
}

/// `op` by both on `d`; what differs is said, and what the live one made answered.
fn both(d: &DrDocument, op: &Op, said: &str) -> Option<DrDocument> {
    let (answer, expected) = (live(d, op), replaced(d, op));
    let said = format!("{said}: {op:?} of {} entries", d.layers.len());
    if let (Err(a), Err(b)) = (&answer, &expected) {
        assert_eq!(a, b, "{said}");
        return None;
    }
    let (made, of) = (answer.unwrap(), expected.unwrap());
    assert_eq!(made.is_some(), of.is_some(), "{said}");
    let (made, mut of) = (made?, of?);
    let around = match op {
        Op::MaskEnabled(i, _) | Op::MaskProperties(i, ..) => {
            oracle::live_vector_mask(d, *i).is_some()
        }
        _ => false,
    };
    aligned(d, &made, &mut of, &said);
    if around {
        // Two bakes are two planes, as the two records that name them: everything else is compared.
        assert_eq!(made.layers.len(), of.layers.len());
    } else {
        assert_eq!(of.p_differs(&made), None, "{said}");
    }
    getters(&made, &said);
    Some(made)
}

fn text(s: *mut c_char) -> Option<String> {
    if s.is_null() {
        return None;
    }
    let out = unsafe { CStr::from_ptr(s) }.to_str().unwrap().to_owned();
    unsafe { doctored_core::ffi::dr_string_free(s) };
    Some(out)
}

const LOCK_KINDS: [EditKind; 5] = [
    EditKind::Pixels,
    EditKind::Position,
    EditKind::Mask,
    EditKind::MaskApply,
    EditKind::Merge,
];

/// Each getter of `d`'s block alone, for every index and one past it, against the view's fields.
fn getters(d: &DrDocument, said: &str) {
    let only = d.p_through();
    let p: *const DrDocument = &only;
    let of = d;
    unsafe {
        assert_eq!(
            (dr_doc_width(p), dr_doc_height(p), dr_doc_layer_count(p)),
            (of.width, of.height, of.layers.len())
        );
        assert_eq!(dr_doc_channel_count(p), of.channels.len());
        assert_eq!(dr_doc_guide_count(p), of.guides.len());
        assert_eq!(dr_doc_color_sampler_count(p), of.color_samplers().len());
        let Resolution { x, y } = of.resolution;
        assert_eq!(dr_doc_resolution_x(p).to_bits(), x.to_bits());
        assert_eq!(dr_doc_resolution_y(p).to_bits(), y.to_bits());
        let light = of.global_light;
        assert_eq!(
            dr_doc_global_light_angle(p).to_bits(),
            light.angle.to_bits()
        );
        assert_eq!(
            dr_doc_global_light_altitude(p).to_bits(),
            light.altitude.to_bits()
        );
        let mut origin = [9.0f64; 2];
        assert!(dr_doc_ruler_origin(p, origin.as_mut_ptr()));
        let bits = |v: [f64; 2]| v.map(f64::to_bits);
        assert_eq!(bits(origin), bits(of.ruler_origin.into()));
        assert_eq!(dr_doc_icc_profile_len(p), of.profile.bytes().len());
        assert_eq!(text(dr_doc_profile_name(p)).unwrap(), of.profile.name());
        let linear = of.p_private()[3];
        assert_eq!(
            dr_doc_evaluation(p) != dr_doc_evaluation(std::ptr::null()),
            linear
        );
        let mark = probe::mark(of).filter(|(id, _)| of.layers.first().map(|l| l.id) == Some(*id));
        let role = mark.map_or(0, |(_, ordinary)| 1 + i32::from(ordinary));
        assert_eq!(dr_doc_background_role(p), role, "{said}");
        for (i, packet) in [&of.metadata.exif, &of.metadata.xmp, &of.metadata.iptc]
            .into_iter()
            .enumerate()
        {
            let len = packet.as_ref().map_or(0, |packet| packet.len());
            assert_eq!(dr_doc_metadata_len(p, i as i32), len);
            let mut held = vec![7u8; len];
            let read = dr_doc_metadata(p, i as i32, held.as_mut_ptr(), len);
            assert_eq!(read, packet.is_some());
            assert!(packet.as_ref().is_none_or(|packet| held == packet[..]));
        }
        assert_eq!(text(dr_doc_paths_json(p)), text(dr_doc_paths_json(d)));
        for i in 0..=of.guides.len() {
            let guide = of.guides.get(i);
            assert_eq!(dr_doc_guide_id(p, i), guide.map_or(0, |g| g.id));
            let side = guide.map_or(-1, |g| g.orientation as i32);
            assert_eq!(dr_doc_guide_orientation(p, i), side);
            let at = guide.map_or(-1.0, |g| g.position);
            assert_eq!(dr_doc_guide_position(p, i).to_bits(), at.to_bits());
        }
        for i in 0..=of.color_samplers().len() {
            let mut xys = [7u32; 3];
            let sampler = of.color_samplers().get(i);
            let there = dr_doc_color_sampler(p, i, xys.as_mut_ptr());
            assert_eq!(there, sampler.is_some());
            let expected = sampler.map_or([7; 3], |s| [s.x, s.y, s.sample_size.into()]);
            assert_eq!(xys, expected);
        }
        let spot = of.channels.iter().any(|c| c.spot.is_some());
        assert_eq!(only.has_spot_channel(), spot, "{said}");
        for i in 0..=of.channels.len() {
            let channel = of.channels.get(i);
            let ink = only.channel_spot(i).map(|ink| ink.lab());
            assert_eq!(
                ink,
                channel.and_then(|c| c.spot.as_ref()).map(|ink| ink.lab())
            );
            assert_eq!(dr_doc_channel_id(p, i), channel.map_or(0, |c| c.id));
            let name = channel.map(|c| c.name.replace('\0', " "));
            assert_eq!(text(dr_doc_channel_name(p, i)), name);
            let opacity = channel.map_or(0.0, |c| c.overlay_opacity);
            assert_eq!(
                dr_doc_channel_overlay_opacity(p, i).to_bits(),
                opacity.to_bits()
            );
            let shows = channel.is_some_and(|c| c.color_indicates_selected);
            assert_eq!(dr_doc_channel_color_indicates_selected(p, i), shows);
            let mut rgb = [9u8; 3];
            dr_doc_channel_overlay_color(p, i, rgb.as_mut_ptr());
            assert_eq!(rgb, channel.map_or([9; 3], |c| c.overlay_color));
        }
        for i in (0..=of.layers.len()).chain([usize::MAX]) {
            layer_getters(d, p, i, &format!("{said}: entry {i}"));
        }
        for id in [0, 1, u64::MAX]
            .into_iter()
            .chain(of.layers.iter().map(|l| l.id))
        {
            let found = of.layers.iter().position(|l| id != 0 && l.id == id);
            assert_eq!(only.layer_index_by_id(id), found, "{said}");
        }
    }
    // None of it made a view.
    assert!(cfg!(two_forms) || !only.p_forms().0, "{said}");
}

/// The getters of one entry.
unsafe fn layer_getters(d: &DrDocument, p: *const DrDocument, i: usize, said: &str) {
    let layer: Option<&Layer> = d.layers.get(i);
    let group = layer.is_some_and(|l| l.kind == LayerKind::Group);
    unsafe {
        let sent = |s: &str| s.replace('\0', " ");
        assert_eq!(text(dr_doc_layer_name(p, i)), layer.map(|l| sent(&l.name)));
        let meta = layer.and_then(|l| l.meta.as_deref());
        assert_eq!(text(dr_doc_layer_meta(p, i)), meta.map(sent), "{said}");
        let style = layer.and_then(|l| l.style.as_ref());
        assert_eq!(dr_doc_layer_has_style(p, i), style.is_some());
        assert_eq!(text(dr_doc_layer_style(p, i)), style.map(|s| s.to_json()));
        let opacity = layer.map_or(0.0, |l| l.opacity);
        assert_eq!(dr_doc_layer_opacity(p, i).to_bits(), opacity.to_bits());
        let blend = layer.map_or(0, |l| l.blend.to_c());
        assert_eq!(dr_doc_layer_blend_mode(p, i), blend);
        assert_eq!(dr_doc_layer_visible(p, i), layer.is_some_and(|l| l.visible));
        assert_eq!(dr_doc_layer_clipped(p, i), layer.is_some_and(|l| l.clipped));
        assert_eq!(dr_doc_layer_open(p, i), layer.is_some_and(|l| l.open));
        assert_eq!(dr_doc_layer_is_group(p, i), group);
        assert_eq!(
            dr_doc_layer_depth(p, i),
            layer.map_or(0, |l| u32::from(l.depth))
        );
        assert_eq!(dr_doc_layer_locks(p, i), layer.map_or(0, |l| l.locks));
        assert_eq!(dr_doc_layer_link(p, i), layer.map_or(0, |l| l.link));
        assert_eq!(
            dr_doc_layer_label(p, i),
            layer.map_or(0, |l| u32::from(l.label))
        );
        assert_eq!(dr_doc_layer_id(p, i), layer.map_or(0, |l| l.id));
        let (rx, ry) = layer.map_or((0, 0), |l| l.reference);
        assert_eq!(dr_doc_layer_reference_x(p, i), rx);
        assert_eq!(dr_doc_layer_reference_y(p, i), ry);
        let raster = layer.filter(|_| !group);
        let pixels = raster.map_or(0, |l| l.pixels.storage_identity());
        assert_eq!(dr_doc_layer_storage_identity(p, i), pixels);
        let mask = layer.and_then(|l| l.mask.as_ref());
        let plane = mask.filter(|_| !group).map_or(0, |m| m.storage_identity());
        assert_eq!(dr_doc_layer_mask_storage_identity(p, i), plane);
        assert_eq!(dr_doc_layer_has_mask(p, i), mask.is_some());
        let enabled = mask.is_some() && layer.is_some_and(|l| l.mask_enabled);
        assert_eq!(dr_doc_layer_mask_enabled(p, i), enabled);
        let said_of_mask = layer.zip(mask).map(|(l, m)| {
            let of = &l.mask_properties;
            serde_json::json!({"linked":of.linked,"density":of.density,"feather":of.feather,"outside_coverage":of.outside_coverage,
                "offset_x":of.offset.0,"offset_y":of.offset.1,"width":m.width(),"height":m.height()})
            .to_string()
        });
        assert_eq!(
            text(dr_doc_layer_mask_properties(p, i)),
            said_of_mask,
            "{said}"
        );
        let source = layer.and_then(|l| oracle::effective_source(l, &d.profile));
        assert_eq!((*p).has_retained_source(i), source.is_some(), "{said}");
        let told = (*p)
            .source_info(i)
            .ok()
            .map(|info| info["source_id"].clone());
        let id =
            layer.map(|_| source.map_or(serde_json::Value::Null, |s| s.asset.id.clone().into()));
        assert_eq!(told, id, "{said}");
        let warp = layer.and_then(|l| oracle::effective_warp(l, &d.profile));
        let told = (*p).warp_info(i).ok().map(|info| info["field"].is_null());
        assert_eq!(told, layer.map(|_| warp.is_none()), "{said}");
        // Of a small mask, the picture `mask_image` makes of the view.
        let seen = (*p)
            .layer_mask_thumbnail(i, 0)
            .map(|image| image.into_raw());
        assert_eq!(
            seen,
            d.mask_image(i).map(|image| image.into_raw()),
            "{said}"
        );
        let rect = oracle::layer_pixel_rect(d, i).unwrap_or_default();
        let told = (
            dr_doc_layer_offset_x(p, i),
            dr_doc_layer_offset_y(p, i),
            dr_doc_layer_width(p, i),
            dr_doc_layer_height(p, i),
        );
        assert_eq!(told, rect, "{said}");
        let (mut start, mut end) = (77, 77);
        let there = dr_doc_layer_subtree(p, i, &mut start, &mut end);
        assert_eq!(there, layer.is_some());
        if there {
            let range = crate::document_stack_oracle::subtree(&d.layers, i);
            assert_eq!(start..end, range, "{said}");
        }
        for (k, kind) in LOCK_KINDS.into_iter().enumerate() {
            let blocked = oracle::lock_block(d, i, kind);
            assert_eq!(dr_doc_lock_block(p, i, k as i32), blocked, "{said} {k}");
        }
        for locks in [0, 1, 2, 3, 4, 7, 8, 12, u32::MAX] {
            let mut owner = 99;
            let found = dr_doc_lock_owner(p, i, locks, &mut owner);
            let expected = oracle::lock_owner(d, i, locks);
            assert_eq!(found.then_some(owner), expected, "{said} {locks}");
        }
    }
}

fn odd32(r: &mut Draw) -> f32 {
    let bits = (
        r.n() as u32,
        [0.0, -0.0, 1.0, 0.5, -1.0, 1.0 + f32::EPSILON][r.to(6) as usize],
    );
    match r.to(8) {
        0 => f32::from_bits(bits.0),
        1 => f32::NAN,
        2 => [f32::INFINITY, f32::NEG_INFINITY][r.to(2) as usize],
        3 | 4 => bits.1,
        5 => r.r(-10.0, 1010.0) as f32,
        _ => r.r(0.0, 1.0) as f32,
    }
}

fn odd64(r: &mut Draw, most: f64) -> f64 {
    match r.to(10) {
        0 => f64::from_bits(r.n()),
        1 => [f64::NAN, f64::INFINITY, f64::NEG_INFINITY][r.to(3) as usize],
        2 => [0.0, -0.0, -0.00004, -0.00005, 1e-300][r.to(5) as usize],
        3 => most + [0.0, 0.00004, 0.00005, 0.0001, 1.0][r.to(5) as usize],
        4 | 5 => r.r(0.0, most).round(),
        _ => r.r(-0.5, most + 0.5),
    }
}

fn far(r: &mut Draw) -> i32 {
    match r.to(6) {
        0 => [i32::MIN, i32::MAX, i32::MIN + 1, i32::MAX - 1][r.to(4) as usize],
        1 => r.n() as i32,
        2 => 0,
        _ => r.to(41) as i32 - 20,
    }
}

/// An edit at odd values, most of them possible.
fn any(r: &mut Draw, d: &DrDocument) -> Op {
    let n = d.layers.len();
    let at = |r: &mut Draw| {
        let past = [0, 1, 1 << 40][(r.to(40) as usize).saturating_sub(37)];
        r.to(n as u64 + past) as usize
    };
    let set = |r: &mut Draw| -> Vec<usize> {
        let count = [0, 1, 2, 2, 3, 4, 7, 12][r.to(8) as usize];
        let past = u64::from(r.p(3));
        (0..count).map(|_| r.to(n as u64 + past) as usize).collect()
    };
    let (w, h) = (f64::from(d.width), f64::from(d.height));
    let i = at(r);
    let of = d.layers.get(i);
    match r.to(26) {
        0 => {
            let long = "n".repeat(70_000);
            let names = ["", "Sky", "Layer 1", "\0", "a\0b", "Ét\u{1F58C}", &long];
            let own = of.map_or("", |l| &l.name);
            let pick = r.to(8) as usize;
            Op::Name(i, names.get(pick).copied().unwrap_or(own).into())
        }
        1 => Op::Opacity(
            i,
            if r.p(20) {
                of.map_or(1.0, |l| l.opacity)
            } else {
                odd32(r)
            },
        ),
        2 | 3 => {
            let mode = BlendMode::from_c(r.to(28) as i32).unwrap();
            Op::Blend(
                i,
                if r.p(15) {
                    of.map_or(mode, |l| l.blend)
                } else {
                    mode
                },
            )
        }
        4 => Op::Visible(i, r.p(50)),
        5 => Op::Clipped(i, r.p(50)),
        6 => Op::Open(i, r.p(50)),
        7 | 8 => {
            let locks = [0, 1, 2, 3, 4, 5, 7, 8, 15, u32::MAX][r.to(10) as usize];
            // Most stay free, so that what a lock stops can be seen not to be stopped.
            Op::Locks(i, if r.p(60) { 0 } else { locks })
        }
        9 => Op::Label(i, [0, 1, 6, 7, 8, 255][r.to(6) as usize]),
        10 => Op::MaskEnabled(i, r.p(50)),
        11 | 12 => {
            let own = of.map(|l| &l.mask_properties);
            let (linked, a, b) = own.map_or((true, 1.0, 0.0), |p| (p.linked, p.density, p.feather));
            let keep = r.p(20);
            let feather = [0.0, 0.5, 3.0, 1000.0, 1000.1, -0.0, f32::NAN][r.to(7) as usize];
            let density = if keep { a } else { odd32(r) };
            Op::MaskProperties(i, linked ^ r.p(40), density, if keep { b } else { feather })
        }
        13 | 14 => {
            let (x, y) = of.map_or((0, 0), |l| l.offset);
            let (x, y) = if r.p(15) { (x, y) } else { (far(r), far(r)) };
            Op::Offset(i, x, y)
        }
        15 => Op::Placement(i, far(r), far(r)),
        16 | 17 => Op::MoveSet(set(r), far(r), far(r)),
        18 => Op::Link(set(r)),
        19 => Op::Unlink(set(r)),
        20 | 21 => {
            let k = r.to(d.guides.len() as u64 + 1) as usize;
            let side = [GuideOrientation::Horizontal, GuideOrientation::Vertical][r.to(2) as usize];
            let near = d.guides.get(k).map(|g| g.position);
            let place = |r: &mut Draw| match near {
                Some(v) if r.p(20) => v,
                _ => odd64(r, w.max(h)),
            };
            Op::Guide(match r.to(8) {
                0..=3 => GuideEdit::Add(side, place(r)),
                4 | 5 => GuideEdit::Move(k, place(r)),
                6 => GuideEdit::Remove(k),
                _ => GuideEdit::Clear,
            })
        }
        22 => {
            let own = d.ruler_origin;
            let own = r.p(15).then_some(own);
            let (x, y) = own.unwrap_or_else(|| (odd64(r, w), odd64(r, h)));
            Op::Origin(x, y)
        }
        23 => {
            if r.p(15) {
                return Op::Samplers(d.color_samplers().to_vec());
            }
            let count = [0, 1, 3, 10, 11][r.to(5) as usize];
            let sampler = |r: &mut Draw| ColorSampler {
                x: r.to(u64::from(d.width) + 1).min(r.to(1 << 20)) as u32,
                y: r.to(u64::from(d.height) + 1).min(r.to(1 << 20)) as u32,
                sample_size: [1, 3, 5, 1, 3, 5, 1, 3, 5, 1, 3, 5, 2, 0, 255][r.to(15) as usize],
            };
            Op::Samplers((0..count).map(|_| sampler(r)).collect())
        }
        24 => {
            let GlobalLight { angle, altitude } = d.global_light;
            let pick = [
                (angle, altitude),
                (30.00001, 45.0),
                (-180.0, 90.0),
                (540.0, -3.0),
            ];
            let (a, b) = pick
                .get(r.to(6) as usize)
                .copied()
                .unwrap_or((odd32(r), odd32(r)));
            Op::Light(a, b)
        }
        _ => {
            let Resolution { x, y } = d.resolution;
            let pick = [(x, y), (72.0, 72.0), (300.00001, 0.5), (1e9, 30_000.0)];
            let (a, b) = pick
                .get(r.to(6) as usize)
                .copied()
                .unwrap_or((odd32(r), odd32(r)));
            Op::Resolution(a, b)
        }
    }
}

type Seen = [[usize; 2]; KINDS];

fn in_four(work: impl Fn(u64, &mut Seen) + Sync) -> Seen {
    let mut all = [[0; 2]; KINDS];
    std::thread::scope(|scope| {
        let start = |t: u64| {
            let work = &work;
            scope.spawn(move || {
                let mut seen = [[0; 2]; KINDS];
                work(t, &mut seen);
                seen
            })
        };
        let started: Vec<_> = (0..4).map(start).collect();
        for thread in started {
            for (sum, seen) in all.iter_mut().zip(thread.join().unwrap()) {
                (sum[0], sum[1]) = (sum[0] + seen[0], sum[1] + seen[1]);
            }
        }
    });
    println!("refused and made: {all:?}");
    all
}

/// `d` written, or only its block, or both.
fn in_a_form(d: &DrDocument, which: u64) -> DrDocument {
    match which % 3 {
        0 => DrDocument::clone(d),
        1 => d.p_through(),
        _ => {
            let through = d.p_through();
            assert_eq!(through.layers.len(), d.layers.len());
            through
        }
    }
}

/// Every value there is of the small ones, at every index.
fn every(d: &DrDocument, run: &mut impl FnMut(Op)) {
    let n = d.layers.len();
    for i in (0..n + 2).chain([usize::MAX]) {
        for mode in (0..40).filter_map(BlendMode::from_c) {
            run(Op::Blend(i, mode));
        }
        for on in [false, true] {
            run(Op::Visible(i, on));
            run(Op::Clipped(i, on));
            run(Op::Open(i, on));
            run(Op::MaskEnabled(i, on));
            for density in [0.0, -0.0, 0.25, 1.0, 1.0 + f32::EPSILON, -1e-9, f32::NAN] {
                for feather in [0.0, 2.5, 1000.0, 1000.1, f32::INFINITY, f32::NAN] {
                    run(Op::MaskProperties(i, on, density, feather));
                }
            }
        }
        (0..10).for_each(|v| run(Op::Locks(i, v)));
        (0..=u8::MAX).step_by(3).for_each(|v| run(Op::Label(i, v)));
        for opacity in [0.0, -0.0, 0.5, 1.0, 2.0, -1.0, f32::NAN, f32::INFINITY] {
            run(Op::Opacity(i, opacity));
        }
        let own = d.layers.get(i).map_or((1, 1), |l| l.offset);
        for (x, y) in [
            own,
            (own.0, i32::MAX),
            (i32::MIN, own.1),
            (i32::MAX, i32::MIN),
            (3, -4),
        ] {
            run(Op::Offset(i, x, y));
            run(Op::Placement(i, x, y));
            run(Op::MoveSet(vec![i], x, y));
        }
        run(Op::Unlink(vec![i]));
        for j in 0..n + 1 {
            run(Op::Link(vec![j, i]));
            run(Op::MoveSet(vec![i, j], 1, 0));
        }
    }
    run(Op::Link((0..n).collect()));
    run(Op::Unlink((0..n).rev().collect()));
    run(Op::MoveSet((0..n).collect(), i32::MAX, 1));
    let (w, h) = (f64::from(d.width), f64::from(d.height));
    let places = [
        0.0,
        -0.0,
        w,
        h,
        w + 0.00004,
        h + 0.00005,
        -0.00004,
        1.23456,
        f64::NAN,
    ];
    for v in places
        .into_iter()
        .chain(d.guides.iter().map(|g| g.position))
    {
        run(Op::Guide(GuideEdit::Add(GuideOrientation::Horizontal, v)));
        run(Op::Guide(GuideEdit::Add(GuideOrientation::Vertical, v)));
        (0..=d.guides.len()).for_each(|i| run(Op::Guide(GuideEdit::Move(i, v))));
        places.iter().for_each(|&y| run(Op::Origin(v, y)));
    }
    (0..=d.guides.len()).for_each(|i| run(Op::Guide(GuideEdit::Remove(i))));
    run(Op::Guide(GuideEdit::Clear));
}

#[test]
fn every_edit_at_every_index_of_full_documents() {
    let seen = in_four(|t, seen| {
        for seed in (t..120).step_by(4) {
            let d = full_document(seed + 210_000, ALL);
            let mut k = seed;
            every(&d, &mut |op| {
                k += 1;
                let on = in_a_form(&d, k);
                let made = both(&on, &op, &format!("seed {seed}")).is_some();
                seen[op.kind()][usize::from(made)] += 1;
            });
            getters(&d, "as made");
        }
    });
    let asked = (2..KINDS).filter(|k| ![17, 18, 19].contains(k));
    for k in asked {
        assert!(seen[k][1] > 50 && seen[k][0] > 50, "{k}: {seen:?}");
    }
}

#[test]
fn long_sequences_of_odd_values_with_undo() {
    let seen = in_four(|t, seen| {
        for seed in (t..160).step_by(4) {
            let mut r = Draw(seed * 977 + 5);
            // Room to spare in every list and in names, which no edit but the guides' own passes on; and an entry no id names.
            let mut first = DrDocument::clone(&full_document(seed + 220_000, ALL));
            first.layers.reserve_exact(5);
            first.guides.reserve_exact(7);
            first.channels.reserve_exact(2);
            first.layers[0].name.reserve_exact(33);
            first.layers[0].id *= seed % 2;
            let mut states = vec![first];
            let mut at = 0usize;
            for step in 0..120 {
                match r.to(9) {
                    0 => at = at.saturating_sub(1 + r.to(3) as usize),
                    1 => at = (at + 1).min(states.len() - 1),
                    _ => {
                        let op = any(&mut r, &states[at]);
                        let made = both(&states[at], &op, &format!("{seed}.{step}"));
                        seen[op.kind()][usize::from(made.is_some())] += 1;
                        if let Some(made) = made {
                            states.truncate(at + 1);
                            states.push(made);
                            at += 1;
                        }
                    }
                }
            }
        }
    });
    assert!(seen.iter().all(|[a, b]| *a > 10 && *b > 50), "{seen:?}");
}

/// Where the depths make no forest the edits of a set answer nothing, and the rest what they did.
#[test]
fn edits_of_any_depths() {
    let mut r = Draw(21);
    let mut seen: Seen = [[0; 2]; KINDS];
    for seed in 0..300 {
        let mut d = DrDocument::clone(&full_document(seed + 290_000, ALL));
        for layer in &mut d.layers {
            layer.depth = [0, 0, 1, 2, 10, 11][r.to(6) as usize];
            layer.locks = 0;
        }
        let n = d.layers.len();
        for i in 0..n {
            let j = r.to(n as u64) as usize;
            for op in [
                Op::MoveSet(vec![i, j], 3, 1),
                Op::Link(vec![i, j]),
                Op::Unlink(vec![i, j]),
                Op::Offset(i, 5, 6),
                any(&mut r, &d),
            ] {
                let made = both(&d, &op, &format!("any depths {seed}"));
                seen[op.kind()][usize::from(made.is_some())] += 1;
            }
        }
    }
    assert!(seen[12][0] > 300 && seen[13][0] > 300, "{seen:?}");
}

/// A mask whose coverage outside it is neither end may have no new properties, and may still be turned off.
#[test]
fn a_mask_with_an_odd_outside() {
    let mut seen = [0; 2];
    for seed in 0..60 {
        let mut d = DrDocument::clone(&full_document(seed + 280_000, ALL));
        for layer in &mut d.layers {
            layer.mask_properties.outside_coverage = 7;
        }
        for i in 0..d.layers.len() {
            let made = both(&d, &Op::MaskProperties(i, true, 0.75, 1.5), "odd outside");
            seen[usize::from(made.is_some())] += 1;
            both(&d, &Op::MaskEnabled(i, false), "odd outside");
        }
    }
    assert!(seen[0] > 50, "{seen:?}");
}

/// A stack of `n` of a full document's layers, deep or flat.
fn tall(r: &mut Draw, n: usize) -> DrDocument {
    let pool: Vec<_> = (0..12)
        .map(|seed| full_document(seed + 230_000, ALL))
        .collect();
    let mut d = DrDocument::clone(&pool[0]);
    d.layers.clear();
    let mut above = (0u16, false);
    for i in 0..n {
        let of = &pool[r.to(12) as usize].layers;
        let mut layer = of[r.to(of.len() as u64) as usize].clone();
        (layer.retained_source, layer.warp, layer.generated) = (None, None, None);
        layer.id = 5_000_000 + i as u64;
        let depth = match above {
            (depth, true) if depth < 10 && r.p(80) => depth + 1,
            (depth, _) => depth - r.to(u64::from(depth) + 1).min(2) as u16,
        };
        (layer.depth, layer.locks) = (if i == 0 { 0 } else { depth }, u32::from(r.p(2)) * 7);
        layer.kind = if r.p(20) {
            LayerKind::Group
        } else {
            LayerKind::Raster
        };
        layer.link = if r.p(10) { 1 + r.to(9) as u32 } else { 0 };
        above = (layer.depth, layer.kind == LayerKind::Group);
        d.layers.push(layer);
    }
    d.layers.reverse();
    d
}

#[test]
fn a_stack_at_the_cap() {
    let most = AtomicUsize::new(0);
    in_four(|t, seen| {
        let mut r = Draw(t + 91);
        let n = [300, 1000, 1024, 1030][t as usize];
        let mut d = tall(&mut r, n);
        most.fetch_max(n, Ordering::Relaxed);
        for step in 0..60 {
            let op = any(&mut r, &d);
            let made = both(&d, &op, &format!("{n}.{step}"));
            seen[op.kind()][usize::from(made.is_some())] += 1;
            d = made.unwrap_or(d);
        }
    });
    assert_eq!(most.into_inner(), 1030);
}

/// Six threads work on from one document that has a block and no view.
#[test]
fn threads_share_one_document_of_edits() {
    for seed in 0..12 {
        let full = full_document(seed + 240_000, ALL);
        let written = DrDocument::clone(&full);
        let shared = written.p_through();
        std::thread::scope(|scope| {
            for t in 0..6 {
                let shared = &shared;
                scope.spawn(move || {
                    let mut r = Draw(seed * 64 + t + 3);
                    let mut d = None;
                    for step in 0..40 {
                        let on = d.as_ref().unwrap_or(shared);
                        let op = any(&mut r, on);
                        d = both(on, &op, &format!("{seed}.{t}.{step}")).or(d);
                    }
                });
            }
        });
        assert_eq!(written.p_differs(&shared), None, "{seed}");
    }
}

/// A guide list at its cap, and the room of one that grew; the same edits of a typed document's list, which are the same body.
#[test]
fn guides_at_their_cap_and_at_both_depths() {
    let d = full_document(250_001, ALL);
    let mut byte = DrDocument::clone(&d)
        .clear_guides()
        .unwrap_or(DrDocument::clone(&d));
    let blank = vec![[0u16; 4]; (byte.width * byte.height) as usize];
    let image =
        PrecisionImage::from_rgba16(byte.width, byte.height, blank, IccProfile::srgb(), None);
    let mut typed =
        PrecisionDocument::from_image(image.unwrap(), Metadata::default(), Resolution::default())
            .unwrap();
    let mut r = Draw(12);
    let size = (byte.width, byte.height);
    let positions = |r: &mut Draw| odd64(r, f64::from(size.0.max(size.1)));
    for step in 0..6000 {
        let n = byte.guides.len() as u64;
        let side = [GuideOrientation::Horizontal, GuideOrientation::Vertical][r.to(2) as usize];
        let edit = match r.to(40) {
            0 => GuideEdit::Remove(r.to(n + 1) as usize),
            1..=3 => GuideEdit::Move(r.to(n + 1) as usize, positions(&mut r)),
            4 if step == 5000 => GuideEdit::Clear,
            _ => GuideEdit::Add(side, positions(&mut r)),
        };
        let expected = oracle::edited(typed.guides(), edit, DRAWN, size);
        let made = match edit {
            GuideEdit::Add(side, v) => typed.add_guide(side, v),
            GuideEdit::Move(i, v) => typed.move_guide(i, v),
            GuideEdit::Remove(i) => typed.remove_guide(i),
            GuideEdit::Clear => typed.clear_guides(),
        };
        assert_eq!(made.is_some(), expected.is_some(), "{step}: {edit:?}");
        if let (Some(made), Some(mut expected)) = (made, expected) {
            for (guide, of) in made.guides().iter().zip(&mut expected) {
                if of.id == DRAWN {
                    of.id = guide.id;
                }
            }
            assert_eq!(made.guides(), expected, "{step}: {edit:?}");
            typed = made;
        }
        byte = both(&byte, &Op::Guide(edit), "cap").unwrap_or(byte);
    }
    assert_eq!(byte.guides.len(), 1024);
    for (x, y) in [
        (0.0, 0.0),
        (1.00004, 2.0),
        (f64::NAN, 1.0),
        (1e9, 1.0),
        (-0.0, 0.0),
    ] {
        let made = typed.set_ruler_origin(x, y).map(|d| d.ruler_origin());
        assert_eq!(made, oracle::origin_set(typed.ruler_origin(), x, y, size));
    }
}

/// The rules both depths ask of a list of links, and the translate a paste asks of an entry.
#[test]
fn links_and_translates_as_rust_asks_them() {
    let mut r = Draw(3);
    for k in 0..4000 {
        let n = r.to(30) as usize;
        let id = |r: &mut Draw| match r.to(6) {
            0 | 1 => 0,
            2 => [u32::MAX, u32::MAX - 1][r.to(2) as usize],
            _ => r.to(8) as u32,
        };
        let links: Vec<u32> = (0..n).map(|_| id(&mut r)).collect();
        let next = doctored_core::doc_group_query::next_link_id(&links);
        assert_eq!(next, oracle::next_link_id(&links), "{k}");
        let (mut live, mut of) = (links.clone(), links);
        probe::prune_lone_links(&mut live);
        oracle::prune_lone_links(&mut of);
        assert_eq!(live, of, "{k}");
    }
    for seed in 0..60 {
        let d = full_document(seed + 260_000, ALL);
        for _ in 0..200 {
            let i = r.to(d.layers.len() as u64 + 1) as usize;
            let (dx, dy) = (far(&mut r), far(&mut r));
            let (mut live, mut of) = (DrDocument::clone(&d), DrDocument::clone(&d));
            let moved = probe::translate_entry(&mut live.layers, i, dx, dy);
            assert_eq!(moved, oracle::translate_entry(&mut of.layers, i, dx, dy));
            assert_eq!(of.p_differs(&live), None, "{seed} {i} {dx} {dy}");
        }
    }
}

/// What align and distribute settle, one delta for each root, is applied so that every entry moves once; and the set each may move.
#[test]
fn each_entry_moves_once_by_the_last_root_that_reaches_it() {
    let mut r = Draw(8);
    let (mut moved, mut movable) = (0, [0; 2]);
    for seed in 0..300 {
        let d = full_document(seed + 270_000, ALL);
        let mut d = DrDocument::clone(&d);
        for layer in &mut d.layers {
            layer.locks &= if r.p(80) { 0 } else { 7 };
            if r.p(40) {
                layer.link = r.to(4) as u32;
            }
        }
        let n = d.layers.len() as u64;
        for k in 0..20 {
            let on = in_a_form(&d, k);
            let set: Vec<usize> = (0..r.to(5))
                .map(|_| r.to(n + u64::from(k == 7)) as usize)
                .collect();
            let may = probe::movable_set(&on, &set);
            assert_eq!(may, oracle::movable_set(&d, &set), "{seed} {set:?}");
            movable[usize::from(may.is_some())] += 1;
            let by = |r: &mut Draw| (far(r), far(r));
            let inside = set.iter().filter(|&&i| i < d.layers.len());
            let deltas: Vec<_> = inside
                .map(|&i| {
                    let (dx, dy) = by(&mut r);
                    (i, dx, dy)
                })
                .collect();
            let made = probe::moved_once(&on, &deltas);
            let of = oracle::moved_once(&d, &deltas);
            assert_eq!(made.is_some(), of.is_some(), "{seed} {deltas:?}");
            if let (Some(made), Some(of)) = (made, of) {
                assert_eq!(of.p_differs(&made), None, "{seed} {deltas:?}");
                moved += 1;
            }
        }
    }
    println!("{moved} moved, {movable:?} sets");
    assert!(moved > 2000 && movable.iter().all(|&n| n > 500));
}
