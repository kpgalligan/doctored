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
//! fields exist twice more in older forms, which `file_info_legacy` handles:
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
//! The reading of all three packets and the XMP packet's edit are Blood's (`blood/file_info.blood`, over
//! `blood/xmp_rdf.blood`). The value's JSON, its limits and which packet is written are here.

use std::sync::Arc;

use serde_json::{json, Value};

use crate::blood;
use crate::blood_host::{refusable, Lists};
use crate::doc_color::check_metadata_packet;
use crate::file_info_legacy as legacy;
use crate::metadata::Metadata;
use crate::metadata_xmp::xmp_minimal_holding;

/// The longest creator or keyword entry, in characters.
pub const MAX_ENTRY_CHARS: usize = 256;
/// The most creators, and the most keywords.
pub const MAX_ENTRIES: usize = 256;
/// The longest copyright notice, in characters.
pub const MAX_COPYRIGHT_CHARS: usize = 2000;
/// The longest description, in characters.
pub const MAX_DESCRIPTION_CHARS: usize = 8000;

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
    /// blank entries dropped, then the limits. `Err` for a control character
    /// (a line feed is allowed in the description), an entry past
    /// [`MAX_ENTRY_CHARS`], a list past [`MAX_ENTRIES`], a copyright notice
    /// past [`MAX_COPYRIGHT_CHARS`] or a description past
    /// [`MAX_DESCRIPTION_CHARS`].
    pub fn checked(self) -> Result<Self, String> {
        let list = |name: &str, entries: Vec<String>| -> Result<Vec<String>, String> {
            let entries: Vec<String> = entries
                .iter()
                .map(|entry| entry.trim().to_string())
                .filter(|entry| !entry.is_empty())
                .collect();
            if entries.len() > MAX_ENTRIES {
                return Err(format!(
                    "file info {name} must hold at most {MAX_ENTRIES} entries"
                ));
            }
            for entry in &entries {
                if entry.chars().count() > MAX_ENTRY_CHARS {
                    return Err(format!(
                        "file info {name} entries must be at most {MAX_ENTRY_CHARS} characters"
                    ));
                }
                if entry.chars().any(char::is_control) {
                    return Err(format!(
                        "file info {name} must not contain control characters"
                    ));
                }
            }
            Ok(entries)
        };
        let text = |name: &str, value: &str, most: usize, line_feed: bool| {
            let value = value.trim().to_string();
            if value.chars().count() > most {
                return Err(format!(
                    "file info {name} must be at most {most} characters"
                ));
            }
            if value
                .chars()
                .any(|c| c.is_control() && !(line_feed && c == '\n'))
            {
                return Err(format!(
                    "file info {name} must not contain control characters{}",
                    if line_feed {
                        " other than a line feed"
                    } else {
                        ""
                    }
                ));
            }
            Ok(value)
        };
        Ok(FileInfo {
            creator: list("creator", self.creator)?,
            copyright: text("copyright", &self.copyright, MAX_COPYRIGHT_CHARS, false)?,
            description: text(
                "description",
                &self.description,
                MAX_DESCRIPTION_CHARS,
                true,
            )?,
            keywords: list("keywords", self.keywords)?,
        })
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
    let Stated(creator, copyright, description, keywords) = Stated::read(&lists);
    FileInfo {
        creator: creator.unwrap_or_default(),
        copyright: copyright.unwrap_or_default(),
        description: description.unwrap_or_default(),
        keywords: keywords.unwrap_or_default(),
    }
}

/// Creator, copyright, description and keywords, each `None` when it is not stated.
#[derive(Default)]
pub(crate) struct Stated(
    pub(crate) Option<Vec<String>>,
    pub(crate) Option<String>,
    pub(crate) Option<String>,
    pub(crate) Option<Vec<String>>,
);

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
/// `file_info_legacy`). `Err` for a value past the limits, an XMP packet
/// with no `</rdf:RDF>` this crate can find, or a result past the packet
/// cap. The EXIF and IPTC packets are only ever edited when present; an XMP
/// packet is created when the document has none and a field is not empty.
pub fn write(metadata: &Metadata, info: &FileInfo) -> Result<Metadata, String> {
    let info = info.clone().checked()?;
    let edit = DcEdit {
        creator: Some(&info.creator),
        rights: Some(&info.copyright),
        description: Some(&info.description),
        subject: Some(&info.keywords),
    };
    let mut out = metadata.clone();
    match metadata.xmp.as_deref() {
        Some(packet) => store(&mut out.xmp, xmp_replaced(packet, &edit)?)?,
        None if !info.is_empty() => store(&mut out.xmp, xmp_minimal_holding(&edit))?,
        None => {}
    }
    if let Some(run) = metadata.iptc.as_deref() {
        match legacy::iim_dropped(run) {
            // Nothing is left of the run, so there is no packet to keep.
            Some(next) if next.is_empty() => out.iptc = None,
            Some(next) => store(&mut out.iptc, next)?,
            None => {}
        }
    }
    if let Some(blob) = metadata.exif.as_deref() {
        if let Some(next) = legacy::exif_written(blob, &info) {
            store(&mut out.exif, next)?;
        }
    }
    Ok(out)
}

/// Puts a rewritten packet in its slot, keeping the stored allocation when
/// the bytes did not change and refusing one past the packet cap.
fn store(slot: &mut Option<Arc<[u8]>>, bytes: Vec<u8>) -> Result<(), String> {
    if slot.as_deref() == Some(&bytes[..]) {
        return Ok(());
    }
    check_metadata_packet(Some(&bytes)).map_err(|e| format!("file info cannot be written: {e}"))?;
    *slot = Some(Arc::from(bytes));
    Ok(())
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

/// `packet` with the properties `edit` replaces removed wherever they are
/// and written once, in a new `rdf:Description` before `</rdf:RDF>` (see the
/// module doc). `Err` when the packet is not one the RDF scanner can describe.
pub(crate) fn xmp_replaced(packet: &[u8], edit: &DcEdit<'_>) -> Result<Vec<u8>, String> {
    let edit = edit.laid();
    let mut out = Vec::new();
    refusable(|refusal| {
        let mut answer = 0;
        out = Lists::bytes(|context| {
            let (text, ends) = (&edit.text, &edit.ends);
            answer = blood::xmp_replaced(
                packet,
                text,
                ends,
                &edit.counts,
                edit.replaced,
                context,
                refusal,
            );
            answer
        });
        answer
    })?;
    Ok(out)
}
