//! The Rust `tiff_layers_order` as it was before `blood/tiff_layers_order.blood` replaced it, over the other modules' oracles.

use doctored_core::metadata::Resolution;

use crate::psd_layer_effects_oracle::Block;
use crate::psd_zip_oracle::zip_predicted32;
use crate::tiff_layers_oracle::{self as layers, locate, locate_ordered, ByteOrder};
use crate::tiff_layers_write_oracle::{write_with, LayeredTiff};

fn resolution(found: Option<layers::Resolution>) -> Resolution {
    found.map_or_else(Resolution::default, |r| Resolution { x: r.x, y: r.y })
}

/// A record's channel-count bound, as the PSD header's channel count.
const MAX_CHANNELS: u16 = 56;
/// The entry walk's bound: Photoshop writes a handful of entries.
const MAX_ENTRIES: usize = 4096;

fn other(order: ByteOrder) -> ByteOrder {
    match order {
        ByteOrder::Big => ByteOrder::Little,
        ByteOrder::Little => ByteOrder::Big,
    }
}

/// Why `thing` stops the walk, in the reader's words (`from` little-endian)
/// or the little-endian writer's (`from` big-endian).
fn refusal(from: ByteOrder, thing: &str) -> String {
    match from {
        ByteOrder::Little => format!(
            "a little-endian (IBM PC) layered TIFF's {thing} is not read; open it flat, or resave it from Photoshop with Macintosh byte order"
        ),
        ByteOrder::Big => format!("a little-endian layered TIFF does not carry a {thing}"),
    }
}

fn record_refusal(from: ByteOrder, key: [u8; 4]) -> String {
    refusal(
        from,
        &format!("“{}” record", String::from_utf8_lossy(&key).trim_end()),
    )
}

fn truncated() -> String {
    "the layered TIFF's layer block is truncated".into()
}

/// One pass over `input` in `from`'s order, writing `out` in the other.
struct Reframe<'a> {
    input: &'a [u8],
    at: usize,
    from: ByteOrder,
    to: ByteOrder,
    out: Vec<u8>,
}

impl<'a> Reframe<'a> {
    fn new(input: &'a [u8], from: ByteOrder) -> Self {
        Self {
            input,
            at: 0,
            from,
            to: other(from),
            out: Vec::with_capacity(input.len()),
        }
    }

    fn remaining(&self) -> usize {
        self.input.len() - self.at
    }

    /// The next `n` input bytes, not written.
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self.at.checked_add(n).ok_or_else(truncated)?;
        let bytes = self.input.get(self.at..end).ok_or_else(truncated)?;
        self.at = end;
        Ok(bytes)
    }

    fn copy(&mut self, n: usize) -> Result<(), String> {
        let bytes = self.take(n)?;
        self.out.extend_from_slice(bytes);
        Ok(())
    }

    fn u16(&mut self) -> Result<u16, String> {
        let value = self.from.u16(self.take(2)?);
        self.out.extend_from_slice(&self.to.put16(value));
        Ok(value)
    }

    /// A u32 read, not written.
    fn read32(&mut self) -> Result<u32, String> {
        Ok(self.from.u32(self.take(4)?))
    }

    fn u32(&mut self) -> Result<u32, String> {
        let value = self.read32()?;
        self.out.extend_from_slice(&self.to.put32(value));
        Ok(value)
    }

    /// An eight-byte field (an f64): its bytes reversed.
    fn u64(&mut self) -> Result<(), String> {
        let bytes = self.take(8)?;
        self.out.extend(bytes.iter().rev());
        Ok(())
    }

    /// A four-character code, returned in its big-endian (readable) form.
    fn code(&mut self) -> Result<[u8; 4], String> {
        let bytes = self.take(4)?;
        let code = self.from.code([bytes[0], bytes[1], bytes[2], bytes[3]]);
        self.out.extend_from_slice(&self.to.code(code));
        Ok(code)
    }

    /// Every input byte left, verbatim.
    fn rest(&mut self) -> Result<(), String> {
        self.copy(self.remaining())
    }
}

/// One tagged block's body (record or document level) in the other order,
/// the same length (module doc's key table).
fn reframe_body(key: [u8; 4], body: &[u8], from: ByteOrder) -> Result<Vec<u8>, String> {
    let mut walk = Reframe::new(body, from);
    match &key {
        b"luni" => {
            let count = walk.u32()? as usize;
            for _ in 0..count.min(walk.remaining() / 2) {
                walk.u16()?;
            }
        }
        b"lyid" | b"lspf" => {
            walk.u32()?;
        }
        b"lclr" => {
            for _ in 0..4 {
                walk.u16()?;
            }
        }
        b"lsct" => {
            walk.u32()?;
            if walk.remaining() >= 8 {
                walk.code()?;
                walk.code()?;
            }
            if walk.remaining() >= 4 {
                walk.u32()?;
            }
        }
        b"lnsr" => {
            walk.code()?;
        }
        b"fxrp" => {
            walk.u64()?;
            walk.u64()?;
        }
        b"shmd" => metadata_items(&mut walk)?,
        b"iOpa" | b"clbl" | b"infx" | b"knko" | b"LMsk" | b"cinf" | b"CAI " | b"GenI" | b"FMsk" => {
        }
        b"Patt" | b"Pat2" | b"Pat3" | b"Mt16" | b"Mt32" if body.is_empty() => {}
        _ => return Err(record_refusal(from, key)),
    }
    walk.rest()?;
    Ok(walk.out)
}

/// A `shmd` body's item heads in the other order, each item's data verbatim
/// (module doc): the u32 count, then per item its `8BIM`, key, the copy
/// byte and three pad bytes, and the u32 length (`psd_comp_records`' layout).
fn metadata_items(walk: &mut Reframe<'_>) -> Result<(), String> {
    let count = walk.u32()?;
    for _ in 0..count {
        if walk.code()? != *b"8BIM" {
            return Err("a layer metadata item has an invalid signature".into());
        }
        walk.code()?;
        walk.copy(4)?;
        let length = walk.u32()? as usize;
        walk.copy(length)?;
    }
    Ok(())
}

/// One record's channel as the record walk found it: its id, the input
/// length, where its length field sits in the output, and the plane's
/// width and rows.
struct Channel {
    length: usize,
    field: usize,
    size: Option<(usize, usize)>,
}

/// A rectangle's width and rows, `None` when reversed.
fn size_of(rect: [i32; 4]) -> Option<(usize, usize)> {
    let [top, left, bottom, right] = rect;
    let rows = usize::try_from(i64::from(bottom) - i64::from(top)).ok()?;
    let width = usize::try_from(i64::from(right) - i64::from(left)).ok()?;
    Some((width, rows))
}

fn rect(walk: &mut Reframe<'_>) -> Result<[i32; 4], String> {
    let mut out = [0i32; 4];
    for edge in &mut out {
        *edge = walk.u32()? as i32;
    }
    Ok(out)
}

/// A channel's plane at `depth` in the other order (module doc, "Channel
/// data"); the little-endian form below 32 bits is read, never written.
fn reframe_channel(
    data: &[u8],
    size: Option<(usize, usize)>,
    from: ByteOrder,
    depth: u16,
) -> Result<Vec<u8>, String> {
    if data.len() < 2 {
        return Err(truncated());
    }
    let to = other(from);
    let word = from.u16(data);
    let payload = &data[2..];
    let name = || match word {
        0 => format!("Raw {depth}-bit channel"),
        1 => format!("RLE {depth}-bit channel"),
        2 => format!("ZIP {depth}-bit channel"),
        other => format!("compression {other} {depth}-bit channel"),
    };
    let framed = |word: u16, payload: &[u8]| {
        let mut out = to.put16(word).to_vec();
        out.extend_from_slice(payload);
        out
    };
    match (from, depth, word) {
        (_, _, 0) if payload.is_empty() => Ok(framed(0, payload)),
        (_, 32, 3) | (ByteOrder::Little, 8, 0 | 2 | 3) | (ByteOrder::Little, 16, 0 | 3) => {
            Ok(framed(word, payload))
        }
        (ByteOrder::Little, 8, 1) => {
            // The row byte counts, one u16 per row, re-laid; the PackBits
            // rows after them are bytes. The reader checks the rows' lengths.
            let rows = size.map(|(_, rows)| rows);
            let table = rows
                .and_then(|rows| rows.checked_mul(2))
                .filter(|table| *table <= payload.len())
                .ok_or("an RLE channel does not match its rectangle")?;
            let mut out = to.put16(1).to_vec();
            for count in payload[..table].as_chunks::<2>().0 {
                out.extend_from_slice(&to.put16(from.u16(count)));
            }
            out.extend_from_slice(&payload[table..]);
            Ok(out)
        }
        (ByteOrder::Big, 32, 0) => {
            let (width, rows) = size.ok_or_else(|| refusal(from, &name()))?;
            if width.checked_mul(rows).and_then(|n| n.checked_mul(4)) != Some(payload.len()) {
                return Err("a Raw 32-bit channel does not match its rectangle".into());
            }
            Ok(framed(3, &zip_predicted32(payload, width)))
        }
        _ => Err(refusal(from, &name())),
    }
}

/// The layer information — count, records, channel data — of a `depth`-bit
/// file in the other byte order (module doc). `Err` names what this walk
/// does not carry.
pub fn reframe_info(info: &[u8], from: ByteOrder, depth: u16) -> Result<Vec<u8>, String> {
    let mut walk = Reframe::new(info, from);
    let count = walk.u16()? as i16;
    let mut channels: Vec<Channel> = Vec::new();
    for _ in 0..count.unsigned_abs() {
        let bounds = rect(&mut walk)?;
        let n = walk.u16()?;
        if n > MAX_CHANNELS {
            return Err("a layer record declares too many channels".into());
        }
        let mut ids = Vec::with_capacity(usize::from(n));
        for _ in 0..n {
            let id = walk.u16()? as i16;
            let field = walk.out.len();
            let length = walk.u32()? as usize;
            ids.push((id, length, field));
        }
        if walk.code()? != *b"8BIM" {
            return Err("a layer record has an invalid signature".into());
        }
        walk.code()?; // the blend key
        walk.copy(4)?; // opacity, clipping, flags, filler
        let extra = walk.u32()? as usize;
        let end = walk.at.checked_add(extra).ok_or_else(truncated)?;
        if end > info.len() {
            return Err(truncated());
        }
        let (mut mask, mut real) = (None, None);
        match walk.u32()? {
            0 => {}
            length @ (20 | 36) => {
                mask = size_of(rect(&mut walk)?);
                let flags = walk.take(2)?;
                walk.out.extend_from_slice(flags);
                if flags[1] & 16 != 0 {
                    return Err(refusal(from, "mask parameter block"));
                }
                // 20: two padding bytes; 36: the real flags and default,
                // then the real rectangle.
                walk.copy(2)?;
                if length == 36 {
                    real = size_of(rect(&mut walk)?);
                }
            }
            _ => return Err(refusal(from, "mask")),
        }
        let ranges = walk.u32()? as usize;
        let ranges = walk.take(ranges)?;
        if !ranges.len().is_multiple_of(4) || ranges.chunks(4).any(|r| r != [0, 0, 0xff, 0xff]) {
            return Err(refusal(from, "non-default blending range"));
        }
        walk.out.extend_from_slice(ranges);
        let name = usize::from(*info.get(walk.at).ok_or_else(truncated)?);
        walk.copy((1 + name).next_multiple_of(4))?;
        while walk.at < end {
            if walk.code()? != *b"8BIM" {
                return Err("a layer record's block has an invalid signature".into());
            }
            let key = walk.code()?;
            let length = walk.u32()? as usize;
            let body = walk.take(length)?;
            let body = reframe_body(key, body, from)?;
            walk.out.extend_from_slice(&body);
        }
        if walk.at != end {
            return Err(truncated());
        }
        for (id, length, field) in ids {
            let size = match id {
                -2 => mask,
                -3 => real,
                _ => size_of(bounds),
            };
            channels.push(Channel {
                length,
                field,
                size,
            });
        }
    }
    let to = other(from);
    for channel in channels {
        let data = walk.take(channel.length)?;
        let plane = reframe_channel(data, channel.size, from, depth)?;
        let length = u32::try_from(plane.len()).map_err(|_| truncated())?;
        walk.out[channel.field..channel.field + 4].copy_from_slice(&to.put32(length));
        walk.out.extend_from_slice(&plane);
    }
    // At most the writer's padding follows the channel data.
    if walk.remaining() > 3 {
        return Err("the layered TIFF's layer block has trailing data".into());
    }
    if !walk.out.len().is_multiple_of(2) {
        walk.out.push(0);
    }
    Ok(walk.out)
}

/// The layer-information key of a `depth`-bit file, and the depth of a key.
fn info_key(depth: u16) -> [u8; 4] {
    match depth {
        8 => *b"Layr",
        16 => *b"Lr16",
        _ => *b"Lr32",
    }
}

fn info_depth(key: &[u8; 4]) -> Option<u16> {
    [8, 16, 32]
        .into_iter()
        .find(|depth| info_key(*depth) == *key)
}

/// Tag 37724's entries after its prefix, each reframed: `(key, body)` with
/// the body in the other order ([`reframe_info`] for `Layr`, `Lr16` and
/// `Lr32`, at the depth the key names) and the key in its readable
/// (big-endian) form, for `tiff_layers::write_with` to frame in the order it
/// writes.
pub fn reframe_entries(entries: &[u8], from: ByteOrder) -> Result<Vec<Block>, String> {
    let mut walk = Reframe::new(entries, from);
    let mut out = Vec::new();
    while walk.remaining() >= 12 {
        if out.len() == MAX_ENTRIES {
            return Err("the layered TIFF's block list has too many entries".into());
        }
        if walk.code()? != *b"8BIM" {
            return Err("the layered TIFF's block list has an invalid signature".into());
        }
        let key = walk.code()?;
        let length = walk.read32()? as usize;
        let body = walk.take(length)?;
        let body = match info_depth(&key) {
            Some(depth) => reframe_info(body, from, depth)?,
            None => reframe_body(key, body, from)?,
        };
        out.push((key, body));
        // Every entry is padded to 4; the last one may end the list early.
        walk.take((length.wrapping_neg() & 3).min(walk.remaining()))?;
    }
    Ok(out)
}

/// The big-endian, layer-only form of a little-endian layered TIFF — what
/// `psd_import::report` and the layered opens read in its place (module doc)
/// — or `None` for every other file, which reads as before. `Err` names what
/// this walk does not read; such a file opens flat.
pub fn big_endian_form(bytes: &[u8]) -> Result<Option<Vec<u8>>, String> {
    let Some((ByteOrder::Little, layers)) = locate_ordered(bytes) else {
        return Ok(None);
    };
    // Saved channels are read from the flat image's extra samples, which the
    // layer-only form does not carry (module doc).
    if layers.depth != 32
        && crate::tiff_spot_oracle::tiff_spot_records(bytes, Some(layers.resources)).is_some()
    {
        return Err(refusal(ByteOrder::Little, "spot or alpha channel data"));
    }
    let wanted = info_key(layers.depth);
    let mut info = None;
    let mut tail = Vec::new();
    for (key, body) in reframe_entries(layers.blocks, ByteOrder::Little)? {
        if key == wanted && info.is_none() {
            info = Some(body);
        } else {
            tail.push((key, body));
        }
    }
    let info = info.ok_or_else(|| {
        format!(
            "the layered TIFF has no {} block",
            String::from_utf8_lossy(&wanted)
        )
    })?;
    write_with(
        &LayeredTiff {
            width: layers.width,
            height: layers.height,
            depth: layers.depth,
            color: layers.color,
            icc: layers.icc.unwrap_or(&[]),
            resolution: resolution(layers.resolution),
            resources: layers.resources,
            tail: &tail,
            order: ByteOrder::Big,
            spots: 0,
        },
        info.len(),
        &|out| {
            out.extend_from_slice(&info);
            Ok(())
        },
        None,
        &|_| Ok(()),
    )
    .map(Some)
}

/// One of Doctored's own big-endian 32-bit layered TIFFs written
/// little-endian, as Photoshop writes byte order IBM PC (module doc): the
/// layer information through [`reframe_info`], every flat-image f32
/// byte-reversed, the resources and profile verbatim. A test and Photoshop
/// take seam (`examples/tiff32_little.rs`), not an export: no admission.
/// `Err` for any other file, and by name for a record or document-level
/// block the little-endian form does not carry (an empty pattern table or
/// `Mt32` is dropped).
pub fn layered_tiff_little_endian(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let layers = locate(bytes)
        .filter(|layers| layers.depth == 32)
        .ok_or("not a big-endian 32-bit layered TIFF")?;
    let strip = layers
        .strip
        .ok_or("the 32-bit layered TIFF's flat image is not one strip")?;
    let mut info = None;
    for (key, body) in reframe_entries(layers.blocks, ByteOrder::Big)? {
        match &key {
            b"Lr32" if info.is_none() => info = Some(body),
            b"Patt" | b"Pat2" | b"Pat3" | b"Mt32" if body.is_empty() => {}
            _ => return Err(record_refusal(ByteOrder::Big, key)),
        }
    }
    let info = info.ok_or("the layered TIFF has no Lr32 block")?;
    write_with(
        &LayeredTiff {
            width: layers.width,
            height: layers.height,
            depth: 32,
            color: 3,
            icc: layers.icc.unwrap_or(&[]),
            resolution: resolution(layers.resolution),
            resources: layers.resources,
            tail: &[],
            order: ByteOrder::Little,
            spots: 0,
        },
        info.len(),
        &|out| {
            out.extend_from_slice(&info);
            Ok(())
        },
        Some(strip.len()),
        &|out| {
            for sample in strip.as_chunks::<4>().0 {
                out.extend(sample.iter().rev());
            }
            Ok(())
        },
    )
}
