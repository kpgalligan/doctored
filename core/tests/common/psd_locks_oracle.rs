//! `core/src/psd_locks.rs` as it was before Blood took it (`blood/psd_locks.blood`): the parity tests' oracle.

use doctored_core::doc_lock::LOCK_ALL;

/// psd-tools' `ProtectedSetting.complete`: Photoshop's "Lock All".
pub const LOCK_ALL_WORD: u32 = 0x8000_0000;

/// Bits Photoshop documents: Lock All plus the four individual locks.
const KNOWN_BITS: u32 = 0x8000_000F;

/// The implicit locks of a Photoshop Background: transparency, position and
/// nesting (`0x0d`, measured above).
const BACKGROUND_IMPLICIT: u32 = 0x0D;

/// The big-endian protection word of an `lspf` body, or `None` when the body
/// is not exactly four bytes or sets a bit no source documents.
pub fn word(body: &[u8]) -> Option<u32> {
    let bytes: [u8; 4] = body.try_into().ok()?;
    let word = u32::from_be_bytes(bytes);
    (word & !KNOWN_BITS == 0).then_some(word)
}

/// Doctored's lock bits for an admitted word: Lock All (bit 31) is
/// `LOCK_ALL`; otherwise bits 0..2 carry directly (`doc_lock` shares their
/// positions) and the nesting bit (`0x8`) is dropped.
pub fn locks(word: u32) -> u32 {
    if word & LOCK_ALL_WORD != 0 {
        LOCK_ALL
    } else {
        word & LOCK_ALL
    }
}

/// A Background record's word with its implicit transparency, position and
/// nesting locks removed. An explicit Lock All is the user's and is kept.
pub fn background(word: u32) -> u32 {
    if word & LOCK_ALL_WORD != 0 {
        word
    } else {
        word & !BACKGROUND_IMPLICIT
    }
}

/// The `lspf` body for Doctored lock bits (reserved bits masked off), or
/// `None` for an unlocked layer, so an unlocked document writes no block.
pub fn encode(locks: u32) -> Option<[u8; 4]> {
    let locks = locks & LOCK_ALL;
    let word = match locks {
        0 => return None,
        LOCK_ALL => LOCK_ALL_WORD,
        bits => bits,
    };
    Some(word.to_be_bytes())
}

/// The writers' one call: the `lspf` block for a record, if it is locked.
pub fn block(locks: u32) -> Option<([u8; 4], Vec<u8>)> {
    Some((*b"lspf", encode(locks)?.to_vec()))
}

/// A Background record's `lspf` body (`psd_background`): the layer's own
/// bits with the Background's implicit `0x0d` OR'd in, Photoshop's form; an
/// explicit Lock All stays the complete lock, which [`background`] keeps on
/// the way back in.
pub fn background_body(locks: u32) -> [u8; 4] {
    let word = match encode(locks) {
        Some(bytes) if u32::from_be_bytes(bytes) == LOCK_ALL_WORD => LOCK_ALL_WORD,
        Some(bytes) => u32::from_be_bytes(bytes) | BACKGROUND_IMPLICIT,
        None => BACKGROUND_IMPLICIT,
    };
    word.to_be_bytes()
}
