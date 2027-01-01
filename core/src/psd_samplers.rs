//! PSD image resource **1073**, Photoshop's colour samplers, both
//! directions and both depths.
//!
//! Layout, from Adobe's "Color samplers resource format" CORRECTED by
//! Photoshop-authored files (`tests/fixtures/psd_photoshop/color_samplers/`,
//! Photoshop 2025 26.10.0), all big-endian: a header of u32 version (1, 2 or
//! 3) and u32 count, then one record per sampler:
//!
//! | version | record | bytes |
//! | --- | --- | --- |
//! | 1 | i32 vertical, i32 horizontal (1/32 pixel), i16 colour space | 10 |
//! | 2 | f32 vertical, f32 horizontal (pixels), i16 colour space, i16 depth | 12 |
//! | 3 | u16 14, then the version-2 record | 14 |
//! | 3 | u32 per-sampler version, then the version-2 record (Adobe's text) | 16 |
//!
//! Three facts the published text gets wrong or leaves open, each MEASURED
//! against Photoshop rather than assumed:
//!
//! - The position is VERTICAL first, then horizontal ("horizontal and
//!   vertical" in the text). A sampler Photoshop placed at pixel (5, 7)
//!   stores 7.0 then 5.0.
//! - The stored position is the PIXEL INDEX: that sampler stores exactly
//!   5.0, not the pixel centre 5.5, and a written 5.0 reopens in Photoshop
//!   at x = 5. The reader floors, so a fractional value names the pixel it
//!   falls in.
//! - Version 1's position is NOT Adobe's 16.16 `Fixed`: Photoshop reads it
//!   in 1/32 pixel (a 16.16 value of 5 opened at x = 10240 = 5·65536/32),
//!   the same unit the obsolete resource 1038 stores.
//!
//! Photoshop 26.10.0 WRITES version 3 with 14-byte records — a u16 holding
//! 14 (the record's own size) where the text promises a u32 "version" —
//! colour space −1 ("Actual Color", the Info panel's default) and depth 8
//! at both file depths, and also writes resource 1038. The version-3 record
//! size is therefore taken as whichever of 14 and 16 makes `8 + count·size`
//! the body length.
//!
//! **Writer.** Version 2 (Photoshop reads it back at the same pixels, which
//! is the probe this module's tests were built from), with Photoshop's own
//! default colour space −1 and depth 8, so a Doctored sampler opens in
//! Photoshop exactly as one placed there. Written only when the list is
//! non-empty, so a sampler-free export is byte-for-byte the prior writer's.
//!
//! **Reader. Never a refusal.** Every odd case is one sentence in the
//! import report and the rest of the import is untouched: an unknown
//! version or a body length that matches no record size skips the resource;
//! a non-finite or off-canvas position drops that sampler; entries past
//! `doc_sampler::MAX_COLOR_SAMPLERS` are dropped; a colour space other than
//! −1 or 0 keeps the sampler and notes that Photoshop's per-sampler readout
//! mode is not kept (Doctored has one app-wide readout mode). Photoshop
//! stores no per-sampler sample size, so an imported sampler takes 1 and the
//! depth word is ignored; the export preflight discloses the reverse
//! (`psd_export_preflight`).
//!
//! `psd_samplers` is image resource 1073 both ways at 8 and 16 bits, its layout MEASURED against
//! Photoshop 2025 (`tests/fixtures/psd_photoshop/color_samplers/`): vertical then horizontal, the
//! pixel index, v1 in 1/32 px, Photoshop writing v3 with 14-byte records (u16 14 + the v2 record);
//! the reader never refuses (`Container::color_samplers`, `tag`, `psd_import16`, sentences in
//! `report`), and the export preflight's `sampler_sizes_lost` is the one loss.
//!
//! Both directions and the sentences are `blood/psd_samplers.blood`'s, and which resource a file's are in `psd_container.blood`'s.

use crate::blood;
use crate::blood_host::{refusable, Lists};
use crate::doc_sampler::ColorSampler;

/// What one 1073 body imports as: the samplers kept, and the sentences the
/// import report carries.
#[derive(Debug, PartialEq)]
pub struct SamplerImport {
    pub kept: Vec<ColorSampler>,
    pub losses: Vec<String>,
    pub observations: Vec<String>,
}

/// The samplers of a file's image `resources` for a `width × height` canvas (`Container::color_samplers`). `Err` is the resource
/// walk's.
pub(crate) fn read(resources: &[u8], width: u32, height: u32) -> Result<SamplerImport, String> {
    let mut given: [Lists; 3] = Default::default();
    refusable(|refusal| {
        // Taking lists refuses nothing.
        let taken = Lists::taken_by(|contexts: [u64; 3]| {
            blood::container_samplers(resources, &[width, height], &contexts, refusal)
        });
        let (answer, lists) = taken.unwrap_or_default();
        given = lists;
        answer
    })?;
    let [places, losses, observations] = given;
    let sampler = |&[x, y]: &[usize; 2]| ColorSampler {
        x: x as u32,
        y: y as u32,
        sample_size: 1,
    };
    Ok(SamplerImport {
        kept: places.counts.as_chunks().0.iter().map(sampler).collect(),
        losses: losses.texts(),
        observations: observations.texts(),
    })
}

/// The 1073 body for `s`, or an empty Vec when there is nothing to write:
/// version 2, each record f32 vertical, f32 horizontal (the pixel index),
/// colour space −1 and depth 8 — Photoshop's own values for a default
/// sampler (module doc).
pub(crate) fn encode(s: &[ColorSampler]) -> Vec<u8> {
    let places: Vec<[u32; 2]> = s.iter().map(|sampler| [sampler.x, sampler.y]).collect();
    Lists::bytes(|context| blood::samplers_encode(&places, context))
}
