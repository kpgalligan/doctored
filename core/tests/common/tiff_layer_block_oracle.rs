//! `core/src/tiff_layer_block.rs` as it was before Blood took the walk (`blood/tiff_layer_block.blood`): the parity tests' oracle.

use crate::tiff_directory_oracle::{file_reader, Directory, MAX_ENTRIES};
use crate::tiff_layers_oracle::{ByteOrder, BLOCK_HEADER, MAX_BLOCKS, TAG_LAYERS};

/// `read(offset, length)`: exactly `length` bytes of the file, or `None`.
type Reader<'a> = &'a mut dyn FnMut(u64, usize) -> Option<Vec<u8>>;

/// The layer-list keys, one per depth, in their big-endian spelling.
const LAYER_KEYS: [[u8; 4]; 3] = [*b"Layr", *b"Lr16", *b"Lr32"];

/// Whether the file at `path` carries a layer block with layers in it, or
/// one whose entries cannot be walked (module doc). False for an unreadable
/// path.
pub fn has_layer_block(path: &str) -> bool {
    let Ok(mut read) = file_reader(path) else {
        return false;
    };
    let Some((start, length)) = block_value(&mut read) else {
        return false;
    };
    holds_layers(&mut read, start, length)
}

/// Tag 37724's value as (offset, length), from the first directory of a
/// classic TIFF or a BigTIFF, when it is byte-typed (BYTE 1 or UNDEFINED 7)
/// and out of line: a value that fits the entry's own field cannot hold the
/// block's 36-byte prefix.
fn block_value(read: Reader) -> Option<(u64, u64)> {
    let head = read(0, 8)?;
    let order = match &head[..2] {
        b"MM" => ByteOrder::Big,
        b"II" => ByteOrder::Little,
        _ => return None,
    };
    match order.u16(&head[2..]) {
        42 => {
            let directory = Directory::first(read)?;
            let entry = directory.entry(TAG_LAYERS)?;
            (matches!(entry.kind, 1 | 7) && entry.count > 4)
                .then(|| (directory.offset_of(entry), u64::from(entry.count)))
        }
        43 => big_tiff_value(read, order, &head),
        _ => None,
    }
}

/// [`block_value`] for a BigTIFF (module doc), whose `head` is already read.
fn big_tiff_value(read: Reader, order: ByteOrder, head: &[u8]) -> Option<(u64, u64)> {
    if order.u16(&head[4..]) != 8 || order.u16(&head[6..]) != 0 {
        return None;
    }
    let directory = order.u64(&read(8, 8)?);
    let count = usize::try_from(order.u64(&read(directory, 8)?)).ok()?;
    if count > MAX_ENTRIES {
        return None;
    }
    let entries = read(directory.checked_add(8)?, count * 20)?;
    let entry = entries
        .as_chunks::<20>()
        .0
        .iter()
        .find(|entry| order.u16(entry.as_slice()) == TAG_LAYERS)?;
    let (kind, length) = (order.u16(&entry[2..]), order.u64(&entry[4..]));
    (matches!(kind, 1 | 7) && length > 8).then(|| (order.u64(&entry[12..]), length))
}

/// Whether the value at `start` of `length` bytes is the block's prefix
/// followed by entries that hold layers or cannot be walked (module doc).
fn holds_layers(read: Reader, start: u64, length: u64) -> bool {
    let prefix = BLOCK_HEADER.len();
    if length < prefix as u64 || read(start, prefix).as_deref() != Some(BLOCK_HEADER) {
        return false;
    }
    // Past the prefix, a walk that fails is content this crate cannot see.
    let Some(end) = start.checked_add(length) else {
        return true;
    };
    walk(read, start + prefix as u64, end).unwrap_or(true)
}

/// `Some(true)` at the first layer entry whose record count is not zero,
/// `Some(false)` when the entries end with none, `None` when they cannot be
/// walked.
fn walk(read: Reader, mut cursor: u64, end: u64) -> Option<bool> {
    for _ in 0..MAX_BLOCKS {
        if cursor.checked_add(12)? > end {
            return Some(false);
        }
        let head = read(cursor, 12)?;
        let order = match &head[..4] {
            b"8BIM" => ByteOrder::Big,
            b"MIB8" => ByteOrder::Little,
            _ => return None,
        };
        let body = u64::from(order.u32(&head[8..]));
        let body_start = cursor + 12;
        let body_end = body_start.checked_add(body)?;
        if body_end > end {
            return None;
        }
        let key = [head[4], head[5], head[6], head[7]];
        if body >= 2
            && LAYER_KEYS.iter().any(|layers| order.code(*layers) == key)
            && read(body_start, 2)? != [0, 0]
        {
            return Some(true);
        }
        cursor = body_end.checked_add(body.wrapping_neg() & 3)?;
    }
    None
}

/// [`has_layer_block`] of the file `read` reads.
pub fn in_reader(read: Reader) -> bool {
    match block_value(read) {
        Some((start, length)) => holds_layers(read, start, length),
        None => false,
    }
}
