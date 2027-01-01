//! `core/src/cmyk_clipboard_codec.rs`' stream as it was before `blood/cmyk_clipboard_codec.blood`, over plain samples.

use std::cell::RefCell;
use std::collections::HashMap;

use doctored_core::blood::probe_codecs::admit;
use doctored_core::blood::probe_modes as live;

use crate::job_oracle::reserved_vec;
use crate::precision_clipboard_codec_oracle::{
    sane_resolution, validate_section, Reader, FIXED_HEADER, FLAG_COVERAGE, FLAG_EDITABLE, MAGIC,
    TONE_WORDS,
};
use crate::precision_png_oracle::pixel_count;

/// The CMYK payload's version.
pub const VERSION_CMYK: u32 = 4;
/// CMYKA16 UNORM.
const STORAGE_CODE_CMYK: u32 = 3;
/// `cmyk_image::CMYK_BYTES_PER_PIXEL`.
const CMYK_BYTES_PER_PIXEL: u64 = 10;

const MAX_DRDC_BLOB_LEN: u32 = 16 * 1024 * 1024;
const BOOKKEEPING_BYTES: u64 = 1024 * 1024;

/// A payload whole.
#[derive(Clone, Debug, PartialEq)]
pub struct Cmyk {
    pub size: (u32, u32),
    pub ink: Vec<[u16; 5]>,
    pub profile: Vec<u8>,
    pub depth: u32,
    pub offset: (i32, i32),
    pub ppi: [f32; 2],
    pub coverage: Option<Vec<u16>>,
    pub editable: Option<String>,
}

/// The samples and the optional coverage plane of a `w × h` CMYK window.
pub fn cmyk_payload_bytes(width: u32, height: u32, coverage: bool) -> u64 {
    let n = u64::from(width) * u64::from(height);
    n * CMYK_BYTES_PER_PIXEL + if coverage { n * 2 } else { 0 }
}

impl Cmyk {
    pub fn payload_bytes(&self) -> u64 {
        let (w, h) = self.size;
        cmyk_payload_bytes(w, h, self.coverage.is_some())
            + self.editable.as_ref().map_or(0, |s| s.len() as u64)
    }

    /// The RZCB v4 stream (module doc).
    /// `clip` is the white a clipped map answers.
    pub fn encode(&self, clip: f32) -> Result<Vec<u8>, String> {
        let (w, h) = self.size;
        let profile = &self.profile;
        let section = self.editable.as_deref().unwrap_or("");
        let total = (FIXED_HEADER as u64 + profile.len() as u64 + 1 + TONE_WORDS as u64 + 8)
            .checked_add(self.payload_bytes())
            .and_then(|n| usize::try_from(n).ok())
            .ok_or("clipboard payload size overflow")?;
        let mut out: Vec<u8> = reserved_vec(total)?;
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&VERSION_CMYK.to_le_bytes());
        out.extend_from_slice(&STORAGE_CODE_CMYK.to_le_bytes());
        out.extend_from_slice(&w.to_le_bytes());
        out.extend_from_slice(&h.to_le_bytes());
        out.extend_from_slice(&self.offset.0.to_le_bytes());
        out.extend_from_slice(&self.offset.1.to_le_bytes());
        out.extend_from_slice(&self.ppi[0].to_le_bytes());
        out.extend_from_slice(&self.ppi[1].to_le_bytes());
        let profile_len =
            u32::try_from(profile.len()).map_err(|_| "clipboard profile is too large")?;
        out.extend_from_slice(&profile_len.to_le_bytes());
        out.extend_from_slice(profile);
        let mut flags = 0u8;
        if self.coverage.is_some() {
            flags |= FLAG_COVERAGE;
        }
        if !section.is_empty() {
            flags |= FLAG_EDITABLE;
        }
        out.push(flags);
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&clip.to_le_bytes());
        let section_len =
            u32::try_from(section.len()).map_err(|_| "clipboard editable section is too large")?;
        out.extend_from_slice(&section_len.to_le_bytes());
        out.extend_from_slice(&self.depth.to_le_bytes());
        out.extend_from_slice(section.as_bytes());
        for v in self.ink.as_flattened() {
            out.extend_from_slice(&v.to_le_bytes());
        }
        if let Some(coverage) = &self.coverage {
            for v in coverage.iter() {
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
        if out.len() != total {
            return Err("clipboard payload encoding length mismatch".into());
        }
        Ok(out)
    }

    /// The RZCB v4 reader (module doc): refuses every malformed stream and
    /// admits the decoded payload (and the handle's re-encoding) before
    /// allocating its samples.
    pub fn decode(bytes: &[u8], limit: u64, other: u64) -> Result<Self, String> {
        admit(0, BOOKKEEPING_BYTES, other, limit)?;
        let mut reader = Reader { bytes, at: 0 };
        if reader.take(4).ok() != Some(&MAGIC[..]) {
            return Err("clipboard payload is not an RZCB stream".into());
        }
        let version = reader.u32()?;
        if version != VERSION_CMYK {
            return Err(format!(
                "clipboard payload version {version} is not a CMYK payload (CMYK payloads are version {VERSION_CMYK})"
            ));
        }
        let storage = reader.u32()?;
        if storage != STORAGE_CODE_CMYK {
            return Err(format!(
                "clipboard payload version {VERSION_CMYK} holds only CMYK storage; storage code {storage} is not CMYK"
            ));
        }
        let width = reader.u32()?;
        let height = reader.u32()?;
        if width == 0 || height == 0 {
            return Err("clipboard payload has an empty window".into());
        }
        let count = pixel_count(width, height)?;
        let offset = (reader.i32()?, reader.i32()?);
        let resolution = [reader.f32()?, reader.f32()?];
        sane_resolution(resolution)?;
        let profile_len = reader.u32()? as usize;
        if profile_len == 0 || profile_len > MAX_DRDC_BLOB_LEN as usize {
            return Err("clipboard payload profile length is out of range".into());
        }
        let profile_bytes = reader.take(profile_len)?;
        let flags = reader.take(1)?[0];
        if flags & !(FLAG_COVERAGE | FLAG_EDITABLE) != 0 {
            return Err(format!("clipboard payload flags {flags} are invalid"));
        }
        let operator = reader.u32()?;
        let _white = reader.f32()?;
        if operator != 0 {
            return Err(format!(
                "clipboard payload tone-map operator {operator} is invalid on CMYK storage"
            ));
        }
        let section_len = u64::from(reader.u32()?);
        if (flags & FLAG_EDITABLE != 0) != (section_len > 0) {
            return Err(format!(
                "clipboard payload editable flag disagrees with its section length {section_len}"
            ));
        }
        if section_len > u64::from(MAX_DRDC_BLOB_LEN) {
            return Err("clipboard editable section exceeds the size cap".into());
        }
        let bits = reader.u32()?;
        let depth = matches!(bits, 8 | 16)
            .then_some(bits)
            .ok_or_else(|| format!("clipboard payload CMYK depth {bits} is not 8 or 16"))?;
        let has_coverage = flags & FLAG_COVERAGE != 0;
        let samples = cmyk_payload_bytes(width, height, has_coverage);
        let expected = (reader.at as u64)
            .checked_add(section_len)
            .and_then(|n| n.checked_add(samples))
            .ok_or("clipboard payload size overflow")?;
        if bytes.len() as u64 != expected {
            return Err(format!(
                "clipboard payload is {} bytes; its header declares {expected}",
                bytes.len()
            ));
        }
        // ICC parsers can materialize sampled curves; 64 times the encoded
        // bytes bounds their parsed state (`ffi_precision_input`'s rule).
        let scratch = BOOKKEEPING_BYTES + profile_len as u64 * 64;
        // The decoded samples and section plus the handle's own
        // re-encoding; the caller's input bytes arrive in `other`.
        admit(2 * (samples + section_len), scratch, other, limit)?;
        let editable = if section_len > 0 {
            Some(validate_section(reader.take(section_len as usize)?)?.to_string())
        } else {
            None
        };
        policy(profile_bytes, depth)?;
        let raw = reader.take(count * 10)?;
        let ink = (0..count)
            .map(|i| {
                let at = i * 10;
                std::array::from_fn(|c| u16::from_le_bytes([raw[at + 2 * c], raw[at + 2 * c + 1]]))
            })
            .collect();
        let coverage = if has_coverage {
            let raw = reader.take(count * 2)?;
            let mut plane = reserved_vec(count)?;
            plane.extend(
                raw.as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| u16::from_le_bytes([c[0], c[1]])),
            );
            Some(plane)
        } else {
            None
        };
        Ok(Self {
            size: (width, height),
            ink,
            profile: profile_bytes.to_vec(),
            depth,
            offset,
            ppi: resolution,
            coverage,
            editable,
        })
    }
}

/// Where a trimmed payload is, and what it holds with its encoding and its profile, as `trim` summed them.
pub fn trimmed(
    own: (i32, i32),
    (x, y, w, h): (u32, u32, u32, u32),
    coverage: bool,
    profile: usize,
) -> Result<((i32, i32), u64), String> {
    let offset = i32::try_from(x)
        .ok()
        .and_then(|x| own.0.checked_add(x))
        .zip(i32::try_from(y).ok().and_then(|y| own.1.checked_add(y)))
        .ok_or("the trimmed clipboard payload's offset overflows")?;
    let retained = cmyk_payload_bytes(w, h, coverage)
        .checked_mul(2)
        .and_then(|n| n.checked_add(profile as u64))
        .ok_or("clipboard payload size overflow")?;
    Ok((offset, retained))
}

/// The version word that decides which payload reads a stream.
pub fn version_of(bytes: &[u8]) -> Option<u32> {
    (bytes.len() >= 8 && bytes[..4] == MAGIC[..])
        .then(|| u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]))
}

/// Whether a CMYK document takes the profile: its reader's answer, kept, since the tests ask it of the same few.
fn policy(profile: &[u8], bits: u32) -> Result<(), String> {
    type Kept = HashMap<(Vec<u8>, u32), Result<(), String>>;
    thread_local!(static KEPT: RefCell<Kept> = RefCell::default());
    KEPT.with_borrow_mut(|kept| {
        kept.entry((profile.to_vec(), bits))
            .or_insert_with(|| live::cmyk_policy(profile, bits))
            .clone()
    })
}
