//! A byte document's plain facts where its block has them, for the C getters and whoever else asks for one: no view is made of it (`doc_block`).
//! What takes more than reading a field is a rule of `blood/document_read.blood`.

use std::mem::size_of;

use crate::block::{Block, Kind};
use crate::doc::{DrDocument, GrayRaster, LayerRaster};
use crate::doc_block::*;
use crate::doc_comps::LayerComp;
use crate::icc::IccProfile;
use crate::style::LayerStyle;

impl DrDocument {
    /// The document's plain data.
    pub(crate) fn record(&self) -> &DocumentRecord {
        document_record(self.block())
    }

    /// What the document shares.
    pub(crate) fn parts(&self) -> &DocumentParts {
        // SAFETY: a document's body starts with its parts (`doc_block_seal`).
        unsafe { self.block().body(Kind::Document) }
    }

    /// Entry `idx` of the stack, bottom first.
    pub(crate) fn entry(&self, idx: usize) -> Option<&LayerBody> {
        let count = self.record().layers as usize;
        let held = self.held(DOCUMENT_PARTS, idx, count)?;
        held.check(Kind::Layer);
        // SAFETY: a layer's body is a `LayerBody`.
        Some(unsafe { held.body(Kind::Layer) })
    }

    /// The `i`th saved channel.
    pub(crate) fn channel(&self, i: usize) -> Option<&ChannelBody> {
        let record = self.record();
        let before = DOCUMENT_PARTS + record.layers as usize;
        let held = self.held(before, i, record.channels as usize)?;
        held.check(Kind::Channel);
        // SAFETY: a channel's body is a `ChannelBody`.
        Some(unsafe { held.body(Kind::Channel) })
    }

    /// The `i`th of `count` handles from the place `from` on.
    fn held(&self, from: usize, i: usize, count: usize) -> Option<&Held> {
        let places = &self.block().places(Kind::Document)[from..from + count];
        places.get(i)?.as_ref()
    }

    pub(crate) fn guides_told(&self) -> &[GuideRecord] {
        let (guides, _, _) = lists_of(self.block());
        guides
    }

    pub(crate) fn samplers_told(&self) -> &[SamplerRecord] {
        let (_, samplers, _) = lists_of(self.block());
        samplers
    }

    pub(crate) fn profile_held(&self) -> &IccProfile {
        self.parts().profile.value()
    }

    pub(crate) fn comps_held(&self) -> &[LayerComp] {
        let held = self.parts().comps.as_ref();
        held.map_or(&[], |held| held.value::<Vec<LayerComp>>())
    }

    /// Whether it has linear-light tables, which is its evaluation policy.
    pub(crate) fn is_linear_light(&self) -> bool {
        self.parts().linear_light.is_some()
    }
}

/// A document's guides, its samplers and the rooms of its names.
pub(crate) fn lists_of(document: &Block) -> (&[GuideRecord], &[SamplerRecord], &[Room]) {
    let record = document_record(document);
    let (guides, samplers) = (record.guides as usize, record.samplers as usize);
    let guides_at = size_of::<DocumentRecord>();
    let samplers_at = guides_at + guides * size_of::<GuideRecord>();
    let rooms_at = samplers_at + samplers * size_of::<SamplerRecord>();
    // SAFETY: the record is followed by as many of each as it says (`doc_block_seal::sealed`).
    unsafe {
        (
            document.records(Kind::Document, guides_at, guides),
            document.records(Kind::Document, samplers_at, samplers),
            document.records(Kind::Document, rooms_at, record.rooms as usize),
        )
    }
}

impl LayerBody {
    /// Whether the entry has one of its record's flags.
    pub(crate) fn has(&self, flag: u32) -> bool {
        self.record.facts.flags & flag != 0
    }

    pub(crate) fn name(&self) -> &str {
        self.parts.name.as_ref().map_or("", |name| name.name())
    }

    pub(crate) fn meta(&self) -> Option<&str> {
        let meta = self.parts.meta.as_ref()?;
        Some(std::str::from_utf8(meta.lent_bytes()).expect("a description is text"))
    }

    pub(crate) fn style(&self) -> Option<&LayerStyle> {
        Some(self.parts.style.as_ref()?.value())
    }

    pub(crate) fn pixels(&self) -> LayerRaster {
        LayerRaster::of_block(&self.parts.pixels)
    }

    pub(crate) fn mask(&self) -> Option<GrayRaster> {
        Some(GrayRaster::of_block(self.parts.mask.as_ref()?))
    }
}

impl ChannelBody {
    pub(crate) fn name(&self) -> &str {
        self.name.as_ref().map_or("", |name| name.name())
    }
}
