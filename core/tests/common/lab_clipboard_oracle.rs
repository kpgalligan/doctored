//! `core/src/lab_clipboard.rs`' stream as it was before `blood/lab_clipboard.blood`.

use doctored_core::blood::probe_codecs::admit;
use doctored_core::blood::probe_modes as live;

use crate::precision_clipboard_codec_oracle::{
    Payload, Pixels, Reader, FIXED_HEADER, FLAG_BYTE_ORIGIN, MAGIC,
};

/// The Lab payload's version.
pub const VERSION_LAB: u32 = 6;
/// The inner stream's version.
const VERSION_INNER: u32 = 3;
/// The inner stream's RGBA16 storage code (`precision_clipboard_codec`).
const STORAGE_U16: u32 = 1;
/// Magic, version and depth byte.
const HEADER: usize = 9;

const BOOKKEEPING_BYTES: u64 = 1024 * 1024;
const NOT_TWIN: &str = "a Lab Color clipboard payload's pixels must be in the Lab twin";
const NOT_U16: &str = "a Lab Color clipboard payload must hold 16-bit storage";
const BYTE_ORIGIN: &str = "a Lab Color clipboard payload never carries the byte-origin flag";

/// A payload whole: the inner one, whose profile is the twin.
#[derive(Clone, Debug, PartialEq)]
pub struct Lab {
    pub rgb: Payload,
    pub depth: u32,
}

impl Lab {
    /// `rgb` under `policy`. Refuses pixels not in the twin (by bytes),
    /// storage that is not RGBA16 and the byte-origin flag (module doc).
    pub fn new(rgb: Payload, depth: u32) -> Result<Self, String> {
        if rgb.profile != live::lab_twin_bytes() {
            return Err(NOT_TWIN.into());
        }
        if matches!(rgb.pixels, Pixels::Floats(_)) {
            return Err(NOT_U16.into());
        }
        if rgb.byte_origin {
            return Err(BYTE_ORIGIN.into());
        }
        Ok(Self { rgb, depth })
    }

    /// The RZCB v6 stream (module doc).
    pub fn encode(&self, clip: f32) -> Result<Vec<u8>, String> {
        let mut header = Vec::with_capacity(HEADER);
        header.extend_from_slice(MAGIC);
        header.extend_from_slice(&VERSION_LAB.to_le_bytes());
        header.push(self.depth as u8);
        // The inner stream is the bulk: prefix it in place rather than copy
        // it into a second buffer (Gray's rule).
        let mut out = self.rgb.encode(clip)?;
        out.try_reserve_exact(header.len())
            .map_err(|_| "clipboard payload size overflow")?;
        out.splice(0..0, header);
        Ok(out)
    }

    /// The RZCB v6 reader (module doc): every refusal before the inner
    /// stream's samples are allocated, which `ClipboardPayload::decode`
    /// admits.
    pub fn decode(bytes: &[u8], limit: u64, other: u64, clip: f32) -> Result<Self, String> {
        admit(0, BOOKKEEPING_BYTES, other, limit)?;
        if bytes.len() < HEADER || bytes[..4] != MAGIC[..] {
            return Err("clipboard payload is not an RZCB stream".into());
        }
        let version = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
        if version != VERSION_LAB {
            return Err(format!(
                "clipboard payload version {version} is not a Lab Color payload (Lab Color payloads are version {VERSION_LAB})"
            ));
        }
        let bits = bytes[8];
        let depth = matches!(bits, 8 | 16)
            .then_some(u32::from(bits))
            .ok_or_else(|| format!("clipboard payload Lab depth {bits} is not 8 or 16"))?;
        let inner = &bytes[HEADER..];
        // The inner header in place (`precision_clipboard_codec`'s layout:
        // magic, version, storage, … the profile length word, the profile,
        // the flag byte), so a payload that is not Lab codes refuses before
        // any sample is allocated.
        let mut reader = Reader {
            bytes: inner,
            at: 0,
        };
        let magic = reader.take(4).ok();
        let inner_version = reader.u32().ok();
        if magic != Some(&MAGIC[..]) || inner_version != Some(VERSION_INNER) {
            return Err("a Lab Color clipboard payload must hold one RZCB version 3 stream".into());
        }
        if reader.u32()? != STORAGE_U16 {
            return Err(NOT_U16.into());
        }
        reader.at = FIXED_HEADER - 4;
        let profile_len = reader.u32()? as usize;
        let twin = live::lab_twin_bytes();
        if reader.take(profile_len)? != &twin[..] {
            return Err(NOT_TWIN.into());
        }
        if reader.take(1)?[0] & FLAG_BYTE_ORIGIN != 0 {
            return Err(BYTE_ORIGIN.into());
        }
        let rgb = Payload::decode(inner, limit, other, clip)?;
        Self::new(rgb, depth)
    }
}
