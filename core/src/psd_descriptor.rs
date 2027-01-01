//! The ONE reader/writer for Photoshop's descriptor structure (Adobe's
//! "Descriptor structure", the `Objc` grammar, always version 16 here). It is
//! framing only: `psd_adjustment` (adjustment/fill bodies) and
//! `psd_layer_effects`/`psd_layer_effects_fx` (the `lfx2` layer-effects body)
//! are its callers and own the meaning of every class and key, so a new
//! descriptor-body record adds arms there, not here.
//!
//! Grammar (big-endian): a unicode string is `u32 count` then `count × u16`
//! (a trailing 0 is stripped on read, written back on write); an id (class or
//! key) is `u32 len` then the bytes, where `len = 0` means four raw bytes; a
//! descriptor is name, classID, `u32 count`, then `count` items; an item is an
//! id, a four-byte OSType and the value. Values read into `Item`: `long`
//! (i32), `doub` (f64), `bool` (u8), `TEXT` (unicode), `Objc`/`GlbO`
//! (descriptor), `UntF` (unit + f64), `enum` (typeID + enumID), `VlLs`
//! (`u32 count` × (OSType + value)). Walked and skipped as `Item::Other`:
//! `tdta`/`alis` (`u32 len` + bytes), `comp` (8 bytes), `type`/`GlbC`
//! (unicode + id). `obj `, `ObAr` and any other OSType decline the whole body
//! — except under [`read_with_references`] (an `.asl` style), which
//! reads an `obj ` reference into `Item::Reference`: each `Enmr` item as
//! [`RefItem::Enumerated`] (class, type and enum ids), each `prop`, `Clss`,
//! `rele`, `Idnt`, `indx` and `name` item walked as [`RefItem::Other`], any
//! other form declining. The writer always writes a reference: its `Enmr`
//! items, `RefItem::Other` skipped.
//!
//! Reader discipline: every declared length is checked against the remaining
//! slice before use, truncation anywhere is the shared shorter-than-layout
//! reason, nesting past 16 and counts past 4096 decline, and nothing panics.
//! The writer emits a four-byte id as `len = 0` + the bytes and any other
//! length explicitly (an [`Item::EnumStringId`]'s enum id always
//! explicitly, and under [`write_with_string_ids`] each id it names, the way
//! Photoshop writes resource 1065's `list` and `Comp`, `psd_comp_records`),
//! unicode as `chars + 1` with the trailing 0, and skips `Item::Other`
//! without counting it.
//!
//! `psd_descriptor.rs` is the ONE Photoshop descriptor-structure reader/writer (version 16, the
//! `Objc` grammar: `long`/`doub`/`bool`/`TEXT`/`Objc`/`UntF`/`enum`/`VlLs` read,
//! `tdta`/`alis`/`comp`/`type` skipped, `obj `/`ObAr` declined, bounded nesting and counts, every
//! length checked before use); it is framing only and its callers — `psd_adjustment` and
//! `psd_layer_effects`/`psd_layer_effects_fx` — own the meaning of every class and key.
//!
//! The reader and the writer are `blood/psd_descriptor.blood`'s, and so is the tree between them. Here is how what a codec read of one, or
//! writes one of, crosses: as [`Told`], heard by [`Hear`].

use crate::blood_host::{refusable, Lists};

// ------------------------------------------------------- between languages --

/// Values for Blood in the order both know (`psd_descriptor.Told`): their bytes one after another, and their numbers the
/// same way, an f64 as its bits.
#[derive(Default)]
pub(crate) struct Told {
    pub bytes: Vec<u8>,
    pub words: Vec<u64>,
}

impl Told {
    /// What `more` tells, after this.
    pub(crate) fn append(&mut self, more: Self) {
        self.bytes.extend(more.bytes);
        self.words.extend(more.words);
    }

    /// Bytes of a length the other side does not know.
    pub(crate) fn piece(&mut self, bytes: &[u8]) {
        self.words.push(bytes.len() as u64);
        self.bytes.extend_from_slice(bytes);
    }

    pub(crate) fn flag(&mut self, value: bool) {
        self.words.push(u64::from(value));
    }

    pub(crate) fn number(&mut self, value: f64) {
        self.words.push(value.to_bits());
    }

    pub(crate) fn long(&mut self, value: i32) {
        self.words.push(u64::from(value as u32));
    }
}

/// What Blood told ([`Told`]), read in its order.
#[derive(Clone)]
pub(crate) struct Hear<'a> {
    bytes: &'a [u8],
    words: &'a [usize],
}

impl<'a> Hear<'a> {
    pub(crate) fn new(lists: &'a Lists) -> Self {
        Self {
            bytes: &lists.bytes,
            words: &lists.counts,
        }
    }

    /// Whether all of it is read.
    pub(crate) fn is_done(&self) -> bool {
        self.words.is_empty()
    }

    pub(crate) fn word(&mut self) -> usize {
        let (word, rest) = self.words.split_first().expect("Blood told too little");
        self.words = rest;
        *word
    }

    fn cut(&mut self, count: usize) -> &'a [u8] {
        let (cut, rest) = self.bytes.split_at(count);
        self.bytes = rest;
        cut
    }

    pub(crate) fn flag(&mut self) -> bool {
        self.word() != 0
    }

    pub(crate) fn number(&mut self) -> f64 {
        f64::from_bits(self.word() as u64)
    }

    pub(crate) fn long(&mut self) -> i32 {
        self.word() as u32 as i32
    }

    pub(crate) fn piece(&mut self) -> Vec<u8> {
        let count = self.word();
        self.cut(count).to_vec()
    }

    pub(crate) fn text(&mut self) -> String {
        // A text of Blood's is UTF-8, and is not copied twice.
        String::from_utf8(self.piece())
            .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
    }
}

/// The lists of an export that takes a context for them and a refusal, or the sentence it refused with.
pub(crate) fn listed(kernel: impl FnOnce(u64, u64) -> i32) -> Result<Lists, String> {
    let mut given = Lists::default();
    refusable(|refusal| {
        // Taking lists refuses nothing.
        let (answer, lists) = Lists::taken(|context| kernel(context, refusal)).unwrap_or_default();
        given = lists;
        answer
    })?;
    Ok(given)
}
