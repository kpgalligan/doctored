//! The PSD/PSB/layered-TIFF PATTERN table: the `Patt` tail block a Pattern
//! Overlay's or a Pattern Stroke's `Ptrn` reference resolves through, read
//! and written.
//! Framing only; the `patternFill` object is `psd_pattern_fill`.
//!
//! # The block
//!
//! A tail block of the layer-and-mask section (after the global layer mask;
//! in a layered TIFF a block of the tag-37724 list, after `Layr`/`Lr16`): a run
//! of records, each `u32 length` + the record, padded to a multiple of 4.
//! Adobe's "Patterns" record: `u32` version 1, `u32` colour mode, `u16`
//! height then width, the Unicode name (`u32` count, UTF-16BE, a trailing 0),
//! the Pascal id (`u8` length + bytes), then the Virtual Memory Array List:
//! `u32` version 3, `u32` length, the rectangle (top, left, bottom, right as
//! `u32`), `u32` channel count, then channel count + 2 arrays (the colour
//! channels, the user mask, the sheet mask). An array is `u32` written (0 =
//! absent and nothing follows), `u32` length (0 = empty), `u32` depth, the
//! rectangle, `u16` pixel depth, `u8` compression (0 raw, 1 RLE: `u16` row
//! counts then PackBits, `psd_framing`) and the data.
//!
//! READ: RGB (3) and Gray (1) at 8 or 16 bits, raw or RLE; the first written
//! array after the colour channels is the alpha. Any other record is kept as
//! an entry whose tile is the reason, so a reference to it declines by name.
//! The importer reads `Patt`, `Pat2` and `Pat3` alike: take2 measured
//! Photoshop 26.10 writing the SAME 8-bit records under `Patt` in an 8-bit
//! file and under `Pat2` in a 16-bit one (its own arrays: 24 channels, raw
//! and RLE mixed). A Pattern Fill layer in a 16-bit document stores its tile
//! at 16 bits (the Pattern Fill take1's P16: depth and pixel depth 16, raw),
//! in Photoshop's internal 16-bit range 0…32768 — tile T's 8-bit code 10 is
//! stored 1285 = round(10 · 32768 / 255) — so a 16-bit sample v reads as
//! the 8-bit code round(min(v, 32768) · 255 / 32768), exactly the code it
//! was made from. A record with a 16-bit sample that is NOT the stored image
//! of an 8-bit code also keeps its own codes, round(min(v, 32768) · 65535 /
//! 32768), as the tile's `rgb16` samples (`pattern_samples`); a record made
//! from 8-bit codes reads as it always did.
//! A CMYK record (mode 4) is declined by `MODE`: no record on disk shows its
//! channel order or ink polarity
//! ([#48](https://github.com/kpgalligan/doctored/issues/48)).
//! WRITE: RGB, raw, one record per distinct pattern, the alpha written as the
//! user mask only when some texel is not opaque, keyed `Patt` at 8 bits and
//! `Pat2` at 16 (Photoshop opened both keys in take2; `Pat2` is its own form).
//! Under `Pat2` a tile with `rgb16` samples writes 16-bit arrays (depth and
//! pixel depth 16, raw, the P16 layout), each code stored round(code · 32768
//! / 65535): the stored range has 32769 levels, so a code comes back within
//! one (its stored image's code exactly). Every other tile writes its RGBA8
//! raster: an `rgb32` or `cmyk16` tile's samples have no recorded PSD form.
//! A Pattern Fill layer's `PtFl` (`psd_fill_layer`) names its tile in the
//! same table: [`tail_blocks_with`] and [`tail_bytes_with`] take the fill
//! layers' patterns after the styles'. A file without a pattern overlay, a
//! Pattern stroke or a pattern fill layer writes no block at all.
//!
//! Every byte of it, both ways, is `blood/psd_patterns.blood`'s. Here are the tiles, and the walk of a document's styles for the patterns
//! they hold.

use std::sync::Arc;

use crate::blood;
use crate::blood_host::{refusable, Lists};
use crate::pattern_samples::TileSamples;
use crate::pattern_tile::PatternTile;
use crate::psd_descriptor::Told;
use crate::psd_layer_effects::Block;
use crate::style::{LayerStyle, Pattern, PatternFill, PatternSource};
use crate::style_pattern_fill::placed_fill;

/// The patterns a file carries, in file order.
#[derive(Default)]
pub(crate) struct PatternTable {
    /// Each one's `Idnt`, its name and the reason its tile was not read, empty when it was, flat: what `psd_patterns.find` looks a
    /// reference up in.
    pub(crate) names: Told,
    tiles: Vec<Option<PatternTile>>,
}

impl PatternTable {
    /// The tile of the entry at `place`, when it was read.
    pub(crate) fn tile(&self, place: usize) -> Option<&PatternTile> {
        self.tiles.get(place)?.as_ref()
    }

    /// Puts `more`'s entries after these.
    pub(crate) fn extend(&mut self, more: PatternTable) {
        self.names.bytes.extend_from_slice(&more.names.bytes);
        self.names.words.extend_from_slice(&more.names.words);
        self.tiles.extend(more.tiles);
    }
}

/// The table of a `Patt` (or `Pat2`/`Pat3`) body. Never panics: a truncated
/// record ends the walk with the entries read so far.
pub(crate) fn read_table(body: &[u8]) -> PatternTable {
    let mut table = PatternTable::default();
    let mut at = 0;
    loop {
        let mut facts = [0; 5];
        let read = table.tiles.len();
        // Taking lists refuses nothing.
        let (answer, told) =
            Lists::taken(|context| blood::pattern_next(body, read, &mut at, &mut facts, context))
                .unwrap_or_default();
        if answer != blood::DONE {
            return table;
        }
        let [width, height, colours, start, end] = facts;
        table.names.bytes.extend_from_slice(&told.bytes);
        let words = told.counts.iter().map(|&count| count as u64);
        table.names.words.extend(words);
        let mut tile = None;
        if colours != 0 {
            match read_tile(&body[start..end], colours, width, height) {
                Ok(read) => tile = Some(read),
                Err(why) => {
                    // The entry's reason, its last piece, which was empty.
                    table.names.words.pop();
                    table.names.piece(why.as_bytes());
                }
            }
        }
        table.tiles.push(tile);
    }
}

/// The record's pixels (module doc's READ).
fn read_tile(
    bytes: &[u8],
    colours: usize,
    width: usize,
    height: usize,
) -> Result<PatternTile, String> {
    let mut rgba = vec![0; width * height * 4];
    // Left untouched unless the record's own codes say more than the bytes.
    let mut codes = vec![0u16; width * height * 4];
    let mut deep = false;
    refusable(|refusal| {
        blood::pattern_tile(
            bytes, colours, width, height, &mut rgba, &mut codes, &mut deep, refusal,
        )
    })?;
    Ok(PatternTile {
        width: width as u32,
        height: height as u32,
        rgba: rgba.into(),
        samples: deep.then(|| Arc::new(TileSamples::Rgb16(codes))),
    })
}

/// FNV-1a over 128 bits: the custom pattern id's hash (stable across builds), its upper and its lower half.
fn fnv1a128(parts: &[&[u8]]) -> [u64; 2] {
    let mut hash = [0; 2];
    blood::fnv1a128(true, &[], &mut hash);
    for part in parts {
        blood::fnv1a128(false, part, &mut hash);
    }
    hash
}

/// The pattern's `Idnt`: a preset's fixed UUID; a custom tile's FNV-1a-128 of
/// (name, width, height, rgba) as 8-4-4-4-12 hex, followed by its native
/// samples' kind and bytes when it holds them (`pattern_samples`), so two
/// tiles that differ only there are two records and a tile without them
/// keeps the id it always had.
pub(crate) fn pattern_id(pattern: &Pattern) -> String {
    let hash = match &pattern.source {
        PatternSource::Preset(id) => fnv1a128(&[b"rasterize-preset-pattern:", id.as_bytes()]),
        PatternSource::Custom { name } => {
            let tile = &pattern.tile;
            let (width, height) = (tile.width.to_be_bytes(), tile.height.to_be_bytes());
            let mut parts: Vec<&[u8]> = vec![name.as_bytes(), &width, &height, &tile.rgba];
            let native = tile
                .samples
                .as_deref()
                .map(|s| (s.kind().name(), s.to_le_bytes()));
            if let Some((kind, bytes)) = &native {
                parts.push(kind.as_bytes());
                parts.push(bytes);
            }
            fnv1a128(&parts)
        }
    };
    Lists::text(|context| blood::uuid_text(&hash, context))
}

/// One pattern's record after its length, padded: 16-bit arrays for a tile with `rgb16`
/// samples in a `Pat2` file (`sixteen`, module doc's WRITE), else its RGBA8
/// raster at 8 bits.
fn record(pattern: &Pattern, sixteen: bool) -> Vec<u8> {
    let tile = &pattern.tile;
    let codes = match tile.samples.as_deref() {
        Some(TileSamples::Rgb16(samples)) if sixteen => samples.as_slice(),
        _ => &[],
    };
    let (name, id) = (pattern.name(), pattern_id(pattern));
    Lists::bytes(|context| {
        blood::pattern_record(
            name.as_bytes(),
            id.as_bytes(),
            tile.width,
            tile.height,
            &tile.rgba,
            codes,
            context,
        )
    })
}

/// The pattern tail block for every distinct pattern the styles' overlays
/// hold (enabled or not), each once in first-seen order; empty without one.
/// Keyed `Patt` in an 8-bit file and `Pat2` in a 16-bit one (`sixteen`), as
/// Photoshop keys the same records (take2's KEY16; module doc).
pub(crate) fn tail_blocks<'a>(
    styles: impl IntoIterator<Item = &'a LayerStyle>,
    sixteen: bool,
) -> Vec<Block> {
    tail_blocks_with(styles, &[], sixteen)
}

/// [`tail_blocks`] with the pattern fill layers' fills after the styles'
/// (module doc).
pub(crate) fn tail_blocks_with<'a>(
    styles: impl IntoIterator<Item = &'a LayerStyle>,
    fills: &[&'a PatternFill],
    sixteen: bool,
) -> Vec<Block> {
    let seen = distinct(styles, fills);
    if seen.is_empty() {
        return Vec::new();
    }
    let mut body = Vec::new();
    for (_, _, pattern) in &seen {
        body.extend_from_slice(&record(pattern, sixteen));
    }
    vec![(if sixteen { *b"Pat2" } else { *b"Patt" }, body)]
}

/// Every distinct pattern the styles' pattern fills hold — an overlay's or a
/// Pattern stroke's, enabled or not — then the fill layers' `fills`, each
/// once in first-seen order, keyed by [`pattern_id`].
fn distinct<'a>(
    styles: impl IntoIterator<Item = &'a LayerStyle>,
    fills: &[&'a PatternFill],
) -> Vec<(String, Arc<PatternTile>, Pattern)> {
    let mut seen: Vec<(String, Arc<PatternTile>, Pattern)> = Vec::new();
    let styled = styles
        .into_iter()
        .flat_map(|style| style.effects.iter().filter_map(placed_fill));
    for fill in styled.chain(fills.iter().copied()) {
        let id = pattern_id(&fill.pattern);
        if !seen.iter().any(|(i, _, _)| *i == id) {
            seen.push((id, Arc::clone(&fill.pattern.tile), fill.pattern.clone()));
        }
    }
    seen
}

/// An upper bound on the length [`encode_tail`] gives [`tail_blocks_with`]'
/// block for these styles and fills, without encoding a tile: the export
/// preflight's worst case adds it (`psd_export_preflight`).
pub(crate) fn tail_bytes_with<'a>(
    styles: impl IntoIterator<Item = &'a LayerStyle>,
    fills: &[&'a PatternFill],
) -> u64 {
    let seen = distinct(styles, fills);
    if seen.is_empty() {
        return 0;
    }
    // The block framing: `8BIM`, the key and the `u32` length.
    let mut total = 12u64;
    for (id, tile, pattern) in &seen {
        // A tile with `rgb16` samples may be written at 16 bits: 2 bytes a
        // sample.
        let sample = if matches!(tile.samples.as_deref(), Some(TileSamples::Rgb16(_))) {
            2
        } else {
            1
        };
        let (name, mut bytes) = (pattern.name(), 0);
        blood::pattern_record_bytes(
            name.as_bytes(),
            id.len(),
            tile.width,
            tile.height,
            sample,
            &mut bytes,
        );
        total += bytes;
    }
    total
}

/// `tail` as tagged blocks (`8BIM`, key, `u32` length, body, padded to a
/// multiple of 4): what follows the global layer mask in a PSD/PSB and the
/// `Layr`/`Lr16` block in a layered TIFF. Empty for an empty `tail`.
pub(crate) fn encode_tail(tail: &[Block]) -> Vec<u8> {
    let mut out = Vec::new();
    for (key, body) in tail {
        let (mut head, mut padding) = ([0; 12], 0);
        blood::tail_head(key, body.len(), &mut head, &mut padding);
        out.extend_from_slice(&head);
        out.extend_from_slice(body);
        out.resize(out.len() + padding, 0);
    }
    out
}
