//! Finite, presence-only disclosure of unsupported PSD layer metadata.
//! Keys and the simple range/protection/knockout fields follow Adobe's
//! https://www.adobe.com/devnet-apps/photoshop/fileformatashtml/ . GIMP's
//! GIMP_3_2_6/plug-ins/file-psd/psd-layer-res-load.c additionally identifies
//! the PlLd/lnkE/Txt2 aliases. Descriptor payloads are never interpreted here.
//! Google's platform/tools/base studio-2.2 pixelprobe PsdFile.java identifies
//! lmfx (stacked effects) and iOpa (fill opacity), absent from Adobe's table.
//! Bounded record framing is owned by psd_group_records; this module neither
//! allocates per block nor changes pixel admission. It carries exactly ONE
//! value into the imported document: the record's `lspf` protection word,
//! decoded through `psd_locks` into Doctored lock bits ([`FeatureMarkers::locks`]).
//!
//! A fixed marker set discloses known style/live/blending records by verified layer/folder
//! identity, distinguishing documented defaults from discarded settings without interpreting
//! descriptors.
//!
//! The markers, what clears them and their sentences are `blood/psd_feature_markers.blood`'s.

use crate::blood;
use crate::blood_host::Lists;

/// What one record's blocks disclose, as `psd_feature_markers.FeatureMarkers` of Blood has it.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct FeatureMarkers {
    losses: u16,
    observations: u16,
    adjustment: [u8; 4],
    lspf: u32,
    /// Which of the two above are kept (1 and 2), and whether an `lspf` is unrecognized (4).
    has: u32,
}

impl FeatureMarkers {
    /// The record header's flags. Must run after every [`FeatureMarkers::block`] of the
    /// record, which `psd_group_records` does.
    pub fn flags(&mut self, flags: u8, raster: bool) {
        blood::markers_flags(self, flags, raster);
    }

    /// The record's blending ranges.
    pub fn ranges(&mut self, bytes: &[u8]) {
        blood::markers_ranges(self, bytes);
    }

    /// One of the record's tagged blocks.
    pub fn block(&mut self, key: &[u8], body: &[u8]) {
        blood::markers_block(self, key, body);
    }

    /// Folds a closing divider's markers into the file's divider summary, its locks left out.
    pub fn merge(&mut self, other: Self) {
        blood::markers_merge(self, &[other]);
    }

    /// The Doctored lock bits this record carries (`psd_locks`), 0
    /// when it has no `lspf` or an unrecognized one.
    pub fn locks(&self) -> u32 {
        let mut out = 0;
        blood::markers_locks(&[*self], &mut out);
        out
    }

    /// This record is Photoshop's Background: its implicit locks are masked
    /// off and, when that changed the carried
    /// locks, the report says so. A no-op without an `lspf`.
    pub fn background(&mut self) {
        blood::markers_background(self);
    }

    /// The record's first adjustment/fill key, or `None` when it carries no
    /// ADJUSTMENT-category block at all.
    pub fn adjustment_key(&self) -> Option<[u8; 4]> {
        (self.has & 1 != 0).then_some(self.adjustment)
    }

    /// The record's adjustment body is carried as a Doctored adjustment
    /// layer (`psd_adjustment`), so its ADJUSTMENT metadata is no longer
    /// discarded and must not be reported as a loss.
    pub fn carry_adjustment(&mut self) {
        blood::markers_carry_adjustment(self);
    }

    /// The record's `PtFl`, `SoCo` or `GdFl` is carried as a Doctored
    /// pattern, solid color or gradient fill layer (`psd_fill_layer`).
    pub fn carry_fill(&mut self) {
        blood::markers_carry_fill(self);
    }

    /// The record's effects body, fill opacity and/or blending ranges are
    /// carried as a Doctored layer style (`psd_layer_effects`), so exactly
    /// those markers are no longer discarded and must not be reported.
    pub fn carry_style(&mut self, effects: bool, fill: bool, ranges: bool) {
        let carried = u32::from(effects) | u32::from(fill) << 1 | u32::from(ranges) << 2;
        blood::markers_carry_style(self, carried);
    }

    /// The record's `knko` and/or `infx` are carried as part of its Doctored
    /// layer style (`psd_layer_effects`), so exactly those markers are no
    /// longer discarded and must not be reported.
    pub fn carry_knockout(&mut self, knockout: bool, interior: bool) {
        blood::markers_carry_knockout(self, u32::from(knockout) | u32::from(interior) << 1);
    }

    /// The record's `(losses, observations)` as predicates, each the words
    /// after the record's name in the report (`psd_record_notes::ReportLines`)
    /// with its full stop.
    pub fn predicates(self) -> (Vec<String>, Vec<String>) {
        let said = Lists::taken_by(|[losses, observations]: [u64; 2]| {
            blood::markers_predicates(&[self], losses, observations)
        });
        // Taking lists refuses nothing.
        let (_, [losses, observations]) = said.unwrap_or_default();
        (losses.texts(), observations.texts())
    }
}
