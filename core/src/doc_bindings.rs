//! What a byte document keeps of Rust's that a rule in Blood asks about: a layer's retained source, its warp and a generated layer's variations, the
//! vector masks' records, and the linear-light tables. Each stays a Rust object in a block of the document's (`doc_block`), with the few numbers
//! the rules need beside it ([`Told`]), so that no rule walks the object.
//!
//! The bindings' rules are `blood/doc_bindings.blood`'s. `Layer::effective_source` and its like ask them here of one layer, and the checks after
//! an edit (`blood/document_checks.blood`) of a whole document.
//!
//! A raster is told as the address it is known by (`Raster::number`), 0 for none, and a profile as its `Arc`'s: the object holds them, so nothing
//! else has those addresses while the record lives.

use std::mem::size_of;
use std::sync::Arc;

use crate::block::{nursery, Block};
use crate::blood;
use crate::doc::{DrDocument, GrayRaster, Layer, LayerKind, LayerRaster};
use crate::doc_block::LayerBody;
use crate::doc_evaluation::ByteTransfer;
use crate::doc_gen_variations::GeneratedBinding8;
use crate::doc_vector_mask::VectorMaskRecord;
use crate::icc::IccProfile;
use crate::retained_source::RetainedSource8;
use crate::source_transform::SourceTransform;
use crate::warp::{WarpBinding8, WarpTarget};

/// A value that tells Blood of itself in records.
pub(crate) trait Tells {
    type Record: 'static;
    /// One record in place, or a list of them: asking a rule of one layer allocates nothing.
    type Records: AsRef<[Self::Record]> + Send + Sync + 'static;
    fn told(&self) -> Self::Records;
}

/// A value and what it told, as a block holds them.
pub(crate) struct Told<T: Tells> {
    pub value: T,
    records: T::Records,
}

impl<T: Tells + Send + Sync + 'static> Told<T> {
    /// The value's block; `None` when memory is refused.
    pub(crate) fn block(value: T) -> Option<Block> {
        let records = value.told();
        Block::telling(Arc::new(Told { value, records }), |told| {
            told.records.as_ref()
        })
    }
}

/// Which profile, and where its bytes are (`block.Profile`).
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct ProfileFacts {
    object: u64,
    at: u64,
    bytes: u64,
}

impl ProfileFacts {
    fn of(profile: &Arc<IccProfile>) -> Self {
        let bytes = profile.bytes();
        ProfileFacts {
            object: Arc::as_ptr(profile) as usize as u64,
            at: bytes.as_ptr() as usize as u64,
            bytes: bytes.len() as u64,
        }
    }
}

/// An entry as the rules take it (`doc_bindings.Bindable`).
#[repr(C)]
pub(crate) struct Bindable {
    pixels: u64,
    mask: u64,
    offset: [i32; 2],
    mask_offset: [i32; 2],
    mask_size: [u32; 2],
    mask_outside: u32,
    flags: u32,
}

impl Bindable {
    fn of(layer: &Layer) -> Self {
        let mask = layer.mask.as_ref();
        let flags = [
            layer.kind == LayerKind::Group,
            layer.meta.is_some(),
            layer.mask_properties.linked,
            layer.retained_source.is_some(),
        ];
        let bits = flags.iter().enumerate();
        Bindable {
            pixels: layer.pixels.number(),
            mask: mask.map_or(0, GrayRaster::number),
            offset: layer.offset.into(),
            mask_offset: layer.mask_properties.offset.into(),
            mask_size: mask.map_or((0, 0), GrayRaster::dimensions).into(),
            mask_outside: layer.mask_properties.outside_coverage.into(),
            flags: bits.fold(0, |flags, (bit, &on)| flags | u32::from(on) << bit),
        }
    }
}

impl Bindable {
    /// [`Self::of`] of an entry where its block has it.
    fn of_entry(entry: &LayerBody) -> Self {
        let (mask, record) = (entry.parts.mask.as_ref(), &entry.record);
        let flags = [
            entry.has(crate::composite_walk::GROUP),
            entry.parts.meta.is_some(),
            entry.has(crate::doc_block::MASK_LINKED),
            entry.parts.retained_source.is_some(),
        ];
        let bits = flags.iter().enumerate();
        Bindable {
            pixels: entry.parts.pixels.number(),
            mask: mask.map_or(0, |mask| mask.number()),
            offset: record.facts.offset,
            mask_offset: record.mask_offset,
            mask_size: mask.map_or((0, 0), |mask| mask.dimensions()).into(),
            mask_outside: record.mask_outside,
            flags: bits.fold(0, |flags, (bit, &on)| flags | u32::from(on) << bit),
        }
    }
}

impl DrDocument {
    /// The profile's facts, by the block.
    fn profile_facts(&self) -> ProfileFacts {
        ProfileFacts::of(&self.parts().profile.shared())
    }

    /// Entry `idx`'s retained source as of now, while it holds (`Layer::effective_source`), by the block where there is one.
    pub(crate) fn live_source(&self, idx: usize) -> Option<RetainedSource8> {
        if let Some(view) = self.unsealed() {
            return view.layers.get(idx)?.effective_source(&view.profile);
        }
        let entry = self.entry(idx)?;
        let told = entry.parts.retained_source.as_ref()?;
        let source = &told.value::<Told<RetainedSource8>>().value;
        source_now(Bindable::of_entry(entry), source, self.profile_facts())
    }

    /// Entry `idx`'s warp while it holds (`Layer::effective_warp`), by the block.
    pub(crate) fn live_warp(&self, idx: usize) -> Option<&WarpBinding8> {
        let entry = self.entry(idx)?;
        let told = entry.parts.warp.as_ref()?;
        let warp = &told.value::<Told<WarpBinding8>>().value;
        bends(Bindable::of_entry(entry), warp, self.profile_facts()).then_some(warp)
    }
}

/// What a source tells (`doc_bindings.Source`).
#[repr(C)]
pub(crate) struct SourceFacts {
    rendered: u64,
    offset: [i32; 2],
    profile: ProfileFacts,
    transform: [f64; 9],
    projective: u32,
    unused: u32,
}

impl Tells for RetainedSource8 {
    type Record = SourceFacts;
    type Records = [SourceFacts; 1];
    fn told(&self) -> [SourceFacts; 1] {
        let numbers = self.transform.numbers();
        let mut transform = [0.0; 9];
        transform[..numbers.len()].copy_from_slice(numbers);
        [SourceFacts {
            rendered: self.rendered.number(),
            offset: self.rendered_offset.into(),
            profile: ProfileFacts::of(&self.rendered_profile),
            transform,
            projective: matches!(self.transform, SourceTransform::Projective(_)).into(),
            unused: 0,
        }]
    }
}

/// A source's map and the place of what it rendered after a move (`doc_bindings.Moved`).
#[repr(C)]
#[derive(Default)]
pub(crate) struct Moved {
    transform: [f64; 9],
    offset: [i32; 2],
    projective: u32,
    unused: u32,
}

impl Moved {
    fn of(&self, source: &RetainedSource8) -> RetainedSource8 {
        let transform = if self.projective != 0 {
            SourceTransform::Projective(self.transform)
        } else {
            let (affine, _) = self.transform.split_first_chunk().expect("nine numbers");
            SourceTransform::Affine(*affine)
        };
        RetainedSource8 {
            transform,
            rendered_offset: self.offset.into(),
            ..source.clone()
        }
    }
}

/// What a warp tells (`doc_bindings.Warp`).
#[repr(C)]
pub(crate) struct WarpFacts {
    pixels: u64,
    mask: u64,
    profile: ProfileFacts,
    offset: [i32; 2],
    mask_offset: [i32; 2],
    mask_outside: u32,
    flags: u32,
}

impl Tells for WarpBinding8 {
    type Record = WarpFacts;
    type Records = [WarpFacts; 1];
    fn told(&self) -> [WarpFacts; 1] {
        let bends = self.target == WarpTarget::Pixels;
        [WarpFacts {
            pixels: self.rendered_pixels.as_ref().map_or(0, LayerRaster::number),
            mask: self.rendered_mask.as_ref().map_or(0, GrayRaster::number),
            profile: ProfileFacts::of(&self.profile),
            offset: self.rendered_offset.into(),
            mask_offset: self.rendered_mask_offset.into(),
            mask_outside: self.mask_outside.into(),
            flags: u32::from(self.source_mask.is_some())
                | u32::from(self.linked_mask) << 1
                | u32::from(bends) << 2,
        }]
    }
}

/// What a generated layer's variations tell (`doc_bindings.Variations`).
#[repr(C)]
pub(crate) struct VariationFacts {
    rendered: u64,
    profile: ProfileFacts,
    offset: [i32; 2],
    raster: [u32; 2],
    ink: u32,
    unused: u32,
}

impl Tells for GeneratedBinding8 {
    type Record = VariationFacts;
    type Records = [VariationFacts; 1];
    fn told(&self) -> [VariationFacts; 1] {
        [VariationFacts {
            rendered: self.rendered.number(),
            profile: ProfileFacts::of(&self.profile),
            offset: self.rendered_offset.into(),
            raster: self.table.raster.into(),
            ink: self.table.ink.into(),
            unused: 0,
        }]
    }
}

/// What a vector mask's record tells (`doc_bindings.Vector`).
#[repr(C)]
pub(crate) struct VectorFacts {
    layer: u64,
    baked: u64,
    raster: u64,
    size: [u32; 2],
}

impl Tells for Arc<Vec<VectorMaskRecord>> {
    type Record = VectorFacts;
    type Records = Box<[VectorFacts]>;
    fn told(&self) -> Box<[VectorFacts]> {
        let of = |record: &VectorMaskRecord| {
            let raster = record.raster.as_ref().map(|raster| &raster.plane);
            VectorFacts {
                layer: record.layer_id,
                baked: record.baked.as_ref().map_or(0, GrayRaster::number),
                raster: raster.map_or(0, GrayRaster::number),
                size: raster.map_or((0, 0), GrayRaster::dimensions).into(),
            }
        };
        self.iter().map(of).collect()
    }
}

/// The tables tell whose they are.
impl Tells for Arc<ByteTransfer> {
    type Record = ProfileFacts;
    type Records = [ProfileFacts; 1];
    fn told(&self) -> [ProfileFacts; 1] {
        [ProfileFacts::of(self.profile())]
    }
}

const _: () = {
    assert!(size_of::<ProfileFacts>() == 24 && size_of::<SourceFacts>() == 120);
    assert!(size_of::<WarpFacts>() == 64 && size_of::<VariationFacts>() == 56);
    assert!(size_of::<VectorFacts>() == 32 && size_of::<Moved>() == 88);
};

/// `source` as of now, where `layer` still shows what it rendered in a document of `profile`.
pub(crate) fn source_of(
    layer: &Layer,
    source: &RetainedSource8,
    profile: &Arc<IccProfile>,
) -> Option<RetainedSource8> {
    source_now(Bindable::of(layer), source, ProfileFacts::of(profile))
}

fn source_now(
    of: Bindable,
    source: &RetainedSource8,
    profile: ProfileFacts,
) -> Option<RetainedSource8> {
    let mut now = Moved::default();
    let holds = blood::source_holds(&[of], &source.told(), &[profile], &mut now) == blood::DONE;
    holds.then(|| now.of(source))
}

/// Whether `layer` still shows what `warp` bent, in a document of `profile`.
pub(crate) fn warp_holds(layer: &Layer, warp: &WarpBinding8, profile: &Arc<IccProfile>) -> bool {
    bends(Bindable::of(layer), warp, ProfileFacts::of(profile))
}

fn bends(of: Bindable, warp: &WarpBinding8, profile: ProfileFacts) -> bool {
    let mut holds = false;
    blood::warp_holds(&[of], &warp.told(), &[profile], &mut holds);
    holds
}

/// Whether `layer` still shows the picture `table` selected, in a document of `profile`; its description is not asked.
pub(crate) fn variations_hold(
    layer: &Layer,
    table: &GeneratedBinding8,
    profile: &Arc<IccProfile>,
) -> bool {
    let mut hold = false;
    let (layer, profile) = ([Bindable::of(layer)], [ProfileFacts::of(profile)]);
    blood::variations_hold(&layer, &table.told(), &profile, &mut hold);
    hold
}

/// Whether the slot that holds `mask` still holds what `record` baked.
pub(crate) fn vector_stands(mask: Option<&GrayRaster>, record: &VectorMaskRecord) -> bool {
    let number = |plane: Option<&GrayRaster>| plane.map_or(0, GrayRaster::number);
    let mut stands = false;
    blood::vector_stands(number(mask), number(record.baked.as_ref()), &mut stands);
    stands
}

/// A held block's number as the block, which whoever told the number keeps.
///
/// # Safety
/// `number` is a live block's for as long as the answer is used.
pub(crate) unsafe fn lent(number: &u64) -> &Block {
    const { assert!(size_of::<Block>() == size_of::<u64>()) };
    // SAFETY: a `Block` is a pointer to its head, as the number is, and the caller vouches that it is live.
    unsafe { &*std::ptr::from_ref(number).cast::<Block>() }
}

/// `block.blood`'s `Blocks.moved`: 0 when memory is refused, `TRAP` where a test wants a trap, which Blood has
/// when it goes to that head.
#[no_mangle]
extern "C" fn drb_block_moved(at: u64, source: u64, moved: &Moved) -> u64 {
    // SAFETY: Blood has the nursery's number from the export's own parameter, and the source's from a layer it holds.
    let (nursery, source) = unsafe { (nursery(at), lent(&source)) };
    nursery.hold(|| {
        let source = &source.value::<Told<RetainedSource8>>().value;
        Told::block(moved.of(source))
    })
}
