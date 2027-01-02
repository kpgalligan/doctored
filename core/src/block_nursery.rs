//! [`Nursery`]: what a call into Blood makes, held until it ends (`block.rs`, "The nursery"), and the calls Blood makes of it.

use std::cell::{Cell, RefCell};
use std::marker::PhantomData;
use std::ptr::NonNull;
use std::sync::atomic::Ordering;

use super::{release, Asked, Block, Head, Kind};

/// What a call into Blood makes, held until it ends (module doc). One call's, on its thread.
pub(crate) struct Nursery {
    made: RefCell<Vec<Block>>,
    plan: Plan,
    steps: Cell<u64>,
    /// Neither `Send` nor `Sync`.
    thread: PhantomData<*const ()>,
}

/// Where a test wants a call to go wrong, by the how-manieth thing Blood asks of the nursery, from 1; 0 is nowhere.
#[derive(Clone, Copy, Default)]
pub(super) struct Plan {
    pub trap: u64,
    pub refuse: u64,
}

thread_local! {
    pub(super) static PLAN: Cell<Plan> = const { Cell::new(Plan { trap: 0, refuse: 0 }) };
}

/// What `make` answers for a trap: no address, and no refusal.
pub(crate) const TRAP: u64 = u64::MAX;

impl Nursery {
    pub(crate) fn new() -> Self {
        Nursery {
            made: RefCell::default(),
            plan: PLAN.get(),
            steps: Cell::new(0),
            thread: PhantomData,
        }
    }

    /// The nursery as Blood hands it back. The number is good while `self` stays where it is.
    pub(crate) fn number(&self) -> u64 {
        std::ptr::from_ref(self) as usize as u64
    }

    /// A handle of the block `number` that this call made, which outlives the nursery.
    pub(crate) fn take(&self, number: u64, kind: Kind) -> Block {
        let made = self.made.borrow();
        // What a call answers is what it made last, or nearly.
        let block = made.iter().rev().find(|block| block.number() == number);
        let block = block.expect("a call answers a block that it made");
        block.check(kind);
        block.clone()
    }

    fn step(&self) -> u64 {
        self.steps.set(self.steps.get() + 1);
        self.steps.get()
    }

    /// Holds what `make` makes, and answers its number; 0 when memory is refused.
    pub(crate) fn hold(&self, make: impl FnOnce() -> Option<Block>) -> u64 {
        let step = self.step();
        if step == self.plan.trap {
            return TRAP;
        }
        let mut made = self.made.borrow_mut();
        if step == self.plan.refuse || made.try_reserve(1).is_err() {
            return 0;
        }
        let Some(block) = make() else {
            return 0;
        };
        let number = block.number();
        made.push(block);
        number
    }

    fn discard(&self, number: u64) -> i32 {
        if self.step() == self.plan.trap {
            return 0;
        }
        let mut made = self.made.borrow_mut();
        let Some(at) = made.iter().rposition(|block| block.number() == number) else {
            return 0;
        };
        drop(made.swap_remove(at));
        1
    }
}

/// The nursery behind a number.
///
/// # Safety
/// `number` is [`Nursery::number`]'s of one that outlives the call.
pub(crate) unsafe fn nursery<'a>(number: u64) -> &'a Nursery {
    // SAFETY: the caller's.
    unsafe { &*(number as usize as *const Nursery) }
}

// None of the four may unwind into Blood: none of them can panic but on a broken count, which Blood is told of instead.

#[no_mangle]
extern "C" fn drb_block_make(at: u64, asked: &Asked) -> u64 {
    // SAFETY: Blood has the number from the export's own parameter, for which the adapter passes a live nursery's.
    unsafe { nursery(at) }.hold(|| Block::make(*asked))
}

#[no_mangle]
extern "C" fn drb_block_retain(at: u64, block: u64) -> i32 {
    // SAFETY: as above; `block` is one whose kind Blood has just read, held by the nursery or by a caller's plane.
    let (nursery, head) = unsafe { (nursery(at), &*(block as usize as *const Head)) };
    if nursery.step() == nursery.plan.trap {
        return 0;
    }
    head.strong.fetch_add(1, Ordering::Relaxed);
    1
}

#[no_mangle]
extern "C" fn drb_block_release(block: u64) -> i32 {
    let Some(head) = NonNull::new(block as usize as *mut Head) else {
        return 0;
    };
    // SAFETY: Blood gives back the count of the child it has just replaced.
    i32::from(unsafe { release(head) })
}

#[no_mangle]
extern "C" fn drb_block_discard(at: u64, block: u64) -> i32 {
    // SAFETY: as `drb_block_make`'s.
    unsafe { nursery(at) }.discard(block)
}
