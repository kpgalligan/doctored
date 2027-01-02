//! What `blood/composite_walk.blood` calls of its host, a [`Walk`] (`composite_walk`). Each function is the service's of the same name; it answers 1, or 0 when the walk
//! refused or panicked.
//!
//! SAFETY, for all: the context is a `Hosted<Walk>` that `Walk::run` holds for the call, and Blood lends each slice for the call alone, the mutable ones
//! disjoint from the rest.

use crate::blood_host::{hosted, lent, lent_mut, Hosted};
use crate::composite_walk::{Entry, Facts, Walk, Window};
use crate::doc::LayerKind;
use crate::doc_group::Unit;
use crate::style_composite::Run;
use crate::style_knockout::KnockoutBackdrop;

/// The `Hosted` behind a context.
unsafe fn walk<'a>(context: u64) -> &'a Hosted<'a, Walk<'a>> {
    unsafe { hosted(context) }
}

/// What a walk's knockouts show, as it lends them: an empty plane is none.
unsafe fn shown<'a>(
    shallow: *const [f32; 4],
    shallow_len: usize,
    deep: *const [f32; 4],
    deep_len: usize,
) -> KnockoutBackdrop<'a> {
    let plane = |at, len| (len > 0).then(|| unsafe { lent(at, len) });
    KnockoutBackdrop {
        shallow: plane(shallow, shallow_len),
        deep: plane(deep, deep_len),
    }
}

#[no_mangle]
extern "C" fn drb_host_stack_begin(context: u64, nest: u32) -> i32 {
    unsafe { walk(context) }.call(|walk| walk.begin(nest as u16))
}

#[no_mangle]
extern "C" fn drb_host_stack_offer(
    context: u64,
    on: &Window,
    shallow: *const [f32; 4],
    shallow_len: usize,
    deep: *const [f32; 4],
    deep_len: usize,
) -> i32 {
    let shown = unsafe { shown(shallow, shallow_len, deep, deep_len) };
    unsafe { walk(context) }.call(|walk| walk.offer(*on, shown))
}

#[no_mangle]
extern "C" fn drb_host_stack_captured(context: u64, stop: &mut bool) -> i32 {
    unsafe { walk(context) }.call(|walk| {
        *stop = walk.env.capture.is_some_and(|c| c.is_filled());
        Ok(())
    })
}

#[no_mangle]
extern "C" fn drb_host_stack_charge(context: u64, pixels: u64) -> i32 {
    unsafe { walk(context) }.call(|walk| walk.charge(pixels))
}

#[no_mangle]
extern "C" fn drb_host_stack_pass(
    context: u64,
    on: &Window,
    start: u64,
    base: u64,
    nest: u32,
    shallow: *const [f32; 4],
    shallow_len: usize,
    deep: *const [f32; 4],
    deep_len: usize,
    acc: *mut [f32; 4],
    len: usize,
    plain: &mut bool,
) -> i32 {
    let (host, acc) = unsafe { (walk(context), lent_mut(acc, len)) };
    let shown = unsafe { shown(shallow, shallow_len, deep, deep_len) };
    let unit = Unit {
        start: start as usize,
        idx: base as usize,
    };
    host.call(|walk| {
        *plain = walk.pass(acc, *on, unit, nest as u16, shown)?;
        Ok(())
    })
}

#[no_mangle]
extern "C" fn drb_host_stack_render(
    context: u64,
    on: &Window,
    start: u64,
    base: u64,
    nest: u32,
    found: &mut bool,
) -> i32 {
    let unit = Unit {
        start: start as usize,
        idx: base as usize,
    };
    unsafe { walk(context) }.call(|walk| {
        *found = walk.render(*on, unit, nest as u16)?;
        Ok(())
    })
}

/// 0 where nothing was rendered of the group.
#[no_mangle]
extern "C" fn drb_host_stack_rendered(context: u64, index: u64, facts: &mut Facts) -> u64 {
    let mut pixels = 0;
    unsafe { walk(context) }.call(|walk| {
        walk.layer(index as usize, |layer| {
            if layer.kind != LayerKind::Group {
                let entry = Entry::of(layer, false);
                (pixels, *facts) = (entry.pixels, entry.facts);
            }
        });
        Ok(())
    });
    pixels
}

#[no_mangle]
extern "C" fn drb_host_stack_done(context: u64) -> i32 {
    unsafe { walk(context) }.call(|walk| {
        walk.done();
        Ok(())
    })
}

#[no_mangle]
extern "C" fn drb_host_stack_dress(context: u64, index: u64, styled: bool, shows: &mut u32) -> i32 {
    unsafe { walk(context) }.call(|walk| {
        *shows = walk.dress(index as usize, styled);
        Ok(())
    })
}

#[no_mangle]
extern "C" fn drb_host_stack_styled(
    context: u64,
    on: &Window,
    base: u64,
    end: u64,
    opacity: f32,
    run: u32,
    shallow: *const [f32; 4],
    shallow_len: usize,
    deep: *const [f32; 4],
    deep_len: usize,
    acc: *mut [f32; 4],
    len: usize,
) -> i32 {
    let (host, acc) = unsafe { (walk(context), lent_mut(acc, len)) };
    let shown = unsafe { shown(shallow, shallow_len, deep, deep_len) };
    host.call(|walk| walk.styled(acc, *on, Run::new(base, end, run), opacity, shown))
}

#[no_mangle]
extern "C" fn drb_host_stack_unit(
    context: u64,
    on: &Window,
    base: u64,
    end: u64,
    opacity: f32,
    run: u32,
    acc: *mut [f32; 4],
    len: usize,
) -> i32 {
    let (host, acc) = unsafe { (walk(context), lent_mut(acc, len)) };
    host.call(|walk| walk.unit(acc, *on, Run::new(base, end, run), opacity))
}

/// The plane's block, 0 for none; `answer` is the status.
#[no_mangle]
extern "C" fn drb_host_stack_mask(context: u64, index: u64, answer: &mut i32) -> u64 {
    let mut plane = 0;
    *answer = unsafe { walk(context) }.call(|walk| {
        plane = walk.mask(index as usize)?;
        Ok(())
    });
    plane
}

#[no_mangle]
extern "C" fn drb_host_stack_reaches(
    context: u64,
    on: &Window,
    index: u64,
    outside: &mut bool,
) -> i32 {
    unsafe { walk(context) }.call(|walk| {
        *outside = walk.reaches(*on, index as usize)?;
        Ok(())
    })
}

#[no_mangle]
extern "C" fn drb_host_stack_outside(
    context: u64,
    x: i64,
    y: i64,
    out: *mut u8,
    len: usize,
) -> i32 {
    let (host, out) = unsafe { (walk(context), lent_mut(out, len)) };
    host.call(|walk| walk.outside(x, y, out))
}

#[no_mangle]
extern "C" fn drb_host_stack_guide(
    context: u64,
    on: &Window,
    acc: *const [f32; 4],
    len: usize,
) -> i32 {
    let (host, acc) = unsafe { (walk(context), lent(acc, len)) };
    host.call(|walk| walk.guide(acc, *on))
}

#[no_mangle]
extern "C" fn drb_host_stack_adjust(
    context: u64,
    on: &Window,
    rgb: *mut [f32; 3],
    len: usize,
    at: *const u32,
    count: usize,
    y: u32,
) -> i32 {
    let (host, rgb) = unsafe { (walk(context), lent_mut(rgb, len)) };
    let at = unsafe { lent(at, count) };
    host.call(|walk| walk.adjust(*on, rgb, at, y))
}

/// The raster's block; `answer` is the status.
#[no_mangle]
extern "C" fn drb_host_stack_framed(
    context: u64,
    on: &Window,
    over: &Window,
    acc: *const [f32; 4],
    len: usize,
    answer: &mut i32,
) -> u64 {
    let (host, acc, mut pixels) = (unsafe { walk(context) }, unsafe { lent(acc, len) }, 0);
    *answer = host.call(|walk| {
        pixels = walk.framed(*on, *over, acc)?;
        Ok(())
    });
    pixels
}
