//! Phase 5-3: the byte document's two forms (`doc_block`). Every field comes back through the block as it was, bit for bit, each shared value the
//! very one, each list and name with its room; the block goes when the document is written to; two threads get one form; and the
//! operations that are whole in Blood make what the Rust they replaced made.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};

use doctored_core::doc::{BlendMode, DrDocument, GrayRaster, LayerKind};
use doctored_core::doc_block::probe::made;
use doctored_core::doc_mask::MaskProperties;
use doctored_core::ffi_resources::dr_mixed_resources_evict_caches;
use doctored_core::icc::IccProfile;
use doctored_core::pixels::{GrayImage, Luma};

use crate::full_stacks::full_document;
use crate::random_stacks::{Document, Draw, ADJUSTMENTS, GROUPS, KNOCKOUTS, LINEAR, MASKS, STYLES};

const ALL: u32 = MASKS | ADJUSTMENTS | STYLES | GROUPS | LINEAR | KNOCKOUTS;

/// The document itself, to write to.
fn edit(d: &mut Document) -> &mut DrDocument {
    // SAFETY: never NULL (`Document::deref`), and nobody else has the pointer.
    unsafe { &mut *d.0 }
}

/// A float of any bits: infinities, subnormals, NaNs of every payload.
fn odd32(r: &mut Draw) -> f32 {
    f32::from_bits(r.n() as u32)
}
fn odd64(r: &mut Draw) -> f64 {
    f64::from_bits(r.n() ^ (r.n() << 40))
}
fn odd_pair(r: &mut Draw) -> (i32, i32) {
    (r.n() as i32, r.n() as i32)
}

/// A name with room to spare, now and then none of it used.
fn odd_name(r: &mut Draw) -> String {
    let text = [
        "",
        "Sky",
        "Ét\u{0}é",
        "\u{1F58C}",
        "a name of more than twenty-four bytes",
    ][r.to(5) as usize];
    let mut name = String::with_capacity(text.len() + [0, 1, 40][r.to(3) as usize]);
    name.push_str(text);
    name
}

/// Every plain field of `d` at a value of its own, and room where there is a list.
fn make_odd(d: &mut DrDocument, r: &mut Draw) {
    (d.width, d.height) = (r.n() as u32, r.n() as u32);
    (d.global_light.angle, d.global_light.altitude) = (odd32(r), odd32(r));
    d.ruler_origin = (odd64(r), odd64(r));
    (d.resolution.x, d.resolution.y) = (odd32(r), odd32(r));
    d.profile = [
        IccProfile::display_p3(),
        IccProfile::adobe_rgb(),
        IccProfile::srgb(),
    ][r.to(3) as usize]
        .clone();
    let room = |r: &mut Draw| r.to(5) as usize;
    d.layers.reserve_exact(room(r));
    d.channels.reserve_exact(room(r));
    d.guides.reserve_exact(room(r));
    for guide in &mut d.guides {
        (guide.id, guide.position) = (r.n(), odd64(r));
    }
    let samplers: Vec<_> = (0..r.to(4))
        .map(|_| (r.n() as u32, r.n() as u32, r.n() as u8))
        .collect();
    let mark = r.p(60).then(|| (r.n(), r.p(50)));
    d.p_set_private(&samplers, samplers.len() + room(r), mark);
    for layer in &mut d.layers {
        layer.id = r.n();
        layer.offset = odd_pair(r);
        layer.name = odd_name(r);
        layer.opacity = odd32(r);
        layer.blend = BlendMode::from_c(r.to(28) as i32).unwrap();
        layer.visible = r.p(50);
        layer.mask_enabled = r.p(50);
        layer.clipped = r.p(50);
        layer.open = r.p(50);
        layer.kind = if r.p(50) {
            LayerKind::Group
        } else {
            LayerKind::Raster
        };
        layer.depth = r.n() as u16;
        layer.locks = r.n() as u32;
        layer.link = r.n() as u32;
        layer.label = r.n() as u8;
        layer.reference = odd_pair(r);
        let mask = &mut layer.mask_properties;
        mask.offset = odd_pair(r);
        mask.linked = r.p(50);
        mask.density = odd32(r);
        mask.feather = odd32(r);
        mask.outside_coverage = r.n() as u8;
        if r.p(20) {
            layer.meta = Some("".into());
        }
    }
    for channel in &mut d.channels {
        channel.id = r.n();
        channel.name = odd_name(r);
        channel.overlay_color = [r.n() as u8, r.n() as u8, r.n() as u8];
        channel.overlay_opacity = odd32(r);
        channel.color_indicates_selected = r.p(50);
    }
}

#[test]
fn every_field_comes_back_as_it_was() {
    let mut seen = [0usize; 24];
    for seed in 0..1500 {
        let mut d = full_document(seed, ALL);
        let mut r = Draw(seed * 2 + 1);
        for odd in [false, true] {
            if odd {
                make_odd(edit(&mut d), &mut r);
            }
            let through = d.p_through();
            assert_eq!(through.p_forms(), (false, true));
            assert_eq!(d.p_differs(&through), None, "seed {seed}, odd {odd}");
            let snug = DrDocument::clone(&d);
            assert_eq!(
                snug.p_differs(&snug.p_copied()),
                None,
                "seed {seed} in Blood, odd {odd}"
            );
            // A document with only its block is cloned to what its view would be.
            let clone = d.p_through().clone();
            assert_eq!(
                snug.p_differs(&clone),
                None,
                "seed {seed} cloned, odd {odd}"
            );
        }
        let private = d.p_private();
        let some = |k: usize, on: bool, seen: &mut [usize; 24]| seen[k] += usize::from(on);
        for (k, on) in private.into_iter().enumerate() {
            some(k, on, &mut seen);
        }
        let any = |f: fn(&doctored_core::doc::Layer) -> bool| d.layers.iter().any(f);
        let more = [
            any(|l| l.retained_source.is_some()),
            any(|l| l.warp.is_some()),
            any(|l| l.generated.is_some()),
            any(|l| l.style.is_some()),
            any(|l| l.meta.is_some()),
            any(|l| l.mask.is_some()),
            any(|l| l.name.capacity() > l.name.len()),
            any(|l| l.name.is_empty() && l.name.capacity() > 0),
            d.channels.iter().any(|c| c.spot.is_some()),
            d.channels.iter().any(|c| c.spot.is_none()),
            d.guides.len() > 1,
            d.metadata.exif.is_some(),
            d.metadata.xmp.is_some(),
            d.metadata.iptc.is_some(),
        ];
        for (k, on) in more.into_iter().enumerate() {
            some(6 + k, on, &mut seen);
        }
    }
    assert!(seen[..20].iter().all(|n| *n > 20), "{seen:?}");
}

#[test]
fn a_write_drops_the_block_and_a_read_makes_the_view() {
    let mut d = full_document(3, ALL).p_through();
    assert_eq!(d.p_forms(), (false, true));
    let block = d.p_weak();
    assert!(!d.layers.is_empty());
    assert_eq!(d.p_forms(), (true, true));
    let before = d.clone();
    d.layers[0].opacity = 0.25;
    assert!(!block.alive(), "a block outlived a write to its document");
    let again = d.p_through();
    assert_eq!(again.layers[0].opacity, 0.25);
    assert_eq!(d.p_differs(&again), None);
    assert!(before.p_differs(&d).is_some());
    // Written to before it was ever read.
    let mut unread = before.p_through();
    unread.width += 1;
    assert_eq!(unread.width, before.width + 1);
    assert_eq!(unread.p_through().width, before.width + 1);
}

/// The Rust the two operations replaced: a clone with one field written.
fn written(
    d: &DrDocument,
    index: usize,
    write: impl FnOnce(&mut doctored_core::doc::Layer),
) -> DrDocument {
    let mut next = d.clone();
    write(&mut next.layers[index]);
    next
}

#[test]
fn a_name_and_an_opacity_are_what_the_rust_made() {
    let mut changed = 0;
    for seed in 0..600 {
        let mut full = full_document(seed + 9000, ALL);
        let mut r = Draw(seed * 2 + 1);
        let n = full.layers.len();
        let odd = edit(&mut full);
        for layer in &mut odd.layers {
            layer.name = odd_name(&mut r);
        }
        // With room to spare, which no clone has and so nothing an operation makes.
        odd.layers.reserve_exact(r.to(3) as usize);
        odd.channels.reserve_exact(r.to(3) as usize);
        odd.guides.reserve_exact(r.to(3) as usize);
        // Each step on what the last one made, so most have a block and no view yet.
        let mut d = full.p_through();
        for _ in 0..8 {
            let index = r.to(n as u64 + 1) as usize;
            let (made, expected) = if r.p(50) {
                let name = odd_name(&mut r);
                let same = d.layers.get(index).is_none_or(|l| l.name == name);
                let expected = (!same).then(|| written(&d, index, |l| l.name = name.clone()));
                (d.with_layer_name(index, &name), expected)
            } else {
                let opacity = [0.0, -0.0, 0.5, 1.0, 7.0, -3.0, f32::NAN, f32::INFINITY, 0.3]
                    [r.to(9) as usize];
                let sane = if opacity.is_finite() {
                    opacity.clamp(0.0, 1.0)
                } else {
                    1.0
                };
                let same = d.layers.get(index).is_none_or(|l| l.opacity == sane);
                let expected = (!same).then(|| written(&d, index, |l| l.opacity = sane));
                (d.with_layer_opacity(index, opacity), expected)
            };
            assert_eq!(made.is_some(), expected.is_some(), "seed {seed}");
            let (Some(made), Some(expected)) = (made, expected) else {
                continue;
            };
            assert_eq!(expected.p_differs(&made), None, "seed {seed}");
            changed += 1;
            d = made;
        }
    }
    assert!(changed > 2500, "{changed}");
}

#[test]
fn what_an_operation_makes_shares_all_the_rest() {
    let d = full_document(12, ALL).p_through();
    let (sealed, viewed) = made();
    let made_of = d.with_layer_opacity(0, 0.125).unwrap();
    assert_eq!(made_of.p_forms(), (false, true));
    assert_eq!(made_of.layers[0].opacity, 0.125);
    for (a, b) in d.layers.iter().zip(&made_of.layers) {
        assert!(doctored_core::doc::LayerRaster::ptr_eq(
            &a.pixels, &b.pixels
        ));
        let meta = |l: &doctored_core::doc::Layer| l.meta.as_ref().map(|m| m.as_ptr());
        assert_eq!(meta(a), meta(b));
    }
    assert!(Arc::ptr_eq(&d.profile, &made_of.profile));
    let now = made();
    assert!(now.0 >= sealed && now.1 >= viewed + 2, "{now:?}");
}

#[test]
fn the_walk_reads_a_block_as_it_is_told_a_layer() {
    for seed in 0..800 {
        let d = full_document(seed + 50_000, ALL);
        assert!(d.p_entries_agree(), "seed {seed}");
    }
}

#[test]
fn whoever_asks_first_makes_the_form_and_all_get_that_one() {
    for seed in 0..60 {
        let full = DrDocument::clone(&full_document(seed + 70_000, ALL));
        let d = full.p_through();
        let (gate, views) = (Barrier::new(8), AtomicUsize::new(0));
        let seen: Vec<(usize, usize)> = std::thread::scope(|scope| {
            let ask = |k: usize| {
                let (gate, views, d, full) = (&gate, &views, &d, &full);
                scope.spawn(move || {
                    gate.wait();
                    // Half ask the sealed one for its view, half the written one for its block.
                    if k.is_multiple_of(2) {
                        views.fetch_add(d.layers.len(), Ordering::Relaxed);
                        (d.layers.as_ptr() as usize, 0)
                    } else {
                        let through = full.p_through();
                        assert_eq!(full.p_differs(&through), None);
                        (0, through.p_weak().address())
                    }
                })
            };
            let asked: Vec<_> = (0..8).map(ask).collect();
            asked.into_iter().map(|t| t.join().unwrap()).collect()
        });
        for k in 2..8 {
            assert_eq!(seen[k], seen[k % 2], "seed {seed}");
        }
    }
}

/// A style's planes and a mask's are in the registry, whose lock their tickets take when they go: the last handle of a layer goes on any
/// thread, by a write, by a Blood operation that was refused and by an eviction, and nobody waits for himself.
#[test]
fn a_layer_goes_while_its_caches_are_registered() {
    let base = |seed: u64| {
        let mut d = DrDocument::clone(&full_document(seed + 90_000, MASKS | STYLES | GROUPS));
        let (w, h) = (d.width, d.height);
        for layer in &mut d.layers {
            layer.mask = Some(GrayRaster::shared(Arc::new(GrayImage::from_pixel(
                w,
                h,
                Luma([90]),
            ))));
            layer.mask_properties = MaskProperties::at((1, 1));
            layer.mask_properties.feather = 3.0;
            (layer.mask_enabled, layer.visible) = (true, true);
        }
        d
    };
    std::thread::scope(|scope| {
        for t in 0..6u64 {
            scope.spawn(move || {
                for seed in t * 40..t * 40 + 40 {
                    let d = base(seed);
                    let drawn = d.flattened().unwrap();
                    let next = d.with_layer_name(0, "gone").unwrap();
                    let third = next.with_layer_opacity(0, 0.5);
                    if seed % 2 == 0 {
                        let (one, mut error) = ([std::ptr::from_ref(&next)], std::ptr::null_mut());
                        let (one, none) = (one.as_ptr(), std::ptr::null());
                        unsafe {
                            let said = dr_mixed_resources_evict_caches(one, 1, none, 0, &mut error);
                            doctored_core::ffi::dr_string_free(said);
                        };
                    }
                    assert_eq!(next.flattened().unwrap(), drawn);
                    let elsewhere = std::thread::spawn(move || drop((d, third)));
                    doctored_core::block::probe::faulty(3, 0, || {
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            next.with_layer_name(0, "x")
                        }))
                    })
                    .map(drop)
                    .unwrap_err();
                    drop(next);
                    elsewhere.join().unwrap();
                }
            });
        }
    });
}
