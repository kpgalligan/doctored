//! The ONE codec for Photoshop's `lspf` (layer protection) block, both
//! directions and both depths.
//!
//! Adobe's additional-layer-information table
//! (https://www.adobe.com/devnet-apps/photoshop/fileformatashtml/) gives
//! `lspf` as a 4-byte protection-flags word: bit 0 transparency, bit 1
//! composite (pixels), bit 2 position. psd-tools' `ProtectedSetting`
//! (psd_tools/constants.py) names the same bits 1/2/4 plus 8 (nesting, the
//! artboard lock) and `complete = 0x80000000`, Photoshop's "Lock All"; ag-psd
//! (src/additionalInfo.ts, `lspf`) reads bits 0–3 the same way. Anything else
//! in the word is not a documented lock, so `word` refuses it whole rather
//! than guessing.
//!
//! Evidence from Photoshop's own files: record 0 of
//! `tests/fixtures/psd_photoshop/knockout/source.psd` and `source16.psd` — the
//! Background — carries `lspf 0x0d` (transparency | position | nesting) with
//! header flags `0x09`, and every other record, the section dividers
//! included, carries `lspf 0`. Those are the Background's IMPLICIT locks:
//! Doctored's Background mark (`doc_background`) locks nothing, so
//! `background` masks them off and keeps only what the user could have
//! added (pixels), and [`background_body`] puts them back on a written
//! Background record (`psd_background`).
//! ImageMagick's `samples/layered.psd` sets header flag bit 0 with no `lspf`
//! at all, so header bit 0 is never read as a lock here.
//!
//! The Lock All mapping is lossy in both directions and stated: Photoshop's
//! complete lock also covers opacity, blend mode and layer style, and
//! Doctored's `LOCK_ALL` does not. A file's separate `0x7` imports as
//! `LOCK_ALL` too — which in Doctored also freezes the mask (`doc_lock`) —
//! and is written back as `0x80000000`. The artboard-nesting bit is dropped.
//!
//! `psd_locks.rs` is the ONE `lspf` codec, both directions and both depths: a word
//! holding only Photoshop's documented bits (0–3 and Lock All's bit 31) carries
//! transparency/pixels/position/Lock All onto the layer or kept folder (the nesting bit dropped, a
//! Background's implicit `0x0d` masked off, header flag bit 0 never read as a lock, a folder's lock
//! on the group, which covers its contents; a folder dissolved past the nesting cap ORs its
//! bits into each layer it held), anything else is a PROTECTION loss.
//!
//! The codec is `blood/psd_locks.blood`; the reader's half is called there, by `psd_feature_markers`.

use crate::blood;

/// The writers' one call: the `lspf` block for a record, if it is locked.
pub(crate) fn block(locks: u32) -> Option<([u8; 4], Vec<u8>)> {
    let (mut body, mut found) = ([0; 4], false);
    blood::lspf_encode(locks, &mut body, &mut found);
    found.then(|| (*b"lspf", body.to_vec()))
}

/// A Background record's `lspf` body (`psd_background`): the layer's own
/// bits with the Background's implicit `0x0d` OR'd in, Photoshop's form; an
/// explicit Lock All stays the complete lock, which the reader keeps on
/// the way back in.
pub(crate) fn background_body(locks: u32) -> [u8; 4] {
    let mut body = [0; 4];
    blood::lspf_background_body(locks, &mut body);
    body
}

/// The `lclr` block of a layer's colour label, if it has one.
pub(crate) fn label_block(label: u8) -> Option<([u8; 4], Vec<u8>)> {
    (label != 0).then(|| {
        let mut body = [0; 8];
        blood::lclr_body(label, &mut body);
        (*b"lclr", body.to_vec())
    })
}
