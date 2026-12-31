//! File Info: the four fields a person authors about a picture —
//! creator, copyright notice, description and keywords — read out of, and
//! written into, the three metadata packets a document already carries.
//! Free functions over [`Metadata`]; the document adapters are
//! `doc_file_info`.
//!
//! # Where each field lives
//!
//! XMP is the authority: `dc:creator` (an `rdf:Seq`), `dc:rights` and
//! `dc:description` (an `rdf:Alt`, its `x-default` entry) and `dc:subject`
//! (an `rdf:Bag`). An XMP packet has no internal offsets, so it can hold any
//! text and is rewritten freely (`metadata_xmp`'s module doc). The same
//! fields exist twice more in older forms, which `blood/file_info_legacy.blood` handles:
//! IIM datasets inside the 8BIM run (read as a fallback, DROPPED on write
//! together with the digest that says they are current, so no reader prefers
//! a stale copy) and three IFD0 ASCII tags of the EXIF packet (kept in step
//! where the packet can hold them).
//!
//! # Reading
//!
//! Per field: the XMP element when the packet has one, else the IIM dataset,
//! else the EXIF tag. What comes back is tidied for display — control
//! characters removed, entries trimmed, blank entries dropped — because the
//! stored bytes are another program's.
//!
//! # Writing
//!
//! [`write`] removes every `dc:creator`, `dc:rights`, `dc:description` and
//! `dc:subject` element from the packet (their spans come from `blood/xmp_rdf.blood`,
//! the crate's one RDF scanner) and inserts ONE `rdf:Description` holding
//! the non-empty fields before `</rdf:RDF>`. A new Description rather than
//! an edit of the first one, because the first may be self-closing
//! (attributes only), which has no content to add to. A Description the
//! removal leaves with nothing but `rdf:about` and namespace declarations is
//! cut whole, so a repeat edit replaces its predecessor's element instead of
//! leaving an empty one behind each time. A document with no XMP packet gets
//! `metadata_xmp`'s minimal packet, and none at all when every field is
//! empty. A packet that scanner cannot describe (no `</rdf:RDF>` it can find)
//! refuses the edit rather than guessing where to write.
//!
//! # Limits
//!
//! In characters: a list entry 256, 256 entries per list, the copyright
//! notice 2000, the description 8000. They bound what a downstream reader is
//! handed, as `export_metadata::MAX_STAMP_CHARS` does for a stamp. Control
//! characters refuse, except a line feed in the description. Every refusal
//! is an `Err` starting "file info".
//!
//! The reading of all three packets, the limits and the writing, the older forms' included, are Blood's
//! (`blood/file_info.blood`, over `blood/xmp_rdf.blood` and `blood/file_info_legacy.blood`). The value's JSON is here.

use std::sync::Arc;

use serde_json::{json, Value};

use crate::blood;
use crate::blood_host::{refusable, Lists};
use crate::metadata::Metadata;

/// The four JSON keys, which are also the four fields.
const KEYS: [&str; 4] = ["creator", "copyright", "description", "keywords"];

/// The authored fields. An empty list or string means the field is absent.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileInfo {
    pub creator: Vec<String>,
    pub copyright: String,
    pub description: String,
    pub keywords: Vec<String>,
}

impl FileInfo {
    /// `{"creator":[string],"copyright":string,"description":string,
    /// "keywords":[string]}` with exactly those four keys, checked against
    /// the limits (see [`FileInfo::checked`]). `Err` names the first thing
    /// wrong.
    pub fn parse(json: &str) -> Result<Self, String> {
        let value: Value =
            serde_json::from_str(json).map_err(|e| format!("file info is not valid json: {e}"))?;
        let object = value.as_object().ok_or("file info must be a json object")?;
        for key in object.keys() {
            if !KEYS.contains(&key.as_str()) {
                return Err(format!("file info has an unknown key \"{key}\""));
            }
        }
        let list = |key: &str| -> Result<Vec<String>, String> {
            let wrong = || format!("file info {key} must be an array of strings");
            match object.get(key) {
                None => Err(format!("file info requires the key \"{key}\"")),
                Some(Value::Array(items)) => items
                    .iter()
                    .map(|item| item.as_str().map(str::to_owned).ok_or_else(wrong))
                    .collect(),
                Some(_) => Err(wrong()),
            }
        };
        let text = |key: &str| -> Result<String, String> {
            match object.get(key) {
                None => Err(format!("file info requires the key \"{key}\"")),
                Some(Value::String(text)) => Ok(text.clone()),
                Some(_) => Err(format!("file info {key} must be a string")),
            }
        };
        FileInfo {
            creator: list("creator")?,
            copyright: text("copyright")?,
            description: text("description")?,
            keywords: list("keywords")?,
        }
        .checked()
    }

    /// The canonical JSON: all four keys, always.
    pub fn to_json(&self) -> String {
        json!({
            "creator": self.creator,
            "copyright": self.copyright,
            "description": self.description,
            "keywords": self.keywords,
        })
        .to_string()
    }

    /// True when no field holds anything.
    pub fn is_empty(&self) -> bool {
        self.creator.is_empty()
            && self.copyright.is_empty()
            && self.description.is_empty()
            && self.keywords.is_empty()
    }

    /// The value as it is stored: every entry and both strings trimmed,
    /// blank entries dropped, then the limits of the module doc. `Err` for a control character
    /// (a line feed is allowed in the description), an entry, a list, a copyright notice or a description past its limit.
    pub fn checked(self) -> Result<Self, String> {
        let laid = self.edit().laid();
        let mut lists = Lists::default();
        refusable(|refusal| {
            let check = |context| {
                blood::info_checked(&laid.text, &laid.ends, &laid.counts, context, refusal)
            };
            let (answer, handed) = Lists::taken(check).unwrap_or_default();
            lists = handed;
            answer
        })?;
        Ok(Stated::read(&lists).into())
    }

    /// The edit that replaces all four fields with these.
    pub(crate) fn edit(&self) -> DcEdit<'_> {
        DcEdit {
            creator: Some(&self.creator),
            rights: Some(&self.copyright),
            description: Some(&self.description),
            subject: Some(&self.keywords),
        }
    }
}

/// The document's file info: per field the XMP element when present, else
/// the IIM dataset, else the EXIF tag, tidied for display (see the module
/// doc). Never fails: a packet that cannot be read states nothing.
pub fn read(metadata: &Metadata) -> FileInfo {
    // A packet that is not there states what an empty one does.
    let [xmp, iptc, exif] = [&metadata.xmp, &metadata.iptc, &metadata.exif]
        .map(|packet| packet.as_deref().unwrap_or_default());
    // Taking a list refuses nothing.
    let lists = Lists::taken(|context| blood::info_read(xmp, iptc, exif, context));
    let (_, lists) = lists.unwrap_or_default();
    Stated::read(&lists).into()
}

/// Creator, copyright, description and keywords, each `None` when it is not stated.
#[derive(Default)]
pub(crate) struct Stated(
    pub(crate) Option<Vec<String>>,
    pub(crate) Option<String>,
    pub(crate) Option<String>,
    pub(crate) Option<Vec<String>>,
);

impl From<Stated> for FileInfo {
    fn from(Stated(creator, copyright, description, keywords): Stated) -> FileInfo {
        FileInfo {
            creator: creator.unwrap_or_default(),
            copyright: copyright.unwrap_or_default(),
            description: description.unwrap_or_default(),
            keywords: keywords.unwrap_or_default(),
        }
    }
}

impl Stated {
    /// The four fields as Blood hands them over (`handed` in `blood/file_info.blood`).
    pub(crate) fn read(lists: &Lists) -> Stated {
        let Some((&[stated, creators, keywords], ends)) = lists.counts.split_first_chunk() else {
            return Stated::default();
        };
        let mut from = 0;
        let mut texts = ends.iter().map(|&end| {
            let text = String::from_utf8_lossy(&lists.bytes[from..end]).into_owned();
            from = end;
            text
        });
        let has = |bit: usize| stated & bit != 0;
        let creator = has(1).then(|| texts.by_ref().take(creators).collect());
        let copyright = has(2).then(|| texts.next()).flatten();
        let description = has(4).then(|| texts.next()).flatten();
        Stated(
            creator,
            copyright,
            description,
            has(8).then(|| texts.take(keywords).collect()),
        )
    }
}

/// `metadata` with `info` written into its packets (see the module doc and
/// `blood/file_info_legacy.blood`). `Err` for a value past the limits, an XMP packet
/// with no `</rdf:RDF>` this crate can find, or a result past the packet
/// cap. The EXIF and IPTC packets are only ever edited when present; an XMP
/// packet is created when the document has none and a field is not empty. A packet that does not change keeps its allocation.
pub fn write(metadata: &Metadata, info: &FileInfo) -> Result<Metadata, String> {
    let laid = info.edit().laid();
    let mut out = metadata.clone();
    let packets = [&metadata.xmp, &metadata.iptc, &metadata.exif];
    let bit = |i: usize, there: bool| u32::from(there) << i;
    let held = (0..3).fold(0, |held, i| held | bit(i, packets[i].is_some()));
    let [xmp, iptc, exif] = packets.map(|packet| packet.as_deref().unwrap_or_default());
    let (mut made, mut written) = (0, Default::default());
    refusable(|refusal| {
        let (text, ends, counts) = (&laid.text, &laid.ends, &laid.counts);
        let write = |contexts: [u64; 3]| {
            blood::info_write(
                xmp, iptc, exif, held, text, ends, counts, &contexts, &mut made, refusal,
            )
        };
        let (answer, lists): (i32, [Lists; 3]) = Lists::taken_by(write).unwrap_or_default();
        written = lists;
        answer
    })?;
    let slots = [&mut out.xmp, &mut out.iptc, &mut out.exif];
    for (i, (slot, lists)) in slots.into_iter().zip(written).enumerate() {
        if made & bit(i, true) != 0 {
            *slot = Some(Arc::from(lists.bytes));
        } else if made & bit(i + 3, true) != 0 {
            *slot = None;
        }
    }
    Ok(out)
}

// ------------------------------------------------------------------ XMP --

/// Which Dublin Core properties an edit replaces, and with what. `None`
/// leaves that property's elements exactly as they are; `Some` removes every
/// one of them and writes the value when it is not empty.
pub(crate) struct DcEdit<'a> {
    pub creator: Option<&'a [String]>,
    pub rights: Option<&'a str>,
    pub description: Option<&'a str>,
    pub subject: Option<&'a [String]>,
}

/// An edit as Blood takes it (`edit_of` in `blood/file_info.blood`): its texts one after another, where each ends, how many of
/// them each field has, and a bit for each field it replaces.
pub(crate) struct Laid {
    pub text: Vec<u8>,
    pub ends: Vec<usize>,
    pub counts: [usize; 4],
    pub replaced: u32,
}

impl DcEdit<'_> {
    pub(crate) fn laid(&self) -> Laid {
        let one = |text: Option<&'_ str>| text.map(|text| vec![text.to_owned()]);
        let (rights, description) = (one(self.rights), one(self.description));
        let fields = [
            self.creator,
            rights.as_deref(),
            description.as_deref(),
            self.subject,
        ];
        let mut out = Laid {
            text: Vec::new(),
            ends: Vec::new(),
            counts: [0; 4],
            replaced: 0,
        };
        for (i, texts) in fields.into_iter().enumerate() {
            let Some(texts) = texts else { continue };
            out.replaced |= 1 << i;
            out.counts[i] = texts.len();
            for text in texts {
                out.text.extend_from_slice(text.as_bytes());
                out.ends.push(out.text.len());
            }
        }
        out
    }
}
