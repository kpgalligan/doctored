//! How `core/src/psd_spot.rs` read a file's spot channels before Blood took it (`blood/psd_spot.blood`): the parity tests' oracle.

use doctored_core::spot_channel::SpotInk;

use crate::psd_container_oracle::Container;
use crate::psd_framing_oracle::{rle_rows, unpack_packbits, validate_packbits};
use crate::psd_framing_replaced_oracle::LayeredContainer;
use crate::psd_spot_records_oracle::{
    read_saved, spot_lab, stored, DISPLAY_INFO, KIND_SPOT, LAB_SPACE, NAMES, UNICODE_NAMES,
};

const MAX_DRDC_NAME_LEN: u32 = 64 * 1024;

/// `doc_channel::channels_fit_at`.
fn channels_fit_at(w: u32, h: u32, count: usize) -> bool {
    let each = u64::from(w) * u64::from(h);
    count
        <= 900_000_000_u64
            .checked_div(each)
            .map_or(256, |most| most.min(256) as usize)
}

/// `psd_spot_records::stored_run` a sample at a time.
fn stored_run(run: &mut [u8], sixteen: bool) {
    if !sixteen {
        for v in run {
            *v = stored(u16::from(*v), 255) as u8;
        }
        return;
    }
    for word in run.as_chunks_mut::<2>().0 {
        *word = stored(u16::from_be_bytes(*word), 65535).to_be_bytes();
    }
}

/// What a file's saved channels give (module doc): the kept spot channels
/// as (saved index, name, ink), the count of saved channels NOT kept, and the
/// report's loss lines.
pub struct SpotRecords {
    pub kept: Vec<(usize, String, SpotInk)>,
    pub alpha: usize,
    pub losses: Vec<String>,
}

impl SpotRecords {
    /// The import observation naming every kept spot channel.
    pub fn observation(&self) -> Option<String> {
        if self.kept.is_empty() {
            return None;
        }
        let names: Vec<String> = self
            .kept
            .iter()
            .map(|(_, name, _)| format!("\u{201c}{name}\u{201d}"))
            .collect();
        Some(format!(
            "{} spot channels open as spot channels with their names, inks (D50 Lab) and solidity: {}.",
            self.kept.len(),
            names.join(", ")
        ))
    }
}

/// True for the files whose spot channels are read: colour mode 1, 3, 4 or
/// 8 at 8 or 16 bits, in a PSD or PSB.
pub fn reads_spots(container: &Container<'_>) -> bool {
    matches!(container.color, 1 | 3 | 4 | 8)
        && matches!(container.depth, 8 | 16)
        && container.kind != LayeredContainer::Tiff
}

fn base_planes(color: u16) -> usize {
    match color {
        3 => 3,
        4 => 4,
        _ => 1,
    }
}

/// `name` cut to the native name limit on a character boundary (a TIFF's
/// spot channels too, `tiff_spot`).
pub fn native_name(name: &str) -> &str {
    let mut end = name.len().min(MAX_DRDC_NAME_LEN as usize);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    &name[..end]
}

/// The spot channels among a file's `count` saved channels, read from its
/// resources (`resource(id)`: 1006, 1045, 1077), as (saved index, name,
/// ink): every channel of kind spot with a Lab ink `SpotInk::new` holds.
/// `merged` lets the lists lead with the merged transparency's entry. A
/// resource mismatch, a non-Lab ink, an ink past the range and a count past
/// the channel caps of a `width` × `height` canvas are `out`'s loss lines;
/// empty when nothing is kept. The PSD container and the flat TIFF
/// (`tiff_spot`) share it, so both name a file's losses alike.
pub fn spot_candidates<'r>(
    resource: impl Fn(u16) -> Option<&'r [u8]>,
    count: usize,
    merged: bool,
    (width, height): (u32, u32),
    out: &mut SpotRecords,
) -> Vec<(usize, String, SpotInk)> {
    let Some(display) = resource(DISPLAY_INFO) else {
        return Vec::new();
    };
    let saved = match read_saved(
        resource(NAMES),
        resource(UNICODE_NAMES),
        Some(display),
        count,
        merged,
    ) {
        Ok(saved) => saved,
        Err(_) => {
            out.losses.push(format!("This file's saved-channel resources (1006, 1045, 1077) do not match its {count} saved channels; no spot channel is retained."));
            return Vec::new();
        }
    };
    let mut candidates = Vec::new();
    for (index, channel) in saved.into_iter().enumerate() {
        if channel.display.kind != KIND_SPOT {
            continue;
        }
        let name = channel.name;
        if channel.display.color_space != LAB_SPACE {
            out.losses.push(format!(
                "Spot channel \u{201c}{name}\u{201d} stores its ink in colour space {}, which Doctored does not read; it is not retained.",
                channel.display.color_space
            ));
            continue;
        }
        match spot_lab(&channel.display).and_then(|(lab, s)| SpotInk::new(lab, s).ok()) {
            Some(ink) => candidates.push((index, name, ink)),
            None => out.losses.push(format!(
                "Spot channel \u{201c}{name}\u{201d} stores an ink Doctored cannot hold; it is not retained."
            )),
        }
    }
    let n = candidates.len();
    if n > 0 && !channels_fit_at(width, height, n) {
        out.losses.push(channel_limit_loss(n));
        return Vec::new();
    }
    candidates
}

/// The loss line for `n` spot channels a file holds but Doctored's channel
/// limits cannot admit; shared by the PSD and TIFF spot readers.
pub fn channel_limit_loss(n: usize) -> String {
    format!("{n} spot channels exceed Doctored's channel limits; none is retained.")
}

/// The loss line for a file's spot channel planes that Doctored cannot
/// read, for `reason`; shared by the PSD and TIFF spot readers.
pub fn planes_unreadable_loss(reason: &str) -> String {
    format!("Spot channel planes in this file are not readable ({reason}); no spot channel is retained.")
}

fn word_at(bytes: &[u8]) -> Result<u16, String> {
    bytes
        .get(..2)
        .map(|b| u16::from_be_bytes([b[0], b[1]]))
        .ok_or_else(|| "truncated PSD composite".to_string())
}

impl Container<'_> {
    /// The first saved plane and the saved channels' count (module doc).
    fn saved_span(&self) -> (usize, usize) {
        let base = base_planes(self.color);
        let channels = usize::from(self.channels);
        let first = base + usize::from(self.merged_alpha && channels > base);
        (first, channels.saturating_sub(first))
    }

    /// The saved channels' reading (module doc); a layered TIFF's are its
    /// composite's extra samples (`tiff_spot::layered_spot_records`). No
    /// plane is decoded, so every open's plan reads it.
    pub fn spot_records(&self) -> SpotRecords {
        let (first, count) = self.saved_span();
        let mut out = SpotRecords {
            kept: Vec::new(),
            alpha: count,
            losses: Vec::new(),
        };
        if count == 0 || !reads_spots(self) {
            return out;
        }
        let merged = first > base_planes(self.color);
        let candidates = spot_candidates(
            |id| self.resource(id).ok().flatten(),
            count,
            merged,
            (self.width, self.height),
            &mut out,
        );
        if candidates.is_empty() {
            return out;
        }
        let n = candidates.len();
        match self.spot_framing(first, &candidates) {
            Ok(true) => {}
            Ok(false) => {
                out.losses.push(format!(
                    "This file's stored composite is ZIP-compressed; its {n} spot channels are not read."
                ));
                return out;
            }
            Err(e) => {
                out.losses.push(planes_unreadable_loss(&e));
                return out;
            }
        }
        out.alpha = count - n;
        out.kept = candidates;
        out
    }

    /// The kept planes' framing (module doc): `Ok(false)` for a ZIP
    /// composite, whose planes are not read.
    fn spot_framing(
        &self,
        first: usize,
        kept: &[(usize, String, SpotInk)],
    ) -> Result<bool, String> {
        let pixels = self.width as usize * self.height as usize;
        let sample_bytes = self.sample_bytes() as usize;
        let channels = usize::from(self.channels);
        let height = self.height as usize;
        match word_at(self.composite)? {
            0 => {
                let expected = pixels
                    .checked_mul(channels * sample_bytes)
                    .and_then(|v| v.checked_add(2))
                    .ok_or("PSD composite size overflow")?;
                if self.composite.len() != expected {
                    return Err("PSD raw composite length mismatch".into());
                }
                Ok(true)
            }
            1 => {
                let rows = rle_rows(&self.composite[2..], channels * height, self.kind.large())?;
                let row_bytes = self.width as usize * sample_bytes;
                for (saved, _, _) in kept {
                    let plane = first + saved;
                    for row in &rows[plane * height..(plane + 1) * height] {
                        validate_packbits(row, row_bytes)?;
                    }
                }
                Ok(true)
            }
            2 | 3 => Ok(false),
            _ => Err("PSD stored composite uses unsupported compression".into()),
        }
    }

    /// Saved channel `saved`'s plane as COVERAGE at the file's depth
    /// (`sample_bytes` 1, or 2 big-endian), the polarity undone.
    pub fn spot_plane(&self, saved: usize, sample_bytes: usize) -> Result<Vec<u8>, String> {
        let (first, count) = self.saved_span();
        if saved >= count {
            return Err("the saved channel is out of range".into());
        }
        let plane = first + saved;
        let pixels = self.width as usize * self.height as usize;
        let height = self.height as usize;
        let row_bytes = self.width as usize * sample_bytes;
        let mut out = match word_at(self.composite)? {
            0 => {
                let start = 2 + plane * pixels * sample_bytes;
                self.composite
                    .get(start..start + pixels * sample_bytes)
                    .ok_or("PSD raw composite length mismatch")?
                    .to_vec()
            }
            1 => {
                let rows = rle_rows(
                    &self.composite[2..],
                    usize::from(self.channels) * height,
                    self.kind.large(),
                )?;
                let mut out = Vec::with_capacity(pixels * sample_bytes);
                for row in &rows[plane * height..(plane + 1) * height] {
                    out.extend_from_slice(&unpack_packbits(row, row_bytes)?);
                }
                out
            }
            _ => return Err("PSD spot planes are read only from a Raw or RLE composite".into()),
        };
        stored_run(&mut out, sample_bytes == 2);
        Ok(out)
    }
}
