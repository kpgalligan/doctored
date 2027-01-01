//! A plain ZIP container for a zipped Action bundle (`<slug>.draction.zip`): one writer, one
//! reader, nothing else.
//!
//! **The writer** (`pack_dir`) stores a folder's regular files under the folder's own name —
//! `<slug>.draction/action.json`, `<slug>.draction/assets/<file>` — which is the layout Finder's
//! Compress gives the folder, so either tool's archive opens in the other. It is deterministic:
//! entries sorted by name, every timestamp 1980-01-01 00:00, raw deflate at level 6 (stored when
//! deflate would not shrink an entry), so packaging the same folder twice gives the same bytes.
//! It enforces the reader's caps, so every archive it writes can be read back.
//!
//! **The reader** (`unpack`) takes untrusted archives. Everything it needs comes from the central
//! directory (sizes and CRC included), so an archive whose local headers defer them to a data
//! descriptor (general-purpose bit 3, what Archive Utility and `ditto` write) reads like any
//! other. Every entry name is checked before anything is written, and a name that is absolute,
//! holds `..`, `.`, an empty component, a backslash, a colon or a NUL is refused, so nothing is
//! ever written outside `dest`. Also refused: zip64, multi-disk and encrypted archives, a method
//! other than stored (0) or deflate (8), a symbolic link entry, a duplicate name (compared without
//! case, as the default macOS volume does), a CRC or size mismatch, trailing bytes after an
//! entry's deflate stream, more than [`MAX_ENTRIES`] entries, an entry over
//! [`MAX_ENTRY_BYTES`], more than [`MAX_TOTAL_BYTES`] in all and a name over [`MAX_NAME_BYTES`].
//! Directory entries (`name/`) are created; `__MACOSX/` entries and any entry with a component
//! starting with `.` (`.DS_Store`, AppleDouble `._*` files) are skipped, after their names are
//! checked. An entry is inflated into a buffer of exactly its declared size (`psd_zip`'s exact
//! inflate), so the declared sizes against the caps are the bomb bound.
//!
//! On `Err`, `dest` may hold the entries written before the failure; the caller unpacks into a
//! fresh folder of its own and removes it whatever the outcome.
//!
//! The headers both ways, an entry's name and every refusal of an archive's own are `blood/zip_store.blood`'s. The files, the
//! folders, the deflate, the inflate and the CRC are here.

use std::collections::HashSet;
use std::fs;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use crate::blood;
use crate::blood_host::{reading, refusable, Lists};
use crate::codecs::{crc32, deflate, RAW};
use crate::native_stream::laid;
use crate::psd_zip::inflate_raw_exact;

/// The most entries an archive may hold — a bundle is an `action.json` and its assets.
pub const MAX_ENTRIES: usize = 1024;
/// The largest one entry may inflate to.
pub const MAX_ENTRY_BYTES: u64 = 512 * 1024 * 1024;
/// The most all entries together may inflate to.
pub const MAX_TOTAL_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// The longest entry name, in bytes.
pub const MAX_NAME_BYTES: usize = 255;
/// The largest archive file read: every entry stored, plus room for the headers.
const MAX_ARCHIVE_BYTES: u64 = MAX_TOTAL_BYTES + 16 * 1024 * 1024;

/// An entry to write, for Blood: how its data is stored (0 as it is, 8 deflated), its CRC, its stored and its own length, and where
/// its local header is.
#[repr(C)]
pub struct Written {
    method: u32,
    crc: u32,
    compressed: u64,
    size: u64,
    offset: u64,
}

// ---- writing ----------------------------------------------------------------------------------

/// Writes `dir`'s regular files into a new ZIP at `zip_path`, each named `<dir name>/<path>`.
/// The archive is written beside `zip_path` and renamed into place, so an existing file there is
/// replaced only by a complete archive. A symbolic link or any other non-regular file, or a folder
/// past the reader's caps, refuses with nothing written.
pub fn pack_dir(dir: &Path, zip_path: &Path) -> Result<(), String> {
    let shown = dir.display();
    let root = dir
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| format!("{shown}: the folder has no usable name"))?;
    let mut files = Vec::new();
    collect(dir, root, &mut files)?;
    files.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    if files.len() > MAX_ENTRIES {
        return Err(format!(
            "{shown}: a bundle holds at most {MAX_ENTRIES} files"
        ));
    }
    let mut total = 0u64;
    for (name, path) in &files {
        check_name(name).map_err(|reason| format!("{shown}: {reason}"))?;
        let size = fs::metadata(path)
            .map_err(|e| format!("failed to read {}: {e}", path.display()))?
            .len();
        if size > MAX_ENTRY_BYTES {
            return Err(format!(
                "{}: a bundle file may be at most 512 MiB",
                path.display()
            ));
        }
        total += size;
    }
    if total > MAX_TOTAL_BYTES {
        return Err(format!("{shown}: a bundle may hold at most 2 GiB"));
    }
    let partial = partial_path(zip_path)?;
    let result = write_archive(&files, &partial).and_then(|()| {
        fs::rename(&partial, zip_path)
            .map_err(|e| format!("failed to write {}: {e}", zip_path.display()))
    });
    if result.is_err() {
        let _ = fs::remove_file(&partial);
    }
    result
}

/// An entry's local header and then its record in the central directory, and where the first ends: `method` is 0 as it is or 8 deflated, and the
/// lengths are its stored one, its own and where its local header is.
pub(crate) fn entry_headers(
    name: &[u8],
    (method, crc, [compressed, size, offset]): (u16, u32, [u64; 3]),
) -> Result<(Vec<u8>, usize), String> {
    let entry = Written {
        method: u32::from(method),
        crc,
        compressed,
        size,
        offset,
    };
    let made = laid(|context, refusal| blood::zip_entry_headers(&[entry], name, context, refusal))?;
    Ok((made.bytes, made.counts[0]))
}

/// Every regular file under `dir`, as (`prefix/relative/name`, path). A symbolic link or a
/// special file refuses.
fn collect(dir: &Path, prefix: &str, out: &mut Vec<(String, PathBuf)>) -> Result<(), String> {
    let entries =
        fs::read_dir(dir).map_err(|e| format!("failed to read {}: {e}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("failed to read {}: {e}", dir.display()))?;
        let path = entry.path();
        let kind = fs::symlink_metadata(&path)
            .map_err(|e| format!("failed to read {}: {e}", path.display()))?
            .file_type();
        let name = entry
            .file_name()
            .to_str()
            .map(str::to_owned)
            .ok_or_else(|| format!("{}: the name is not UTF-8", path.display()))?;
        let joined = format!("{prefix}/{name}");
        if kind.is_dir() {
            collect(&path, &joined, out)?;
        } else if kind.is_file() {
            out.push((joined, path));
        } else {
            return Err(format!(
                "{}: a bundle holds regular files only",
                path.display()
            ));
        }
        if out.len() > MAX_ENTRIES {
            return Err(format!(
                "{}: a bundle holds at most {MAX_ENTRIES} files",
                dir.display()
            ));
        }
    }
    Ok(())
}

/// `.<name>.partial` beside `zip_path`, so the rename that publishes it stays on one volume.
fn partial_path(zip_path: &Path) -> Result<PathBuf, String> {
    let name = zip_path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| format!("{}: the archive has no usable name", zip_path.display()))?;
    Ok(zip_path.with_file_name(format!(".{name}.partial")))
}

fn write_archive(files: &[(String, PathBuf)], target: &Path) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("failed to write {}: {e}", target.display());
    let file = fs::File::create(target).map_err(failed)?;
    let mut out = BufWriter::new(file);
    let mut central = Vec::new();
    let mut offset = 0u64;
    for (name, path) in files {
        let data = fs::read(path).map_err(|e| format!("failed to read {}: {e}", path.display()))?;
        let crc = crc32(0, &data);
        let deflated = deflate(&data, 6, RAW);
        let (method, body) = if deflated.len() < data.len() {
            (8, deflated.as_slice())
        } else {
            (0, data.as_slice())
        };
        let lengths = [body.len() as u64, data.len() as u64, offset];
        let (headers, local) = entry_headers(name.as_bytes(), (method, crc, lengths))?;
        let (local, record) = headers.split_at(local);
        out.write_all(local).map_err(failed)?;
        out.write_all(body).map_err(failed)?;
        offset += (local.len() + body.len()) as u64;
        central.extend_from_slice(record);
    }
    let (count, size) = (files.len(), central.len());
    let end = laid(|context, refusal| blood::zip_end(count, size, offset, context, refusal))?.bytes;
    out.write_all(&central).map_err(failed)?;
    out.write_all(&end).map_err(failed)?;
    let file = out.into_inner().map_err(|e| failed(e.into_error()))?;
    file.sync_all().map_err(failed)
}

// ---- reading ----------------------------------------------------------------------------------

/// One central-directory entry, as the reader uses it: `name` is where it starts and ends in the archive, and `skipped` a name that is
/// Finder's metadata.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Entry {
    name: [usize; 2],
    compressed: u64,
    size: u64,
    offset: u64,
    method: u32,
    crc: u32,
    directory: u32,
    skipped: u32,
}

/// Extracts the archive at `zip_path` into the existing folder `dest` (module doc: what it
/// refuses, and what `dest` may hold after an `Err`).
pub fn unpack(zip_path: &Path, dest: &Path) -> Result<(), String> {
    let shown = zip_path.display();
    if !dest.is_dir() {
        return Err(format!(
            "{}: the destination is not a folder",
            dest.display()
        ));
    }
    let length = fs::metadata(zip_path)
        .map_err(|e| format!("failed to read {shown}: {e}"))?
        .len();
    if length > MAX_ARCHIVE_BYTES {
        return Err(format!(
            "{shown}: the archive is larger than a bundle may be"
        ));
    }
    let bytes = fs::read(zip_path).map_err(|e| format!("failed to read {shown}: {e}"))?;
    let entries = central_directory(&bytes).map_err(|reason| format!("{shown}: {reason}"))?;
    // Every name and cap is checked before the first byte is written.
    for entry in &entries {
        if entry.skipped != 0 {
            continue;
        }
        let target = dest.join(String::from_utf8_lossy(name_of(&bytes, entry)).as_ref());
        if entry.directory != 0 {
            fs::create_dir_all(&target)
                .map_err(|e| format!("failed to write {}: {e}", target.display()))?;
            continue;
        }
        let data = entry_data(&bytes, entry).map_err(|reason| format!("{shown}: {reason}"))?;
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("failed to write {}: {e}", parent.display()))?;
        }
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
            .map_err(|e| format!("failed to write {}: {e}", target.display()))?;
        file.write_all(&data)
            .map_err(|e| format!("failed to write {}: {e}", target.display()))?;
    }
    Ok(())
}

/// The refusal for a name that could reach outside the destination, or nil.
fn check_name(name: &str) -> Result<(), String> {
    refusable(|refusal| blood::zip_check_name(name.as_bytes(), refusal)).map(drop)
}

fn central_directory(bytes: &[u8]) -> Result<Vec<Entry>, String> {
    let (mut entries, mut count) = (vec![Entry::default(); MAX_ENTRIES], 0);
    let mut names = HashSet::new();
    // Found while it is new, the names compared without case; no byte of it is asked for.
    let mut new = |from: u64, length: usize| {
        let name = String::from_utf8_lossy(&bytes[from as usize..][..length]);
        names
            .insert(name.trim_end_matches('/').to_lowercase())
            .then(Vec::new)
    };
    refusable(|refusal| {
        reading(&mut new, |names| {
            blood::zip_directory(bytes, &mut entries, &mut count, names, refusal)
        })
    })?;
    entries.truncate(count);
    Ok(entries)
}

/// An entry's name, which the directory's walk has checked.
fn name_of<'a>(bytes: &'a [u8], entry: &Entry) -> &'a [u8] {
    &bytes[entry.name[0]..entry.name[1]]
}

/// One entry's bytes: located through its local header, inflated to exactly its declared size,
/// its CRC checked.
fn entry_data(bytes: &[u8], entry: &Entry) -> Result<Vec<u8>, String> {
    let mut span = [0; 2];
    refusable(|refusal| blood::zip_entry_data(bytes, &[*entry], &mut span, refusal))?;
    let body = &bytes[span[0]..span[1]];
    let refused = |reason: &str| {
        let shown = Lists::text(|context| blood::zip_shown(name_of(bytes, entry), context));
        format!("\"{shown}\": {reason}")
    };
    let data = if entry.method == 0 {
        body.to_vec()
    } else {
        inflate_raw_exact(body, entry.size as usize).map_err(|reason| refused(&reason))?
    };
    if crc32(0, &data) != entry.crc {
        return Err(refused("the CRC does not match its data"));
    }
    Ok(data)
}

/// An archive's entry as its directory lists it, and its data: what [`unpack`] writes.
#[doc(hidden)]
#[derive(Debug, PartialEq)]
pub struct Listed {
    pub name: String,
    /// Its method, its CRC, its stored length, its own, and where its local header is.
    pub numbers: [u64; 5],
    pub directory: bool,
    pub skipped: bool,
    pub data: Result<Vec<u8>, String>,
}

/// Every entry of an archive in memory, for the tests.
pub(crate) fn listed(bytes: &[u8]) -> Result<Vec<Listed>, String> {
    let listed = |entry: &Entry| Listed {
        name: String::from_utf8_lossy(name_of(bytes, entry)).into_owned(),
        numbers: [
            u64::from(entry.method),
            u64::from(entry.crc),
            entry.compressed,
            entry.size,
            entry.offset,
        ],
        directory: entry.directory != 0,
        skipped: entry.skipped != 0,
        data: entry_data(bytes, entry),
    };
    Ok(central_directory(bytes)?.iter().map(listed).collect())
}
