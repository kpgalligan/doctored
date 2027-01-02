//! Batch 5-5a: the byte document's compositor, one walk of a stack in Blood (`blood/composite_walk.blood` and beside it), against the Rust it replaced
//! (`byte_compositor_oracle`): the numbers before they are stored, the bytes, the checkpoints, a cancel at each of them, the group budget's sentence.
//! Styles, feathered masks and the linear-light policy are held to the regional compositor, a walk of its own that `blood_region` holds to the sampler it
//! replaced, and each adjustment's row form to its one-colour form through the filter.

use std::cell::Cell;
use std::ffi::{CStr, CString};
use std::ptr;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use doctored_core::doc::{BlendMode, DrDocument, LayerKind};
use doctored_core::ffi::*;
use doctored_core::ffi_adjust::dr_image_adjust_op;
use doctored_core::ffi_doc::*;
use doctored_core::ffi_mask::dr_doc_set_mask;
use doctored_core::ffi_regional::dr_doc_render_region;
use doctored_core::ffi_style::{dr_doc_layer_style, dr_doc_set_layer_style};
use doctored_core::style::BlendIfChannel;

use crate::blend_oracle::{
    blend_kind_byte, composite_source_into, dissolve_threshold, mix_adjusted_rgb, BlendKind,
};
use crate::byte_compositor_oracle::{flattened, Budget};
use crate::job_oracle::{Job, JobContext};
use crate::opacity_byte_oracle::{joint as joint_of, quantized};
use crate::random_stacks::{
    document, op, Document, Draw, ADJUSTMENTS, GROUPS, KNOCKOUTS, LARGE, MASKS, OPS, STYLES,
};
use crate::stack_parity::{
    all_hold, live, plain, plain_op, same_band, stack, taken, GRAYSCALE, INVERT,
};
use crate::style_blend_if_oracle::{channel_value, ramp_weight};
use crate::style_composite_oracle::mix_premultiplied_planes;

const KINDS: [u32; 5] = [
    0,
    MASKS,
    MASKS | ADJUSTMENTS,
    GROUPS | MASKS,
    GROUPS | MASKS | ADJUSTMENTS,
];

#[test]
fn blood_a_stack_composites_as_the_rust_did() {
    let read = all_hold(1, 300_000, |seed| KINDS[seed as usize % KINDS.len()], 0);
    assert!(read > 200_000, "{read} documents read");
}

/// A cancel at each of two checkpoints drawn for every document.
#[test]
fn blood_a_cancelled_stack_stops_where_the_rust_did() {
    let read = all_hold(
        1_000_000,
        4_000,
        |seed| KINDS[seed as usize % KINDS.len()],
        2,
    );
    assert!(read > 2_500, "{read} documents read");
}

/// Canvases of several tiles, whose runs meet the tiles' edges.
#[test]
fn blood_a_large_stack_composites_as_the_rust_did() {
    let read = all_hold(
        2_000_000,
        300,
        |seed| LARGE | KINDS[seed as usize % KINDS.len()],
        0,
    );
    assert!(read > 180, "{read} documents read");
}

/// Every blend mode in every place: a layer, a group, an adjustment, a clip base and a clip member.
#[test]
fn blood_every_mode_in_every_place_as_the_rust() {
    for mode in 0..28 {
        for place in 0..5 {
            let seed = 3_000_000 + mode * 5 + place;
            let mut d = plain(seed, if place == 1 { GROUPS } else { MASKS });
            let top = d.layers.len() - 1;
            unsafe {
                if place == 2 {
                    let meta = CString::new(INVERT).unwrap();
                    let made = dr_doc_with_layer_meta(d.0, top, meta.as_ptr());
                    d.set(made);
                }
                if place >= 3 {
                    let made = dr_doc_with_layer_clipped(d.0, top, true);
                    d.set(made);
                    let made = dr_doc_with_layer_clipped(d.0, top - 1, false);
                    d.set(made);
                }
                let groups = (0..=top)
                    .rev()
                    .find(|&k| d.layers[k].kind == LayerKind::Group);
                let at = match place {
                    1 => groups.unwrap_or(top),
                    3 => top - 1,
                    _ => top,
                };
                for k in [at, top] {
                    let made = dr_doc_with_layer_visible(d.0, k, true);
                    d.set(made);
                }
                let made = dr_doc_with_layer_blend_mode(d.0, at, mode as i32);
                d.set(made);
                let set = d.layers[at].blend == BlendMode::from_c(mode as i32).unwrap();
                assert!(set || mode == 27, "mode {mode} at {place}");
            }
            let d = Rc::new(d);
            let Some(old) = stack(&d) else { continue };
            let budget = Budget {
                limit: u64::MAX,
                used: Cell::new(0),
            };
            let job = Job::default();
            let (band, bytes) =
                flattened((d.width, d.height), &old, &budget, JobContext::new(&job)).unwrap();
            let case = format!("mode {mode} at {place}");
            same_band(&d.projection_band().unwrap(), &band, &case);
            assert!(live(&d, u64::MAX, None).unwrap() == bytes, "{case}");
        }
    }
}

/// Whether a style of the document goes through the routed unit (`style_knockout::routes_unit`): a knockout, or interior effects blended as a group.
fn may_route(doc: &DrDocument) -> bool {
    (0..doc.layers.len()).any(|k| unsafe {
        let style = dr_doc_layer_style(doc, k);
        if style.is_null() {
            return false;
        }
        let json = CStr::from_ptr(style).to_string_lossy().into_owned();
        dr_string_free(style);
        json.contains("\"knockout\"") || json.contains("\"blend_interior_as_group\"")
    })
}

/// Styles of every kind, feathers, every adjustment and the linear-light policy: the whole canvas as the regional compositor has it. What a region refuses (a stack it does not admit) is passed over, and counted. Where a document has a knockout a region differs
/// from the whole canvas for about one in some thousands, in the all-Rust core too: a Background under a clipped group is taken out of its run there. Each walk
/// keeps its own bytes, so those are counted.
#[test]
fn blood_a_styled_stack_is_what_the_sampler_reads() {
    const COUNT: u64 = 60_000;
    // Documents compared, those with a routed style, and how many of these differed.
    let counts = [const { AtomicU64::new(0) }; 3];
    std::thread::scope(|scope| {
        for t in 0..4 {
            let counts = &counts;
            scope.spawn(move || {
                for seed in (4_000_000 + t..4_000_000 + COUNT).step_by(4) {
                    let knocks = if seed % 3 == 0 { KNOCKOUTS } else { 0 };
                    let what = STYLES | knocks | (seed as u32 % 32);
                    let d = document(seed, what);
                    let (w, h) = (d.width, d.height);
                    let region = unsafe {
                        let (most, mut err) = (u64::MAX, ptr::null_mut());
                        let none = ptr::null();
                        taken(
                            dr_doc_render_region(d.0, 0, 0, w, h, 1, most, none, &mut err),
                            err,
                        )
                    };
                    let Ok(region) = region else { continue };
                    let differs = live(&d, u64::MAX, None).unwrap() != region;
                    let routed = may_route(&d);
                    assert!(routed || !differs, "document {seed} of {what}");
                    for (count, on) in counts.iter().zip([true, routed, differs]) {
                        count.fetch_add(on.into(), Ordering::Relaxed);
                    }
                }
            });
        }
    });
    let [compared, routed, differ] = counts.map(AtomicU64::into_inner);
    println!("{compared} of {COUNT} documents compared, {routed} that may route, {differ} differ");
    assert!(compared > COUNT / 2 && routed > COUNT / 10);
    assert!(
        differ * 1000 < routed,
        "{differ} of {routed} routed documents differ"
    );
}

/// A styled adjustment's interior, which no region renders: an adjustment at the top under a mask, a Fill, a Blend If and an opacity, as the replaced loop
/// (`style_adjustment::Adjusted::interior_into`) leaves the numbers beneath it; and one that knocks out, through the routed unit: its interior is the
/// adjusted backdrop as it would be stored, over nothing.
#[test]
fn blood_a_styled_adjustment_as_the_rust() {
    let mut r = Draw(4242);
    for round in 0..4000 {
        let mut d = document(5_000_000 + round, if round % 4 == 0 { MASKS } else { 0 });
        // Nothing a knockout can stop at (`style_knockout::background_entry`).
        d.set(unsafe { dr_doc_with_layer_opacity(d.0, 0, 0.5) });
        let (w, h) = (d.width, d.height);
        let beneath = d.projection_band().unwrap();
        let (this, under) = ([0u8, 40, 200, 255], [20u8, 90, 220, 255]);
        let (fill, opacity) = (r.to(256) as f32 / 255.0, r.to(256) as f32 / 255.0);
        let mode = BlendMode::from_c(r.to(27) as i32).unwrap();
        let cover = r
            .p(70)
            .then(|| (0..w * h).map(|_| r.n() as u8).collect::<Vec<u8>>());
        let (weighs, knocks) = (r.p(60), r.p(40));
        let knockout = if knocks { "shallow" } else { "none" };
        let meta = if r.p(50) { INVERT } else { GRAYSCALE };
        unsafe {
            let px = vec![0u8; (w * h * 4) as usize];
            let (image, name) = (
                dr_image_from_rgba(px.as_ptr(), w, h),
                CString::new("a").unwrap(),
            );
            let top = d.layers.len();
            assert!(d.set(dr_doc_add_image_layer_at(
                d.0,
                top - 1,
                image,
                name.as_ptr(),
                0,
                0
            )));
            dr_image_free(image);
            let text = CString::new(meta).unwrap();
            assert!(d.set(dr_doc_with_layer_meta(d.0, top, text.as_ptr())));
            d.set(dr_doc_with_layer_blend_mode(d.0, top, mode.to_c()));
            d.set(dr_doc_with_layer_opacity(d.0, top, opacity));
            if let Some(cover) = &cover {
                assert!(d.set(dr_doc_set_mask(
                    d.0,
                    top,
                    cover.as_ptr(),
                    w,
                    h,
                    0,
                    0,
                    true,
                    0
                )));
            }
            let weigh =
                format!(r#"{{"channel":"gray","this_layer":{this:?},"underlying":{under:?}}}"#);
            let weigh = if weighs { weigh } else { "null".into() };
            let style = format!(
                r#"{{"version":1,"fill_opacity":{fill},"blend_if":{weigh},"knockout":"{knockout}","effects":[]}}"#
            );
            let (style, mut err) = (CString::new(style).unwrap(), ptr::null_mut());
            // A Fill of 1 and no range is no style, and the plain adjustment the same.
            d.set(dr_doc_set_layer_style(d.0, top, style.as_ptr(), &mut err));
            assert!(err.is_null());
        }
        let op = plain_op(meta).unwrap();
        let joint = joint_of(quantized(fill), quantized(opacity), false);
        let kind = blend_kind_byte(mode, true);
        let mut old = beneath.clone();
        for (i, px) in old.iter_mut().enumerate() {
            let coverage = cover.as_ref().map_or(1.0, |c| f32::from(c[i]) / 255.0);
            if coverage * joint <= 0.0 && !knocks || px[3] <= 0.0 {
                continue;
            }
            let (x, y) = (i as i64 % i64::from(w), i as i64 / i64::from(w));
            let cb = [px[0], px[1], px[2]];
            let adjusted = op(cb.map(|v| v.clamp(0.0, 1.0)), (x, y)).map(|v| v.clamp(0.0, 1.0));
            // This Layer is the adjusted pixel as it would be stored, its gray the 30/59/11 one on 255.
            let weight = |rgb: [f32; 3], ramp: [u8; 4]| {
                ramp_weight(channel_value(BlendIfChannel::Gray, rgb, 255.0), ramp)
            };
            let stored = adjusted.map(|v| (v * 255.0).round() / 255.0);
            let weight = if weighs {
                weight(stored, this) * weight(cb, under)
            } else {
                1.0
            };
            if knocks {
                let s = (px[3] * 255.0).round() / 255.0 * coverage;
                if s <= 0.0 {
                    continue;
                }
                let sa = s * weight * joint_of(quantized(fill), 1.0, false);
                let q = (sa / s).min(1.0).clamp(0.0, 1.0);
                let mut made = [[0.0; 4]];
                if q > 0.0 {
                    composite_source_into(&mut made, 0, stored, q, kind, (x, y));
                }
                *px = mix_premultiplied_planes(*px, made[0], s * quantized(opacity), true);
                continue;
            }
            let k = coverage * joint * weight;
            if k <= 0.0 {
                continue;
            }
            let target = match kind {
                BlendKind::Dissolve => {
                    if dissolve_threshold(x, y) < k {
                        *px = [adjusted[0], adjusted[1], adjusted[2], px[3]];
                    }
                    continue;
                }
                BlendKind::Separable(f) => std::array::from_fn(|c| f(cb[c], adjusted[c])),
                BlendKind::NonSeparable(f) => f(cb, adjusted),
            };
            mix_adjusted_rgb(px, target, k);
        }
        same_band(
            &d.projection_band().unwrap(),
            &old,
            &format!("round {round}, {mode:?}"),
        );
    }
}

/// Each adjustment over a whole row at a time, as a layer, and a colour at a time, as the filter of the same description.
#[test]
fn blood_an_adjustment_row_is_its_colours() {
    let (w, h) = (700u32, 40u32);
    let mut r = Draw(99);
    let px: Vec<u8> = (0..w * h)
        .flat_map(|i| {
            let v = r.n();
            // A ramp, grays and noise.
            let (x, rgb) = (i % w, [v as u8, (v >> 8) as u8, (v >> 16) as u8]);
            let [a, b, c] = if x < 256 { [x as u8; 3] } else { rgb };
            [a, b, c, 255]
        })
        .collect();
    let image = unsafe { dr_image_from_rgba(px.as_ptr(), w, h) };
    let name = CString::new("a").unwrap();
    for which in 0..OPS {
        for _ in 0..12 {
            let meta = op(&mut r, which);
            let body: serde_json::Value = serde_json::from_str(&meta).unwrap();
            let kind = body["op"].as_str().unwrap();
            // A guided op reads its neighbourhood, and the filter has the document's profile for a calibrated one only through a document.
            if kind == "shadows_highlights" || body["params"].get("evaluation").is_some() {
                continue;
            }
            let (kind, params) = (
                CString::new(kind).unwrap(),
                CString::new(body["params"].to_string()).unwrap(),
            );
            let mut err = ptr::null_mut();
            let filtered = unsafe {
                let made = dr_image_adjust_op(image, kind.as_ptr(), params.as_ptr(), &mut err);
                taken(made, err).unwrap()
            };
            let layered = unsafe {
                let base = Document(dr_doc_from_image(image));
                let one = dr_image_from_rgba([0; 4].as_ptr(), 1, 1);
                let mut d = Document(dr_doc_add_image_layer_at(
                    base.0,
                    0,
                    one,
                    name.as_ptr(),
                    0,
                    0,
                ));
                dr_image_free(one);
                let text = CString::new(meta.clone()).unwrap();
                let made = dr_doc_with_layer_meta(d.0, 1, text.as_ptr());
                assert!(d.set(made));
                let made = dr_doc_flattened(d.0, u64::MAX, ptr::null(), &mut err);
                taken(made, err).unwrap()
            };
            let differs = layered.iter().zip(&filtered).position(|(a, b)| a != b);
            assert_eq!(differs, None, "{meta}");
        }
    }
    unsafe { dr_image_free(image) };
}
