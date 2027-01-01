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
//! The reader and the writer are `blood/psd_descriptor.blood`, whose tree of the same shape is what ported code reads. The one here
//! is for the Rust that is not ported yet: a tree crosses either way flat, as [`Told`].

use crate::blood;
use crate::blood_host::{refusable, Lists};

/// One descriptor: its class id and its items in file order.
#[derive(Debug)]
pub struct Descriptor {
    pub class: Vec<u8>,
    pub items: Vec<(Vec<u8>, Item)>,
}

/// One item value.
#[derive(Debug)]
pub enum Item {
    Long(i32),
    Double(f64),
    Bool(bool),
    Text(String),
    Object(Descriptor),
    Unit([u8; 4], f64),
    Enum(Vec<u8>, Vec<u8>),
    /// An `enum` whose enum id is a stringID even at four bytes (`deep`,
    /// which has no four-char code): written with its length, never as a
    /// charID. Written only; the reader returns every `enum` as
    /// [`Item::Enum`].
    EnumStringId(Vec<u8>, Vec<u8>),
    List(Vec<Item>),
    /// A walked-and-skipped value (`tdta`, `alis`, `comp`, `type`, `GlbC`).
    Other,
    /// An `obj ` reference, read only by [`read_with_references`] (module
    /// doc).
    Reference(Vec<RefItem>),
}

/// One item of an `obj ` reference (module doc).
#[derive(Debug)]
pub enum RefItem {
    /// `Enmr`: the class id, the enum's type id and its value.
    Enumerated {
        class: Vec<u8>,
        kind: Vec<u8>,
        value: Vec<u8>,
    },
    /// Any other form, walked and skipped.
    Other,
}

impl Descriptor {
    fn find(&self, key: &[u8]) -> Option<&Item> {
        self.items
            .iter()
            .find(|(candidate, _)| candidate == key)
            .map(|(_, item)| item)
    }

    fn unexpected(key: &[u8]) -> String {
        format!(
            "descriptor key {} has an unexpected type",
            String::from_utf8_lossy(key).trim_end()
        )
    }

    /// `Ok(None)` when absent; the unexpected-type reason when present with
    /// another type.
    pub fn long(&self, key: &[u8]) -> Result<Option<i32>, String> {
        match self.find(key) {
            None => Ok(None),
            Some(Item::Long(value)) => Ok(Some(*value)),
            Some(_) => Err(Self::unexpected(key)),
        }
    }

    pub fn double(&self, key: &[u8]) -> Result<Option<f64>, String> {
        match self.find(key) {
            None => Ok(None),
            Some(Item::Double(value)) => Ok(Some(*value)),
            Some(_) => Err(Self::unexpected(key)),
        }
    }

    pub fn bool(&self, key: &[u8]) -> Result<Option<bool>, String> {
        match self.find(key) {
            None => Ok(None),
            Some(Item::Bool(value)) => Ok(Some(*value)),
            Some(_) => Err(Self::unexpected(key)),
        }
    }

    pub fn object(&self, key: &[u8]) -> Result<Option<&Descriptor>, String> {
        match self.find(key) {
            None => Ok(None),
            Some(Item::Object(value)) => Ok(Some(value)),
            Some(_) => Err(Self::unexpected(key)),
        }
    }

    /// A `UntF` value WITHOUT its unit tag: every caller knows which unit its
    /// key carries, and Photoshop writes the same key with `#Prc`, `#Pxl` or
    /// `#Ang` interchangeably across versions.
    pub fn unit(&self, key: &[u8]) -> Result<Option<f64>, String> {
        match self.find(key) {
            None => Ok(None),
            Some(Item::Unit(_, value)) => Ok(Some(*value)),
            Some(_) => Err(Self::unexpected(key)),
        }
    }

    /// An `enum` value's ENUM id (its type id is the key's own vocabulary).
    pub fn enumeration(&self, key: &[u8]) -> Result<Option<&[u8]>, String> {
        match self.find(key) {
            None => Ok(None),
            Some(Item::Enum(_, value)) => Ok(Some(value)),
            Some(_) => Err(Self::unexpected(key)),
        }
    }

    pub fn list(&self, key: &[u8]) -> Result<Option<&[Item]>, String> {
        match self.find(key) {
            None => Ok(None),
            Some(Item::List(values)) => Ok(Some(values)),
            Some(_) => Err(Self::unexpected(key)),
        }
    }

    /// An `obj ` reference's first `Enmr` value (a Blend If entry's `Chnl`,
    /// `asl`); the unexpected-type reason for any other value, or a
    /// reference without one.
    pub fn enumerated_reference(&self, key: &[u8]) -> Result<Option<&[u8]>, String> {
        match self.find(key) {
            None => Ok(None),
            Some(Item::Reference(items)) => items
                .iter()
                .find_map(|item| match item {
                    RefItem::Enumerated { value, .. } => Some(Some(value.as_slice())),
                    RefItem::Other => None,
                })
                .ok_or_else(|| Self::unexpected(key)),
            Some(_) => Err(Self::unexpected(key)),
        }
    }
}

// ------------------------------------------------------- between languages --

/// Trees flat, for Blood (`psd_descriptor.Told`, which says how they lie): their bytes one after another, and their numbers the
/// same way, an f64 as its bits.
#[derive(Default)]
pub(crate) struct Told {
    pub bytes: Vec<u8>,
    pub words: Vec<u64>,
}

impl Told {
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

    fn descriptor(&mut self, descriptor: &Descriptor) {
        self.piece(&descriptor.class);
        self.entries(&descriptor.items);
    }

    pub(crate) fn entries(&mut self, items: &[(Vec<u8>, Item)]) {
        self.words.push(items.len() as u64);
        for (key, item) in items {
            self.piece(key);
            self.item(item);
        }
    }

    /// A value: its kind, which both languages number in the order of [`Item`], and then what it holds.
    fn item(&mut self, item: &Item) {
        let mut ids = |kind: u64, type_id: &[u8], enum_id: &[u8]| {
            self.words.push(kind);
            self.piece(type_id);
            self.piece(enum_id);
        };
        match item {
            Item::Long(value) => {
                self.words.push(0);
                self.long(*value);
            }
            Item::Double(value) => {
                self.words.push(1);
                self.number(*value);
            }
            Item::Bool(value) => {
                self.words.push(2);
                self.flag(*value);
            }
            Item::Text(text) => {
                self.words.push(3);
                self.piece(text.as_bytes());
            }
            Item::Object(descriptor) => {
                self.words.push(4);
                self.descriptor(descriptor);
            }
            Item::Unit(unit, value) => {
                self.words.push(5);
                self.bytes.extend_from_slice(unit);
                self.number(*value);
            }
            Item::Enum(type_id, enum_id) => ids(6, type_id, enum_id),
            Item::EnumStringId(type_id, enum_id) => ids(7, type_id, enum_id),
            Item::List(values) => {
                self.words.extend([8, values.len() as u64]);
                for value in values {
                    self.item(value);
                }
            }
            Item::Other => self.words.push(9),
            Item::Reference(items) => {
                self.words.extend([10, items.len() as u64]);
                for item in items {
                    let named = matches!(item, RefItem::Enumerated { .. });
                    self.flag(named);
                    if let RefItem::Enumerated { class, kind, value } = item {
                        self.piece(class);
                        self.piece(kind);
                        self.piece(value);
                    }
                }
            }
        }
    }
}

/// What Blood told ([`Told`]), read in its order.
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

    fn piece(&mut self) -> Vec<u8> {
        let count = self.word();
        self.cut(count).to_vec()
    }

    pub(crate) fn text(&mut self) -> String {
        String::from_utf8_lossy(&self.piece()).into_owned()
    }

    pub(crate) fn descriptor(&mut self) -> Descriptor {
        let class = self.piece();
        let count = self.word();
        let items = (0..count).map(|_| (self.piece(), self.item())).collect();
        Descriptor { class, items }
    }

    fn item(&mut self) -> Item {
        match self.word() {
            0 => Item::Long(self.long()),
            1 => Item::Double(self.number()),
            2 => Item::Bool(self.flag()),
            3 => Item::Text(self.text()),
            4 => Item::Object(self.descriptor()),
            5 => {
                let unit = self.cut(4);
                Item::Unit([unit[0], unit[1], unit[2], unit[3]], self.number())
            }
            6 => Item::Enum(self.piece(), self.piece()),
            7 => Item::EnumStringId(self.piece(), self.piece()),
            8 => {
                let count = self.word();
                Item::List((0..count).map(|_| self.item()).collect())
            }
            9 => Item::Other,
            _ => {
                let count = self.word();
                Item::Reference((0..count).map(|_| self.reference_item()).collect())
            }
        }
    }

    fn reference_item(&mut self) -> RefItem {
        if !self.flag() {
            return RefItem::Other;
        }
        RefItem::Enumerated {
            class: self.piece(),
            kind: self.piece(),
            value: self.piece(),
        }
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

// --------------------------------------------------------------- reading --

/// The body's structure, and how many bytes it and the version took.
fn read_at(body: &[u8], references: bool) -> Result<(Descriptor, usize), String> {
    let mut used = 0;
    let lists = listed(|context, refusal| {
        blood::descriptor_read(body, references, &mut used, context, refusal)
    })?;
    Ok((Hear::new(&lists).descriptor(), used))
}

/// `u32 version` (must be 16) then the structure; any tail is ignored. `Err`
/// is the decline reason, read after "whose" in the import report.
pub(crate) fn read(body: &[u8]) -> Result<Descriptor, String> {
    read_at(body, false).map(|(descriptor, _)| descriptor)
}

/// [`read`] that also returns how many bytes of `body` the version and the
/// structure took — for a caller whose descriptors follow one another (an
/// `.asl` style record's two, `asl`).
pub(crate) fn read_prefix(body: &[u8]) -> Result<(Descriptor, usize), String> {
    read_at(body, false)
}

/// [`read`] that also reads `obj ` references (module doc): an `.asl`
/// style's `Styl`, whose Blend If entries name their channel by one.
pub(crate) fn read_with_references(body: &[u8]) -> Result<Descriptor, String> {
    read_at(body, true).map(|(descriptor, _)| descriptor)
}

// --------------------------------------------------------------- writing --

/// Version 16 then the structure, name "" on every descriptor. Never fails.
pub(crate) fn write(descriptor: &Descriptor) -> Vec<u8> {
    write_with_string_ids(descriptor, &[])
}

/// [`write`], with each four-byte id in `string_ids` written as a STRING
/// id (explicit length 4) wherever it appears as a class or key: Photoshop
/// writes `list` and `Comp` that way in resource 1065 (`psd_comp_records`),
/// where a char id would be a different id.
pub(crate) fn write_with_string_ids(descriptor: &Descriptor, string_ids: &[[u8; 4]]) -> Vec<u8> {
    let mut told = Told::default();
    told.descriptor(descriptor);
    Lists::bytes(|context| blood::descriptor_write(&told.bytes, &told.words, string_ids, context))
}
