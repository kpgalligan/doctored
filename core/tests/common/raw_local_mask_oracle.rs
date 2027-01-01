//! The Rust `raw_local_mask` and `raw_local_remap`'s own loops as they were before `blood/raw_local_mask.blood` replaced them.

use crate::job_oracle::JobContext;

pub const MAX_RAW_LOCAL_PIXELS: u64 = 64_000_000;
pub const RAW_LOCAL_HEADER: usize = 16;
fn pixel_count(width: u32, height: u32) -> Result<usize, String> {
    let count = u64::from(width) * u64::from(height);
    if count == 0 || count > 100_000_000 {
        return Err("precision prototype dimensions exceed the supported pixel limit".into());
    }
    Ok(count as usize)
}

pub fn dimensions(width: u32, height: u32) -> Result<usize, String> {
    let n = pixel_count(width, height)?;
    if n as u64 > MAX_RAW_LOCAL_PIXELS {
        return Err("local mask exceeds the 64 megapixel limit".into());
    }
    Ok(n)
}

/// Validate borrowed records before any native image or mask allocation.
pub fn header_dimensions(bytes: &[u8]) -> Result<(u32, u32), String> {
    if bytes.len() < RAW_LOCAL_HEADER || &bytes[..4] != b"RZLM" {
        return Err("local mask requires a complete RZLM header".into());
    }
    let word = |at| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    if word(4) != 1 {
        return Err("unsupported local mask payload version".into());
    }
    let (w, h) = (word(8), word(12));
    dimensions(w, h)?;
    Ok((w, h))
}
pub fn validate_blob(bytes: &[u8]) -> Result<(u32, u32), String> {
    let (w, h) = header_dimensions(bytes)?;
    let n = dimensions(w, h)?;
    if bytes.len() != RAW_LOCAL_HEADER + n * 2 {
        return Err("local mask sample length differs from its dimensions".into());
    }
    Ok((w, h))
}

/// Native containers preserve unknown binary versions as opaque resources.
/// Only a known version grants permission to interpret coverage samples.
pub fn validate_stored_blob(bytes: &[u8]) -> Result<Option<(u32, u32)>, String> {
    if bytes.len() < RAW_LOCAL_HEADER || &bytes[..4] != b"RZLM" {
        return Err("local mask requires a complete RZLM header".into());
    }
    let version = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
    if version != 1 {
        return Ok(None);
    }
    validate_blob(bytes).map(Some)
}

/// The blob of no coverage.
pub fn empty_bytes(width: u32, height: u32) -> Result<Vec<u8>, String> {
    let n = dimensions(width, height)?;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"RZLM");
    for word in [1, width, height] {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    bytes.resize(RAW_LOCAL_HEADER + n * 2, 0);
    Ok(bytes)
}

/// Byte coverage's blob (`from_coverage`'s loop), or `None` of none; each run of samples is one check of `job`'s.
pub fn from_coverage(
    samples: &[u8],
    width: u32,
    height: u32,
    job: JobContext<'_>,
) -> Result<Option<Vec<u8>>, String> {
    let mut bytes = empty_bytes(width, height)?;
    let mut covered = false;
    for (input, output) in samples
        .chunks(65536)
        .zip(bytes[RAW_LOCAL_HEADER..].chunks_mut(2 * 65536))
    {
        job.check()?;
        for (sample, stored) in input.iter().zip(output.as_chunks_mut::<2>().0) {
            covered |= *sample != 0;
            stored.copy_from_slice(&(u16::from(*sample) * 257).to_le_bytes());
        }
    }
    Ok(covered.then_some(bytes))
}

/// An exact map's copy (`remap`'s loop) of a blob of `source`.
pub fn remap_exact(
    blob: &[u8],
    map: [i64; 6],
    source: (u32, u32),
    (dw, dh): (u32, u32),
    job: JobContext<'_>,
) -> Result<Vec<u8>, String> {
    let exact = |x: u32, y: u32| {
        let (m, x, y) = (map, i64::from(x), i64::from(y));
        (
            m[0] * x + m[2] * y + m[4] + (m[0] + m[2] - 1) / 2,
            m[1] * x + m[3] * y + m[5] + (m[1] + m[3] - 1) / 2,
        )
    };
    let at = |index: usize| {
        let at = RAW_LOCAL_HEADER + index * 2;
        u16::from_le_bytes([blob[at], blob[at + 1]])
    };
    let mut bytes = empty_bytes(dw, dh)?;
    for y in 0..dh {
        job.check()?;
        for x in 0..dw {
            job.every(x as usize)?;
            let (sx, sy) = exact(x, y);
            let value =
                if sx >= 0 && sy >= 0 && sx < i64::from(source.0) && sy < i64::from(source.1) {
                    at(sy as usize * source.0 as usize + sx as usize)
                } else {
                    0
                };
            let i = y as usize * dw as usize + x as usize;
            bytes[RAW_LOCAL_HEADER + i * 2..RAW_LOCAL_HEADER + i * 2 + 2]
                .copy_from_slice(&value.to_le_bytes());
        }
        job.report(f64::from(y + 1) / f64::from(dh), 6)?;
    }
    Ok(bytes)
}
