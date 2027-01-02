//! The byte document's two forms: a counted block that Blood reads and makes (`blood/document.blood`), and [`DocumentView`], the Rust
//! struct every reader here knows, made of it. [`DrDocument`] holds one of them, or both, and makes the other when it is first asked for.
//!
//! **Reading** goes through `Deref`, which makes the view of a document Blood made. **Writing** goes through `DerefMut`, which drops the
//! block first, so none outlives a change of what it was made from. **Blood** takes [`DrDocument::block`], which makes the block
//! of a document written here ("sealing" it) and keeps it beside the view.
//!
//! **Where they live.** Each in a `OnceLock` of the document's own, in place. Of two threads that ask for the missing one at once, one makes
//! it and the other waits; neither making asks for the other form's lock, so they cannot wait for each other. A clone takes the view
//! and costs what it did; a document with no view yet gives its block, which is one count.
//!
//! **The blocks.** A document's has handles of what it shares (`DocumentParts`), of its layers, bottom first, and of its channels, and then its
//! plain data, its guides and its samplers. A layer's and a channel's have their handles and their plain data. A name is a text block;
//! an empty one is none. What is still Rust's is a foreign block around its `Arc`, and comes back as the same `Arc`: a
//! layer's description, its style, its sources and its mask's memos, the document's profile, packets, comps and paths. So two states of a
//! document share whatever they shared, and a raster's identity, its weak handles and the keys of every cache are the same through both forms.
//!
//! **Room.** A document's figures count the spare room of its lists and names, and a clone has none. So a block records the
//! lists' room, and beside its layers the few names with any ([`Room`]); what Blood makes of a document is as its clone would be, and
//! records none. Nobody counts a comp's, and its comes back without.
//!
//! **No field is lost silently.** Both makings take both structs apart without `..`, so a new field does not compile until it crosses.
//! `tests/blood_document.rs` brings every field back at an odd value; and built with `--cfg two_forms` every document that is read has been
//! through its block since it was last written to, so any suite can be run that way.

use std::mem::{size_of, ManuallyDrop};
use std::ops::{Deref, DerefMut};
use std::sync::atomic::AtomicU64;
use std::sync::OnceLock;

use crate::block::{Block, Kind, Nursery};
use crate::blood;
use crate::composite_walk::Facts;
use crate::doc_block_seal::sealed;
use crate::doc_block_view::view_of;
use crate::doc_lock::AroundVector;

pub use crate::doc::DocumentView;

/// A layered document: canvas size plus an ordered layer stack ([`DocumentView`]'s fields), in the two forms of the module doc.
pub struct DrDocument {
    view: OnceLock<DocumentView>,
    block: OnceLock<Block>,
    /// What was last written to, until it is read: the block is made of it and the view of the block.
    #[cfg(two_forms)]
    written: std::sync::Mutex<Option<Box<DocumentView>>>,
}

/// How many documents were sealed, and how many views made of a block, in the whole process.
pub(crate) static SEALED: AtomicU64 = AtomicU64::new(0);
pub(crate) static VIEWED: AtomicU64 = AtomicU64::new(0);

/// Said, as a panic, where there is no memory for a block: neither form can be refused.
pub(crate) const NO_BLOCK: &str = "could not allocate a document's block";

impl DrDocument {
    /// A document Blood made.
    fn of_block(block: Block) -> Self {
        DrDocument {
            view: OnceLock::new(),
            block: block.into(),
            #[cfg(two_forms)]
            written: Default::default(),
        }
    }

    /// The document as Blood takes it, sealed if it is not yet. The block stays while nobody writes to `self`.
    pub(crate) fn block(&self) -> &Block {
        #[cfg(two_forms)]
        let _: &DocumentView = self;
        self.block.get_or_init(|| sealed(self))
    }

    /// The view of a document that has no block yet, for a question about one layer that should not make one: a plan may not allocate to ask.
    pub(crate) fn unsealed(&self) -> Option<&DocumentView> {
        self.view.get().filter(|_| self.block.get().is_none())
    }

    /// What a Blood operation makes of the document; `None` where it changes nothing or refuses.
    pub(crate) fn made(&self, make: impl FnOnce(u64, u64, &mut u64) -> i32) -> Option<Self> {
        /// `document.NO_MEMORY`.
        const NO_MEMORY: i32 = 3;
        let document = self.block();
        let nursery = Nursery::new();
        let mut out = 0;
        let answer = make(nursery.number(), document.number(), &mut out);
        assert!(answer != NO_MEMORY, "{NO_BLOCK}");
        (answer == blood::DONE).then(|| Self::of_block(nursery.take(out, Kind::Document)))
    }

    /// [`Self::made`] of a mask's edit, which may be one to make around a vector mask.
    pub(crate) fn made_around(
        &self,
        make: impl FnOnce(u64, u64, &mut u64) -> i32,
    ) -> Result<Option<Self>, AroundVector> {
        /// `document.VECTOR`.
        const VECTOR: i32 = 5;
        let mut around = false;
        let made = self.made(|nursery, document, out| {
            let answer = make(nursery, document, out);
            around = answer == VECTOR;
            answer
        });
        if around {
            return Err(AroundVector);
        }
        Ok(made)
    }

    /// How many entries its stack has, by the block.
    pub(crate) fn entries(&self) -> usize {
        document_record(self.block()).layers as usize
    }

    fn of_its_block(&self) -> DocumentView {
        view_of(self.block.get().expect("a document has one of its forms"))
    }

    /// The Rust form by itself.
    pub(crate) fn into_view(mut self) -> DocumentView {
        let _: &mut DocumentView = &mut self;
        #[cfg(two_forms)]
        let view = self
            .written
            .get_mut()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .map(|view| *view);
        #[cfg(not(two_forms))]
        let view = self.view.take();
        view.expect("just made")
    }
}

#[cfg(not(two_forms))]
impl From<DocumentView> for DrDocument {
    fn from(view: DocumentView) -> Self {
        DrDocument {
            view: view.into(),
            block: OnceLock::new(),
        }
    }
}

#[cfg(not(two_forms))]
impl Deref for DrDocument {
    type Target = DocumentView;
    fn deref(&self) -> &DocumentView {
        self.view.get_or_init(|| self.of_its_block())
    }
}

#[cfg(not(two_forms))]
impl DerefMut for DrDocument {
    fn deref_mut(&mut self) -> &mut DocumentView {
        let _: &DocumentView = self;
        self.block.take();
        self.view.get_mut().expect("just made")
    }
}

/// The tests' way: nobody reads what was written, only the view of its block.
#[cfg(two_forms)]
mod through {
    use super::*;

    impl From<DocumentView> for DrDocument {
        fn from(view: DocumentView) -> Self {
            DrDocument {
                view: OnceLock::new(),
                block: OnceLock::new(),
                written: Some(Box::new(view)).into(),
            }
        }
    }

    impl Deref for DrDocument {
        type Target = DocumentView;
        fn deref(&self) -> &DocumentView {
            self.view.get_or_init(|| {
                // One that could not be sealed stays, for the next to ask.
                let mut written = self.written.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(view) = written.as_deref() {
                    assert!(self.block.set(sealed(view)).is_ok());
                }
                *written = None;
                self.of_its_block()
            })
        }
    }

    impl DerefMut for DrDocument {
        fn deref_mut(&mut self) -> &mut DocumentView {
            let mut view = self.view.take();
            let written = self.written.get_mut().unwrap_or_else(|e| e.into_inner());
            if written.is_none() {
                let made = || view_of(self.block.get().expect("a document has one of its forms"));
                *written = Some(Box::new(view.take().unwrap_or_else(made)));
            }
            self.block.take();
            written.as_mut().expect("just made")
        }
    }
}

impl Clone for DrDocument {
    fn clone(&self) -> Self {
        let block = self.block.get().filter(|_| self.view.get().is_none());
        match block.filter(|block| document_record(block).without_room()) {
            Some(block) => Self::of_block(block.clone()),
            None => DocumentView::clone(self).into(),
        }
    }
}

// ------------------------------------------------------------ the blocks --

/// A handle the block it lies in holds.
pub(crate) type Held = ManuallyDrop<Block>;
pub(crate) type Perhaps = Option<Held>;

const _: () = assert!(size_of::<Held>() == 8 && size_of::<Perhaps>() == 8);

/// A layer's handles in their places (`block.LAYER_PLACES`): in its body handles, as Blood is told them numbers, 0 for none.
#[repr(C)]
pub(crate) struct LayerParts<H = Held, P = Perhaps> {
    /// A `LayerRaster`.
    pub pixels: H,
    /// A `GrayRaster`.
    pub mask: P,
    pub name: P,
    /// An `Arc<str>` as a packet.
    pub meta: P,
    /// An `Arc<LayerStyle>`.
    pub style: P,
    /// A value in a `Told`, so the next two.
    pub retained_source: P,
    pub warp: P,
    pub generated: P,
    pub mask_caches: H,
}

/// A layer's plain data (`document.LayerRecord`).
#[repr(C)]
pub(crate) struct LayerRecord {
    /// What a composite reads (`composite_walk::Facts`), its flags the layer's own.
    pub facts: Facts,
    pub id: u64,
    pub reference: [i32; 2],
    pub locks: u32,
    pub link: u32,
    pub label: u32,
    pub mask_offset: [i32; 2],
    pub mask_density: f32,
    pub mask_feather: f32,
    pub mask_outside: u32,
}

// Beside `composite_walk`'s flags (`document.blood` has the same).
pub(crate) const MASK_ENABLED: u32 = 128;
pub(crate) const MASK_LINKED: u32 = 256;
pub(crate) const OPEN: u32 = 512;
/// It has a style that renders; of a group, what a walk asks (`composite_walk::STYLED`).
pub(crate) const RENDERS: u32 = 1024;

#[repr(C)]
pub(crate) struct LayerBody<H = Held, P = Perhaps> {
    pub parts: LayerParts<H, P>,
    pub record: LayerRecord,
}

/// A layer or a channel as Blood is told it: its body, every handle a number.
pub(crate) type LayerTold = LayerBody<u64, u64>;
pub(crate) type ChannelTold = ChannelBody<u64, u64>;

/// A channel's handles (`block.CHANNEL_PLACES`), then its plain data (`document.ChannelRecord`).
#[repr(C)]
pub(crate) struct ChannelBody<H = Held, P = Perhaps> {
    /// A `GrayRaster`.
    pub data: H,
    pub name: P,
    pub id: u64,
    pub ink_lab: [f64; 3],
    pub overlay_opacity: f32,
    pub overlay_color: [u8; 3],
    pub ink_solidity: u8,
    pub flags: u32,
    pub unused: u32,
}

pub(crate) const INDICATES_SELECTED: u32 = 1;
pub(crate) const SPOT: u32 = 2;

/// The handles a document's body starts with (`block.DOCUMENT_PLACES`), its layers' and its channels' behind them.
#[repr(C)]
pub(crate) struct DocumentParts<H = Held, P = Perhaps> {
    /// An `Arc<IccProfile>` that lends its bytes.
    pub profile: H,
    /// A `Told`, so `vector_masks`.
    pub linear_light: P,
    /// An `Arc` of the list; none for an empty one.
    pub comps: P,
    /// `DocPaths`' two.
    pub paths: H,
    pub vector_masks: H,
    /// `Metadata`'s packets.
    pub exif: P,
    pub xmp: P,
    pub iptc: P,
}

pub(crate) const DOCUMENT_PARTS: usize = size_of::<DocumentParts>() / 8;

/// A document's plain data (`document.DocumentRecord`), behind its handles; behind it its guides, samplers and [`Room`]s.
#[repr(C)]
pub(crate) struct DocumentRecord {
    pub size: [u32; 2],
    pub layers: u32,
    pub channels: u32,
    pub guides: u32,
    pub samplers: u32,
    pub rooms: u32,
    /// A `BackgroundRole`'s code, 0 for no mark, and the layer it names.
    pub background_role: u32,
    pub background_layer: u64,
    pub ruler_origin: [f64; 2],
    pub light: [f32; 2],
    pub resolution: [f32; 2],
    /// The room of the lists of layers, channels, guides and samplers.
    pub list_room: [u64; 4],
}

impl DocumentRecord {
    /// Whether the lists and names have as little room as a clone's.
    pub(crate) fn without_room(&self) -> bool {
        let lengths = [self.layers, self.channels, self.guides, self.samplers];
        self.rooms == 0 && self.list_room == lengths.map(u64::from)
    }
}

#[repr(C)]
pub(crate) struct GuideRecord {
    pub id: u64,
    pub position: f64,
    pub orientation: u32,
    pub unused: u32,
}

#[repr(C)]
pub(crate) struct SamplerRecord {
    pub x: u32,
    pub y: u32,
    pub sample_size: u32,
    pub unused: u32,
}

/// The room of a name that has some to spare: the `at`th of the layers' and then the channels'.
#[repr(C)]
pub(crate) struct Room {
    pub at: u64,
    pub room: u64,
}

pub(crate) fn document_record(document: &Block) -> &DocumentRecord {
    // SAFETY: what follows a document's handles is its record (`NewDocument`).
    unsafe { &document.records(Kind::Document, 0, 1)[0] }
}

const _: () = {
    assert!(size_of::<LayerRecord>() == 72 && size_of::<LayerBody>() == 144);
    assert!(size_of::<ChannelBody>() == 64 && size_of::<DocumentRecord>() == 104);
    assert!(size_of::<LayerTold>() == 144 && size_of::<ChannelTold>() == 64);
    assert!(size_of::<GuideRecord>() == 24 && size_of::<SamplerRecord>() == 16);
};

#[doc(hidden)]
#[path = "doc_block_probe.rs"]
pub mod probe;
