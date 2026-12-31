//! The limits of `core/src/file_info.rs` and its choice of the packets an edit writes, as they were before Blood took them
//! (`blood/file_info.blood`): the parity tests' oracle.

use std::sync::Arc;

use doctored_core::file_info::FileInfo;
use doctored_core::metadata::Metadata;

use crate::file_info_legacy_oracle as legacy;
use crate::file_info_replaced_oracle::{xmp_replaced, DcEdit};
use crate::metadata_oracle::MAX_DRDC_BLOB_LEN;
use crate::metadata_xmp_replaced_oracle::xmp_minimal_holding;

/// The longest creator or keyword entry, in characters.
pub const MAX_ENTRY_CHARS: usize = 256;
/// The most creators, and the most keywords.
pub const MAX_ENTRIES: usize = 256;
/// The longest copyright notice, in characters.
pub const MAX_COPYRIGHT_CHARS: usize = 2000;
/// The longest description, in characters.
pub const MAX_DESCRIPTION_CHARS: usize = 8000;

/// The value as it is stored: every entry and both strings trimmed,
/// blank entries dropped, then the limits. `Err` for a control character
/// (a line feed is allowed in the description), an entry past
/// [`MAX_ENTRY_CHARS`], a list past [`MAX_ENTRIES`], a copyright notice
/// past [`MAX_COPYRIGHT_CHARS`] or a description past
/// [`MAX_DESCRIPTION_CHARS`].
pub fn checked(info: FileInfo) -> Result<FileInfo, String> {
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
        creator: list("creator", info.creator)?,
        copyright: text("copyright", &info.copyright, MAX_COPYRIGHT_CHARS, false)?,
        description: text(
            "description",
            &info.description,
            MAX_DESCRIPTION_CHARS,
            true,
        )?,
        keywords: list("keywords", info.keywords)?,
    })
}

/// `metadata` with `info` written into its packets (see the module doc and
/// `file_info_legacy`). `Err` for a value past the limits, an XMP packet
/// with no `</rdf:RDF>` this crate can find, or a result past the packet
/// cap. The EXIF and IPTC packets are only ever edited when present; an XMP
/// packet is created when the document has none and a field is not empty.
pub fn write(metadata: &Metadata, info: &FileInfo) -> Result<Metadata, String> {
    let info = checked(info.clone())?;
    let edit = DcEdit {
        creator: Some(&info.creator),
        rights: Some(&info.copyright),
        description: Some(&info.description),
        subject: Some(&info.keywords),
    };
    let mut out = metadata.clone();
    match metadata.xmp.as_deref() {
        Some(packet) => store(&mut out.xmp, xmp_replaced(packet, &edit)?)?,
        None if !info.is_empty() => store(
            &mut out.xmp,
            xmp_minimal_holding(|out| edit.properties(out)),
        )?,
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
    if bytes.len() > MAX_DRDC_BLOB_LEN as usize {
        return Err("file info cannot be written: metadata packet exceeds the 16 MiB limit".into());
    }
    *slot = Some(Arc::from(bytes));
    Ok(())
}
