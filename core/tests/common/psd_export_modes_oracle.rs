//! The samples and the forms `core/src/psd_export16.rs` and `core/src/psd_export_{cmyk,float,gray,gray32,lab}.rs` made themselves before
//! Blood took them (`blood/psd_export_{planes,gray}.blood`): the parity tests' oracle.

use doctored_core::blood::probe_psd_export::Record;
use doctored_core::precision_image::{PrecisionImage, PrecisionRun};

use crate::cmyk_composite_oracle::{codes, on_paper};
use crate::lab_encode_oracle::{matte_white, psd_sample, tiff_samples16, tiff_samples8};
use crate::psd_export_encode_oracle::{
    encode_plane, matte, matte16, photoshop_folder_lsct, raw_plane,
};

/// The record walk's per-depth sample writer: one u16 code as the file
/// stores it, at 8 bits `round(v / 257)`.
#[derive(Clone, Copy)]
pub struct Depth {
    pub eight: bool,
}

impl Depth {
    pub fn bytes(self) -> u32 {
        if self.eight {
            1
        } else {
            2
        }
    }

    pub fn push(self, out: &mut Vec<u8>, value: u16) {
        if self.eight {
            out.push(((u32::from(value) + 128) / 257) as u8);
        } else {
            out.extend_from_slice(&value.to_be_bytes());
        }
    }

    /// `max − v` at the file's depth: an ink as PSD stores it.
    pub fn push_inverted(self, out: &mut Vec<u8>, value: u16) {
        if self.eight {
            out.push(255 - ((u32::from(value) + 128) / 257) as u8);
        } else {
            out.extend_from_slice(&(65535 - value).to_be_bytes());
        }
    }
}

/// An RGBA16 image's samples in plane order, read from its runs; `None` for
/// f32 storage.
pub fn samples16(image: &PrecisionImage) -> Option<impl Iterator<Item = &[u16; 4]> + '_> {
    image.runs_rgba16().map(Iterator::flatten)
}

/// An RGBA16 image's alpha, red, green and blue channels as [`plane16`]
/// encodes them, ids -1, 0, 1, 2 in that order, from ONE walk of its
/// samples; `None` for f32 storage.
pub fn channels16(image: &PrecisionImage, large: bool) -> Option<Vec<(i16, Vec<u8>)>> {
    let (width, height) = image.dimensions();
    let count = width as usize * height as usize * 2;
    let mut planes: [Vec<u8>; 4] = std::array::from_fn(|_| Vec::with_capacity(count));
    samples16(image)?.for_each(|pixel| {
        let [a, r, g, b] = &mut planes;
        a.extend_from_slice(&pixel[3].to_be_bytes());
        r.extend_from_slice(&pixel[0].to_be_bytes());
        g.extend_from_slice(&pixel[1].to_be_bytes());
        b.extend_from_slice(&pixel[2].to_be_bytes());
    });
    Some(
        [-1i16, 0, 1, 2]
            .into_iter()
            .zip(planes)
            .map(|(id, bytes)| (id, encode_plane(&bytes, width * 2, height, large)))
            .collect(),
    )
}

/// One 16-bit plane as PSD stores it: big-endian samples, PackBits rows of
/// `width * 2` BYTES.
pub fn plane16(
    samples: impl Iterator<Item = u16>,
    width: u32,
    height: u32,
    large: bool,
) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(width as usize * height as usize * 2);
    for sample in samples {
        bytes.extend_from_slice(&sample.to_be_bytes());
    }
    encode_plane(&bytes, width * 2, height, large)
}

/// A CMYK raster's alpha and its four inks inverted, as the record walk pushed them.
pub fn ink_planes(samples: &[[u16; 5]], depth: Depth) -> [Vec<u8>; 5] {
    let count = samples.len() * depth.bytes() as usize;
    let mut planes: [Vec<u8>; 5] = std::array::from_fn(|_| Vec::with_capacity(count));
    for sample in samples {
        depth.push(&mut planes[0], sample[4]);
        for c in 0..4 {
            depth.push_inverted(&mut planes[c + 1], sample[c]);
        }
    }
    planes
}

/// A composited CMYK row's planes, or a layered TIFF's strip of it.
pub fn ink_composite(acc: &[[f32; 5]], depth: Depth, tiff: bool) -> Vec<Vec<u8>> {
    let mut planes = vec![Vec::new(); if tiff { 1 } else { 5 }];
    for ink in acc {
        if tiff {
            for v in codes(*ink) {
                depth.push(&mut planes[0], v);
            }
            continue;
        }
        let paper = on_paper(*ink);
        let flat = codes([paper[0], paper[1], paper[2], paper[3], ink[4]]);
        for c in 0..4 {
            depth.push_inverted(&mut planes[c], flat[c]);
        }
        depth.push(&mut planes[4], flat[4]);
    }
    planes
}

/// An RGBA16 image's alpha and gray (its R) channels at `depth`, ids `-1`
/// and `0` in that order, from ONE walk of its samples; `None` for f32
/// storage.
pub fn channels_gray(
    image: &PrecisionImage,
    depth: Depth,
    large: bool,
) -> Option<Vec<(i16, Vec<u8>)>> {
    let (width, height) = image.dimensions();
    let count = width as usize * height as usize * depth.bytes() as usize;
    let mut planes: [Vec<u8>; 2] = std::array::from_fn(|_| Vec::with_capacity(count));
    for pixel in image.runs_rgba16()?.flatten() {
        let [a, gray] = &mut planes;
        depth.push(a, pixel[3]);
        depth.push(gray, pixel[0]);
    }
    Some(
        [-1i16, 0]
            .into_iter()
            .zip(planes)
            .map(|(id, bytes)| {
                (
                    id,
                    encode_plane(&bytes, width * depth.bytes(), height, large),
                )
            })
            .collect(),
    )
}

/// A Gray document's ONE composite plane (M1): its gray, white-matted, at
/// the file's `depth`. At 8 bits each code is reduced first (`round(v /
/// 257)`, `Depth::push`'s rule) and matted in bytes (`matte`); at 16 bits
/// `matte16`, big-endian. The alpha is not written: Photoshop's own gray
/// files carry no merged-alpha plane.
pub fn composite_plane_gray(
    composite: &PrecisionImage,
    width: u32,
    height: u32,
    depth: Depth,
) -> Result<Vec<u8>, String> {
    if composite.dimensions() != (width, height) {
        return Err("PSD composite preview does not match the canvas".into());
    }
    let runs = composite
        .runs_rgba16()
        .ok_or("a Grayscale PSD export requires an RGBA16 UNORM projection")?;
    let mut plane = Vec::with_capacity(width as usize * height as usize * depth.bytes() as usize);
    for pixel in runs.flatten() {
        if depth.eight {
            let byte = |v: u16| ((u32::from(v) + 128) / 257) as u8;
            plane.push(matte(byte(pixel[0]), byte(pixel[3])));
        } else {
            plane.extend_from_slice(&matte16(pixel[0], pixel[3]).to_be_bytes());
        }
    }
    Ok(plane)
}

/// The default blending-range slot (`0000ffff0000ffff`): the full ramp for
/// this layer and the underlying one.
const RANGE_DEFAULT: [u8; 8] = [0, 0, 0xff, 0xff, 0, 0, 0xff, 0xff];

/// A `levl` record that changes nothing: input 0–255, output 0–255, gamma
/// 1.00 (`100`).
const LEVELS_IDENTITY: [u8; 10] = [0, 0, 0, 0xff, 0, 0, 0, 0xff, 0, 100];

/// The record walk's output in Photoshop's own Grayscale form (module doc,
/// M3, M4 and M5), applied after `psd_export16::records`.
pub fn photoshop_form(records: &mut [Record]) {
    for record in records.iter_mut() {
        // M3: a pixel-less adjustment record sets bit 4 (pixel data
        // irrelevant to the appearance), 0x18 as Photoshop writes it.
        if record.adjustment.is_some() {
            record.flags |= 0x10;
        }
        // M4: an open or closed folder's `lsct` is 16 bytes, the sub-type
        // (0, normal) after the blend key; the block moves to the head of
        // `blocks`, the same byte position `divider` gave it.
        photoshop_folder_lsct(record);
        // M5: Blend If's Gray range in slot 1, every other slot the default.
        if record.ranges.len() == 40 {
            let gray: [u8; 8] = record.ranges[..8].try_into().unwrap_or(RANGE_DEFAULT);
            let mut ranges = Vec::with_capacity(40);
            for slot in 0..5 {
                ranges.extend_from_slice(if slot == 1 { &gray } else { &RANGE_DEFAULT });
            }
            record.ranges = ranges;
        }
        // M5: Levels on the Gray channel record. With no channel stage the
        // master moves to record 1 and record 0 is the identity; with one,
        // record 0 stays the master and record 1 is the channel's. Records
        // 2–28 (no Green or Blue in a gray file) are the identity.
        if let Some((key, body)) = record.adjustment.as_mut() {
            if key == b"levl" && body.len() >= 2 + 29 * 10 {
                let at = |i: usize| 2 + 10 * i;
                let master: [u8; 10] = body[at(0)..at(1)].try_into().unwrap_or(LEVELS_IDENTITY);
                let channel: [u8; 10] = body[at(1)..at(2)].try_into().unwrap_or(LEVELS_IDENTITY);
                let (zero, one) = if channel == LEVELS_IDENTITY {
                    (LEVELS_IDENTITY, master)
                } else {
                    (master, channel)
                };
                body[at(0)..at(1)].copy_from_slice(&zero);
                body[at(1)..at(2)].copy_from_slice(&one);
                for i in 2..29 {
                    body[at(i)..at(i + 1)].copy_from_slice(&LEVELS_IDENTITY);
                }
            }
        }
    }
}

/// An RGBA32 float image's alpha and gray (its R) channels as Raw planes of
/// big-endian f32, ids `-1` and `0`, from ONE walk of its samples; `None` for
/// u16 storage.
pub fn channels_gray32(image: &PrecisionImage) -> Option<Vec<(i16, Vec<u8>)>> {
    let (width, height) = image.dimensions();
    let count = width as usize * height as usize * 4;
    let mut planes: [Vec<u8>; 2] = std::array::from_fn(|_| Vec::with_capacity(count));
    image.runs_rgba32()?.flatten().for_each(|pixel| {
        let [a, gray] = &mut planes;
        a.extend_from_slice(&pixel[3].to_be_bytes());
        gray.extend_from_slice(&pixel[0].to_be_bytes());
    });
    Some(
        [-1i16, 0]
            .into_iter()
            .zip(planes)
            .map(|(id, bytes)| (id, raw_plane(&bytes)))
            .collect(),
    )
}

/// The ONE composite plane of a 32-bit Gray canvas appended to `out`,
/// row-major big-endian f32: the gray (R) matted over white, `c·a + (1 − a)`
/// formed in f64 and rounded once to f32 (module doc). Exact at alpha 1 (the
/// gray itself) and 0 (1.0).
pub fn append_composite_gray32(
    composite: &PrecisionImage,
    width: u32,
    height: u32,
    out: &mut Vec<u8>,
) -> Result<(), String> {
    if composite.dimensions() != (width, height) {
        return Err("PSD composite preview does not match the canvas".into());
    }
    let runs = composite
        .runs_rgba32()
        .ok_or("32-bit PSD export requires an RGBA32 float projection")?;
    for pixel in runs.flatten() {
        let (c, a) = (f64::from(pixel[0]), f64::from(pixel[3]));
        out.extend_from_slice(&((c * a + (1.0 - a)) as f32).to_be_bytes());
    }
    Ok(())
}

/// An RGBA32 float image's alpha, red, green and blue channels as Raw planes
/// of big-endian f32, ids -1, 0, 1, 2; `None` for u16 storage.
pub fn channels32(image: &PrecisionImage) -> Option<Vec<(i16, Vec<u8>)>> {
    let (width, height) = image.dimensions();
    let count = width as usize * height as usize * 4;
    let mut planes: [Vec<u8>; 4] = std::array::from_fn(|_| Vec::with_capacity(count));
    image.runs_rgba32()?.flatten().for_each(|pixel| {
        let [a, r, g, b] = &mut planes;
        a.extend_from_slice(&pixel[3].to_be_bytes());
        r.extend_from_slice(&pixel[0].to_be_bytes());
        g.extend_from_slice(&pixel[1].to_be_bytes());
        b.extend_from_slice(&pixel[2].to_be_bytes());
    });
    Some(
        [-1i16, 0, 1, 2]
            .into_iter()
            .zip(planes)
            .map(|(id, bytes)| (id, raw_plane(&bytes)))
            .collect(),
    )
}

/// A u16 coverage plane as a Raw plane of big-endian f32 `v / 65535`. The
/// quotient is formed in f64 and rounded once to f32, so the reader's
/// `round(v · 65535)` returns every code exactly.
pub fn mask_plane32(samples: impl Iterator<Item = u16>) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(samples.size_hint().0 * 4);
    for sample in samples {
        bytes.extend_from_slice(&((f64::from(sample) / 65535.0) as f32).to_be_bytes());
    }
    raw_plane(&bytes)
}

/// The four composite planes of a float canvas appended to `out`, row-major
/// big-endian f32 in R, G, B, A order: each colour sample matted over white,
/// `c·a + (1 − a)`, alpha straight (module doc). Exact at alpha 1 (the colour
/// itself) and 0 (1.0). Written straight into the file's buffer
/// (`psd_export_encode::write_psd32`), one plane per walk of the runs.
pub fn append_composite32(
    composite: &PrecisionImage,
    width: u32,
    height: u32,
    out: &mut Vec<u8>,
) -> Result<(), String> {
    if composite.dimensions() != (width, height) {
        return Err("PSD composite preview does not match the canvas".into());
    }
    let matte = |c: f32, a: f32| (f64::from(c) * f64::from(a) + (1.0 - f64::from(a))) as f32;
    for component in 0..4 {
        let runs = composite
            .runs_rgba32()
            .ok_or("32-bit PSD export requires an RGBA32 float projection")?;
        for pixel in runs.flatten() {
            let value = if component == 3 {
                pixel[3]
            } else {
                matte(pixel[component], pixel[3])
            };
            out.extend_from_slice(&value.to_be_bytes());
        }
    }
    Ok(())
}

/// A 32-bit layered TIFF's flat strip appended to `out`: the projection's
/// straight RGBA, interleaved, row 0 first, each sample a big-endian f32 as
/// stored (module doc), no matte.
pub fn append_flat32(
    projection: &PrecisionImage,
    width: u32,
    height: u32,
    out: &mut Vec<u8>,
) -> Result<(), String> {
    if projection.dimensions() != (width, height) {
        return Err("layered TIFF flat image does not match the canvas".into());
    }
    let runs = projection
        .runs_rgba32()
        .ok_or("32-bit PSD export requires an RGBA32 float projection")?;
    for pixel in runs.flatten() {
        for sample in pixel {
            out.extend_from_slice(&sample.to_be_bytes());
        }
    }
    Ok(())
}

/// The colour planes of a Lab file.
const LAB_PLANES: usize = 3;
/// The ONE refusal sentence of a projection this export cannot read.
const PROJECTION: &str = "a Lab Color PSD export requires an RGBA16 UNORM projection";

/// One sample at the file's depth: a byte at 8 bits (already
/// `psd_sample`'s byte), else big-endian.
fn push_sample(depth: Depth, out: &mut Vec<u8>, sample: u16) {
    if depth.eight {
        out.push(sample as u8);
    } else {
        out.extend_from_slice(&sample.to_be_bytes());
    }
}

/// The file's bits per sample.
fn bits(depth: Depth) -> u16 {
    (depth.bytes() * 8) as u16
}

/// An RGBA16 Lab image's alpha, L, a and b channels at `depth`, ids `-1`,
/// `0`, `1`, `2` in that order, from ONE walk of its samples: alpha at the
/// depth (`Depth::push`), each code through `lab_encode::psd_sample`.
/// `None` for f32 storage.
pub fn channels_lab(
    image: &PrecisionImage,
    depth: Depth,
    large: bool,
) -> Option<Vec<(i16, Vec<u8>)>> {
    let (width, height) = image.dimensions();
    let count = width as usize * height as usize * depth.bytes() as usize;
    let mut planes: [Vec<u8>; 4] = std::array::from_fn(|_| Vec::with_capacity(count));
    let bits = bits(depth);
    for pixel in image.runs_rgba16()?.flatten() {
        let [alpha, colour @ ..] = &mut planes;
        depth.push(alpha, pixel[3]);
        for (channel, plane) in colour.iter_mut().enumerate() {
            push_sample(depth, plane, psd_sample(bits, channel, pixel[channel]));
        }
    }
    Some(
        [-1i16, 0, 1, 2]
            .into_iter()
            .zip(planes)
            .map(|(id, bytes)| {
                (
                    id,
                    encode_plane(&bytes, width * depth.bytes(), height, large),
                )
            })
            .collect(),
    )
}

/// A Lab document's THREE composite planes (L1): L, a and b matted over Lab
/// white (`lab_encode::matte_white`), then stored as
/// `lab_encode::psd_sample` at the file's `depth`, in ONE walk of the
/// composite's runs, each pixel matted as it is read (no matted copy of the
/// canvas). The alpha is not written: Photoshop's own Lab files carry no
/// merged-alpha plane.
pub fn composite_planes_lab(
    composite: &PrecisionImage,
    width: u32,
    height: u32,
    depth: Depth,
) -> Result<Vec<Vec<u8>>, String> {
    if composite.dimensions() != (width, height) {
        return Err("PSD composite preview does not match the canvas".into());
    }
    let bits = bits(depth);
    let count = width as usize * height as usize * depth.bytes() as usize;
    let mut planes: Vec<Vec<u8>> = (0..LAB_PLANES).map(|_| Vec::with_capacity(count)).collect();
    for pixel in composite.runs_rgba16().ok_or(PROJECTION)?.flatten() {
        for (channel, plane) in planes.iter_mut().enumerate() {
            let code = matte_white(channel, pixel[channel], pixel[3]);
            push_sample(depth, plane, psd_sample(bits, channel, code));
        }
    }
    Ok(planes)
}

/// The pixels a Lab strip row is matted in at a time: the row's scratch (the
/// matted chunk at 8 B a pixel, and at 16 bits its 6 B of samples) is at
/// most 57,344 bytes whatever the canvas width, inside the plan's
/// `BOOKKEEPING_BYTES`. A contiguous plane answers ONE run for a whole row
/// (`PrecisionImage::row_segments`), so the chunking is over each run.
const STRIP_CHUNK_PIXELS: usize = 4096;

/// Appends row `y` of a Lab document's layered-TIFF strip (L4) to `out`: the
/// composite matted over Lab white as three CIELab samples a pixel
/// (`lab_encode::tiff_samples8` / `tiff_samples16`, alpha dropped),
/// big-endian at 16 bits — a `tiff_layers_write::AppendRow` body.
/// `tiff_layers_write::append_strip` hands it one Vec it clears and reuses,
/// so an empty one is reserved at exactly the row's `3 · width · sample`
/// bytes, the figure `lab_save_plan` charges, and keeps that capacity; the
/// matting runs in chunks of [`STRIP_CHUNK_PIXELS`], so nothing else here
/// grows with the width. `Err` with the projection sentence for a run that
/// is not RGBA16.
pub fn strip_row_lab(
    composite: &PrecisionImage,
    width: u32,
    depth: Depth,
    y: u32,
    out: &mut Vec<u8>,
) -> Result<(), String> {
    if out.is_empty() {
        out.reserve_exact(width as usize * LAB_PLANES * depth.bytes() as usize);
    }
    let mut pixels: Vec<[u16; 4]> = Vec::with_capacity(STRIP_CHUNK_PIXELS);
    let mut samples: Vec<u16> = if depth.eight {
        Vec::new()
    } else {
        Vec::with_capacity(STRIP_CHUNK_PIXELS * LAB_PLANES)
    };
    for (_, run) in composite.row_segments(y, 0, width) {
        let PrecisionRun::Rgba16(run) = run else {
            return Err(PROJECTION.into());
        };
        for chunk in run.chunks(STRIP_CHUNK_PIXELS) {
            pixels.clear();
            pixels.extend(chunk.iter().map(|p| {
                [
                    matte_white(0, p[0], p[3]),
                    matte_white(1, p[1], p[3]),
                    matte_white(2, p[2], p[3]),
                    65535,
                ]
            }));
            if depth.eight {
                tiff_samples8(&pixels, false, out);
            } else {
                samples.clear();
                tiff_samples16(&pixels, false, &mut samples);
                for sample in &samples {
                    out.extend_from_slice(&sample.to_be_bytes());
                }
            }
        }
    }
    Ok(())
}

/// The record walk's output in Photoshop's own Lab form (module doc, L3),
/// applied after `psd_export16::records`.
pub fn photoshop_form_lab(records: &mut [Record]) {
    for record in records.iter_mut() {
        photoshop_folder_lsct(record);
    }
}
