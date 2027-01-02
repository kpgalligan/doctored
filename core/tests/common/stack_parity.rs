//! The live byte compositor over a random document beside `byte_compositor_oracle`: the numbers before they are stored, the bytes, the checkpoints, a cancel
//! at some of them and the group budget's sentence. `blood_compositor` and `blood_styled_stacks` say which documents.

use std::cell::{Cell, RefCell};
use std::ffi::{CStr, CString};
use std::ptr;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use doctored_core::doc::{DrDocument, LayerKind};
use doctored_core::ffi::*;
use doctored_core::ffi_doc::*;
use doctored_core::job_control::DrJobControl;
use doctored_core::DrImage;

use crate::byte_compositor_oracle::{flattened, Budget, Entry, Mask, Op, CANCELLED};
use crate::job_oracle::{controlled, Job, JobContext};
use crate::random_stacks::{document, Document, Draw, ADJUSTMENTS, GROUPS, LINEAR};
use crate::styled_compositor_oracle::Style;

/// What a call of the C function made: the bytes, or its sentence.
pub fn taken(image: *mut DrImage, err: *mut std::ffi::c_char) -> Result<Vec<u8>, String> {
    unsafe {
        if image.is_null() {
            assert!(!err.is_null());
            let why = CStr::from_ptr(err).to_string_lossy().into_owned();
            dr_string_free(err);
            return Err(why);
        }
        let count = dr_image_width(image) as usize * dr_image_height(image) as usize * 4;
        let px = std::slice::from_raw_parts(dr_image_pixels_rgba(image), count).to_vec();
        dr_image_free(image);
        Ok(px)
    }
}

pub fn live(
    doc: &DrDocument,
    budget: u64,
    control: Option<&DrJobControl>,
) -> Result<Vec<u8>, String> {
    let (control, mut err) = (control.map_or(ptr::null(), ptr::from_ref), ptr::null_mut());
    let made = unsafe { dr_doc_flattened(doc, budget, control, &mut err) };
    taken(made, err)
}

/// The stack as the oracle reads it, or `None` where it holds what the oracle doesn't: a feather, or an adjustment but those of `plain_op`.
pub fn stack(doc: &Rc<Document>) -> Option<Vec<Entry>> {
    doc.layers
        .iter()
        .enumerate()
        .map(|(index, layer)| {
            let p = &layer.mask_properties;
            let mask = layer.mask.as_ref().filter(|_| layer.mask_enabled);
            if mask.is_some() && p.feather != 0.0 {
                return None;
            }
            let group = layer.kind == LayerKind::Group;
            let op = match layer.meta.as_deref().filter(|_| !group) {
                Some(meta) => Some(plain_op(meta)?),
                None => None,
            };
            Some(Entry {
                size: layer.pixels.dimensions(),
                pixels: layer.pixels.to_contiguous().unwrap().into_raw(),
                offset: layer.offset,
                opacity: layer.opacity,
                blend: layer.blend,
                visible: layer.visible,
                clipped: layer.clipped,
                group,
                depth: layer.depth,
                mask: mask.map(|m| Mask {
                    offset: p.offset,
                    size: m.dimensions(),
                    coverage: m.samples(),
                    density: p.density,
                    outside: p.outside_coverage,
                }),
                op,
                style: Style::of(doc, index),
                mute: group && layer.meta.as_deref().and_then(plain_op).is_some(),
                aligned: RefCell::new(None),
            })
        })
        .collect()
}

/// The adjustments that are a line of arithmetic, written out from `adjust`'s schema; the walk around one is what is tested here.
pub fn plain_op(meta: &str) -> Option<Op> {
    Some(match meta {
        INVERT => Rc::new(|rgb, _| rgb.map(|v| 1.0 - v)),
        GRAYSCALE => Rc::new(|rgb, _| [0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2]; 3]),
        _ => return None,
    })
}

pub const INVERT: &str = r#"{"type":"adjust","op":"invert"}"#;
pub const GRAYSCALE: &str = r#"{"type":"adjust","op":"grayscale"}"#;

/// Document `seed`, its adjustments made ones of `plain_op`.
pub fn plain(seed: u64, what: u32) -> Document {
    let mut d = document(seed, what & !(LINEAR | ADJUSTMENTS));
    if what & ADJUSTMENTS != 0 {
        let mut r = Draw(seed * 31 + 7);
        for k in 0..d.layers.len() {
            if r.p(40) {
                let meta = CString::new(if r.p(70) { INVERT } else { GRAYSCALE }).unwrap();
                let made = unsafe { dr_doc_with_layer_meta(d.0, k, meta.as_ptr()) };
                d.set(made);
            }
        }
    }
    d
}

pub fn same_band(live: &[[f32; 4]], old: &[[f32; 4]], case: &str) {
    assert_eq!(live.len(), old.len(), "{case}");
    for (i, (a, b)) in live.iter().zip(old).enumerate() {
        // Any NaN is any other; no stack of bytes has been seen to make one.
        let same = a
            .iter()
            .zip(b)
            .all(|(a, b)| a.to_bits() == b.to_bits() || a.is_nan() && b.is_nan());
        assert!(same, "{case}: pixel {i}: {a:?} for {b:?}");
    }
}

/// The live compositor and the oracle over document `seed`; false where the oracle does not read it.
pub fn holds(seed: u64, what: u32, cancels: u64) -> bool {
    let d = Rc::new(plain(seed, what));
    let Some(old) = stack(&d) else {
        return false;
    };
    let case = format!("document {seed} of {what}");
    let size = (d.width, d.height);
    let fresh = || {
        // A layer keeps its derived mask, on both sides, so each run starts with a document that has none.
        for entry in &old {
            entry.aligned.replace(None);
            if let Some(style) = &entry.style {
                style.paid.set(false);
            }
        }
        plain(seed, what)
    };
    let run = |limit: u64, refuse_at: u64| {
        let (job, budget) = (
            Job::refusing(refuse_at),
            Budget {
                limit,
                used: Cell::new(0),
            },
        );
        let made = flattened(size, &old, &budget, JobContext::new(&job));
        (made, job)
    };
    let (made, job) = run(u64::MAX, 0);
    let doc = fresh();
    let control = DrJobControl::default();
    match made {
        Ok((band, bytes)) => {
            same_band(&fresh().projection_band().unwrap(), &band, &case);
            assert!(
                live(&doc, u64::MAX, Some(&control)).unwrap() == bytes,
                "{case}: bytes"
            );
        }
        Err(why) => assert_eq!(
            live(&doc, u64::MAX, Some(&control)).unwrap_err(),
            why,
            "{case}"
        ),
    }
    assert_eq!(control.checkpoints(), job.seen.get(), "{case}: checkpoints");
    let all = job.seen.get();
    let mut r = Draw(seed ^ 0x77);
    for _ in 0..cancels {
        let at = 1 + r.to(all);
        let (made, job) = run(u64::MAX, at);
        assert_eq!(
            made.err().as_deref(),
            Some(CANCELLED),
            "{case}: cancel at {at}"
        );
        let doc = fresh();
        let pointer = doc.0 as usize;
        let (answer, control) = controlled(at, |control| {
            live(
                unsafe { &*(pointer as *const DrDocument) },
                u64::MAX,
                Some(control),
            )
        });
        assert_eq!(answer.unwrap_err(), CANCELLED, "{case}: cancel at {at}");
        assert_eq!(
            control.checkpoints(),
            job.seen.get(),
            "{case}: cancel at {at}"
        );
    }
    // Budgets from none to enough: the sentence, at the same checkpoint.
    if what & GROUPS != 0 {
        // 0 is the production limit.
        let limit = 1 + r.to(4 * u64::from(size.0 * size.1));
        let (made, job) = run(limit, 0);
        let (doc, control) = (fresh(), DrJobControl::default());
        let answer = live(&doc, limit, Some(&control));
        assert_eq!(
            answer,
            made.map(|(_, bytes)| bytes),
            "{case}: budget {limit}"
        );
        assert_eq!(
            control.checkpoints(),
            job.seen.get(),
            "{case}: budget {limit}"
        );
    }
    true
}

/// `count` documents from `from` on, over four threads; how many the oracle read.
pub fn all_hold(from: u64, count: u64, what: impl Fn(u64) -> u32 + Sync, cancels: u64) -> u64 {
    let read = AtomicU64::new(0);
    std::thread::scope(|scope| {
        for t in 0..4 {
            let (read, what) = (&read, &what);
            scope.spawn(move || {
                for seed in (from + t..from + count).step_by(4) {
                    let held = holds(seed, what(seed), cancels);
                    read.fetch_add(held.into(), Ordering::Relaxed);
                }
            });
        }
    });
    read.into_inner()
}
