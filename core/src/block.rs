//! Counted blocks: the memory a document keeps, in a layout Rust and Blood both know, so that either side holds, reads and lets
//! go of it in place (`blood/block.blood` is the other half). `tile_store` is the first to use them.
//!
//! **The block.** A [`Head`] of 64 bytes and a body, each an allocation of its own. The head has the two counts, what the block
//! is ([`Kind`]), and where its body is and how long. A body that starts with handles of other blocks, its children, has them
//! zeroed when it is made (0 is "none yet"). The body lives while there is a strong handle and the head while there is any
//! handle, so a weak one keeps 64 bytes and never the samples, and the head's address names the block for as long as anyone
//! remembers it. A tile's samples alone in their allocation take what they did in a `Box<[S]>`; behind the head, a 256 KiB tile
//! would take 6 % more.
//!
//! **The counts** are `Arc`'s, with its orderings: every strong handle together holds one weak one. They are Rust's, and Blood asks
//! for them; so is the memory, from Rust's allocator. Nothing else in a block changes once the call that made it has ended, which
//! is what makes a handle `Send` and `Sync`.
//!
//! **The nursery.** A trap in Blood frees nothing that the call owned, so Blood owns no block. What a call makes belongs to its
//! [`Nursery`], a list the Rust adapter holds, and what lives on is what the adapter takes ([`Nursery::take`]) or what such a block
//! holds. The nursery lets go of everything when it is dropped, whether the call finished, refused, was cancelled or trapped.
//!
//! **What keeps it safe.** A handle in Blood is a number: nothing but the rules in `blood/block.blood` stops one from outliving
//! its nursery. What would go wrong is made loud. A head whose last strong handle went says [`GONE`], a freed one [`FREED`], and
//! every read in Blood, and in a debug build every read here, checks the kind. A release with nothing to release is refused. Each
//! live block is counted ([`live`]), and every test binary ends by looking that none is left (`tests/common/blocks_left.rs`).
//!
//! Counted blocks for document memory: `Head`, `Block` (a strong handle), `WeakBlock`, `Foreign` (a Rust object as a block), and
//! `Nursery`, what a Blood call's blocks belong to until it ends.

use std::alloc::{alloc, alloc_zeroed, dealloc, Layout};
use std::mem::{size_of, ManuallyDrop};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::Arc;

/// What a block is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub(crate) enum Kind {
    /// Row-major samples without padding.
    Tile = 1,
    /// The handles of a plane's tiles in index order, and nothing else.
    Plane = 2,
    /// A plane or a picture under an identity of its own (`raster::Held`).
    Raster = 3,
    /// One entry of a stack: handles, then its plain data (`doc_block::LayerBody`).
    Layer = 4,
    /// A canvas and its stack (`doc_block`, "The blocks").
    Document = 5,
    /// A name's bytes, UTF-8 and never none.
    Text = 6,
    /// A Rust object ([`Foreign`]).
    Foreign = 7,
    /// A named plane beside the stack (`doc_block::ChannelBody`).
    Channel = 8,
}

/// A head's kind once its last strong handle went and its body with it.
const GONE: u32 = 0x474F_4E45;
/// A head's kind once its memory went.
const FREED: u32 = 0xDEAD_B10C;

/// A block's head. Blood reads everything after the counts as `block.Facts`.
#[repr(C, align(64))]
pub(crate) struct Head {
    strong: AtomicU64,
    weak: AtomicU64,
    kind: u32,
    /// How many handles the body starts with.
    children: u32,
    /// The body's bytes.
    bytes: u64,
    body: *mut u8,
    /// The how-manieth block of the process this is.
    serial: u64,
    /// The size in pixels of a tile, a plane, a raster or a picture a foreign block lends, and its sample's in bytes; 0 elsewhere,
    /// but for an object's type ([`name_of`]) and a text's sample.
    width: u32,
    height: u32,
    size: u32,
    /// The body's alignment, which its allocation is given back with.
    align: u32,
}

const _: () = assert!(size_of::<Head>() == 64 && size_of::<*mut u8>() == 8);

/// What a block is asked to be (`block.Asked`).
#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct Asked {
    kind: u32,
    children: u32,
    bytes: u64,
    width: u32,
    height: u32,
    size: u32,
    unused: u32,
}

/// A Rust object a block stands for, and how it is dropped (`block.Lent`).
#[repr(C)]
struct Foreign {
    object: *const (),
    drop: unsafe fn(&Foreign),
    /// The samples the object lends, for Blood to read where they lie, and their bytes; none for an object that lends none. They stay
    /// where they are while the block lives: it holds the object, which nothing writes.
    samples: *const u8,
    bytes: u64,
}

/// Live blocks and heads, and every block made.
static LIVE: AtomicI64 = AtomicI64::new(0);
static HEADS: AtomicI64 = AtomicI64::new(0);
static MADE: AtomicU64 = AtomicU64::new(0);

/// How many blocks have a strong handle, and how many heads are not freed, in the whole process.
#[doc(hidden)]
pub fn live() -> (i64, i64) {
    (LIVE.load(Ordering::SeqCst), HEADS.load(Ordering::SeqCst))
}

/// A strong handle: the block and everything it holds live while this does.
#[repr(transparent)]
pub(crate) struct Block(NonNull<Head>);

// SAFETY: a block's contents do not change once the call that made it has ended, its counts are atomic, and a foreign block's
// object is `Send + Sync` ([`Block::foreign`]), so it may be read and dropped on any thread.
unsafe impl Send for Block {}
unsafe impl Sync for Block {}

/// `bytes` with `align`, a power of two no larger than 8.
fn layout(bytes: u64, align: u32) -> Option<Layout> {
    Layout::from_size_align(usize::try_from(bytes).ok()?, align as usize).ok()
}

/// A type by 64 bits of its name for itself, in the places of a size no object has.
fn name_of<T: 'static>() -> (u32, u32) {
    struct Said(u64);
    impl std::hash::Hasher for Said {
        fn finish(&self) -> u64 {
            self.0
        }
        fn write(&mut self, bytes: &[u8]) {
            bytes.iter().for_each(|&b| self.write_u64(b.into()));
        }
        fn write_u64(&mut self, part: u64) {
            self.0 = self.0.rotate_left(8) ^ part;
        }
    }
    let mut said = Said(0);
    std::hash::Hash::hash(&std::any::TypeId::of::<T>(), &mut said);
    (said.0 as u32, (said.0 >> 32) as u32)
}

/// The alignment a body of `size`-byte samples is allocated with: the sample type's own, so that a `Box<[S]>` can be one.
fn sample_align(size: u32) -> u32 {
    match size {
        2 | 8 | 10 => 2,
        16 => 4,
        _ => 1,
    }
}

/// A new head over `body`, with one strong handle; `None` when its memory is refused.
fn head(asked: Asked, body: *mut u8, align: u32) -> Option<Block> {
    // SAFETY: the layout is a `Head`'s, which is not empty, and the write is to memory that holds one.
    unsafe {
        let at = NonNull::new(alloc(Layout::new::<Head>()).cast::<Head>())?;
        at.write(Head {
            strong: AtomicU64::new(1),
            weak: AtomicU64::new(1),
            kind: asked.kind,
            children: asked.children,
            bytes: asked.bytes,
            body,
            serial: MADE.fetch_add(1, Ordering::Relaxed),
            width: asked.width,
            height: asked.height,
            size: asked.size,
            align,
        });
        LIVE.fetch_add(1, Ordering::Relaxed);
        HEADS.fetch_add(1, Ordering::Relaxed);
        Some(Block(at))
    }
}

impl Block {
    /// A block as Blood asks for it. The samples of a tile and the bytes of a text are not written yet; the others' children are none.
    fn make(asked: Asked) -> Option<Block> {
        debug_assert!(asked.kind != Kind::Foreign as u32);
        let samples = [Kind::Tile as u32, Kind::Text as u32].contains(&asked.kind);
        let align = if samples { sample_align(asked.size) } else { 8 };
        let body = layout(asked.bytes, align).filter(|l| l.size() > 0)?;
        // SAFETY: the layout is not empty, and the memory goes back with it when the head is refused.
        unsafe {
            let at = if samples {
                alloc(body)
            } else {
                alloc_zeroed(body)
            };
            if at.is_null() {
                return None;
            }
            let made = head(asked, at, align);
            if made.is_none() {
                dealloc(at, body);
            }
            made
        }
    }

    /// A tile over samples that are ready. `S` is one of `tile_store`'s six, so the box's alignment is `sample_align`'s.
    pub(crate) fn tile<S: Copy>(width: u32, height: u32, samples: Box<[S]>) -> Block {
        let size = size_of::<S>() as u32;
        assert!(!samples.is_empty() && sample_align(size) as usize == align_of::<S>());
        let asked = Asked {
            kind: Kind::Tile as u32,
            children: 0,
            bytes: size_of_val(&*samples) as u64,
            width,
            height,
            size,
            unused: 0,
        };
        let made = head(
            asked,
            samples.as_ptr().cast_mut().cast(),
            sample_align(size),
        );
        let made = made.unwrap_or_else(|| std::alloc::handle_alloc_error(Layout::new::<Head>()));
        // The block frees them from here on, with the layout the box would have.
        std::mem::forget(samples);
        made
    }

    /// A Rust object as a block, which holds one of its counts and knows its type. The object comes back as the same `Arc`
    /// ([`Block::shared`]).
    pub(crate) fn foreign<T: Send + Sync + 'static>(object: Arc<T>) -> Option<Block> {
        let (a, b) = name_of::<T>();
        Self::standing_for(object, (a, b, 0), (std::ptr::null(), 0))
    }

    /// [`Self::foreign`] of an object that tells Blood what it asks of it: `told` are the records it keeps, `#[repr(C)]` as Blood has them.
    pub(crate) fn telling<T: Send + Sync + 'static, R>(
        object: Arc<T>,
        told: impl FnOnce(&T) -> &[R],
    ) -> Option<Block> {
        let (a, b) = name_of::<T>();
        let records = told(&object);
        let told = (records.as_ptr().cast(), size_of_val(records) as u64);
        Self::standing_for(object, (a, b, 0), told)
    }

    /// The object of a [`Self::foreign`] where it lies.
    pub(crate) fn value<T: Send + Sync + 'static>(&self) -> &T {
        self.check(Kind::Foreign);
        let head = self.head();
        let whose = (head.width, head.height);
        assert!(head.size == 0 && whose == name_of::<T>(), "another object");
        // SAFETY: the block was made of an `Arc<T>`, whose count it holds.
        unsafe { self.object_ref() }
    }

    /// The object of a [`Self::foreign`], with a count of its own.
    pub(crate) fn shared<T: Send + Sync + 'static>(&self) -> Arc<T> {
        let _: &T = self.value();
        // SAFETY: it is a `T`'s, as the line above asked.
        unsafe { self.object() }
    }

    /// [`Self::foreign`] of a picture of `width` x `height` samples of `size` bytes, which Blood reads where the object keeps them:
    /// `samples` are the bytes it lends, the picture's row by row and perhaps more.
    pub(crate) fn lending<T: Send + Sync>(
        object: Arc<T>,
        (width, height, size): (u32, u32, u32),
        samples: impl FnOnce(&T) -> &[u8],
    ) -> Option<Block> {
        let lent = samples(&object);
        let needed = u128::from(width) * u128::from(height) * u128::from(size);
        assert!(size > 0 && lent.len() as u128 >= needed);
        assert!(lent
            .as_ptr()
            .addr()
            .is_multiple_of(sample_align(size) as usize));
        let lent = (lent.as_ptr(), lent.len() as u64);
        Self::standing_for(object, (width, height, size), lent)
    }

    fn standing_for<T: Send + Sync>(
        object: Arc<T>,
        (width, height, size): (u32, u32, u32),
        (samples, lent): (*const u8, u64),
    ) -> Option<Block> {
        /// Gives back the count `foreign` took.
        unsafe fn let_go<T>(body: &Foreign) {
            // SAFETY: the pointer is the one `into_raw` answered for this `T`, and this is the one call for it.
            drop(unsafe { Arc::from_raw(body.object.cast::<T>()) });
        }
        let object = Arc::into_raw(object);
        let body = Foreign {
            object: object.cast(),
            drop: let_go::<T>,
            samples,
            bytes: lent,
        };
        let made = Self::around(body, (width, height, size));
        if made.is_none() {
            // SAFETY: as `let_go`'s, which nobody will call.
            drop(unsafe { Arc::from_raw(object) });
        }
        made
    }

    /// Shared bytes as a block that lends them, which holds one of their counts.
    pub(crate) fn packet(bytes: Arc<[u8]>) -> Option<Block> {
        unsafe fn let_go(body: &Foreign) {
            // SAFETY: the address and the length are of what `into_raw` answered, and this is the one call for it.
            drop(unsafe { Arc::from_raw(packet(body)) });
        }
        let object = Arc::into_raw(bytes);
        let body = Foreign {
            object: object.cast(),
            drop: let_go,
            samples: object.cast(),
            bytes: object.len() as u64,
        };
        let made = Self::around(body, (0, 0, 1));
        if made.is_none() {
            // SAFETY: as `let_go`'s, which nobody will call.
            drop(unsafe { Arc::from_raw(object) });
        }
        made
    }

    /// The bytes of a [`Self::packet`] where they lie.
    pub(crate) fn lent_bytes(&self) -> &[u8] {
        self.check(Kind::Foreign);
        let head = self.head();
        // No picture is so small.
        assert!(
            (head.width, head.height, head.size) == (0, 0, 1),
            "not a packet"
        );
        // SAFETY: a foreign body is a `Foreign`, and the block holds the count that keeps its bytes.
        unsafe { &*packet(&*head.body.cast::<Foreign>()) }
    }

    /// The bytes of a [`Self::packet`], with a count of their own.
    pub(crate) fn shared_bytes(&self) -> Arc<[u8]> {
        let object = std::ptr::from_ref(self.lent_bytes());
        // SAFETY: the bytes are those `into_raw` answered (`packet`), and the block holds a count of them.
        unsafe {
            Arc::increment_strong_count(object);
            Arc::from_raw(object)
        }
    }

    /// A block over `foreign`, written whole; on refusal the object keeps the count the body was given.
    fn around(foreign: Foreign, (width, height, size): (u32, u32, u32)) -> Option<Block> {
        let body = Layout::new::<Foreign>();
        let asked = Asked {
            kind: Kind::Foreign as u32,
            children: 0,
            bytes: body.size() as u64,
            width,
            height,
            size,
            unused: 0,
        };
        // SAFETY: the layout is a `Foreign`'s, which is written before anyone can read it; on refusal the memory goes back.
        unsafe {
            let at = NonNull::new(alloc(body).cast::<Foreign>())?;
            let Some(made) = head(asked, at.as_ptr().cast(), body.align() as u32) else {
                dealloc(at.as_ptr().cast(), body);
                return None;
            };
            at.write(foreign);
            Some(made)
        }
    }

    /// The object of a foreign block, with a count of its own.
    ///
    /// # Safety
    /// The block was made of an `Arc<T>`.
    pub(crate) unsafe fn object<T: Send + Sync>(&self) -> Arc<T> {
        // SAFETY: the object is the `Arc<T>`'s whose count this block holds.
        unsafe {
            let object = std::ptr::from_ref(self.object_ref::<T>());
            Arc::increment_strong_count(object);
            Arc::from_raw(object)
        }
    }

    /// The object of a foreign block where it lies.
    ///
    /// # Safety
    /// As [`Self::object`]'s.
    pub(crate) unsafe fn object_ref<T: Send + Sync>(&self) -> &T {
        self.check(Kind::Foreign);
        // SAFETY: a foreign body is a `Foreign`, and the block holds its object, the caller's `T`, for as long as it lives.
        unsafe { &*(*self.head().body.cast::<Foreign>()).object.cast::<T>() }
    }

    /// The body of a block of `kind`.
    ///
    /// # Safety
    /// A body of `kind` is a `T`, and the block is one of `kind`, written whole: what `Nursery::take` answers is.
    pub(crate) unsafe fn body<T>(&self, kind: Kind) -> &T {
        if cfg!(debug_assertions) {
            self.check(kind);
        }
        // SAFETY: the caller's, and the body lives while `self` does.
        unsafe { &*self.head().body.cast::<T>() }
    }

    /// The places for handles a body of `kind` starts with.
    pub(crate) fn places(&self, kind: Kind) -> &[Option<ManuallyDrop<Block>>] {
        self.check(kind);
        let (body, count) = (self.head().body, self.head().children as usize);
        assert!(count * 8 <= self.head().bytes as usize);
        // SAFETY: each place is a handle the block holds, or 0, which is `None`; the body lives while `self` does.
        unsafe { std::slice::from_raw_parts(body.cast(), count) }
    }

    /// `count` records `at` bytes behind the handles of a body of `kind`.
    ///
    /// # Safety
    /// They were written there as `T`s.
    pub(crate) unsafe fn records<T>(&self, kind: Kind, at: usize, count: usize) -> &[T] {
        self.check(kind);
        let head = self.head();
        let from = head.children as usize * 8 + at;
        assert!(from + count * size_of::<T>() <= head.bytes as usize);
        assert!(from.is_multiple_of(align_of::<T>()) && align_of::<T>() <= head.align as usize);
        // SAFETY: the caller's, inside the body by the lines above, which lives while `self` does.
        unsafe { std::slice::from_raw_parts(head.body.add(from).cast(), count) }
    }

    /// A name's bytes as a block; `None` when memory is refused.
    pub(crate) fn text(text: &str) -> Option<Block> {
        let made = Self::make(Asked {
            kind: Kind::Text as u32,
            children: 0,
            bytes: text.len() as u64,
            width: 0,
            height: 0,
            size: 1,
            unused: 0,
        })?;
        // SAFETY: the body is as long, and nobody else has the block yet.
        unsafe {
            made.head()
                .body
                .copy_from_nonoverlapping(text.as_ptr(), text.len())
        };
        Some(made)
    }

    /// The name of a text block.
    pub(crate) fn name(&self) -> &str {
        // SAFETY: a text's body is its bytes.
        let bytes = unsafe { self.records(Kind::Text, 0, self.head().bytes as usize) };
        std::str::from_utf8(bytes).expect("a name is made of a text")
    }

    /// Weak handles, without the one the strong ones share.
    pub(crate) fn weak_count(&self) -> usize {
        self.head().weak.load(Ordering::Relaxed) as usize - 1
    }

    fn head(&self) -> &Head {
        // SAFETY: a strong handle keeps the head, and nothing in it but the atomics changes meanwhile.
        unsafe { self.0.as_ref() }
    }

    pub(crate) fn check(&self, kind: Kind) {
        let found = self.head().kind;
        assert!(
            found == kind as u32,
            "a block of kind {found:#x}, not {kind:?}"
        );
    }

    /// The head's address, which no other block has while anyone holds this one, weakly or not.
    pub(crate) fn address(&self) -> usize {
        self.0.as_ptr() as usize
    }

    /// The block as Blood takes it. The number is good while `self` is.
    pub(crate) fn number(&self) -> u64 {
        self.address() as u64
    }

    pub(crate) fn dimensions(&self) -> (u32, u32) {
        (self.head().width, self.head().height)
    }

    /// The body's bytes.
    pub(crate) fn bytes(&self) -> u64 {
        self.head().bytes
    }

    /// A tile's samples.
    ///
    /// # Safety
    /// The block is a tile of `S`, all of it written.
    pub(crate) unsafe fn samples<S>(&self) -> &[S] {
        let head = self.head();
        if cfg!(debug_assertions) {
            self.check(Kind::Tile);
            assert_eq!(head.size as usize, size_of::<S>());
        }
        // SAFETY: the body is `bytes` of them, aligned for them, and lives while `self` does.
        unsafe {
            std::slice::from_raw_parts(head.body.cast::<S>(), head.bytes as usize / size_of::<S>())
        }
    }

    /// Where the handles of a plane of `size`-byte samples are, every one of them given, and how many. They stay there while the
    /// block does.
    pub(crate) fn children(&self, size: usize) -> (NonNull<Block>, usize) {
        self.check(Kind::Plane);
        let (head, count) = (self.head(), self.head().children as usize);
        assert_eq!(head.size as usize, size);
        let at = NonNull::new(head.body.cast::<Block>()).expect("a plane has a body");
        // SAFETY: a plane's body is its handles, each a number that is 0 until it is given.
        let handles = unsafe { std::slice::from_raw_parts(at.as_ptr().cast::<usize>(), count) };
        assert!(
            handles.iter().all(|handle| *handle != 0),
            "a plane without a tile"
        );
        (at, count)
    }

    /// A sample's bytes.
    pub(crate) fn sample_size(&self) -> usize {
        self.head().size as usize
    }

    pub(crate) fn downgrade(&self) -> WeakBlock {
        self.head().weak.fetch_add(1, Ordering::Relaxed);
        WeakBlock(self.0)
    }

    pub(crate) fn ptr_eq(a: &Self, b: &Self) -> bool {
        a.0 == b.0
    }
}

impl Clone for Block {
    fn clone(&self) -> Self {
        // `Relaxed` as `Arc::clone`: whoever clones already holds a handle.
        self.head().strong.fetch_add(1, Ordering::Relaxed);
        Block(self.0)
    }
}

impl Drop for Block {
    fn drop(&mut self) {
        // SAFETY: this handle's count is given back once, here.
        assert!(
            unsafe { release(self.0) },
            "a block was released more often than it was held"
        );
    }
}

/// What a packet's `into_raw` answered.
fn packet(body: &Foreign) -> *const [u8] {
    std::ptr::slice_from_raw_parts(body.object.cast::<u8>(), body.bytes as usize)
}

/// Gives back one strong count; the last frees the body, and everything it held. False when there was none to give back.
///
/// # Safety
/// The head is not freed, and the count is the caller's to give.
unsafe fn release(at: NonNull<Head>) -> bool {
    // SAFETY: the head lives until the weak count the strong handles share goes, at the end.
    unsafe {
        let head = at.as_ptr();
        match (*head).strong.fetch_sub(1, Ordering::Release) {
            0 => {
                (*head).strong.store(0, Ordering::Relaxed);
                return false;
            }
            1 => {}
            _ => return true,
        }
        // Everything done through the other handles happens before the body goes (`Arc`'s fence; a load is what
        // ThreadSanitizer knows).
        (*head).strong.load(Ordering::Acquire);
        let kind = (*head).kind;
        let body = (*head).body;
        // A stale strong handle finds this instead of its kind. Volatile, so that it is written though nobody here reads it.
        std::ptr::addr_of_mut!((*head).kind).write_volatile(GONE);
        for k in 0..(*head).children as usize {
            if let Some(child) = *body.cast::<Option<NonNull<Head>>>().add(k) {
                assert!(
                    release(child),
                    "a block's child was released more often than it was held"
                );
            }
        }
        if kind == Kind::Foreign as u32 {
            let foreign = body.cast::<Foreign>().read();
            (foreign.drop)(&foreign);
        }
        let layout = layout((*head).bytes, (*head).align).expect("the layout it was made with");
        dealloc(body, layout);
        LIVE.fetch_sub(1, Ordering::Relaxed);
        release_weak(at);
    }
    true
}

/// Gives back one weak count; the last frees the head.
///
/// # Safety
/// The head is not freed, and the count is the caller's to give.
unsafe fn release_weak(at: NonNull<Head>) {
    // SAFETY: as `release`; after the last count nobody has the address.
    unsafe {
        let head = at.as_ptr();
        if (*head).weak.fetch_sub(1, Ordering::Release) != 1 {
            return;
        }
        (*head).weak.load(Ordering::Acquire);
        std::ptr::addr_of_mut!((*head).kind).write_volatile(FREED);
        std::ptr::addr_of_mut!((*head).body).write_volatile(std::ptr::null_mut());
        dealloc(head.cast(), Layout::new::<Head>());
        HEADS.fetch_sub(1, Ordering::Relaxed);
    }
}

/// A handle that keeps the head and not the body: what a memo and a cache know a block by.
pub(crate) struct WeakBlock(NonNull<Head>);

// SAFETY: as `Block`'s; a weak handle reads nothing but the counts.
unsafe impl Send for WeakBlock {}
unsafe impl Sync for WeakBlock {}

impl WeakBlock {
    /// The strong and the weak count, and never the whole head: the rest of it changes when the last strong handle goes.
    fn counts(&self) -> (&AtomicU64, &AtomicU64) {
        // SAFETY: a weak handle keeps the head, and the counts are atomic.
        unsafe { (&(*self.0.as_ptr()).strong, &(*self.0.as_ptr()).weak) }
    }

    /// The block's address while it lived, which no other has while this handle does.
    pub(crate) fn address(&self) -> usize {
        self.0.as_ptr() as usize
    }

    pub(crate) fn alive(&self) -> bool {
        self.counts().0.load(Ordering::Relaxed) > 0
    }

    /// A strong handle, unless the last one has gone.
    pub(crate) fn upgrade(&self) -> Option<Block> {
        let held = |count: u64| (count > 0).then_some(count + 1);
        self.counts()
            .0
            .try_update(Ordering::Acquire, Ordering::Relaxed, held)
            .ok()
            .map(|_| Block(self.0))
    }
}

impl Clone for WeakBlock {
    fn clone(&self) -> Self {
        self.counts().1.fetch_add(1, Ordering::Relaxed);
        WeakBlock(self.0)
    }
}

impl Drop for WeakBlock {
    fn drop(&mut self) {
        // SAFETY: this handle's count is given back once, here.
        unsafe { release_weak(self.0) };
    }
}

#[path = "block_nursery.rs"]
mod nursery;
pub(crate) use nursery::{nursery, Nursery, TRAP};

#[doc(hidden)]
#[path = "block_probe.rs"]
pub mod probe;
