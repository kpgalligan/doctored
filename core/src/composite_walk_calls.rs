//! What `blood/composite_walk.blood` calls of its host, a [`Walk`] (`composite_walk`). Each function is the service's of the same name; it answers 1, or 0 when the walk
//! refused or panicked.
//!
//! SAFETY, for all: the context is a `Hosted<Walk>` that `Walk::run` holds for the call, and Blood lends each slice for the call alone, the mutable ones
//! disjoint from the rest.

use crate::blood_host::{hosted, lent, lent_mut, Hosted};
use crate::composite_walk::{Entry, Facts, Walk};
use crate::doc::LayerKind;
use crate::doc_group::Unit;

/// The `Hosted` behind a context.
unsafe fn walk<'a>(context: u64) -> &'a Hosted<'a, Walk<'a>> {
    unsafe { hosted(context) }
}

#[no_mangle]
extern "C" fn drb_host_stack_level(
    context: u64,
    from: u64,
    to: u64,
    depth: u32,
    nest: u32,
    stop: &mut bool,
) -> i32 {
    unsafe { walk(context) }.call(|walk| {
        *stop = walk.level(from as usize..to as usize, depth, nest as u16)?;
        Ok(())
    })
}

#[no_mangle]
extern "C" fn drb_host_stack_captured(context: u64, stop: &mut bool) -> i32 {
    unsafe { walk(context) }.call(|walk| {
        *stop = walk.env.capture.is_some_and(|c| c.is_filled());
        Ok(())
    })
}

#[no_mangle]
extern "C" fn drb_host_stack_pass(
    context: u64,
    start: u64,
    base: u64,
    nest: u32,
    acc: *mut [f32; 4],
    len: usize,
    plain: &mut bool,
) -> i32 {
    let (host, acc) = unsafe { (walk(context), lent_mut(acc, len)) };
    let unit = Unit {
        start: start as usize,
        idx: base as usize,
    };
    host.call(|walk| {
        *plain = walk.pass(acc, unit, nest as u16)?;
        Ok(())
    })
}

#[no_mangle]
extern "C" fn drb_host_stack_render(
    context: u64,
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
        *found = walk.render(unit, nest as u16)?;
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
    base: u64,
    end: u64,
    opacity: f32,
    acc: *mut [f32; 4],
    len: usize,
) -> i32 {
    let (host, acc) = unsafe { (walk(context), lent_mut(acc, len)) };
    host.call(|walk| walk.styled(acc, base as usize, end as usize, opacity))
}

#[no_mangle]
extern "C" fn drb_host_stack_unit(
    context: u64,
    base: u64,
    end: u64,
    opacity: f32,
    acc: *mut [f32; 4],
    len: usize,
) -> i32 {
    let (host, acc) = unsafe { (walk(context), lent_mut(acc, len)) };
    host.call(|walk| walk.unit(acc, base as usize, end as usize, opacity))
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
extern "C" fn drb_host_stack_reaches(context: u64, index: u64, outside: &mut bool) -> i32 {
    unsafe { walk(context) }.call(|walk| {
        *outside = walk.reaches(index as usize)?;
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
extern "C" fn drb_host_stack_guide(context: u64, acc: *const [f32; 4], len: usize) -> i32 {
    let (host, acc) = unsafe { (walk(context), lent(acc, len)) };
    host.call(|walk| walk.guide(acc))
}

#[no_mangle]
extern "C" fn drb_host_stack_adjust(
    context: u64,
    rgb: *mut [f32; 3],
    len: usize,
    at: *const u32,
    count: usize,
    y: u32,
) -> i32 {
    let (host, rgb) = unsafe { (walk(context), lent_mut(rgb, len)) };
    let at = unsafe { lent(at, count) };
    host.call(|walk| walk.adjust(rgb, at, y))
}
