//! #1 spot channels 1b-1: PSD and PSB spot channels in and out, the
//! adapter over the `psd_spot_records` kernel (resources 1006/1045/1077/1053
//! and the polarity).
//!
//! READ ([`Container::spot_records`]). A file in RGB, CMYK, Grayscale or
//! Duotone at 8 or 16 bits, PSD or PSB ([`reads_spots`]), has saved
//! channels after its colour planes and merged alpha: the first is plane
//! `base + merged alpha` (RGB 3, CMYK 4, Gray 1), and every plane after it is
//! one. Those whose DisplayInfo kind is spot, with a Lab ink in range, are
//! KEPT; the rest stay the disclosed loss they were before (`alpha`, the
//! existing "additional saved channels" sentences). The spot planes' framing
//! is checked before any open uses them — the Raw length, or every kept
//! plane's RLE rows through `psd_framing::rle_rows` and `validate_packbits`,
//! as `Container::composite_planes` checks the planes it skips — so a plane
//! that cannot be read is a loss line with nothing kept, the layered open
//! still succeeds, and the report and every open agree. A ZIP composite's
//! spot planes are not read (disclosed). Every open site calls
//! [`DrDocument::with_psd_spots`] or [`PrecisionDocument::with_psd_spots`],
//! which decode only the kept planes, one at a time, coverage = `max −
//! stored`; an 8-bit plane in a typed document is ×257.
//!
//! WRITE (`psd_spot_planes`). The first [`spots_capacity`] spot channels in
//! channel order become PackBits rows at the file's depth (a typed 8-bit
//! file through `psd_export_cmyk::Depth`'s `round(v / 257)`, after the
//! polarity), and `psd_export_encode::write_psd` declares them after the
//! composite with their resources. Alpha channels are not written.
//!
//! The reading is `blood/psd_spot.blood`'s, its losses' words with it. A document's channels are here, both ways.

use std::sync::Arc;

use image::GrayImage;

use crate::blood;
use crate::blood_host::{refusable, Lists};
use crate::doc::DrDocument;
use crate::doc_channel::{channels_fit_at, Channel};
use crate::precision_document::PrecisionDocument;
use crate::precision_image::admit;
use crate::precision_mask::{PrecisionChannel, PrecisionPlane};
use crate::psd_container::Container;
use crate::psd_descriptor::Hear;
use crate::psd_export_encode::packbits_row;
use crate::psd_export_preflight::{spot_bytes, spots_capacity};
use crate::psd_spot_records::{stored_run, stored_words};
use crate::spot_channel::SpotInk;
use crate::tiff_spot::{layered_report_records, layered_spot_records};

/// What a file's saved channels give (module doc): the kept spot channels
/// as (saved index, name, ink), the count of saved channels NOT kept, and the
/// report's loss lines.
pub(crate) struct SpotRecords {
    pub kept: Vec<(usize, String, SpotInk)>,
    pub alpha: usize,
    pub losses: Vec<String>,
}

impl SpotRecords {
    /// The import observation naming every kept spot channel.
    pub(crate) fn observation(&self) -> Option<String> {
        if self.kept.is_empty() {
            return None;
        }
        let (mut names, mut ends) = (Vec::new(), Vec::new());
        for (_, name, _) in &self.kept {
            names.extend_from_slice(name.as_bytes());
            ends.push(names.len());
        }
        Some(Lists::text(|context| {
            blood::spot_observation(&names, &ends, context)
        }))
    }
}

/// A file's spot channels as `write_psd` writes them: each (name, D50 Lab,
/// Solidity) in channel order, and their PackBits rows, plane-major.
#[derive(Default)]
pub(crate) struct SpotPlanes {
    pub inks: Vec<(String, [f64; 3], u8)>,
    pub rows: Vec<Vec<u8>>,
}

/// `name` cut to the native name limit on a character boundary (a TIFF's
/// spot channels too, `tiff_spot`).
pub(crate) fn native_name(name: &str) -> &str {
    let mut end = 0;
    blood::spot_native_end(name.as_bytes(), &mut end);
    &name[..end]
}

/// The kept spot channels Blood told, as [`SpotRecords::kept`] has them, and its losses after `losses`.
fn heard(
    losses: &mut Vec<String>,
    kernel: impl FnOnce(u64, u64) -> i32,
) -> Vec<(usize, String, SpotInk)> {
    let mut told = Lists::default();
    Lists::each_text(losses, |losses| {
        // Taking lists refuses nothing.
        let (answer, lists) = Lists::taken(|context| kernel(context, losses)).unwrap_or_default();
        told = lists;
        answer
    });
    let mut hear = Hear::new(&told);
    let mut kept = Vec::new();
    while !hear.is_done() {
        let (index, name) = (hear.word(), hear.text());
        let lab = [hear.number(), hear.number(), hear.number()];
        // Blood keeps an ink only when it is one.
        if let Ok(ink) = SpotInk::new(lab, hear.word() as u8) {
            kept.push((index, name, ink));
        }
    }
    kept
}

/// The spot channels among a file's `count` saved channels, read from its
/// resources (1006, 1045, 1077, in the 8BIM `run`), as (saved index, name,
/// ink): every channel of kind spot with a Lab ink `SpotInk::new` holds.
/// `merged` lets the lists lead with the merged transparency's entry. A
/// resource mismatch, a non-Lab ink, an ink past the range and a count past
/// the channel caps of a `width` × `height` canvas are `out`'s loss lines;
/// empty when nothing is kept. The PSD container and the flat TIFF
/// (`tiff_spot`) share it, so both name a file's losses alike.
pub(crate) fn spot_candidates(
    run: &[u8],
    count: usize,
    merged: bool,
    (width, height): (u32, u32),
    out: &mut SpotRecords,
) -> Vec<(usize, String, SpotInk)> {
    heard(&mut out.losses, |context, losses| {
        blood::spot_candidates(run, count, merged, &[width, height], context, losses)
    })
}

/// The loss line for `n` spot channels a file holds but Doctored's channel
/// limits cannot admit; shared by the PSD and TIFF spot readers.
pub(crate) fn channel_limit_loss(n: usize) -> String {
    Lists::text(|context| blood::spot_limit_loss(n, context))
}

/// The loss line for a file's spot channel planes that Doctored cannot
/// read, for `reason`; shared by the PSD and TIFF spot readers.
pub(crate) fn planes_unreadable_loss(reason: &str) -> String {
    Lists::text(|context| blood::spot_unreadable_loss(reason.as_bytes(), context))
}

impl Container<'_> {
    /// [`Self::spot_records`] as the import report reads it: a layered
    /// TIFF's kept planes that do not decode are named as lost
    /// (`tiff_spot::layered_report_records`); a PSD's are as they stand.
    pub(crate) fn report_spot_records(&self) -> SpotRecords {
        if self.tiff_file.is_some() {
            return layered_report_records(self);
        }
        self.spot_records()
    }

    /// The saved channels' reading (module doc); a layered TIFF's are its
    /// composite's extra samples (`tiff_spot::layered_spot_records`). No
    /// plane is decoded, so every open's plan reads it.
    pub(crate) fn spot_records(&self) -> SpotRecords {
        if self.tiff_file.is_some() {
            return layered_spot_records(self);
        }
        let mut out = SpotRecords {
            kept: Vec::new(),
            alpha: 0,
            losses: Vec::new(),
        };
        let SpotRecords { alpha, losses, .. } = &mut out;
        out.kept = heard(losses, |context, losses| {
            blood::spot_records(
                self.resources,
                self.composite,
                &self.head(),
                alpha,
                context,
                losses,
            )
        });
        out
    }

    /// Saved channel `saved`'s plane as COVERAGE at the file's depth
    /// (`sample_bytes` 1, or 2 big-endian), the polarity undone.
    pub(crate) fn spot_plane(&self, saved: usize, sample_bytes: usize) -> Result<Vec<u8>, String> {
        let pixels = self.width as usize * self.height as usize;
        let mut out = vec![0; pixels * sample_bytes];
        refusable(|refusal| {
            let (head, wide) = (self.head(), sample_bytes == 2);
            blood::spot_plane(self.composite, &head, saved, wide, &mut out, refusal)
        })?;
        Ok(out)
    }

    /// The kept planes' retained bytes at `sample_bytes` a sample.
    pub(crate) fn spot_retained_bytes(&self, sample_bytes: u64) -> u64 {
        (self.spot_records().kept.len() as u64)
            .saturating_mul(u64::from(self.width) * u64::from(self.height))
            .saturating_mul(sample_bytes)
    }
}

/// The export inventory's spot counts, `(channels, name UTF-16 units)`, from
/// the names of a document's spot channels: the one fill the byte, 16-bit
/// and CMYK exports share.
pub(crate) fn spot_inventory<'a>(names: impl Iterator<Item = &'a str>) -> (u64, u64) {
    names.fold((0, 0), |(count, units), name| {
        (count + 1, units + name.encode_utf16().count() as u64)
    })
}

impl DrDocument {
    /// This document with the file's kept spot channels appended (module
    /// doc); unchanged when there are none or the channel caps would break.
    pub(crate) fn with_psd_spots(mut self, container: &Container<'_>) -> Result<Self, String> {
        if container.tiff_file.is_some() {
            return self.with_layered_tiff_spots(container);
        }
        let records = container.spot_records();
        if records.kept.is_empty() || container.depth != 8 || !self.channels_fit(records.kept.len())
        {
            return Ok(self);
        }
        for (saved, name, ink) in records.kept {
            let plane = container.spot_plane(saved, 1)?;
            let data = GrayImage::from_raw(self.width, self.height, plane)
                .ok_or("a spot channel plane does not match the canvas")?;
            self.channels.push(Channel {
                spot: Some(ink),
                ..Channel::new(native_name(&name), crate::doc::GrayRaster::new(data))
            });
        }
        Ok(self)
    }

    /// The first [`spots_capacity`] spot channels as an 8-bit RGB file
    /// writes them (four composite planes).
    pub(crate) fn psd_spot_planes(&self) -> SpotPlanes {
        let mut out = SpotPlanes::default();
        let width = self.width as usize;
        let spots = self
            .channels
            .iter()
            .filter_map(|c| c.spot.map(|ink| (c, ink)));
        for (channel, ink) in spots.take(spots_capacity(4)) {
            out.inks
                .push((channel.name.clone(), ink.lab(), ink.solidity()));
            // Each row read in place (`GrayRaster::row`).
            let mut scratch = Vec::new();
            for y in 0..channel.data.height() {
                let row = channel.data.row(y, 0, width as u32, &mut scratch);
                let mut row = row.to_vec();
                stored_run(&mut row, false);
                out.rows.push(packbits_row(&row));
            }
        }
        out
    }
}

impl PrecisionDocument {
    /// The composite planes this document's PSD writes: five for CMYK, one
    /// for Grayscale (and Duotone), four for RGB.
    pub(crate) fn psd_composite_planes(&self) -> usize {
        if self.is_cmyk() {
            5
        } else if self.is_gray() {
            1
        } else {
            4
        }
    }

    /// This document with the file's kept spot channels appended (module
    /// doc), admitted against `limit`; unchanged when there are none or the
    /// channel caps would break.
    pub(crate) fn with_psd_spots(
        mut self,
        container: &Container<'_>,
        limit: u64,
        other: u64,
    ) -> Result<Self, String> {
        if container.tiff_file.is_some() {
            return self.with_layered_tiff_spots(container, limit, other);
        }
        let records = container.spot_records();
        let (w, h) = self.dimensions();
        if records.kept.is_empty()
            || !channels_fit_at(w, h, self.channels.len() + records.kept.len())
        {
            return Ok(self);
        }
        admit(
            self.retained_bytes(),
            container.spot_retained_bytes(2),
            other,
            limit,
        )?;
        let sample_bytes = container.sample_bytes() as usize;
        let channels = Arc::make_mut(&mut self.channels);
        for (saved, name, ink) in records.kept {
            let plane = container.spot_plane(saved, sample_bytes)?;
            let mut samples = vec![0; plane.len() / sample_bytes];
            blood::mask_samples(&plane, sample_bytes, &mut samples);
            let mut channel =
                PrecisionChannel::new(native_name(&name), PrecisionPlane::adopt(w, h, samples)?)?;
            channel.metadata.spot = Some(ink);
            channels.push(channel);
        }
        Ok(self)
    }

    /// The first [`spots_capacity`] spot channels as this document's PSD
    /// writes them, at 8 bits when `eight`.
    pub(crate) fn psd_spot_planes(&self, eight: bool) -> SpotPlanes {
        let mut out = SpotPlanes::default();
        let width = self.dimensions().0 as usize;
        let spots = self
            .channels
            .iter()
            .filter_map(|c| c.metadata.spot.map(|ink| (c, ink)));
        for (channel, ink) in spots.take(spots_capacity(self.psd_composite_planes())) {
            out.inks
                .push((channel.name().to_string(), ink.lab(), ink.solidity()));
            // Each row read in place (`PrecisionPlane::row`).
            let mut scratch = Vec::new();
            for y in 0..channel.plane().height() {
                let samples = channel.plane().row(y, 0, width as u32, &mut scratch);
                out.rows.push(packbits_row(&stored_words(samples, eight)));
            }
        }
        out
    }

    /// The bytes [`psd_spot_planes`](Self::psd_spot_planes) and their
    /// resources can take in a file (`psd_export_preflight::spot_bytes`).
    pub(crate) fn psd_spot_worst_case(&self, eight: bool, large: bool) -> u64 {
        let (w, h) = self.dimensions();
        let spots = self.channels.iter().filter(|c| c.metadata.spot.is_some());
        let written: Vec<&PrecisionChannel> = spots
            .take(spots_capacity(self.psd_composite_planes()))
            .collect();
        let units: u64 = written
            .iter()
            .map(|c| c.name().encode_utf16().count() as u64)
            .sum();
        spot_bytes(
            written.len() as u64,
            units,
            u64::from(w) * if eight { 1 } else { 2 },
            u64::from(h),
            large,
        )
    }
}
