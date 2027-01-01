//! `core/src/gray_clipboard.rs`' stream, samples and charges as they were before `blood/gray_clipboard.blood`.

use std::cell::RefCell;
use std::collections::HashMap;

use doctored_core::blood::probe_codecs::admit;
use doctored_core::blood::probe_modes as live;

use crate::job_oracle::reserved_vec;
use crate::precision_clipboard_codec_oracle::{Payload, Pixels, MAGIC};

/// The Gray payload's version.
pub const VERSION_GRAY: u32 = 5;
/// The inner stream's version.
const VERSION_INNER: u32 = 3;
/// Magic, version, depth byte and ICC length word.
const HEADER: usize = 13;

const MAX_DRDC_BLOB_LEN: u32 = 16 * 1024 * 1024;
const BOOKKEEPING_BYTES: u64 = 1024 * 1024;
const OVERFLOW: &str = "clipboard size overflow";

/// A payload whole: the inner one, whose profile is the Gray `profile`'s twin.
#[derive(Clone, Debug, PartialEq)]
pub struct Gray {
    pub rgb: Payload,
    pub profile: Vec<u8>,
    pub depth: u32,
}

impl Gray {
    /// `rgb` under `policy`. Refuses pixels not in the policy's twin (by
    /// bytes) and storage that disagrees with the depth (f32 ⇔ 32).
    pub fn new(rgb: Payload, profile: Vec<u8>, depth: u32) -> Result<Self, String> {
        if rgb.profile != gray_twin(&profile, depth)? {
            return Err(
                "a Grayscale clipboard payload's pixels must be in its Gray profile's twin".into(),
            );
        }
        if matches!(rgb.pixels, Pixels::Floats(_)) != (depth == 32) {
            return Err("a Grayscale clipboard payload's storage does not match its depth".into());
        }
        Ok(Self {
            rgb,
            profile,
            depth,
        })
    }

    /// The RZCB v5 stream (module doc).
    pub fn encode(&self, clip: f32) -> Result<Vec<u8>, String> {
        let icc = &self.profile;
        let icc_len = u32::try_from(icc.len()).map_err(|_| "clipboard profile is too large")?;
        let mut header: Vec<u8> = reserved_vec(HEADER + icc.len())?;
        header.extend_from_slice(MAGIC);
        header.extend_from_slice(&VERSION_GRAY.to_le_bytes());
        header.push(self.depth as u8);
        header.extend_from_slice(&icc_len.to_le_bytes());
        header.extend_from_slice(icc);
        // The inner stream is the bulk: prefix it in place rather than copy
        // it into a second buffer.
        let mut out = self.rgb.encode(clip)?;
        out.try_reserve_exact(header.len())
            .map_err(|_| "clipboard payload size overflow")?;
        out.splice(0..0, header);
        Ok(out)
    }

    /// The RZCB v5 reader (module doc): every refusal before the inner
    /// stream's samples are allocated, which `ClipboardPayload::decode`
    /// admits.
    pub fn decode(bytes: &[u8], limit: u64, other: u64, clip: f32) -> Result<Self, String> {
        admit(0, BOOKKEEPING_BYTES, other, limit)?;
        if bytes.len() < HEADER || bytes[..4] != MAGIC[..] {
            return Err("clipboard payload is not an RZCB stream".into());
        }
        let word = |at: usize| {
            u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
        };
        let version = word(4);
        if version != VERSION_GRAY {
            return Err(format!(
                "clipboard payload version {version} is not a Grayscale payload (Grayscale payloads are version {VERSION_GRAY})"
            ));
        }
        let bits = bytes[8];
        let depth = matches!(bits, 8 | 16 | 32)
            .then_some(u32::from(bits))
            .ok_or_else(|| format!("clipboard payload Gray depth {bits} is not 8, 16 or 32"))?;
        let icc_len = word(9) as usize;
        if icc_len == 0 || icc_len > MAX_DRDC_BLOB_LEN as usize {
            return Err("clipboard payload Gray profile length is out of range".into());
        }
        let inner_at = HEADER
            .checked_add(icc_len)
            .filter(|end| *end <= bytes.len())
            .ok_or("clipboard payload is shorter than its Gray profile")?;
        // ICC parsers can materialize sampled curves; 64 times the encoded
        // bytes bounds their parsed state (`ffi_precision_input`'s rule).
        admit(0, BOOKKEEPING_BYTES + icc_len as u64 * 64, other, limit)?;
        let profile = bytes[HEADER..inner_at].to_vec();
        gray_twin(&profile, depth)?;
        let inner = &bytes[inner_at..];
        let inner_version = (inner.len() >= 8 && inner[..4] == MAGIC[..])
            .then(|| u32::from_le_bytes([inner[4], inner[5], inner[6], inner[7]]));
        if inner_version != Some(VERSION_INNER) {
            return Err("a Grayscale clipboard payload must hold one RZCB version 3 stream".into());
        }
        let rgb = Payload::decode(inner, limit, other, clip)?;
        Self::new(rgb, profile, depth)
    }
}

/// The one-channel TIFF's 8-bit samples, as `gray_tiff` made them.
pub fn samples8(run: &[[u16; 4]]) -> (bool, Vec<u8>) {
    let alpha = run.iter().any(|p| p[3] < u16::MAX);
    let byte = |v: u16| ((u32::from(v) + 128) / 257) as u8;
    let mut samples: Vec<u8> = Vec::new();
    for pixel in run {
        samples.push(byte(pixel[0]));
        if alpha {
            samples.push(byte(pixel[3]));
        }
    }
    (alpha, samples)
}

/// A gray TIFF's samples as pixels, as `from_gray_tiff` made them.
pub fn pixels(samples: &[u16], channels: usize) -> Vec<[u16; 4]> {
    let mut pixels: Vec<[u16; 4]> = Vec::new();
    for sample in samples.chunks_exact(channels) {
        let gray = sample[0];
        let alpha = if channels == 2 { sample[1] } else { u16::MAX };
        pixels.push([gray, gray, gray, alpha]);
    }
    pixels
}

/// `conversion_scratch`, `gray_tiff` and `converted_to_gray`: samples of `per` bytes, a pipeline's tables and bookkeeping.
pub fn conversion(held: u64, per: u64, tables: u64) -> Result<u64, String> {
    held.checked_mul(per)
        .and_then(|n| n.checked_add(tables))
        .and_then(|n| n.checked_add(BOOKKEEPING_BYTES))
        .ok_or_else(|| OVERFLOW.to_string())
}

/// A converted paste's insertion, `margin` a canvas pixel.
pub fn insertion(pixels: u64, margin: u64) -> Result<u64, String> {
    pixels
        .checked_mul(margin)
        .and_then(|n| n.checked_add(4 * BOOKKEEPING_BYTES))
        .ok_or_else(|| OVERFLOW.to_string())
}

/// What is held while it runs.
pub fn holding(other: u64, held: u64, times: u64) -> Result<u64, String> {
    held.checked_mul(times)
        .and_then(|n| n.checked_add(other))
        .ok_or_else(|| OVERFLOW.to_string())
}

/// The twin of a Gray profile: its reader's answer, kept, since the tests ask it of the same few.
fn gray_twin(profile: &[u8], bits: u32) -> Result<Vec<u8>, String> {
    type Kept = HashMap<(Vec<u8>, u32), Result<Vec<u8>, String>>;
    thread_local!(static KEPT: RefCell<Kept> = RefCell::default());
    KEPT.with_borrow_mut(|kept| {
        kept.entry((profile.to_vec(), bits))
            .or_insert_with(|| live::gray_twin(profile, bits))
            .clone()
    })
}
