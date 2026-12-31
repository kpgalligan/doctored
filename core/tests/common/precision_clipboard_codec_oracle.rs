//! `core/src/precision_clipboard_codec.rs`'s stream as it was before `blood/precision_clipboard_codec.blood`, over plain samples.

use doctored_core::blood::probe_codecs::{admit, profile as parsed_profile};
use serde_json::Value;

use crate::precision_png_oracle::pixel_count;

const MAX_DRDC_BLOB_LEN: u32 = 16 * 1024 * 1024;
const BOOKKEEPING_BYTES: u64 = 1024 * 1024;
const FLOAT_RANGE_MAX: f32 = 65504.0;

fn reserved_vec<T>(count: usize) -> Result<Vec<T>, String> {
    Ok(Vec::with_capacity(count))
}

/// The samples, as bits where they are floats.
#[derive(Clone, Debug, PartialEq)]
pub enum Pixels {
    Codes(Vec<[u16; 4]>),
    Floats(Vec<[u32; 4]>),
}

impl Pixels {
    fn bytes_per_pixel(&self) -> u64 {
        match self {
            Pixels::Codes(_) => 8,
            Pixels::Floats(_) => 16,
        }
    }
}

/// A payload whole.
#[derive(Clone, Debug, PartialEq)]
pub struct Payload {
    pub size: (u32, u32),
    pub pixels: Pixels,
    pub profile: Vec<u8>,
    pub offset: (i32, i32),
    pub ppi: [f32; 2],
    pub coverage: Option<Vec<u16>>,
    pub byte_origin: bool,
    /// The map's code and its white's bits.
    pub tone_map: Option<(u32, u32)>,
    pub editable: Option<String>,
}

/// `ToneMap::from_code`, `clip` being the white `ToneMap::Clip` answers.
pub fn tone_map(code: u32, white: f32, clip: f32) -> Result<(u32, u32), String> {
    match code {
        0 => Ok((0, clip.to_bits())),
        1 if white.is_finite() && (1.0..=FLOAT_RANGE_MAX).contains(&white) => {
            Ok((1, white.to_bits()))
        }
        1 => Err("invalid native tone map white point".into()),
        _ => Err("unsupported native tone map operator".into()),
    }
}

fn extended_pixel(pixel: [f32; 4]) -> bool {
    pixel[..3].iter().all(|v| v.abs() <= FLOAT_RANGE_MAX) && (0.0..=1.0).contains(&pixel[3])
}

pub const MAGIC: &[u8; 4] = b"RZCB";
/// The version this build writes.
const VERSION: u32 = 3;
/// 12G-2's stream, still read: no editable-length word.
const VERSION_2: u32 = 2;
/// 12G-1's stream, still read.
const VERSION_1: u32 = 1;
const STORAGE_U16: u32 = 1;
const STORAGE_F32: u32 = 2;
/// Magic through the profile length word: ten 4-byte fields.
pub const FIXED_HEADER: usize = 40;
/// The v2 words after the flag byte: tone-map operator and white.
pub const TONE_WORDS: usize = 8;
pub const FLAG_COVERAGE: u8 = 1;
pub const FLAG_BYTE_ORIGIN: u8 = 2;
/// v3: the stream ends with an editable section.
pub const FLAG_EDITABLE: u8 = 4;

/// A little-endian cursor over a borrowed stream; every read is bounded.
pub struct Reader<'a> {
    pub bytes: &'a [u8],
    pub at: usize,
}

impl<'a> Reader<'a> {
    pub fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self
            .at
            .checked_add(n)
            .filter(|&end| end <= self.bytes.len())
            .ok_or("clipboard payload is truncated")?;
        let out = &self.bytes[self.at..end];
        self.at = end;
        Ok(out)
    }
    pub fn word(&mut self) -> Result<[u8; 4], String> {
        let mut out = [0; 4];
        out.copy_from_slice(self.take(4)?);
        Ok(out)
    }
    pub fn u32(&mut self) -> Result<u32, String> {
        self.word().map(u32::from_le_bytes)
    }
    pub fn i32(&mut self) -> Result<i32, String> {
        self.word().map(i32::from_le_bytes)
    }
    pub fn f32(&mut self) -> Result<f32, String> {
        self.word().map(f32::from_le_bytes)
    }
}

/// The editable section's shape (module doc), shared by `decode` and
/// `with_editable` so the two can never admit different sections — and by
/// the CMYK payload's v4 section (`cmyk_clipboard_codec`).
pub fn validate_section(bytes: &[u8]) -> Result<&str, String> {
    if bytes.len() as u64 > u64::from(MAX_DRDC_BLOB_LEN) {
        return Err("clipboard editable section exceeds the size cap".into());
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|_| "clipboard editable section is not UTF-8".to_string())?;
    let value: Value = serde_json::from_str(text)
        .map_err(|e| format!("clipboard editable section is not JSON: {e}"))?;
    let object = value
        .as_object()
        .ok_or("clipboard editable section is not a JSON object")?;
    for (key, value) in object {
        match key.as_str() {
            "type" | "name" if !value.is_string() => {
                return Err(format!(
                    "clipboard editable section `{key}` must be a string"
                ))
            }
            "record" if value.as_str().is_none_or(str::is_empty) => {
                return Err("clipboard editable section `record` must be a non-empty string".into())
            }
            "anchor" => {
                let pair = value.as_array().filter(|a| a.len() == 2);
                let finite = pair
                    .is_some_and(|a| a.iter().all(|v| v.as_f64().is_some_and(|n| n.is_finite())));
                if !finite {
                    return Err(
                        "clipboard editable section `anchor` must be two finite numbers".into(),
                    );
                }
            }
            "type" | "name" | "record" => {}
            other => {
                return Err(format!(
                    "clipboard editable section key `{other}` is not recognized"
                ))
            }
        }
    }
    if !object.contains_key("type") {
        return Err("clipboard editable section has no `type`".into());
    }
    if !object.contains_key("record") {
        return Err("clipboard editable section has no `record`".into());
    }
    Ok(text)
}

pub fn sane_resolution(ppi: [f32; 2]) -> Result<(), String> {
    if ppi.iter().any(|v| !v.is_finite() || *v <= 0.0) {
        return Err("clipboard payload resolution must be finite and positive".into());
    }
    Ok(())
}

pub fn payload_bytes(width: u32, height: u32, bytes_per_pixel: u64, coverage: bool) -> u64 {
    let n = u64::from(width) * u64::from(height);
    n * bytes_per_pixel + if coverage { n * 2 } else { 0 }
}

impl Payload {
    pub fn from_rgba8(
        pixels: &[u8],
        (width, height): (u32, u32),
        icc: &[u8],
        offset: (i32, i32),
        ppi: [f32; 2],
        limit: u64,
        other: u64,
    ) -> Result<Self, String> {
        let count = pixel_count(width, height)?;
        if pixels.len() != count.checked_mul(4).ok_or("RGBA8 sample count overflow")? {
            return Err("clipboard RGBA8 pixels must match width times height times four".into());
        }
        if icc.is_empty() || icc.len() > MAX_DRDC_BLOB_LEN as usize {
            return Err("clipboard RGBA8 input requires a bounded original ICC profile".into());
        }
        sane_resolution(ppi)?;
        let input_bytes = pixels.len() as u64 + icc.len() as u64;
        let payload = payload_bytes(width, height, 8, false);
        // ICC parsers can materialize sampled curves; 64 times the encoded
        // bytes bounds their parsed state (`ffi_precision_input`'s rule).
        let scratch = 4 * BOOKKEEPING_BYTES + 2 * payload + icc.len() as u64 * 64;
        admit(input_bytes, scratch, other, limit)?;
        let parsed = parsed_profile(icc)
            .ok_or("clipboard RGBA8 profile is not a supported RGB ICC profile")?;
        if parsed.bytes().len() != icc.len() || parsed.model().is_none() {
            return Err(
                "clipboard RGBA8 profile must be exact complete RGB matrix/TRC ICC bytes".into(),
            );
        }
        let mut samples = reserved_vec(count)?;
        for pixel in pixels.as_chunks::<4>().0 {
            samples.push(std::array::from_fn(|c| u16::from(pixel[c]) * 257));
        }
        Ok(Self {
            size: (width, height),
            pixels: Pixels::Codes(samples),
            profile: icc.to_vec(),
            offset,
            ppi,
            coverage: None,
            byte_origin: true,
            tone_map: None,
            editable: None,
        })
    }

    /// The RZCB v3 stream; `clip` is the white `ToneMap::Clip` answers.
    pub fn encode(&self, clip: f32) -> Result<Vec<u8>, String> {
        let (w, h) = self.size;
        let profile = &self.profile;
        let own = payload_bytes(w, h, self.pixels.bytes_per_pixel(), self.coverage.is_some())
            + self.editable.as_ref().map_or(0, |s| s.len() as u64);
        let total = (FIXED_HEADER as u64 + profile.len() as u64 + 1 + TONE_WORDS as u64 + 4)
            .checked_add(own)
            .and_then(|n| usize::try_from(n).ok())
            .ok_or("clipboard payload size overflow")?;
        let mut out: Vec<u8> = reserved_vec(total)?;
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&VERSION.to_le_bytes());
        let storage = match self.pixels {
            Pixels::Codes(_) => STORAGE_U16,
            Pixels::Floats(_) => STORAGE_F32,
        };
        out.extend_from_slice(&storage.to_le_bytes());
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
        if self.byte_origin {
            flags |= FLAG_BYTE_ORIGIN;
        }
        let section = self.editable.as_deref().unwrap_or("");
        if !section.is_empty() {
            flags |= FLAG_EDITABLE;
        }
        out.push(flags);
        let map = self.tone_map.unwrap_or((0, clip.to_bits()));
        out.extend_from_slice(&map.0.to_le_bytes());
        out.extend_from_slice(&map.1.to_le_bytes());
        let section_len =
            u32::try_from(section.len()).map_err(|_| "clipboard editable section is too large")?;
        out.extend_from_slice(&section_len.to_le_bytes());
        match &self.pixels {
            Pixels::Codes(p) => {
                p.iter().flatten().for_each(|v| out.extend(v.to_le_bytes()));
            }
            Pixels::Floats(p) => {
                p.iter().flatten().for_each(|v| out.extend(v.to_le_bytes()));
            }
        }
        if let Some(coverage) = &self.coverage {
            for v in coverage.iter() {
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
        out.extend_from_slice(section.as_bytes());
        if out.len() != total {
            return Err("clipboard payload encoding length mismatch".into());
        }
        Ok(out)
    }

    /// The RZCB reader (versions 1, 2 and 3). Refuses every malformed stream
    /// (module doc) and admits the decoded payload before allocating its
    /// samples.
    pub fn decode(bytes: &[u8], limit: u64, other: u64, clip: f32) -> Result<Self, String> {
        admit(0, BOOKKEEPING_BYTES, other, limit)?;
        let mut reader = Reader { bytes, at: 0 };
        if reader.take(4).ok() != Some(&MAGIC[..]) {
            return Err("clipboard payload is not an RZCB stream".into());
        }
        let version = reader.u32()?;
        if ![VERSION_1, VERSION_2, VERSION].contains(&version) {
            return Err(format!(
                "clipboard payload version {version} is not supported (this build reads versions {VERSION_1} to {VERSION})"
            ));
        }
        let storage = match reader.u32()? {
            STORAGE_U16 => 8,
            STORAGE_F32 => 16,
            other => return Err(format!("clipboard payload storage code {other} is unknown")),
        };
        let width = reader.u32()?;
        let height = reader.u32()?;
        if width == 0 || height == 0 {
            return Err("clipboard payload has an empty window".into());
        }
        let count = pixel_count(width, height)?;
        let offset = (reader.i32()?, reader.i32()?);
        let ppi = [reader.f32()?, reader.f32()?];
        sane_resolution(ppi)?;
        let profile_len = reader.u32()? as usize;
        if profile_len == 0 || profile_len > MAX_DRDC_BLOB_LEN as usize {
            return Err("clipboard payload profile length is out of range".into());
        }
        let profile_bytes = reader.take(profile_len)?;
        let flags = reader.take(1)?[0];
        let (has_coverage, byte_origin, tone_map, section_len) = if version == VERSION_1 {
            let has_coverage = match flags {
                0 => false,
                1 => true,
                _ => return Err("clipboard payload coverage flag is invalid".into()),
            };
            let map = (storage == 16).then_some((0, clip.to_bits()));
            (has_coverage, false, map, 0)
        } else {
            let allowed = if version == VERSION {
                FLAG_COVERAGE | FLAG_BYTE_ORIGIN | FLAG_EDITABLE
            } else {
                FLAG_COVERAGE | FLAG_BYTE_ORIGIN
            };
            if flags > allowed {
                return Err(format!("clipboard payload flags {flags} are invalid"));
            }
            let byte_origin = flags & FLAG_BYTE_ORIGIN != 0;
            if byte_origin && storage == 16 {
                return Err(
                    "clipboard payload byte-origin flag is invalid on 32-bit float storage".into(),
                );
            }
            let operator = reader.u32()?;
            let white = reader.f32()?;
            let map = match storage {
                8 if operator != 0 => {
                    return Err(format!(
                    "clipboard payload tone-map operator {operator} is invalid on 16-bit storage"
                ))
                }
                8 => None,
                _ => Some(
                    tone_map(operator, white, clip)
                        .map_err(|e| format!("clipboard payload tone map is refused: {e}"))?,
                ),
            };
            let section_len = if version == VERSION {
                u64::from(reader.u32()?)
            } else {
                0
            };
            if (flags & FLAG_EDITABLE != 0) != (section_len > 0) {
                return Err(format!(
                    "clipboard payload editable flag disagrees with its section length {section_len}"
                ));
            }
            if section_len > u64::from(MAX_DRDC_BLOB_LEN) {
                return Err("clipboard editable section exceeds the size cap".into());
            }
            (flags & FLAG_COVERAGE != 0, byte_origin, map, section_len)
        };
        let samples = payload_bytes(width, height, storage, has_coverage);
        let expected = (reader.at as u64)
            .checked_add(samples)
            .and_then(|n| n.checked_add(section_len))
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
        // The decoded samples and section plus the handle's own re-encoding
        // (Copy's `2·payload_bytes`); the caller's input bytes arrive in
        // `other`.
        admit(2 * (samples + section_len), scratch, other, limit)?;
        let section_at = bytes.len() - section_len as usize;
        let editable = if section_len > 0 {
            Some(validate_section(&bytes[section_at..])?.to_string())
        } else {
            None
        };
        let profile = parsed_profile(profile_bytes)
            .filter(|p| p.bytes().len() == profile_len)
            .ok_or("clipboard payload profile is not a supported RGB ICC profile")?;
        let image = match storage {
            8 => {
                let raw = reader.take(count * 8)?;
                let mut pixels = reserved_vec(count)?;
                for chunk in raw.as_chunks::<8>().0 {
                    let v = |i: usize| u16::from_le_bytes([chunk[2 * i], chunk[2 * i + 1]]);
                    let pixel = [v(0), v(1), v(2), v(3)];
                    if byte_origin && pixel.iter().any(|s| s % 257 != 0) {
                        return Err(
                            "clipboard payload is flagged byte-origin but a sample is not a multiple of 257"
                                .into(),
                        );
                    }
                    pixels.push(pixel);
                }
                Pixels::Codes(pixels)
            }
            _ => {
                let raw = reader.take(count * 16)?;
                let mut pixels = reserved_vec(count)?;
                for chunk in raw.as_chunks::<16>().0 {
                    let v = |i: usize| {
                        f32::from_le_bytes([
                            chunk[4 * i],
                            chunk[4 * i + 1],
                            chunk[4 * i + 2],
                            chunk[4 * i + 3],
                        ])
                    };
                    let pixel = [v(0), v(1), v(2), v(3)];
                    if !extended_pixel(pixel) {
                        return Err(
                            "clipboard payload float sample is non-finite or outside the stored range"
                                .into(),
                        );
                    }
                    pixels.push(pixel.map(f32::to_bits));
                }
                Pixels::Floats(pixels)
            }
        };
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
            pixels: image,
            profile: profile.bytes().to_vec(),
            offset,
            ppi,
            coverage,
            byte_origin,
            tone_map,
            editable,
        })
    }
}
