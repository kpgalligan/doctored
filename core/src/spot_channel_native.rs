//! The conditional SPOT CHANNEL word and table (#1, `spot_channel`): which
//! channels are spot channels, and each one's ink. The plane and name are
//! the channel record's own, written as every alpha channel's are.
//! `reference_native.rs` is the shape this follows; `gradient_map_method_native`
//! the placement.
//!
//! Word 112 is one number at both depths: in a byte file the FIRST word
//! inside 45 (ahead of 111), in a typed file the word right after the CMYK
//! slot (ahead of 111, a CMYK file's too). Its table, `SPOT`, is u32 schema
//! 1, u32 count (1..=channels), then count × (u32 channel index strictly
//! ascending, f64 L, f64 a, f64 b little-endian, u8 solidity): in a byte
//! file after `LREF`, before LIDS; in a typed file after `LREF`, before the
//! CMYK table. The ink is D50 Lab, solidity a percent (`SpotInk`).
//!
//! Both are written ONLY when some channel is a spot channel, so every other
//! document is byte-for-byte the prior writer's file. A pre-112 reader
//! refuses the word by its number (`DRDC_VERSION` stays 89). A bad schema,
//! count, order, index or ink refuses before any pixel decodes, as every
//! other conditional table does. The typed reader applies the entries after
//! the CHPR block, which replaces each channel's whole metadata.
//!
//! The table's layout, its size and its checks are Blood's, both ways (`blood/spot_channel_native.blood`); what a document has is found here.
use crate::doc_channel::Channel;
use crate::drdc::Reader;
use crate::job_control::JobContext;
use crate::precision_document::PrecisionDocument;
use crate::precision_native::append_fields;
use crate::spot_channel::SpotInk;

/// The conditional `.rz` word at both depths (module doc).
pub(crate) const WORD: u32 = 112;

/// One table entry: a channel index and its ink.
pub(crate) type Entry = (usize, SpotInk);

/// (index, ink) for every byte spot channel, ascending.
pub(crate) fn byte_entries(channels: &[Channel]) -> Vec<Entry> {
    channels
        .iter()
        .enumerate()
        .filter_map(|(i, c)| c.spot.map(|ink| (i, ink)))
        .collect()
}

/// (index, ink) for every typed spot channel, ascending.
pub(crate) fn precision_entries(document: &PrecisionDocument) -> Vec<Entry> {
    document
        .channels()
        .iter()
        .enumerate()
        .filter_map(|(i, c)| c.metadata().spot.map(|ink| (i, ink)))
        .collect()
}

/// The word and the table's size together (4 + 12 + 29 · count), or 0 when
/// neither is written.
pub(crate) fn header_bytes(count: usize) -> u64 {
    let mut out = 0;
    crate::blood::spot_channel_size(count, &mut out);
    out
}

pub(crate) fn encode(
    entries: &[Entry],
    out: &mut Vec<u8>,
    bound: u64,
    job: JobContext<'_>,
) -> Result<(), String> {
    let indices: Vec<_> = entries.iter().map(|&(index, _)| index).collect();
    let labs: Vec<_> = entries.iter().map(|(_, ink)| ink.lab()).collect();
    let solidities: Vec<_> = entries.iter().map(|(_, ink)| ink.solidity()).collect();
    let layout =
        |fields, _| crate::blood::spot_channel_encode(&indices, &labs, &solidities, fields);
    append_fields(out, layout, &[], bound, job)
}

pub(crate) fn parse(
    reader: &mut Reader<'_>,
    channels: usize,
    job: JobContext<'_>,
) -> Result<Vec<Entry>, String> {
    let (_, [entries]) = reader.lend(|context, cursor, [entries], refusal| {
        let job = crate::blood::host(&job);
        crate::blood::spot_channel_parse(context, cursor, channels, job, entries, refusal)
    })?;
    let inks = entries.numbers.as_chunks::<3>().0.iter();
    (entries.counts.iter().zip(inks).zip(&entries.bytes))
        .map(|((&index, &lab), &solidity)| Ok((index, SpotInk::new(lab, solidity)?)))
        .collect()
}
