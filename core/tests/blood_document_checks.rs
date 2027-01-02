//! Phase 5-4b: what runs after every edit of a byte document (`blood/document_checks.blood`) and the rules of its bindings (`doc_bindings.blood`)
//! against the Rust they replaced: documents whose sources, warps, variations and vector masks an edit makes stale, and documents at the native
//! file's caps, from both sides.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use doctored_core::blood::probe_setters as probe;
use doctored_core::doc::{BlendMode, DrDocument, GrayRaster, Layer, LayerKind, LayerRaster};
use doctored_core::doc_channel::Channel;
use doctored_core::ffi_vector_mask::dr_doc_set_vector_mask_properties;
use doctored_core::icc::IccProfile;
use doctored_core::pixels::{GrayImage, Luma, Rgba, RgbaImage};
use doctored_core::retained_source::{RetainedSource8, SourcePixels};
use doctored_core::source_transform::SourceTransform;
use doctored_core::warp::WarpBinding8;

use crate::document_setters_oracle as oracle;
use crate::full_stacks::full_document;
use crate::random_stacks::{Draw, ADJUSTMENTS, GROUPS, KNOCKOUTS, LINEAR, MASKS, STYLES};

const ALL: u32 = MASKS | ADJUSTMENTS | STYLES | GROUPS | LINEAR | KNOCKOUTS;

/// What the decoder of a layer's pixels may allocate (`PictureLimits`).
const DECODER: u64 = 512 * 1024 * 1024;

fn numbers(t: SourceTransform) -> (usize, Vec<u64>) {
    match t {
        SourceTransform::Affine(m) => (6, m.iter().map(|v| v.to_bits()).collect()),
        SourceTransform::Projective(m) => (9, m.iter().map(|v| v.to_bits()).collect()),
    }
}

fn source_told(source: &Option<RetainedSource8>) -> Option<String> {
    let s = source.as_ref()?;
    let (asset, link) = (Arc::as_ptr(&s.asset), s.link.as_ref().map(Arc::as_ptr));
    let (rendered, profile) = (
        s.rendered.storage_identity(),
        Arc::as_ptr(&s.rendered_profile),
    );
    let (map, at) = (numbers(s.transform), s.rendered_offset);
    Some(format!(
        "{asset:?} {link:?} {rendered} {profile:?} {map:?} {at:?}"
    ))
}

fn warp_told(warp: &Option<WarpBinding8>) -> Option<String> {
    let w = warp.as_ref()?;
    let of = (Arc::as_ptr(&w.field), Arc::as_ptr(&w.profile));
    let at = (w.rendered_offset, w.rendered_mask_offset, w.mask_outside);
    Some(format!("{of:?} {at:?} {}", w.linked_mask))
}

/// Each layer's bindings after the check, by both; whether any changed.
fn settle(d: &DrDocument, said: &str) -> bool {
    let mut of = DrDocument::clone(d);
    // A clone has no room to spare, and the check keeps what there is.
    of.layers = Vec::with_capacity(d.layers.capacity());
    of.layers.extend(d.layers.iter().cloned());
    for (layer, from) in of.layers.iter_mut().zip(&d.layers) {
        layer.name = String::with_capacity(from.name.capacity());
        layer.name.push_str(&from.name);
    }
    oracle::detach_invalid_sources(&mut of);
    let (mut changed, n) = (false, d.layers.len());
    for form in 0..2 {
        let on = if form == 0 {
            let mut same = d.p_through();
            // Written, with the same rooms: its own two forms told once more.
            let _: &mut Vec<Layer> = &mut same.layers;
            same
        } else {
            d.p_through()
        };
        let anew = probe::settles(&on);
        let made = probe::settled(on);
        assert_eq!(made.layers.len(), n);
        changed = false;
        for (i, (a, b)) in made.layers.iter().zip(&of.layers).enumerate() {
            let said = format!("{said}: entry {i}, {form}");
            assert_eq!(
                source_told(&a.retained_source),
                source_told(&b.retained_source),
                "{said}"
            );
            assert_eq!(warp_told(&a.warp), warp_told(&b.warp), "{said}");
            let table = |l: &Layer| l.generated.as_ref().map(|g| Arc::as_ptr(&g.table));
            assert_eq!(table(a), table(b), "{said}");
            let was = &d.layers[i];
            changed |= source_told(&was.retained_source) != source_told(&b.retained_source)
                || was.warp.is_some() != b.warp.is_some()
                || was.generated.is_some() != b.generated.is_some();
        }
        // It makes another document only where something is another.
        assert_eq!(anew, changed, "{said}");
        assert_eq!(of.p_differs(&made), None, "{said}");
    }
    changed
}

/// A change that may make a binding stale, written into the document as a Rust operation does.
fn spoil(r: &mut Draw, d: &mut DrDocument) -> usize {
    let i = r.to(d.layers.len() as u64) as usize;
    let kind = r.to(17) as usize;
    let far = |r: &mut Draw| match r.to(5) {
        0 => [i32::MIN, i32::MAX][r.to(2) as usize],
        _ => r.to(21) as i32 - 10,
    };
    let other = d.layers[r.to(d.layers.len() as u64) as usize].clone();
    if kind == 15 || kind == 16 {
        let bytes = d.profile.bytes().to_vec();
        d.profile = match kind {
            // The same bytes in another object, and another profile's.
            15 => Arc::new(IccProfile::parse(&bytes).unwrap()),
            _ => IccProfile::display_p3(),
        };
        return kind;
    }
    let l = &mut d.layers[i];
    match kind {
        0..=2 => l.offset = (far(r), far(r)),
        3 => l.pixels = LayerRaster::new(l.pixels.to_contiguous().unwrap()),
        4 => l.meta = Some(Arc::from(r#"{"type":"text"}"#)),
        5 => l.meta = None,
        6 => l.mask_properties.offset = (far(r), far(r)),
        7 => l.mask_properties.linked ^= true,
        8 => l.mask_properties.outside_coverage ^= 255,
        9 => l.mask = None,
        10 => l.mask = other.mask,
        11 => l.kind = LayerKind::Group,
        12 => l.retained_source = other.retained_source,
        13 => l.pixels = other.pixels,
        _ => (l.warp, l.generated) = (other.warp, other.generated),
    }
    kind
}

/// Documents whose layers are bound, as they are and after each thing that makes a binding stale, and both again.
#[test]
fn stale_bindings_are_dropped_and_sources_follow_their_layers() {
    let counts: [AtomicUsize; 17] = Default::default();
    let bound: [AtomicUsize; 4] = Default::default();
    std::thread::scope(|scope| {
        for t in 0..4u64 {
            let (counts, bound) = (&counts, &bound);
            scope.spawn(move || {
                for seed in (t..600).step_by(4) {
                    let full = full_document(seed + 310_000, ALL);
                    let mut r = Draw(seed + 17);
                    let has = |l: &Layer| {
                        [
                            l.retained_source.is_some(),
                            l.warp.is_some(),
                            l.generated.is_some(),
                        ]
                    };
                    for of in full.layers.iter().map(has) {
                        (0..3).for_each(|k| {
                            bound[k].fetch_add(usize::from(of[k]), Ordering::Relaxed);
                        });
                    }
                    settle(&full, &format!("seed {seed}"));
                    for step in 0..24 {
                        let mut d = DrDocument::clone(&full);
                        if r.p(30) {
                            d.layers.reserve_exact(3);
                            d.layers[0].name.reserve_exact(40);
                        }
                        let kind = spoil(&mut r, &mut d);
                        if r.p(40) {
                            spoil(&mut r, &mut d);
                        }
                        let changed = settle(&d, &format!("seed {seed}.{step}: {kind}"));
                        counts[kind].fetch_add(usize::from(changed), Ordering::Relaxed);
                        bound[3].fetch_add(1, Ordering::Relaxed);
                        rules(&d, &format!("seed {seed}.{step}: {kind}"));
                        fit(&full, &d, "spoilt");
                        fit(&d, &full, "spoilt, back");
                    }
                }
            });
        }
    });
    println!("changed by kind {counts:?}; sources, warps, variations and documents {bound:?}");
    assert!(counts.iter().all(|n| n.load(Ordering::Relaxed) > 10));
    assert!(bound.iter().all(|n| n.load(Ordering::Relaxed) > 30));
}

/// A layer that holds both a source and a warp of its pixels: the source that is live ends the warp, and one that is not leaves it.
#[test]
fn a_live_source_ends_a_warp() {
    let held = |seed: u64| {
        let d = full_document(seed + 360_000, ALL);
        d.layers.iter().find_map(|l| l.retained_source.clone())
    };
    let source = (0..).find_map(held).unwrap();
    let mut seen = 0;
    for seed in 0..1200 {
        let mut d = DrDocument::clone(&full_document(seed + 370_000, ALL));
        let bent = |l: &Layer| {
            let warp = l.warp.as_ref().filter(|w| w.rendered_pixels.is_some());
            warp.is_some() && oracle::effective_warp(l, &d.profile).is_some()
        };
        let Some(i) = d.layers.iter().position(bent) else {
            continue;
        };
        for live in [true, false] {
            let layer = &d.layers[i];
            let own = RetainedSource8 {
                rendered: if live {
                    layer.pixels.clone()
                } else {
                    source.rendered.clone()
                },
                rendered_offset: layer.offset,
                rendered_profile: Arc::clone(&d.profile),
                ..source.clone()
            };
            d.layers[i].retained_source = Some(own);
            assert!(settle(&d, "both"));
            let made = probe::settled(DrDocument::clone(&d));
            assert_eq!(made.layers[i].retained_source.is_some(), live);
            assert_eq!(made.layers[i].warp.is_some(), !live);
        }
        seen += 1;
    }
    assert!(seen > 5, "{seen}");
}

/// The three rules as Rust asks them of one layer, and as it asks the block of one entry.
fn rules(d: &DrDocument, said: &str) {
    let only = d.p_through();
    for (i, layer) in d.layers.iter().enumerate() {
        let live = oracle::effective_source(layer, &d.profile).is_some();
        assert_eq!(only.has_retained_source(i), live, "{said}");
        // And of a document that has no block, which that question does not give it.
        let written = DrDocument::clone(d);
        assert_eq!(written.has_retained_source(i), live, "{said}");
        assert!(cfg!(two_forms) || !written.p_forms().1, "{said}");
        let bent = oracle::effective_warp(layer, &d.profile).is_some();
        let field = &only.warp_info(i).unwrap()["field"];
        assert_eq!(!field.is_null(), bent, "{said}");
        let source = layer.effective_source(&d.profile);
        let of = oracle::effective_source(layer, &d.profile);
        assert_eq!(source_told(&source), source_told(&of), "{said}");
        let warp = probe::effective_warp(layer, &d.profile);
        let of = oracle::effective_warp(layer, &d.profile);
        assert_eq!(warp_told(&warp), warp_told(&of), "{said}");
        let table = probe::effective_variations(layer, &d.profile);
        let of = oracle::effective_generated(layer, &d.profile);
        assert_eq!(table.is_some(), of.is_some(), "{said}");
    }
}

/// Whether an edit from `d` to `next` fits, by both.
fn fit(d: &DrDocument, next: &DrDocument, said: &str) -> bool {
    let fits = probe::fits(d, next);
    assert_eq!(fits, oracle::native_edit_fits(d, next, DECODER), "{said}");
    fits
}

fn flat(raster: &LayerRaster, n: usize) -> DrDocument {
    let mut d = DrDocument::from_pixels(RgbaImage::from_pixel(1, 1, Rgba([1, 2, 3, 255])));
    let layer = d.layers[0].clone();
    d.layers.clear();
    for i in 0..n {
        let mut layer = layer.clone();
        (layer.id, layer.pixels) = (i as u64 + 1, raster.clone());
        d.layers.push(layer);
    }
    d
}

/// Every cap from both sides, and past it what an edit may keep: planes shared by many layers count for each.
#[test]
fn an_edit_fits_up_to_each_cap() {
    let (mut yes, mut no) = (0, 0);
    let mut check = |d: &DrDocument, next: &DrDocument, expected: bool, said: &str| {
        assert_eq!(fit(d, next, said), expected, "{said}");
        (yes, no) = (yes + i32::from(expected), no + i32::from(!expected));
    };
    // Layers: 1,024 of them, and 400,000,000 pixels in all.
    let small = LayerRaster::new(RgbaImage::new(2, 2));
    check(&flat(&small, 1), &flat(&small, 1024), true, "1024");
    check(&flat(&small, 1), &flat(&small, 1025), false, "1025");
    check(&flat(&small, 1030), &flat(&small, 1030), true, "as many");
    check(&flat(&small, 1030), &flat(&small, 1031), false, "one more");
    check(&flat(&small, 1030), &flat(&small, 1029), true, "one fewer");
    let megapixel = LayerRaster::new(RgbaImage::new(1000, 1000));
    check(&flat(&small, 1), &flat(&megapixel, 400), true, "400 MP");
    let past = |n: usize, more: usize| {
        let mut d = flat(&megapixel, n);
        let extra = LayerRaster::new(RgbaImage::new(1, 1));
        for i in 0..more {
            let mut layer = d.layers[0].clone();
            (layer.id, layer.pixels) = (9_000 + i as u64, extra.clone());
            d.layers.push(layer);
        }
        d
    };
    check(&flat(&small, 1), &past(400, 1), false, "a pixel past it");
    check(&past(400, 2), &past(400, 2), true, "past it already");
    check(&past(400, 2), &past(400, 3), false, "further past it");
    check(&past(400, 2), &past(400, 1), true, "less far past it");
    // Masks: each a plane, and the layers' cap and the groups' together in all.
    let mask = GrayRaster::new(GrayImage::from_pixel(10_000, 8_000, Luma([9])));
    let masked = |n: usize| {
        let mut d = flat(&small, n);
        d.layers
            .iter_mut()
            .for_each(|l| l.mask = Some(mask.clone()));
        d
    };
    let most = ((64 + 4) * 100_000_000usize) / 80_000_000;
    check(&flat(&small, 1), &masked(most), true, "masks at the cap");
    check(&flat(&small, 1), &masked(most + 1), false, "masks past it");
    check(&masked(most + 1), &masked(most + 1), true, "as many masks");
    check(&masked(most + 1), &masked(most + 2), false, "one more mask");
    let mut odd = masked(1);
    odd.layers[0].mask_properties.feather = 1000.1;
    check(&flat(&small, 1), &odd, false, "a feather no mask may have");
    check(&odd, &odd, false, "and had");
    // Groups: each that asks for a canvas.
    let grouped = |n: usize, side: u32| {
        let mut d = flat(&small, n + 1);
        (d.width, d.height) = (side, side);
        for layer in &mut d.layers[..n] {
            (layer.kind, layer.blend) = (LayerKind::Group, BlendMode::Normal);
        }
        d
    };
    check(&grouped(0, 10_000), &grouped(64, 10_000), true, "64 groups");
    check(&grouped(0, 10_000), &grouped(65, 10_000), false, "65");
    check(
        &grouped(65, 10_000),
        &grouped(65, 10_000),
        true,
        "65 already",
    );
    check(&grouped(65, 10_000), &grouped(66, 10_000), false, "66");
    let of_65 = |change: &dyn Fn(&mut Layer)| {
        let mut d = grouped(65, 10_000);
        for layer in &mut d.layers[..65] {
            layer.blend = BlendMode::PassThrough;
            change(layer);
        }
        d
    };
    let none = grouped(0, 10_000);
    check(&none, &of_65(&|_| ()), true, "65 that ask for nothing");
    type Ask<'a> = (&'a dyn Fn(&mut Layer), &'a str);
    let asks: [Ask<'_>; 5] = [
        (&|l| l.opacity = 0.999, "an opacity"),
        (&|l| l.clipped = true, "a clip"),
        (
            &|l| l.mask = Some(GrayRaster::new(GrayImage::new(1, 1))),
            "a mask",
        ),
        (&|l| l.style = Some(Arc::default()), "a style"),
        (&|l| l.opacity = -3.0, "a negative opacity"),
    ];
    asks.into_iter()
        .for_each(|(ask, said)| check(&none, &of_65(ask), false, said));
    let off = |l: &mut Layer| {
        l.mask = Some(GrayRaster::new(GrayImage::new(1, 1)));
        l.mask_enabled = false;
    };
    check(&none, &of_65(&off), true, "a mask that is off");
    check(&none, &of_65(&|l| l.opacity = f32::NAN), true, "no opacity");
    // Channels: 900,000,000 pixels in all, by the canvas.
    let held = |seed| full_document(seed, ALL).channels.first().cloned();
    let one: Channel = (0..).find_map(held).unwrap();
    let channels = |n: usize, side: u32| {
        let mut d = flat(&small, 1);
        (d.width, d.height) = (side, 10_000);
        d.channels = vec![one.clone(); n];
        d
    };
    check(
        &channels(0, 10_000),
        &channels(9, 10_000),
        true,
        "9 channels",
    );
    check(&channels(0, 10_000), &channels(9, 10_001), false, "wider");
    check(
        &channels(10, 10_000),
        &channels(10, 10_000),
        true,
        "10 already",
    );
    check(&channels(10, 10_000), &channels(11, 10_000), false, "11");
    println!("{yes} fit, {no} do not");
}

/// Full documents filled up to a cap to the pixel, and one past it: what is counted of their sources and their vector masks.
#[test]
fn full_documents_fit_to_the_pixel() {
    const LAYERS: u64 = 400_000_000;
    const MASKS: u64 = 6_800_000_000;
    let megapixel = LayerRaster::new(RgbaImage::new(1000, 1000));
    let plane = GrayRaster::new(GrayImage::new(10_000, 8_000));
    let entry = |d: &DrDocument, n: usize| {
        let mut layer = flat(&LayerRaster::new(RgbaImage::new(1, 1)), 1)
            .layers
            .remove(0);
        layer.id = 7_000_000 + (d.layers.len() + n) as u64;
        layer
    };
    let layers_to = |of: &DrDocument, total: u64| {
        let mut d = DrDocument::clone(of);
        let mut add = |raster: LayerRaster| {
            let mut layer = entry(&d, 0);
            layer.pixels = raster;
            d.layers.push(layer);
        };
        let mut left = total - oracle::layer_total(of).unwrap();
        (0..left / 1_000_000).for_each(|_| add(megapixel.clone()));
        left %= 1_000_000;
        for (w, h) in [(1000, left / 1000), (left % 1000, 1)] {
            if w > 0 && h > 0 {
                add(LayerRaster::new(RgbaImage::new(w as u32, h as u32)));
            }
        }
        assert_eq!(oracle::layer_total(&d), Some(total));
        d
    };
    let masks_to = |of: &DrDocument, total: u64| {
        let mut d = DrDocument::clone(of);
        let mut add = |mask: GrayRaster| {
            let mut layer = entry(&d, 0);
            layer.mask = Some(mask);
            d.layers.push(layer);
        };
        let mut left = total - oracle::mask_total(of);
        (0..left / 80_000_000).for_each(|_| add(plane.clone()));
        left %= 80_000_000;
        for (w, h) in [(10_000, left / 10_000), (left % 10_000, 1)] {
            if w > 0 && h > 0 {
                add(GrayRaster::new(GrayImage::new(w as u32, h as u32)));
            }
        }
        assert_eq!(oracle::mask_total(&d), total);
        d
    };
    let empty = flat(&LayerRaster::new(RgbaImage::new(1, 1)), 1);
    let mut seen = [0; 4];
    for seed in 0..600 {
        if seen.iter().all(|&n| n > 6) {
            break;
        }
        // Every other one with its vector masks turned off, which leaves the layer's own mask in the slot.
        let mut full = full_document(seed + 340_000, ALL);
        for i in 0..if seed % 2 == 0 { full.layers.len() } else { 0 } {
            let (off, none) = (std::ptr::null(), std::ptr::null_mut());
            let made =
                unsafe { dr_doc_set_vector_mask_properties(full.0, i, false, true, off, none) };
            full.set(made);
        }
        let mut stale = DrDocument::clone(&full);
        let live = |l: &Layer| l.effective_source(&full.profile).is_some();
        let source = full.layers.iter().position(live);
        let vector = (0..full.layers.len()).find(|&i| oracle::live_vector_mask(&full, i).is_some());
        let slot = full.layers.iter().zip(0..).any(|(l, i)| {
            let part = oracle::live_vector_mask(&full, i).and_then(|r| r.2);
            part.map(|p| p.0) == l.mask.as_ref().map(|m| m.storage_identity()) && part.is_some()
        });
        if let Some(i) = source.filter(|_| seen[0] < 8) {
            stale.layers[i].meta = Some(Arc::from("{}"));
            for d in [&full as &DrDocument, &stale] {
                let (whole, past) = (layers_to(d, LAYERS), layers_to(d, LAYERS + 1));
                assert!(fit(&empty, &whole, "sources at the cap"));
                assert!(!fit(&empty, &past, "sources past it"));
                assert!(fit(&past, &past, "past it already"));
                assert!(fit(&past, &whole, "less"));
            }
            seen[0] += 1;
        }
        if let Some(i) = vector.filter(|_| seen[1] < 8 || (slot && seen[2] < 8)) {
            let mut dead = DrDocument::clone(&full);
            dead.layers[i].mask = Some(GrayRaster::new(GrayImage::new(5, 5)));
            for d in [&full as &DrDocument, &dead] {
                assert!(fit(&empty, &masks_to(d, MASKS), "masks at the cap"));
                assert!(!fit(&empty, &masks_to(d, MASKS + 1), "masks past it"));
            }
            seen[1] += 1;
            seen[2] += usize::from(slot);
        }
        seen[3] += 1;
    }
    println!("sources, vector masks, those whose part is the slot, documents: {seen:?}");
    assert!(seen.iter().all(|&n| n > 3), "{seen:?}");
}

/// Masters past what a file may decode, though the document had as many before.
#[test]
fn masters_past_the_decoded_cap() {
    let of = |seed: u64| {
        let d = full_document(seed + 350_000, ALL);
        let live = d
            .layers
            .iter()
            .find(|l| l.effective_source(&d.profile).is_some());
        live.map(|l| (l.clone(), Arc::clone(&d.profile)))
    };
    let (layer, profile) = (0u64..).find_map(of).unwrap();
    let large = LayerRaster::new(RgbaImage::new(5000, 2000));
    let holding = |n: usize| {
        let mut d = flat(&large, 1);
        d.profile = Arc::clone(&profile);
        d.layers.clear();
        for i in 0..n {
            let mut layer = layer.clone();
            layer.id = i as u64 + 1;
            let source = layer.retained_source.as_mut().unwrap();
            let mut asset = (*source.asset).clone();
            asset.revision_id = format!("r{i}");
            asset.pixels = SourcePixels::Rgba8 {
                pixels: large.clone(),
                profile: Arc::clone(asset.profile()),
            };
            source.asset = Arc::new(asset);
            d.layers.push(layer);
        }
        d
    };
    assert!(fit(&holding(1), &holding(39), "39 masters of 10 MP"));
    assert!(!fit(&holding(1), &holding(41), "41"));
    assert!(!fit(&holding(41), &holding(41), "41 already"));
    assert!(fit(&holding(41), &holding(39), "fewer"));
}

/// A vector mask's own plane beside the slot's counts as one more mask while its record is live.
#[test]
fn a_vector_masks_raster_part_counts() {
    let (mut live, mut dead) = (0, 0);
    for seed in 0..400 {
        let d = full_document(seed + 320_000, ALL);
        let n = probe::vector_masks(&d).len();
        if n == 0 {
            continue;
        }
        fit(&d, &d, "as it is");
        for i in 0..d.layers.len() {
            live += usize::from(oracle::live_vector_mask(&d, i).is_some());
            let mut next = DrDocument::clone(&d);
            next.layers[i].mask = Some(GrayRaster::new(GrayImage::new(3, 2)));
            dead += usize::from(oracle::live_vector_mask(&next, i).is_none());
            fit(&d, &next, "another plane in the slot");
            fit(&next, &d, "and back");
        }
    }
    println!("{live} live, {dead} dead");
    assert!(live > 40 && dead > 40);
}

/// One map after another, over maps that do and do not have an inverse.
#[test]
fn maps_compose_as_they_did() {
    let mut r = Draw(40);
    let mut seen = [0; 4];
    for k in 0..200_000 {
        let number = |r: &mut Draw| match r.to(12) {
            0 => f64::from_bits(r.n()),
            1 => [0.0, -0.0, 1.0, -1.0, 1e-9, 1e-5, 1e200, f64::NAN][r.to(8) as usize],
            _ => r.r(-3.0, 3.0),
        };
        let map = |r: &mut Draw| match r.to(3) {
            0 => {
                let mut m = [0.0; 9];
                m.iter_mut().for_each(|v| *v = number(r));
                if r.p(70) {
                    (m[6], m[7], m[8]) = (r.r(-0.01, 0.01), r.r(-0.01, 0.01), 1.0);
                }
                SourceTransform::Projective(m)
            }
            1 => SourceTransform::Affine([1., 0., 0., 1., number(r), number(r)]),
            _ => {
                let mut m = [0.0; 6];
                m.iter_mut().for_each(|v| *v = number(r));
                SourceTransform::Affine(m)
            }
        };
        let (after, before) = (map(&mut r), map(&mut r));
        let made = probe::composed(after, before);
        let of = oracle::compose(after, before);
        let bits = |t: Result<SourceTransform, String>| t.map(numbers);
        let kind = match &made {
            Ok(SourceTransform::Affine(_)) => 0,
            Ok(SourceTransform::Projective(_)) => 1,
            Err(why) => 2 + usize::from(why.starts_with("composed")),
        };
        seen[kind] += 1;
        assert_eq!(bits(made), bits(of), "{k}: {after:?} {before:?}");
    }
    println!("affine, projective, singular, not finite: {seen:?}");
    assert!(seen.iter().all(|&n| n > 1000), "{seen:?}");
}

/// A document whose linear-light tables are another profile's says so, whichever form it has.
#[test]
fn a_light_of_another_profile_is_stale() {
    let (mut stale, mut whole) = (0, 0);
    for seed in 0..300 {
        let d = full_document(seed + 330_000, ALL);
        let linear = d.p_private()[3];
        assert_eq!(d.linear_light_refusal(), None);
        assert_eq!(d.p_through().linear_light_refusal(), None);
        whole += usize::from(linear);
        let mut other = DrDocument::clone(&d);
        other.profile = Arc::new(IccProfile::parse(d.profile.bytes()).unwrap());
        for of in [other.p_through(), other] {
            assert_eq!(of.linear_light_refusal().is_some(), linear, "{seed}");
            stale += usize::from(linear);
        }
    }
    assert!(stale > 20 && whole > 10, "{stale} {whole}");
}
