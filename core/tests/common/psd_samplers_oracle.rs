//! `core/src/psd_samplers.rs` as it was before Blood took it (`blood/psd_samplers.blood`): the parity tests' oracle.

use doctored_core::doc_sampler::{ColorSampler, MAX_COLOR_SAMPLERS};

/// What one 1073 body imports as: the samplers kept, and the sentences the
/// import report carries.
#[derive(Debug, PartialEq)]
pub struct SamplerImport {
    pub kept: Vec<ColorSampler>,
    pub losses: Vec<String>,
    pub observations: Vec<String>,
}

impl SamplerImport {
    fn skipped(reason: String) -> Self {
        Self {
            kept: Vec::new(),
            losses: vec![reason],
            observations: Vec::new(),
        }
    }
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([b[at], b[at + 1]])
}
fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// Decodes a 1073 body for a `width × height` canvas. Never fails; see the
/// module doc for every sentence it can add.
pub fn decode(body: &[u8], width: u32, height: u32) -> SamplerImport {
    if body.len() < 8 {
        return SamplerImport::skipped(
            "Photoshop's color sampler resource is truncated; its color samplers are not imported."
                .into(),
        );
    }
    let version = u32_at(body, 0);
    let count = u32_at(body, 4) as u64;
    let rest = (body.len() - 8) as u64;
    // (record size, offset of the vertical position inside the record).
    let layout = match version {
        1 => Some((10u64, 0usize)),
        2 => Some((12, 0)),
        3 if count.checked_mul(14) == Some(rest) => Some((14, 2)),
        3 if count.checked_mul(16) == Some(rest) => Some((16, 4)),
        3 => None,
        _ => {
            return SamplerImport::skipped(format!(
                "Photoshop's color sampler resource has version {version}, which Doctored does not read; its color samplers are not imported."
            ))
        }
    };
    let Some((size, at)) = layout.filter(|(size, _)| count.checked_mul(*size) == Some(rest)) else {
        return SamplerImport::skipped(
            "Photoshop's color sampler resource has a length that matches none of its record layouts; its color samplers are not imported."
                .into(),
        );
    };
    let mut kept = Vec::new();
    let mut outside = 0usize;
    let mut beyond = 0usize;
    let mut modes = Vec::new();
    for index in 0..count as usize {
        let record = &body[8 + index * size as usize..8 + (index + 1) * size as usize];
        let (vertical, horizontal, space) = if version == 1 {
            // 1/32 pixel, measured (module doc).
            (
                f64::from(u32_at(record, 0) as i32) / 32.0,
                f64::from(u32_at(record, 4) as i32) / 32.0,
                u16_at(record, 8) as i16,
            )
        } else {
            (
                f64::from(f32::from_bits(u32_at(record, at))),
                f64::from(f32::from_bits(u32_at(record, at + 4))),
                u16_at(record, at + 8) as i16,
            )
        };
        let (x, y) = (horizontal.floor(), vertical.floor());
        let inside = x.is_finite()
            && y.is_finite()
            && (0.0..f64::from(width)).contains(&x)
            && (0.0..f64::from(height)).contains(&y);
        if !inside {
            outside += 1;
            continue;
        }
        if kept.len() == MAX_COLOR_SAMPLERS {
            beyond += 1;
            continue;
        }
        if space != -1 && space != 0 {
            modes.push((kept.len() + 1, space));
        }
        kept.push(ColorSampler {
            x: x as u32,
            y: y as u32,
            sample_size: 1,
        });
    }
    let mut losses = Vec::new();
    let mut observations = Vec::new();
    match outside {
        0 => {}
        1 => losses.push(
            "1 Photoshop color sampler lies outside the canvas (or has no finite position) and is not imported."
                .into(),
        ),
        n => losses.push(format!(
            "{n} Photoshop color samplers lie outside the canvas (or have no finite position) and are not imported."
        )),
    }
    if beyond > 0 {
        losses.push(format!(
            "This file has {} color samplers on the canvas; Doctored keeps the first {MAX_COLOR_SAMPLERS} and drops the other {beyond}.",
            MAX_COLOR_SAMPLERS + beyond
        ));
    }
    for (label, space) in modes {
        observations.push(format!(
            "Color sampler #{label} reads in Photoshop color mode {space}; Doctored keeps the sampler but not that readout mode — every sampler reads in the Info panel's one readout mode."
        ));
    }
    if !kept.is_empty() {
        observations.push(format!(
            "{} color sampler{} imported at a point (1 × 1) sample size; Photoshop stores no per-sampler sample size.",
            kept.len(),
            if kept.len() == 1 { " is" } else { "s are" }
        ));
    }
    SamplerImport {
        kept,
        losses,
        observations,
    }
}

/// The 1073 body for `s`, or an empty Vec when there is nothing to write:
/// version 2, each record f32 vertical, f32 horizontal (the pixel index),
/// colour space −1 and depth 8 — Photoshop's own values for a default
/// sampler (module doc).
pub fn encode(s: &[ColorSampler]) -> Vec<u8> {
    if s.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(8 + 12 * s.len());
    out.extend_from_slice(&2u32.to_be_bytes());
    out.extend_from_slice(&(s.len() as u32).to_be_bytes());
    for sampler in s {
        out.extend_from_slice(&(sampler.y as f32).to_be_bytes());
        out.extend_from_slice(&(sampler.x as f32).to_be_bytes());
        out.extend_from_slice(&(-1i16).to_be_bytes());
        out.extend_from_slice(&8i16.to_be_bytes());
    }
    out
}
