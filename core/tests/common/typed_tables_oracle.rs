//! The typed native file's own tables as they were before Phase 4.18 (`core/src/precision_{clip,group_open,lock,light,guide,blend,
//! blend_if,style}_native.rs`, `precision_channel_metadata.rs`, and the `{artwork,cmyk,gray,lab,duotone,indexed,bitmap,float}_native.rs`
//! of its modes), over `native_stream_oracle`'s reader and a `Vec`. What a document has is found in the live code still, and so is
//! what a style, a description or a mode's policy may be.

use std::sync::Arc;

use doctored_core::blood::probe_native::{Input, Read};
use doctored_core::blood::probe_typed::{Asked, Table};
use doctored_core::job_control::DrJobControl;

use crate::native_readers_oracle::over;
use crate::native_stream_oracle::Reader;
use crate::native_tables_oracle::append;

/// The white point a clip is stored and read with (`float_document::DEFAULT_WHITE`).
const DEFAULT_WHITE: f32 = 4.0;

/// A blend mode by its code in a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlendMode(i32);

#[allow(non_upper_case_globals)]
impl BlendMode {
    pub const Normal: Self = Self(0);
    pub const Multiply: Self = Self(1);
    pub const Screen: Self = Self(2);
    pub const Overlay: Self = Self(3);
    pub const SoftLight: Self = Self(4);
    pub const HardLight: Self = Self(5);
    pub const Darken: Self = Self(6);
    pub const Lighten: Self = Self(7);
    pub const Difference: Self = Self(8);
    pub const Exclusion: Self = Self(9);
    pub const ColorDodge: Self = Self(10);
    pub const ColorBurn: Self = Self(11);
    pub const Addition: Self = Self(12);
    pub const Subtract: Self = Self(13);
    pub const Dissolve: Self = Self(14);
    pub const LinearBurn: Self = Self(15);
    pub const DarkerColor: Self = Self(16);
    pub const LighterColor: Self = Self(17);
    pub const VividLight: Self = Self(18);
    pub const LinearLight: Self = Self(19);
    pub const PinLight: Self = Self(20);
    pub const HardMix: Self = Self(21);
    pub const Divide: Self = Self(22);
    pub const Hue: Self = Self(23);
    pub const Saturation: Self = Self(24);
    pub const Color: Self = Self(25);
    pub const Luminosity: Self = Self(26);
    pub const PassThrough: Self = Self(27);
    pub fn from_c(value: i32) -> Option<Self> {
        (0..28).contains(&value).then_some(Self(value))
    }
    pub fn to_c(self) -> i32 {
        self.0
    }
}

fn pixel_count(width: u32, height: u32) -> Result<usize, String> {
    let count = u64::from(width) * u64::from(height);
    if count == 0 || count > 100_000_000 {
        return Err("precision prototype dimensions exceed the supported pixel limit".into());
    }
    Ok(count as usize)
}

pub mod clip {
    use super::*;

    pub fn header_bytes(count: usize) -> u64 {
        if count == 0 {
            0
        } else {
            16 + count as u64 * 4
        }
    }

    pub fn encode(
        indices: &[usize],
        out: &mut Vec<u8>,
        bound: u64,
        job: &DrJobControl,
    ) -> Result<(), String> {
        if indices.is_empty() {
            return Ok(());
        }
        append(out, b"LCLP", bound, job)?;
        for value in [1, indices.len() as u32] {
            append(out, &value.to_le_bytes(), bound, job)?;
        }
        for &index in indices {
            append(out, &(index as u32).to_le_bytes(), bound, job)?;
        }
        Ok(())
    }

    pub fn parse(
        reader: &mut Reader<'_>,
        records: usize,
        job: &DrJobControl,
    ) -> Result<Vec<usize>, String> {
        if reader.take(4)? != b"LCLP" || reader.u32()? != 1 {
            return Err("unsupported native clipping schema".into());
        }
        let count = reader.u32()? as usize;
        if count == 0 || count > records {
            return Err("invalid native clipping count".into());
        }
        let mut indices = Vec::with_capacity(count);
        for _ in 0..count {
            job.checkpoint()?;
            let index = reader.u32()? as usize;
            if index >= records || indices.last().is_some_and(|&previous| previous >= index) {
                return Err("invalid native clipping reference order or index".into());
            }
            indices.push(index);
        }
        Ok(indices)
    }
}

pub mod group_open {
    use super::*;

    /// The table's own size, or 0 when it is not written: the version word the
    /// writer emits alongside it, then the tag, the schema word and the count
    /// word ahead of the indices.
    pub fn header_bytes(count: usize) -> u64 {
        if count == 0 {
            0
        } else {
            16 + count as u64 * 4
        }
    }

    pub fn encode(
        entries: &[usize],
        out: &mut Vec<u8>,
        bound: u64,
        job: &DrJobControl,
    ) -> Result<(), String> {
        if entries.is_empty() {
            return Ok(());
        }
        // The writer must never emit a file its own reader refuses, so the
        // ordering claim `parse` makes is checked here too.
        if entries.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err("invalid native group open table".into());
        }
        let count =
            u32::try_from(entries.len()).map_err(|_| "too many native group open entries")?;
        append(out, b"LOPN", bound, job)?;
        for value in [1u32, count] {
            append(out, &value.to_le_bytes(), bound, job)?;
        }
        for &index in entries {
            let index = u32::try_from(index).map_err(|_| "invalid native group open table")?;
            append(out, &index.to_le_bytes(), bound, job)?;
        }
        Ok(())
    }

    /// Reads the closed-group indices. Whether each one names a GROUP is checked
    /// where the pending records are attached (`precision_native_read`), which is
    /// the only place the record kinds are known.
    pub fn parse(
        reader: &mut Reader<'_>,
        records: usize,
        job: &DrJobControl,
    ) -> Result<Vec<usize>, String> {
        if reader.take(4)? != b"LOPN" || reader.u32()? != 1 {
            return Err("unsupported native group open schema".into());
        }
        let count = reader.u32()? as usize;
        if count == 0 || count > records {
            return Err("invalid native group open table".into());
        }
        let mut entries: Vec<usize> = Vec::with_capacity(count);
        for _ in 0..count {
            job.checkpoint()?;
            let index = reader.u32()? as usize;
            if index >= records || entries.last().is_some_and(|&last| index <= last) {
                return Err("invalid native group open table".into());
            }
            entries.push(index);
        }
        Ok(entries)
    }
}

pub mod lock {
    use super::*;
    const LOCK_ALL: u32 = 7;
    /// The table's own size, or 0 when it is not written: the version word the
    /// writer emits alongside it, then the tag, the schema word and the count
    /// word ahead of the pairs.
    pub fn header_bytes(count: usize) -> u64 {
        if count == 0 {
            0
        } else {
            16 + count as u64 * 8
        }
    }

    pub fn encode(
        entries: &[(u32, u32)],
        out: &mut Vec<u8>,
        bound: u64,
        job: &DrJobControl,
    ) -> Result<(), String> {
        if entries.is_empty() {
            return Ok(());
        }
        // The writer must never emit a file its own reader refuses, so the one
        // structural claim `parse` makes about a value is checked here too.
        if entries.iter().any(|&(locks, _)| locks & !LOCK_ALL != 0) {
            return Err("native layer lock flags exceed the known bits".into());
        }
        let count = u32::try_from(entries.len()).map_err(|_| "too many native layer locks")?;
        append(out, b"LLNK", bound, job)?;
        for value in [1u32, count] {
            append(out, &value.to_le_bytes(), bound, job)?;
        }
        for &(locks, link) in entries {
            append(out, &locks.to_le_bytes(), bound, job)?;
            append(out, &link.to_le_bytes(), bound, job)?;
        }
        Ok(())
    }

    pub fn parse(
        reader: &mut Reader<'_>,
        records: usize,
        job: &DrJobControl,
    ) -> Result<Vec<(u32, u32)>, String> {
        if reader.take(4)? != b"LLNK" || reader.u32()? != 1 {
            return Err("unsupported native layer lock schema".into());
        }
        let count = reader.u32()? as usize;
        if count != records {
            return Err("invalid native layer lock count".into());
        }
        let mut entries: Vec<(u32, u32)> = Vec::with_capacity(count);
        for _ in 0..count {
            job.checkpoint()?;
            // Masked, never refused: bits 3..31 are reserved, and a file from a
            // newer build loads with the locks this one understands rather than
            // being rejected outright (`doc_lock`'s module doc).
            let locks = reader.u32()? & LOCK_ALL;
            let link = reader.u32()?;
            entries.push((locks, link));
        }
        Ok(entries)
    }
}

pub mod light {
    use super::*;
    use doctored_core::style::GlobalLight;
    /// The table's own size, or 0 when it is not written: the version word the
    /// writer emits alongside it, then the tag, the schema word and the two
    /// f32 components.
    pub fn header_bytes(light: GlobalLight) -> u64 {
        if light == GlobalLight::default() {
            0
        } else {
            20
        }
    }

    /// Writes the table, or nothing for the default light.
    pub fn encode(
        light: GlobalLight,
        out: &mut Vec<u8>,
        bound: u64,
        job: &DrJobControl,
    ) -> Result<(), String> {
        if light == GlobalLight::default() {
            return Ok(());
        }
        append(out, b"LGLT", bound, job)?;
        append(out, &1u32.to_le_bytes(), bound, job)?;
        append(out, &light.angle.to_le_bytes(), bound, job)?;
        append(out, &light.altitude.to_le_bytes(), bound, job)
    }

    /// Reads the table. The values are repaired, never refused, through the one
    /// sanitizer.
    pub fn parse(reader: &mut Reader<'_>) -> Result<GlobalLight, String> {
        if reader.take(4)? != b"LGLT" || reader.u32()? != 1 {
            return Err("unsupported native global light schema".into());
        }
        Ok(GlobalLight {
            angle: reader.f32()?,
            altitude: reader.f32()?,
        }
        .sane())
    }
}

pub mod guide {
    use super::*;
    use crate::drdc_oracle::{sane_origin, sane_position};
    const MAX_GUIDES: usize = 1024;
    /// What the writer stores: the sanitized ruler origin, then one
    /// `(orientation byte, position)` pair per guide. Named because the plan,
    /// the writer and the size helper all pass it around, and an anonymous tuple
    /// that deep reads as noise at every one of them.
    pub type GuideEntries = ((f64, f64), Vec<(u8, f64)>);

    /// The table's own size, or 0 when it is not written: the version word the
    /// writer emits alongside it, then the tag, the schema word, the two origin
    /// doubles and the count word ahead of the nine-byte guides.
    pub fn header_bytes(entries: Option<&GuideEntries>) -> u64 {
        match entries {
            None => 0,
            Some((_, guides)) => 32 + guides.len() as u64 * 9,
        }
    }

    pub fn encode(
        entries: &Option<GuideEntries>,
        out: &mut Vec<u8>,
        bound: u64,
        job: &DrJobControl,
    ) -> Result<(), String> {
        let Some((origin, guides)) = entries else {
            return Ok(());
        };
        // The writer enforces the reader's cap, as the byte writer does.
        let count = u32::try_from(guides.len())
            .ok()
            .filter(|&c| c as usize <= MAX_GUIDES)
            .ok_or_else(|| format!("too many guides (max {MAX_GUIDES})"))?;
        append(out, b"LGDE", bound, job)?;
        append(out, &1u32.to_le_bytes(), bound, job)?;
        for value in [origin.0, origin.1] {
            append(out, &value.to_le_bytes(), bound, job)?;
        }
        append(out, &count.to_le_bytes(), bound, job)?;
        for (orientation, position) in guides {
            append(out, &[*orientation], bound, job)?;
            append(out, &position.to_le_bytes(), bound, job)?;
        }
        Ok(())
    }

    pub fn parse(
        reader: &mut Reader<'_>,
        width: u32,
        height: u32,
        job: &DrJobControl,
    ) -> Result<GuideEntries, String> {
        if reader.take(4)? != b"LGDE" || reader.u32()? != 1 {
            return Err("unsupported native guide schema".into());
        }
        let origin = sane_origin((reader.f64()?, reader.f64()?), width, height);
        let count = reader.u32()? as usize;
        if count > MAX_GUIDES {
            return Err("invalid native guide count".into());
        }
        let mut guides: Vec<(u8, f64)> = Vec::with_capacity(count);
        for _ in 0..count {
            job.checkpoint()?;
            let raw = reader.u8()?;
            if raw > 1 {
                return Err("unsupported native guide orientation".into());
            }
            let extent = f64::from(if raw == 0 { height } else { width });
            // Through `Guide::new`, so a loaded guide takes a FRESH identity:
            // the id is a session handle, never a persisted property.
            if let Some(position) = sane_position(reader.f64()?, extent) {
                guides.push((raw, position));
            }
        }
        Ok((origin, guides))
    }
}

pub mod blend {
    use super::*;
    /// `precision_layer_blend::is_nondefault`, whose `COLOR_MODES` were every mode but Pass Through.
    fn is_nondefault(mode: BlendMode) -> bool {
        mode != BlendMode::Normal && mode != BlendMode::PassThrough
    }

    pub const BASIC_VERSION: u32 = 26;

    pub const SEPARABLE_VERSION: u32 = 27;

    pub const FOUR_MODE_VERSION: u32 = 30;

    pub const FIVE_MODE_VERSION: u32 = 31;

    pub const HSL_VERSION: u32 = 33;

    pub const THRESHOLD_VERSION: u32 = 34;

    /// Schema 7: schema6's twenty-six modes, now also on adjustment records.
    pub const ADJUSTMENT_VERSION: u32 = 37;

    const SCHEMA1_MODES: [BlendMode; 2] = [BlendMode::Multiply, BlendMode::Screen];

    const SCHEMA2_MODES: [BlendMode; 9] = [
        BlendMode::Multiply,
        BlendMode::Screen,
        BlendMode::Overlay,
        BlendMode::SoftLight,
        BlendMode::HardLight,
        BlendMode::Darken,
        BlendMode::Lighten,
        BlendMode::Difference,
        BlendMode::Exclusion,
    ];

    const SCHEMA3_ADDITIONS: [BlendMode; 4] = [
        BlendMode::ColorDodge,
        BlendMode::ColorBurn,
        BlendMode::Addition,
        BlendMode::LinearBurn,
    ];

    const SCHEMA4_ADDITIONS: [BlendMode; 5] = [
        BlendMode::Subtract,
        BlendMode::VividLight,
        BlendMode::LinearLight,
        BlendMode::PinLight,
        BlendMode::Divide,
    ];

    const SCHEMA5_ADDITIONS: [BlendMode; 4] = [
        BlendMode::Hue,
        BlendMode::Saturation,
        BlendMode::Color,
        BlendMode::Luminosity,
    ];

    const SCHEMA6_ADDITIONS: [BlendMode; 4] = [
        BlendMode::Dissolve,
        BlendMode::DarkerColor,
        BlendMode::LighterColor,
        BlendMode::HardMix,
    ];

    fn schema_allows(version: u32, mode: BlendMode) -> bool {
        match version {
            BASIC_VERSION => SCHEMA1_MODES.contains(&mode),
            SEPARABLE_VERSION => SCHEMA2_MODES.contains(&mode),
            FOUR_MODE_VERSION => SCHEMA2_MODES.contains(&mode) || SCHEMA3_ADDITIONS.contains(&mode),
            FIVE_MODE_VERSION => {
                SCHEMA2_MODES.contains(&mode)
                    || SCHEMA3_ADDITIONS.contains(&mode)
                    || SCHEMA4_ADDITIONS.contains(&mode)
            }
            HSL_VERSION => {
                SCHEMA2_MODES.contains(&mode)
                    || SCHEMA3_ADDITIONS.contains(&mode)
                    || SCHEMA4_ADDITIONS.contains(&mode)
                    || SCHEMA5_ADDITIONS.contains(&mode)
            }
            THRESHOLD_VERSION | ADJUSTMENT_VERSION => {
                SCHEMA2_MODES.contains(&mode)
                    || SCHEMA3_ADDITIONS.contains(&mode)
                    || SCHEMA4_ADDITIONS.contains(&mode)
                    || SCHEMA5_ADDITIONS.contains(&mode)
                    || SCHEMA6_ADDITIONS.contains(&mode)
            }
            _ => false,
        }
    }

    pub fn version(records: &[(BlendMode, bool)]) -> Option<u32> {
        let mut version = None;
        for &(mode, adjusts) in records {
            if is_nondefault(mode) {
                // An adjustment TARGET needs schema7 whatever its mode is; every
                // other record keeps the oldest schema its mode first appeared in.
                let required = if adjusts {
                    ADJUSTMENT_VERSION
                } else if SCHEMA1_MODES.contains(&mode) {
                    BASIC_VERSION
                } else if SCHEMA2_MODES.contains(&mode) {
                    SEPARABLE_VERSION
                } else if SCHEMA3_ADDITIONS.contains(&mode) {
                    FOUR_MODE_VERSION
                } else if SCHEMA4_ADDITIONS.contains(&mode) {
                    FIVE_MODE_VERSION
                } else if SCHEMA5_ADDITIONS.contains(&mode) {
                    HSL_VERSION
                } else {
                    THRESHOLD_VERSION
                };
                version = Some(version.unwrap_or(0).max(required));
            }
        }
        version
    }

    fn schema(version: u32) -> Result<u32, String> {
        match version {
            BASIC_VERSION => Ok(1),
            SEPARABLE_VERSION => Ok(2),
            FOUR_MODE_VERSION => Ok(3),
            FIVE_MODE_VERSION => Ok(4),
            HSL_VERSION => Ok(5),
            THRESHOLD_VERSION => Ok(6),
            ADJUSTMENT_VERSION => Ok(7),
            _ => Err("unsupported native layer blend version".into()),
        }
    }

    fn count(records: &[(BlendMode, bool)]) -> usize {
        records.iter().filter(|r| is_nondefault(r.0)).count()
    }

    pub fn header_bytes(records: &[(BlendMode, bool)]) -> u64 {
        let n = count(records);
        if n == 0 {
            0
        } else {
            16 + n as u64 * 8
        }
    }

    pub fn encode(
        records: &[(BlendMode, bool)],
        out: &mut Vec<u8>,
        bound: u64,
        job: &DrJobControl,
    ) -> Result<(), String> {
        let n = count(records);
        if n == 0 {
            return Ok(());
        }
        append(out, b"LBLD", bound, job)?;
        for value in [
            schema(version(records).ok_or("missing native blend version")?)?,
            n as u32,
        ] {
            append(out, &value.to_le_bytes(), bound, job)?;
        }
        for (index, &(mode, _)) in records.iter().enumerate() {
            job.checkpoint()?;
            if is_nondefault(mode) {
                for value in [index as u32, mode.to_c() as u32] {
                    append(out, &value.to_le_bytes(), bound, job)?;
                }
            }
        }
        Ok(())
    }

    pub fn parse(
        reader: &mut Reader<'_>,
        records: usize,
        version: u32,
        job: &DrJobControl,
    ) -> Result<Vec<(usize, BlendMode)>, String> {
        if reader.take(4)? != b"LBLD" || reader.u32()? != schema(version)? {
            return Err("unsupported native layer blend schema".into());
        }
        let count = reader.u32()? as usize;
        if count == 0 || count > records {
            return Err("invalid native layer blend count".into());
        }
        let mut out = Vec::with_capacity(count);
        for _ in 0..count {
            job.checkpoint()?;
            let index = reader.u32()? as usize;
            let mode = i32::try_from(reader.u32()?)
                .ok()
                .and_then(BlendMode::from_c)
                .filter(|&mode| schema_allows(version, mode))
                .ok_or("unsupported native layer blend mode")?;
            if index >= records || out.last().is_some_and(|&(prior, _)| index <= prior) {
                return Err("invalid native layer blend reference order or index".into());
            }
            out.push((index, mode));
        }
        Ok(out)
    }
}

pub mod blend_if {
    use super::*;
    use doctored_core::style::{BlendIf, BlendIfChannel, BlendIfRange, MAX_EXTRA_RANGES};
    /// The channel codes: 0 gray, 1 red, 2 green, 3 blue and (#1, a CMYK
    /// document's plates, under DRDC 86) 4 cyan, 5 magenta, 6 yellow, 7 black.
    const CHANNELS: [BlendIfChannel; 8] = [
        BlendIfChannel::Gray,
        BlendIfChannel::Red,
        BlendIfChannel::Green,
        BlendIfChannel::Blue,
        BlendIfChannel::Cyan,
        BlendIfChannel::Magenta,
        BlendIfChannel::Yellow,
        BlendIfChannel::Black,
    ];

    /// The `LBIF` table's bound: schema 1 (`multichannel` false) is 16 bytes of
    /// header plus 16 an entry; schema 2 bounds an entry at its index, its range
    /// count and eight ranges of 12 bytes (`16 + count·(8 + 12·8)`).
    pub fn header_bytes(count: usize, multichannel: bool) -> u64 {
        if count == 0 {
            0
        } else if multichannel {
            16 + count as u64 * (8 + 12 * MAX_RANGES as u64)
        } else {
            16 + count as u64 * 16
        }
    }

    /// The most ranges one schema 2 entry holds: one per channel.
    const MAX_RANGES: usize = MAX_EXTRA_RANGES + 1;

    /// Whether some entry needs schema 2 (more than one range).
    pub fn needs_schema2(entries: &[(usize, BlendIf)]) -> bool {
        entries.iter().any(|(_, b)| b.is_multichannel())
    }

    fn channel_code(channel: BlendIfChannel) -> Result<u32, String> {
        Ok(CHANNELS
            .iter()
            .position(|&c| c == channel)
            .ok_or("unknown native blend-if channel")? as u32)
    }

    /// Schema 1 when every entry holds one range (the prior writer's exact
    /// bytes), else schema 2 (module doc). The writer enforces the reader's
    /// rules: a schema 2 entry's ranges are canonical (channels strictly
    /// ascending, none identity), so every table it writes reads back.
    pub fn encode(
        entries: &[(usize, BlendIf)],
        out: &mut Vec<u8>,
        bound: u64,
        job: &DrJobControl,
    ) -> Result<(), String> {
        if entries.is_empty() {
            return Ok(());
        }
        let schema2 = needs_schema2(entries);
        append(out, b"LBIF", bound, job)?;
        for value in [if schema2 { 2 } else { 1 }, entries.len() as u32] {
            append(out, &value.to_le_bytes(), bound, job)?;
        }
        for &(index, blend_if) in entries {
            if !schema2 {
                let channel = channel_code(blend_if.channel)?;
                for value in [index as u32, channel] {
                    append(out, &value.to_le_bytes(), bound, job)?;
                }
                append(out, &blend_if.this_layer, bound, job)?;
                append(out, &blend_if.underlying, bound, job)?;
                continue;
            }
            let ranges: Vec<BlendIfRange> = blend_if.ranges().collect();
            let canonical = ranges.windows(2).all(|w| w[0].channel < w[1].channel)
                && ranges.iter().all(|r| !r.is_identity());
            if !canonical {
                return Err("noncanonical native blend-if entry".into());
            }
            for value in [index as u32, ranges.len() as u32] {
                append(out, &value.to_le_bytes(), bound, job)?;
            }
            for range in ranges {
                append(out, &channel_code(range.channel)?.to_le_bytes(), bound, job)?;
                append(out, &range.this_layer, bound, job)?;
                append(out, &range.underlying, bound, job)?;
            }
        }
        Ok(())
    }

    fn ordered(ramp: [u8; 4]) -> bool {
        ramp[0] <= ramp[1] && ramp[1] <= ramp[2] && ramp[2] <= ramp[3]
    }

    /// One range's channel code and two ramps.
    fn read_range(reader: &mut Reader<'_>) -> Result<BlendIfRange, String> {
        let channel = *CHANNELS
            .get(reader.u32()? as usize)
            .ok_or("unsupported native blend-if channel")?;
        let mut ramps = [[0u8; 4]; 2];
        for ramp in &mut ramps {
            ramp.copy_from_slice(reader.take(4)?);
            if !ordered(*ramp) {
                return Err("invalid native blend-if ramp order".into());
            }
        }
        Ok(BlendIfRange {
            channel,
            this_layer: ramps[0],
            underlying: ramps[1],
        })
    }

    /// The `LBIF` table. Schema 2 needs word 101 (`multichannel`,
    /// `blend_if_channels_native`); every refusal lands before any PNG decodes
    /// (module doc).
    pub fn parse(
        reader: &mut Reader<'_>,
        records: usize,
        multichannel: bool,
        job: &DrJobControl,
    ) -> Result<Vec<(usize, BlendIf)>, String> {
        if reader.take(4)? != b"LBIF" {
            return Err("unsupported native blend-if schema".into());
        }
        let schema2 = match reader.u32()? {
            1 => false,
            // Worded as the schema refusal an older reader gives too, ending in
            // the word's own refusal.
            2 => claim(multichannel)
                .map(|()| true)
                .map_err(|why| format!("unsupported native blend-if schema: {why}"))?,
            _ => return Err("unsupported native blend-if schema".into()),
        };
        let count = reader.u32()? as usize;
        if count == 0 || count > records {
            return Err("invalid native blend-if count".into());
        }
        let mut out: Vec<(usize, BlendIf)> = Vec::with_capacity(count);
        for _ in 0..count {
            job.checkpoint()?;
            let index = reader.u32()? as usize;
            if index >= records || out.last().is_some_and(|&(previous, _)| previous >= index) {
                return Err("invalid native blend-if reference order or index".into());
            }
            let n = if schema2 { reader.u32()? as usize } else { 1 };
            if !(1..=MAX_RANGES).contains(&n) {
                return Err("invalid native blend-if range count".into());
            }
            let mut ranges: Vec<BlendIfRange> = Vec::with_capacity(n);
            for _ in 0..n {
                let range = read_range(reader)?;
                if ranges
                    .last()
                    .is_some_and(|last| last.channel >= range.channel)
                {
                    return Err("invalid native blend-if channel order".into());
                }
                if range.is_identity() {
                    return Err("invalid native blend-if identity entry".into());
                }
                ranges.push(range);
            }
            let (first, rest) = ranges
                .split_first()
                .ok_or("invalid native blend-if range count")?;
            let blend_if = BlendIf::from_ranges(*first, rest)?;
            out.push((index, blend_if));
        }
        if schema2 && !needs_schema2(&out) {
            return Err("noncanonical native blend-if schema".into());
        }
        Ok(out)
    }

    /// `drdc::claim` of word 101 by a file that holds what it claims.
    fn claim(has: bool) -> Result<(), String> {
        if has {
            Ok(())
        } else {
            Err("native multichannel blend if requires DRDC 101".into())
        }
    }
}

pub mod style {
    use super::*;
    use doctored_core::blood::probe_typed::holds_samples;
    use doctored_core::style::LayerStyle;
    const MAX_SAMPLES_STYLE_JSON_LEN: usize = 16 * 1024 * 1024;
    /// The largest canonical style body an entry may carry: the effects with
    /// 32-stop gradients are a few kilobytes, and a Pattern Overlay's custom
    /// tile is at most 512² × 4 bytes as base64, 1,398,104 bytes; 2 MiB
    /// holds that with every other effect beside it. A style holding native
    /// pattern samples takes [`MAX_SAMPLES_STYLE_JSON_LEN`] instead (module doc).
    pub const MAX_STYLE_JSON_LEN: usize = 2 * 1024 * 1024;

    /// The cap `style`'s canonical body is held to (module doc).
    pub fn body_cap(style: &LayerStyle) -> usize {
        if holds_samples(style) {
            MAX_SAMPLES_STYLE_JSON_LEN
        } else {
            MAX_STYLE_JSON_LEN
        }
    }

    pub fn header_bytes(entries: &[(usize, String, usize)]) -> u64 {
        if entries.is_empty() {
            0
        } else {
            16 + entries
                .iter()
                .map(|(_, s, _)| 8 + s.len() as u64)
                .sum::<u64>()
        }
    }

    pub fn encode(
        entries: &[(usize, String, usize)],
        out: &mut Vec<u8>,
        bound: u64,
        job: &DrJobControl,
    ) -> Result<(), String> {
        if entries.is_empty() {
            return Ok(());
        }
        append(out, b"LSTY", bound, job)?;
        for value in [1, entries.len() as u32] {
            append(out, &value.to_le_bytes(), bound, job)?;
        }
        for (index, json, cap) in entries {
            if json.is_empty() || json.len() > *cap {
                return Err("native layer style body exceeds its byte limit".into());
            }
            for value in [*index as u32, json.len() as u32] {
                append(out, &value.to_le_bytes(), bound, job)?;
            }
            append(out, json.as_bytes(), bound, job)?;
        }
        Ok(())
    }

    /// The `LSTY` table of a file with `records` records; `samples` is whether
    /// the file claims word 115 (module doc).
    pub fn parse(
        reader: &mut Reader<'_>,
        records: usize,
        samples: bool,
        job: &DrJobControl,
    ) -> Result<Vec<(usize, Arc<LayerStyle>)>, String> {
        let cap = if samples {
            MAX_SAMPLES_STYLE_JSON_LEN
        } else {
            MAX_STYLE_JSON_LEN
        };
        if reader.take(4)? != b"LSTY" || reader.u32()? != 1 {
            return Err("unsupported native layer style schema".into());
        }
        let count = reader.u32()? as usize;
        if count == 0 || count > records {
            return Err("invalid native layer style count".into());
        }
        let mut out: Vec<(usize, Arc<LayerStyle>)> = Vec::with_capacity(count);
        for _ in 0..count {
            job.checkpoint()?;
            let index = reader.u32()? as usize;
            if index >= records || out.last().is_some_and(|&(previous, _)| previous >= index) {
                return Err("invalid native layer style reference order or index".into());
            }
            let length = reader.u32()? as usize;
            if length == 0 || length > cap {
                return Err("invalid native layer style body length".into());
            }
            let bytes = reader.take(length)?;
            let text = std::str::from_utf8(bytes)
                .map_err(|_| "native layer style body is not UTF-8".to_string())?;
            let style = LayerStyle::from_json(text)
                .map_err(|e| format!("invalid native layer style body: {e}"))?;
            if length > body_cap(&style) {
                return Err("invalid native layer style body length".into());
            }
            if style.blend_if.is_some() {
                return Err("native layer style body carries a Blend If".into());
            }
            if style.is_identity() {
                return Err("invalid native layer style identity entry".into());
            }
            if style.to_json().as_bytes() != bytes {
                return Err("native layer style body is not canonical".into());
            }
            out.push((index, Arc::new(style)));
        }
        Ok(out)
    }
}

pub mod channel {
    use super::*;
    use doctored_core::precision_channel_metadata::ChannelMetadata;
    use serde::Deserialize;
    fn validate(metadata: &ChannelMetadata) -> Result<(), String> {
        if !metadata.overlay_opacity.is_finite() || !(0.0..=1.0).contains(&metadata.overlay_opacity)
        {
            return Err("channel overlay opacity must be finite and within0...1".into());
        }
        if let Some(text) = &metadata.provenance {
            provenance(text)?;
        }
        Ok(())
    }
    fn present(channels: &[ChannelMetadata]) -> bool {
        channels
            .iter()
            .any(|metadata| *metadata != ChannelMetadata::default())
    }
    pub const MAX_PROVENANCE_BYTES: usize = 32 * 1024;

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct AuxiliaryProvenance {
        version: u32,
        kind: String,
        name: String,
        source_format: String,
        source_bits: u32,
        precision_basis: String,
        encoded_precision: String,
        source_width: u32,
        source_height: u32,
        exif_orientation: u32,
        orientation_applied: bool,
        coverage_mapping: String,
        alignment: String,
        finite_range: Option<[f64; 2]>,
    }

    pub fn provenance(text: &str) -> Result<Arc<String>, String> {
        if text.len() > MAX_PROVENANCE_BYTES {
            return Err("auxiliary channel provenance exceeds32KiB".into());
        }
        let value: AuxiliaryProvenance = serde_json::from_str(text)
            .map_err(|e| format!("invalid auxiliary channel provenance: {e}"))?;
        let bits = match value.source_format.as_str() {
            "one_component8" => 8,
            "one_component16" | "float16" | "disparity_float16" | "depth_float16" => 16,
            "float32" | "disparity_float32" | "depth_float32" => 32,
            _ => return Err("unsupported auxiliary source coverage format".into()),
        };
        let depth = value.source_format.starts_with("depth_")
            || value.source_format.starts_with("disparity_");
        if value.version != 1
            || value.kind != "camera_auxiliary"
            || value.name.len() > 64 * 1024
            || value.source_bits != bits
            || value.precision_basis != "decoded_auxiliary_buffer"
            || value.encoded_precision != "not_inspected"
            || !(1..=8).contains(&value.exif_orientation)
            || !value.orientation_applied
            || value.alignment != "oriented_full_image_bilinear"
            || value.coverage_mapping
                != if depth {
                    "finite_scene_range_near_white"
                } else {
                    "identity_unorm"
                }
            || value
                .finite_range
                .is_some_and(|r| !r[0].is_finite() || !r[1].is_finite() || r[0] > r[1])
        {
            return Err("invalid auxiliary coverage precision or alignment contract".into());
        }
        pixel_count(value.source_width, value.source_height)?;
        // Canonical sorted JSON makes equivalent caller field ordering a no-op.
        let canonical: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let canonical = canonical.to_string();
        if canonical.len() > MAX_PROVENANCE_BYTES {
            return Err("canonical auxiliary provenance exceeds32KiB".into());
        }
        Ok(Arc::new(canonical))
    }

    pub fn header_bytes(channels: &[ChannelMetadata]) -> u64 {
        if present(channels) {
            12 + channels
                .iter()
                .map(|c| 12 + c.provenance.as_ref().map_or(0, |s| s.len() as u64))
                .sum::<u64>()
        } else {
            0
        }
    }

    pub fn encode(
        channels: &[ChannelMetadata],
        out: &mut Vec<u8>,
        bound: u64,
        job: &DrJobControl,
    ) -> Result<(), String> {
        if !present(channels) {
            return Ok(());
        }
        append(out, b"CHPR", bound, job)?;
        append(out, &(channels.len() as u32).to_le_bytes(), bound, job)?;
        for metadata in channels {
            validate(metadata)?;
            append(out, &metadata.overlay_color, bound, job)?;
            append(out, &metadata.overlay_opacity.to_le_bytes(), bound, job)?;
            append(
                out,
                &[u8::from(metadata.color_indicates_selected)],
                bound,
                job,
            )?;
            let text = metadata.provenance.as_ref().map_or("", |s| s.as_str());
            append(out, &(text.len() as u32).to_le_bytes(), bound, job)?;
            append(out, text.as_bytes(), bound, job)?;
        }
        Ok(())
    }

    pub fn parse<'a>(
        reader: &mut Reader<'a>,
        count: usize,
        job: &DrJobControl,
    ) -> Result<Vec<(ChannelMetadata, &'a str)>, String> {
        if reader.take(4)? != b"CHPR" || reader.u32()? as usize != count {
            return Err("native channel metadata count differs from channel records".into());
        }
        let mut out = Vec::with_capacity(count);
        for _ in 0..count {
            job.checkpoint()?;
            let color = reader.take(3)?;
            let overlay_color = [color[0], color[1], color[2]];
            let overlay_opacity = reader.f32()?;
            let color_indicates_selected = match reader.u8()? {
                0 => false,
                1 => true,
                _ => return Err("invalid native channel overlay flag".into()),
            };
            let length = reader.u32()? as usize;
            if length > MAX_PROVENANCE_BYTES {
                return Err("native channel provenance exceeds32KiB".into());
            }
            let text = std::str::from_utf8(reader.take(length)?)
                .map_err(|_| "native channel provenance is not UTF-8")?;
            // Keep text borrowed until complete native memory admission. Parsing
            // transiently uses at most one bounded descriptor, not their aggregate.
            if !text.is_empty() {
                provenance(text)?;
            }
            let metadata = ChannelMetadata {
                overlay_color,
                overlay_opacity,
                color_indicates_selected,
                provenance: None,
                spot: None,
            };
            validate(&metadata)?;
            out.push((metadata, text));
        }
        Ok(out)
    }
}

pub mod artwork {
    use super::*;
    use doctored_core::artwork_document::validate;
    pub fn header_bytes(entries: &[(usize, &str)]) -> u64 {
        let mut bytes = 0;
        for (_, s) in entries {
            bytes += 8 + s.len() as u64;
        }
        if bytes == 0 {
            0
        } else {
            12 + bytes
        }
    }

    pub fn encode(
        entries: &[(usize, &str)],
        out: &mut Vec<u8>,
        bound: u64,
        job: &DrJobControl,
    ) -> Result<(), String> {
        let count = entries.len();
        append(out, b"ADSC", bound, job)?;
        append(out, &(count as u32).to_le_bytes(), bound, job)?;
        for &(index, text) in entries {
            {
                validate(text)?;
                append(out, &(index as u32).to_le_bytes(), bound, job)?;
                append(out, &(text.len() as u32).to_le_bytes(), bound, job)?;
                append(out, text.as_bytes(), bound, job)?;
            }
        }
        Ok(())
    }

    /// The ADSC table, each entry at most `cap` bytes (`MAX_DESCRIPTION`, or
    /// `MAX_LARGE_DESCRIPTION` under word 102).
    pub fn parse<'a>(
        reader: &mut Reader<'a>,
        records: usize,
        cap: usize,
    ) -> Result<Vec<(usize, &'a str)>, String> {
        if reader.take(4)? != b"ADSC" {
            return Err("missing typed artwork description table".into());
        }
        let count = reader.u32()? as usize;
        if count > records {
            return Err("typed artwork description count exceeds layer count".into());
        }
        let mut out = Vec::with_capacity(count);
        let mut previous = None;
        for _ in 0..count {
            let index = reader.u32()? as usize;
            let size = reader.u32()? as usize;
            if index >= records || previous.is_some_and(|old| index <= old) || size > cap {
                return Err("invalid typed artwork description reference or size".into());
            }
            let text = std::str::from_utf8(reader.take(size)?)
                .map_err(|_| "typed artwork description is not UTF-8")?;
            out.push((index, text));
            previous = Some(index);
        }
        Ok(out)
    }
}

pub mod cmyk {
    use super::*;
    const MAX_DRDC_BLOB_LEN: u32 = 16 * 1024 * 1024;
    /// Writes the `CMYK` table for a CMYK document; nothing otherwise.
    pub fn encode(
        (depth, bytes): (u32, &[u8]),
        out: &mut Vec<u8>,
        bound: u64,
        job: &DrJobControl,
    ) -> Result<(), String> {
        append(out, b"CMYK", bound, job)?;
        append(out, &1_u32.to_le_bytes(), bound, job)?;
        append(out, &[depth as u8], bound, job)?;
        append(out, &(bytes.len() as u32).to_le_bytes(), bound, job)?;
        append(out, bytes, bound, job)
    }

    /// Reads the table into a policy. A schema, depth or profile this build does
    /// not admit refuses before any pixel decodes.
    pub fn parse(reader: &mut Reader<'_>) -> Result<(u32, Vec<u8>), String> {
        if reader.take(4)? != b"CMYK" || reader.u32()? != 1 {
            return Err("unsupported native CMYK schema".into());
        }
        let depth = Some(u32::from(reader.u8()?))
            .filter(|d| matches!(d, 8 | 16))
            .ok_or("invalid native CMYK depth")?;
        let length = reader.u32()?;
        if length > MAX_DRDC_BLOB_LEN {
            return Err("native CMYK profile exceeds its byte limit".into());
        }
        Ok((depth, reader.take(length as usize)?.to_vec()))
    }
}

pub mod gray {
    use super::*;
    const MAX_DRDC_BLOB_LEN: u32 = 16 * 1024 * 1024;
    /// The `GRAY` table's bytes (module doc).
    pub fn table_bytes(depth: u32, bytes: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(13 + bytes.len());
        out.extend_from_slice(b"GRAY");
        out.extend_from_slice(&1_u32.to_le_bytes());
        out.push(depth as u8);
        out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(bytes);
        out
    }

    /// Reads the table into a policy. A schema, depth or profile this build does
    /// not admit refuses before any pixel decodes.
    pub fn parse(reader: &mut Reader<'_>) -> Result<(u32, Vec<u8>), String> {
        if reader.take(4)? != b"GRAY" || reader.u32()? != 1 {
            return Err("unsupported native Gray schema".into());
        }
        let depth = Some(u32::from(reader.u8()?))
            .filter(|d| matches!(d, 8 | 16 | 32))
            .ok_or("invalid native Gray depth")?;
        let length = reader.u32()?;
        if length > MAX_DRDC_BLOB_LEN {
            return Err("native Gray profile exceeds its byte limit".into());
        }
        Ok((depth, reader.take(length as usize)?.to_vec()))
    }
}

pub mod lab {
    use super::*;

    /// The `LAB ` table's bytes (module doc).
    pub fn table_bytes(depth: u32) -> Vec<u8> {
        let mut out = Vec::with_capacity(9);
        out.extend_from_slice(b"LAB ");
        out.extend_from_slice(&1_u32.to_le_bytes());
        out.push(depth as u8);
        out
    }

    /// Reads the table into a policy. A schema or depth this build does not
    /// admit refuses before any pixel decodes.
    pub fn parse(reader: &mut Reader<'_>) -> Result<u32, String> {
        if reader.take(4)? != b"LAB " || reader.u32()? != 1 {
            return Err("unsupported native Lab schema".into());
        }
        let depth = Some(u32::from(reader.u8()?))
            .filter(|d| matches!(d, 8 | 16))
            .ok_or("invalid native Lab depth")?;
        Ok(depth)
    }
}

pub mod duotone {
    use super::*;
    use doctored_core::blood::probe_typed::Duotone;
    const MAX_INKS: usize = 4;
    fn bits(lab: [f64; 3]) -> [u64; 3] {
        lab.map(f64::to_bits)
    }
    /// The `DUOT` table's bytes (module doc).
    pub fn table_bytes((inks, overprints): &Duotone) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"DUOT");
        out.extend_from_slice(&1_u32.to_le_bytes());
        out.push(inks.len() as u8);
        for (name, lab, curve) in inks {
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(name.as_bytes());
            for v in lab {
                out.extend_from_slice(&v.to_le_bytes());
            }
            for slot in curve {
                out.push(u8::from(slot.is_some()));
                out.extend_from_slice(&slot.unwrap_or(0).to_le_bytes());
            }
        }
        out.push(overprints.len() as u8);
        for lab in overprints {
            out.push(u8::from(lab.is_some()));
            for v in lab.unwrap_or([0; 3]) {
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
        out
    }

    /// A set flag: 0 or 1, else a refusal.
    fn flag(reader: &mut Reader<'_>) -> Result<bool, String> {
        match reader.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err("native Duotone flag must be 0 or 1".into()),
        }
    }

    /// Reads the `DUOT` table. A schema, count, name, flag or value this build
    /// does not admit refuses before any pixel decodes.
    pub fn parse(reader: &mut Reader<'_>) -> Result<Duotone, String> {
        if reader.take(4)? != b"DUOT" || reader.u32()? != 1 {
            return Err("unsupported native Duotone schema".into());
        }
        let count = usize::from(reader.u8()?);
        if !(1..=MAX_INKS).contains(&count) {
            return Err("native Duotone ink count must be 1 to 4".into());
        }
        let mut inks = Vec::with_capacity(count);
        for _ in 0..count {
            let length = usize::from(reader.u16()?);
            let name = std::str::from_utf8(reader.take(length)?)
                .map_err(|_| "native Duotone ink name is not UTF-8")?
                .to_string();
            let lab = [reader.f64()?, reader.f64()?, reader.f64()?];
            let mut curve = [None; 13];
            for slot in &mut curve {
                let set = flag(reader)?;
                let value = reader.f64()?;
                *slot = set.then_some(value.to_bits());
            }
            inks.push((name, bits(lab), curve));
        }
        let expected = (1 << count) - 1 - count;
        if usize::from(reader.u8()?) != expected {
            return Err("native Duotone overprint count does not match its inks".into());
        }
        let mut overprints = Vec::with_capacity(expected);
        for _ in 0..expected {
            let authored = flag(reader)?;
            let lab = [reader.f64()?, reader.f64()?, reader.f64()?];
            overprints.push(authored.then_some(bits(lab)));
        }
        let made = (inks, overprints);
        doctored_core::blood::probe_typed::duotone(&made)
            .map_err(|e| format!("native Duotone document: {e}"))?;
        Ok(made)
    }
}

pub mod indexed {
    use super::*;
    pub type Policy = (Vec<[u8; 3]>, Option<u8>, [u32; 2], Vec<u8>);
    /// The `INDX` table's bytes (module doc).
    pub fn table_bytes((palette, transparent, [width, height], indices): &Policy) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"INDX");
        out.extend_from_slice(&1_u32.to_le_bytes());
        out.extend_from_slice(&(palette.len() as u16).to_le_bytes());
        for rgb in palette {
            out.extend_from_slice(rgb);
        }
        let transparent = transparent.map_or(-1, i16::from);
        out.extend_from_slice(&transparent.to_le_bytes());
        out.extend_from_slice(&width.to_le_bytes());
        out.extend_from_slice(&height.to_le_bytes());
        out.extend_from_slice(indices);
        out
    }

    /// Reads the table into a policy. A schema, count, transparent index or
    /// index this build does not admit refuses before any pixel decodes.
    pub fn parse(reader: &mut Reader<'_>) -> Result<Policy, String> {
        if reader.take(4)? != b"INDX" || reader.u32()? != 1 {
            return Err("unsupported native Indexed Color schema".into());
        }
        let count = usize::from(reader.u16()?);
        if !(2..=256).contains(&count) {
            return Err("native Indexed Color palette must hold 2 to 256 colours".into());
        }
        let palette: Vec<[u8; 3]> = reader
            .take(count * 3)?
            .as_chunks::<3>()
            .0
            .iter()
            .map(|c| [c[0], c[1], c[2]])
            .collect();
        let transparent = match reader.u16()? as i16 {
            -1 => None,
            t if (0..count as i16).contains(&t) => Some(t as u8),
            _ => {
                return Err("native Indexed Color transparent index is outside the palette".into())
            }
        };
        let width = reader.u32()?;
        let height = reader.u32()?;
        let pixels = pixel_count(width, height)?;
        let indices = reader.take(pixels)?.to_vec();
        let size = [width, height];
        doctored_core::blood::probe_typed::indexed(&palette, transparent, size, &indices)
            .map_err(|e| format!("native Indexed Color document: {e}"))?;
        Ok((palette, transparent, size, indices))
    }
}

pub mod bitmap {
    use super::*;

    /// The `BTMP` table's bytes (module doc).
    pub fn table_bytes([width, height]: [u32; 2], packed: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"BTMP");
        out.extend_from_slice(&1_u32.to_le_bytes());
        out.extend_from_slice(&width.to_le_bytes());
        out.extend_from_slice(&height.to_le_bytes());
        out.extend_from_slice(packed);
        out
    }

    /// Reads the table into a policy. A schema, size or pad bit this build does
    /// not admit refuses before any pixel is compared.
    pub fn parse(reader: &mut Reader<'_>) -> Result<([u32; 2], Vec<u8>), String> {
        if reader.take(4)? != b"BTMP" || reader.u32()? != 1 {
            return Err("unsupported native Bitmap schema".into());
        }
        let width = reader.u32()?;
        let height = reader.u32()?;
        pixel_count(width, height)?;
        let bytes = (width as usize)
            .div_ceil(8)
            .checked_mul(height as usize)
            .ok_or("native Bitmap plane is too large")?;
        let packed = reader.take(bytes)?.to_vec();
        let size = [width, height];
        doctored_core::blood::probe_typed::bitmap(size, &packed)
            .map_err(|e| format!("native Bitmap document: {e}"))?;
        Ok((size, packed))
    }
}

pub mod float {
    use super::*;

    /// Writes the `FLOT` table for a float document; writes nothing otherwise.
    pub fn encode(
        (operator, white): (u32, f32),
        out: &mut Vec<u8>,
        bound: u64,
        job: &DrJobControl,
    ) -> Result<(), String> {
        append(out, b"FLOT", bound, job)?;
        for value in [1_u32, operator] {
            append(out, &value.to_le_bytes(), bound, job)?;
        }
        append(out, &white.to_le_bytes(), bound, job)
    }

    /// Reads the table. A schema, an operator or a white point this build does
    /// not admit is a refusal, not a repair.
    pub fn parse(reader: &mut Reader<'_>) -> Result<(u32, f32), String> {
        if reader.take(4)? != b"FLOT" || reader.u32()? != 1 {
            return Err("unsupported native float schema".into());
        }
        let operator = reader.u32()?;
        let white = reader.f32()?;
        match operator {
            0 => Ok((0, DEFAULT_WHITE)),
            1 if (1.0..=65504.0).contains(&white) => Ok((1, white)),
            1 => Err("invalid native tone map white point".into()),
            _ => Err("unsupported native tone map operator".into()),
        }
    }
}

fn range(bytes: &[u8; 9]) -> doctored_core::style::BlendIfRange {
    use doctored_core::style::BlendIfChannel::*;
    let ramp = |at: usize| std::array::from_fn(|i| bytes[at + i]);
    doctored_core::style::BlendIfRange {
        channel: [Gray, Red, Green, Blue, Cyan, Magenta, Yellow, Black][usize::from(bytes[0])],
        this_layer: ramp(1),
        underlying: ramp(5),
    }
}

fn held(ranges: &[[u8; 9]]) -> doctored_core::style::BlendIf {
    let first = range(&ranges[0]);
    let mut held =
        doctored_core::style::BlendIf::single(first.channel, first.this_layer, first.underlying);
    for (slot, bytes) in held.extra.iter_mut().zip(&ranges[1..]) {
        *slot = Some(range(bytes));
    }
    held
}

fn mode(code: u32) -> BlendMode {
    BlendMode::from_c(code as i32).expect("a mode's code")
}

fn modes(entries: &[(u32, bool)]) -> Vec<(BlendMode, bool)> {
    entries
        .iter()
        .map(|&(code, adjusts)| (mode(code), adjusts))
        .collect()
}

fn settings(
    entries: &[doctored_core::blood::probe_typed::Settings],
) -> Vec<doctored_core::precision_channel_metadata::ChannelMetadata> {
    let settings = |(color, opacity, selected, provenance): &(_, u32, bool, Option<String>)| {
        doctored_core::precision_channel_metadata::ChannelMetadata {
            overlay_color: *color,
            overlay_opacity: f32::from_bits(*opacity),
            color_indicates_selected: *selected,
            provenance: provenance.clone().map(Arc::new),
            spot: None,
        }
    };
    entries.iter().map(settings).collect()
}

fn light(bits: [u32; 2]) -> doctored_core::style::GlobalLight {
    let [angle, altitude] = bits.map(f32::from_bits);
    doctored_core::style::GlobalLight { angle, altitude }
}

fn guides(
    entry: &Option<doctored_core::blood::probe_typed::Guides>,
) -> Option<guide::GuideEntries> {
    entry.as_ref().map(|(origin, guides)| {
        let guides = guides.iter().map(|&(o, at)| (o, f64::from_bits(at)));
        (origin.map(f64::from_bits).into(), guides.collect())
    })
}

fn texts(entries: &[(usize, String)]) -> Vec<(usize, &str)> {
    entries
        .iter()
        .map(|(i, text)| (*i, text.as_str()))
        .collect()
}

fn styles(entries: &[(usize, String, bool)]) -> Vec<(usize, String, usize)> {
    let cap = |samples: bool| if samples { 16 << 20 } else { 2 << 20 };
    (entries.iter())
        .map(|(i, json, samples)| (*i, json.clone(), cap(*samples)))
        .collect()
}

/// A table written after what `out` has; the modes' are made whole and put whole.
pub fn write(
    table: &Table,
    out: &mut Vec<u8>,
    bound: u64,
    job: &DrJobControl,
) -> Result<(), String> {
    match table {
        Table::Clipped(indices) => clip::encode(indices, out, bound, job),
        Table::Closed(indices) => group_open::encode(indices, out, bound, job),
        Table::Locks(entries) => lock::encode(entries, out, bound, job),
        Table::Light(bits) => light::encode(light(*bits), out, bound, job),
        Table::Guides(entry) => guide::encode(&guides(entry), out, bound, job),
        Table::Modes(entries) => blend::encode(&modes(entries), out, bound, job),
        Table::Blended(_) => unreachable!("the writer is told every record"),
        Table::BlendIf(entries) => {
            let entries: Vec<_> = entries.iter().map(|(i, r)| (*i, held(r))).collect();
            blend_if::encode(&entries, out, bound, job)
        }
        Table::Styles(entries) => style::encode(&styles(entries), out, bound, job),
        Table::Channels(entries) => channel::encode(&settings(entries), out, bound, job),
        Table::Artwork(entries) => artwork::encode(&texts(entries), out, bound, job),
        Table::Cmyk(depth, profile) => cmyk::encode((*depth, profile), out, bound, job),
        Table::Gray(depth, profile) => append(out, &gray::table_bytes(*depth, profile), bound, job),
        Table::Lab(depth) => append(out, &lab::table_bytes(*depth), bound, job),
        Table::Duotone(made) => append(out, &duotone::table_bytes(made), bound, job),
        Table::Indexed(palette, transparent, size, indices) => {
            let policy = (palette.clone(), *transparent, *size, indices.clone());
            append(out, &indexed::table_bytes(&policy), bound, job)
        }
        Table::Bitmap(size, packed) => append(out, &bitmap::table_bytes(*size, packed), bound, job),
        Table::Float(operator, white) => {
            float::encode((*operator, f32::from_bits(*white)), out, bound, job)
        }
    }
}

/// The word of records with these modes and how many are written.
pub fn claimed(entries: &[(u32, bool)]) -> Option<(u32, usize)> {
    let entries = modes(entries);
    let count = entries
        .iter()
        .filter(|(m, _)| !matches!(m.to_c(), 0 | 27))
        .count();
    blend::version(&entries).map(|version| (version, count))
}

fn read_one(reader: &mut Reader<'_>, asked: &Asked, job: &DrJobControl) -> Result<Table, String> {
    let records = asked.records;
    Ok(match asked.which {
        0 => Table::Clipped(clip::parse(reader, records, job)?),
        1 => Table::Closed(group_open::parse(reader, records, job)?),
        2 => Table::Locks(lock::parse(reader, records, job)?),
        3 => {
            let light = light::parse(reader)?;
            Table::Light([light.angle, light.altitude].map(f32::to_bits))
        }
        4 => {
            let ((x, y), mut guides) = guide::parse(reader, asked.canvas[0], asked.canvas[1], job)?;
            // The model's order (`doc_guide::normalized`).
            guides.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
            guides.dedup();
            let guides = guides.iter().map(|&(o, at)| (o, at.to_bits())).collect();
            Table::Guides(Some(([x.to_bits(), y.to_bits()], guides)))
        }
        5 => {
            let entries = blend::parse(reader, records, asked.version, job)?;
            Table::Blended(entries.iter().map(|(i, m)| (*i, m.to_c() as u32)).collect())
        }
        6 => {
            let entries = blend_if::parse(reader, records, asked.claimed, job)?;
            let bytes = |r: doctored_core::style::BlendIfRange| {
                let mut bytes = [r.channel as u8; 9];
                bytes[1..5].copy_from_slice(&r.this_layer);
                bytes[5..].copy_from_slice(&r.underlying);
                bytes
            };
            let entry = |(i, b): &(usize, doctored_core::style::BlendIf)| {
                (*i, b.ranges().map(bytes).collect())
            };
            Table::BlendIf(entries.iter().map(entry).collect())
        }
        7 => {
            let entries = style::parse(reader, records, asked.claimed, job)?;
            let holds = doctored_core::blood::probe_typed::holds_samples;
            Table::Styles((entries.iter().map(|(i, s)| (*i, s.to_json(), holds(s)))).collect())
        }
        8 => {
            let entries = channel::parse(reader, records, job)?;
            let entry = |(m, text): &(
                doctored_core::precision_channel_metadata::ChannelMetadata,
                &str,
            )| {
                let text = (!text.is_empty()).then(|| text.to_string());
                let opacity = m.overlay_opacity.to_bits();
                (m.overlay_color, opacity, m.color_indicates_selected, text)
            };
            Table::Channels(entries.iter().map(entry).collect())
        }
        9 => {
            let entries = artwork::parse(reader, records, asked.cap)?;
            Table::Artwork(entries.iter().map(|(i, t)| (*i, t.to_string())).collect())
        }
        10 => {
            let (depth, profile) = cmyk::parse(reader)?;
            Table::Cmyk(depth, profile)
        }
        11 => {
            let (depth, profile) = gray::parse(reader)?;
            Table::Gray(depth, profile)
        }
        12 => Table::Lab(lab::parse(reader)?),
        13 => Table::Duotone(duotone::parse(reader)?),
        14 => {
            let (palette, transparent, size, indices) = indexed::parse(reader)?;
            Table::Indexed(palette, transparent, size, indices)
        }
        15 => {
            let (size, packed) = bitmap::parse(reader)?;
            Table::Bitmap(size, packed)
        }
        _ => {
            let (operator, white) = float::parse(reader)?;
            Table::Float(operator, white.to_bits())
        }
    })
}

pub fn read(input: Input<'_>, asked: &Asked, job: &DrJobControl) -> (Read<Table>, u64) {
    over(input, |reader| read_one(reader, asked, job))
}
