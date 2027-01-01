//! Tables of a native file's retained sources in every version, valid ones and spoilt, and the masters a table is written from
//! (`blood_native_sources.rs`).

use std::sync::Arc;

use doctored_core::blood::probe_native::{Bound, Question};
use doctored_core::icc::IccProfile;
use doctored_core::layer_raster::LayerRaster;
use doctored_core::precision_image::PrecisionImage;
use doctored_core::precision_sampling::GeometryFilter;
use doctored_core::raw_source::{RawDecoder, RawDescriptor, RawSource};
use doctored_core::source_asset::{SourceAsset, SourceLink, SourcePixels};
use doctored_core::source_attachment::{
    AttachmentDescriptor, AttachmentResource, SourceAttachment, SourceBlob,
};
use doctored_core::source_transform::SourceTransform;
use serde_json::json;

use crate::random_bits::Random;

/// A table's bytes, with where each of its numbers stands and how wide it is.
#[derive(Clone, Default)]
pub struct Table {
    pub bytes: Vec<u8>,
    pub numbers: Vec<(usize, usize)>,
}

impl Table {
    pub fn raw(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
    }
    pub fn u8(&mut self, value: u8) {
        self.numbers.push((self.bytes.len(), 1));
        self.bytes.push(value);
    }
    pub fn u32(&mut self, value: u32) {
        self.numbers.push((self.bytes.len(), 4));
        self.raw(&value.to_le_bytes());
    }
    pub fn u64(&mut self, value: u64) {
        self.numbers.push((self.bytes.len(), 8));
        self.raw(&value.to_le_bytes());
    }
    pub fn slot(&mut self, bytes: &[u8]) {
        self.u32(bytes.len() as u32);
        self.raw(bytes);
    }
}

pub fn bytes(random: &mut Random, most: usize) -> Vec<u8> {
    (0..random.below(most + 1))
        .map(|_| random.next() as u8)
        .collect()
}

/// An identity of its own for each `n`.
fn name(random: &mut Random, n: usize) -> String {
    let long = if random.below(8) == 0 { 120 } else { 0 };
    format!("{}-A_z{n}", "q".repeat(long + random.below(5)))
}

fn digits(random: &mut Random) -> String {
    (0..64)
        .map(|_| char::from(b"0123456789abcdef"[random.below(16)]))
        .collect()
}

pub fn original_descriptor(random: &mut Random) -> RawDescriptor {
    let text = |random: &mut Random, what: &str| format!("{what} é {}", random.below(1000));
    RawDescriptor {
        schema_version: 1,
        original_filename: text(random, "IMG.DNG"),
        content_sha256: digits(random),
        decoder: RawDecoder {
            identifier: text(random, "a decoder"),
            version: text(random, "v"),
            implementation: text(random, "of the host"),
        },
        recipe: json!({"schema_version": 3, "tint": random.below(1000) as f64 / 7.0,
            "more": "x".repeat(random.below(60))}),
    }
}

/// A local mask's blob of `size`.
fn local_mask(random: &mut Random, (width, height): (u32, u32)) -> Vec<u8> {
    let mut out = b"RZLM".to_vec();
    for word in [1, width, height] {
        out.extend_from_slice(&word.to_le_bytes());
    }
    out.extend((0..width * height * 2).map(|_| random.next() as u8));
    out
}

/// An attachment of `count` resources: local masks of a camera original of `size`, or a host's own.
pub fn attachment(
    random: &mut Random,
    count: usize,
    masks: Option<(u32, u32)>,
) -> (AttachmentDescriptor, Vec<Vec<u8>>) {
    let resources: Vec<Vec<u8>> = (0..count)
        .map(|_| match masks {
            Some(size) => local_mask(random, size),
            None => {
                let mut blob = bytes(random, 20);
                blob.push(7);
                blob
            }
        })
        .collect();
    let info = |(i, blob): (usize, &Vec<u8>)| AttachmentResource {
        id: format!("node-{i}"),
        media_type: "com.kgalligan.doctored.raw-local-mask".into(),
        sha256: "ab".repeat(32),
        byte_length: blob.len() as u64,
    };
    let nodes: Vec<_> = (0..count).map(|i| format!("node-{i}")).collect();
    let descriptor = AttachmentDescriptor {
        schema_version: 1,
        kind: match masks {
            Some(_) => "raw_local_masks".into(),
            None => ["host_media", "another-kind"][random.below(2)].into(),
        },
        state: match masks {
            Some((width, height)) => json!({"schema_version": 1, "width": width, "height": height,
                "coordinates": "oriented-source-pixel-centers-v1", "nodes": nodes}),
            None => json!({"frame": random.below(90)}),
        },
        resources: resources.iter().enumerate().map(info).collect(),
    };
    (descriptor, resources)
}

pub const VERSIONS: [u32; 10] = [14, 15, 16, 17, 18, 19, 21, 22, 23, 24];

/// A valid table of `version` with what it is asked with, some of its bytes before it.
pub fn table(random: &mut Random, version: u32) -> (Table, Question) {
    let mut out = Table::default();
    out.raw(&bytes(random, 5));
    let from = out.bytes.len() as u64;
    let claims = [random.below(2) == 0, random.below(2) == 0];
    let pooled = version >= 21;
    if pooled {
        out.u32(16 + (version + 1) % 2);
    }
    let raw = version == 18 || version == 19;
    let advanced = version >= 16;
    let owner = if version % 2 == u32::from(version >= 21) {
        8
    } else {
        16
    };
    let count = 1 + random.below(4);
    out.raw(b"RSRC");
    out.u32(count as u32);
    let mut names: Vec<(String, String)> = Vec::new();
    let mut depths = Vec::new();
    let mut sizes = Vec::new();
    // The camera originals of an RRAW table, each used at least once.
    let mut originals = 0_usize;
    for n in 0..count {
        // One master in twelve has another's identity, and with it one in two the revision.
        let twin = n > 0 && random.below(12) == 0;
        let id = match twin {
            true => names[n - 1].0.clone(),
            false => name(random, n),
        };
        out.slot(id.as_bytes());
        let mut depth = owner;
        let revision = match twin && random.below(2) == 0 {
            true => names[n - 1].1.clone(),
            false => name(random, n + 10),
        };
        names.push((id, revision.clone()));
        if advanced {
            out.slot(revision.as_bytes());
            depth = [8, 16, 16, 32][random.below(if claims[0] { 4 } else { 3 })];
            out.u8(depth);
            for _ in 0..3 {
                out.u8(0);
            }
        }
        out.slot(&bytes(random, 30));
        let size = (1 + random.below(3) as u32, 1 + random.below(3) as u32);
        out.u32(size.0);
        out.u32(size.1);
        let pixels = match depth {
            32 => vec![random.next() as u8; (size.0 * size.1 * 16) as usize],
            _ => bytes(random, 40),
        };
        out.u64(pixels.len() as u64);
        out.raw(&pixels);
        depths.push(depth);
        sizes.push(size);
        if raw {
            let may = depth == 16 || (depth == 32 && claims[1]);
            if may && random.below(3) > 0 {
                out.u8(1);
                let payload = random.below(originals + 1);
                originals = originals.max(payload + 1);
                out.u32(payload as u32);
                descriptor_slot(random, &mut out);
            } else {
                out.u8(0);
            }
        }
    }
    // Each asset is bound at least once.
    let bindings = count + random.below(3);
    let records = bindings + random.below(3);
    let mut layers: Vec<usize> = (0..records).collect();
    for i in (1..records).rev() {
        layers.swap(i, random.below(i + 1));
    }
    out.u32(bindings as u32);
    for (i, &layer) in layers.iter().take(bindings).enumerate() {
        out.u32(layer as u32);
        out.u32(if i < count { i } else { random.below(count) } as u32);
        out.u8(random.below(4) as u8);
        for _ in 0..3 {
            out.u8(0);
        }
        for _ in 0..6 {
            let value = match random.below(5) {
                0 => random.next(),
                _ => (random.unit() as f64 * 9.0 - 4.0).to_bits(),
            };
            out.u64(value);
        }
        if advanced {
            let linked = random.below(2) == 0;
            out.u8(linked.into());
            if linked {
                out.slot(format!("/a path/é{}", "x".repeat(random.below(9))).as_bytes());
                out.raw(digits(random).as_bytes());
            }
        }
    }
    if raw {
        // A table with no camera original has no payload to list, so it is refused.
        out.raw(b"RRAW");
        out.u32(originals as u32);
        for _ in 0..originals {
            let blob = [bytes(random, 30), vec![1]].concat();
            out.u64(blob.len() as u64);
            out.raw(&blob);
        }
    }
    if pooled {
        attachments(
            random,
            &mut out,
            (&depths, &sizes),
            claims[1],
            version >= 23,
            bindings,
        );
    }
    // What follows a table is not its own.
    out.raw(&bytes(random, 6));
    let question = Question {
        from,
        records,
        version,
        claims,
    };
    (out, question)
}

/// A camera original's descriptor, one in six no JSON.
fn descriptor_slot(random: &mut Random, out: &mut Table) {
    match random.below(6) {
        0 => out.slot("no descriptor é".as_bytes()),
        _ => {
            let text = original_descriptor(random).to_json().unwrap();
            out.slot(text.as_bytes());
        }
    }
}

fn attachments(
    random: &mut Random,
    out: &mut Table,
    (depths, sizes): (&[u8], &[(u32, u32)]),
    float_original: bool,
    filters: bool,
    bindings: usize,
) {
    let mut pool: Vec<Vec<u8>> = Vec::new();
    out.raw(b"ATCH");
    out.u32(depths.len() as u32);
    for (&depth, &size) in depths.iter().zip(sizes) {
        let may = depth == 16 || (depth == 32 && float_original);
        let original = may && random.below(3) > 0;
        out.u8(original.into());
        if original {
            // An original two assets share, or one of its own.
            if pool.is_empty() || random.below(3) > 0 {
                pool.push([bytes(random, 30), vec![1]].concat());
            }
            out.u32(random.below(pool.len()) as u32);
            descriptor_slot(random, out);
        }
        let attached = random.below(3) > 0;
        out.u8(attached.into());
        if attached {
            let count = match random.below(9) {
                0 => 16,
                _ => 1 + random.below(3),
            };
            let masks = (original && random.below(2) == 0).then_some(size);
            let (descriptor, resources) = attachment(random, count, masks);
            out.slot(descriptor.to_json().unwrap().as_bytes());
            out.u32(count as u32);
            for resource in resources {
                out.u32(pool.len() as u32);
                pool.push(resource);
            }
        }
    }
    // An original left with no reference, as `random` may have it, gets the table refused; an LFLT table may still name it.
    out.raw(b"RBIN");
    if filters && random.below(2) == 0 {
        pool.push(vec![3; 1 + random.below(9)]);
    }
    out.u32(pool.len() as u32);
    for blob in &pool {
        out.u64(blob.len() as u64);
        out.raw(blob);
    }
    if !filters {
        return;
    }
    out.raw(b"LFLT");
    out.u32(bindings as u32);
    for i in 0..bindings {
        let filtered = i == 0 || random.below(2) == 0;
        out.u8(filtered.into());
        if filtered {
            out.slot("{\"a filter\":1}".as_bytes());
            let count = random.below(4);
            out.u32(count as u32 + 1);
            for _ in 0..count {
                let masked = !pool.is_empty() && random.below(3) > 0;
                out.u32(match masked {
                    true => random.below(pool.len()) as u32,
                    false => u32::MAX,
                });
            }
            out.u32(match pool.len() {
                0 => u32::MAX,
                n => n as u32 - 1,
            });
        }
    }
}

/// Spoils a table, or what it is asked with, in one place or two.
pub fn spoil(random: &mut Random, table: &mut Table, question: &mut Question) {
    for _ in 0..1 + random.below(2) {
        let bytes = &mut table.bytes;
        let place = random.below(bytes.len().max(1));
        match random.below(12) {
            0..=5 => {
                let (at, width) = table.numbers[random.below(table.numbers.len())];
                let held = |bytes: &[u8]| {
                    let mut word = [0; 8];
                    word[..width].copy_from_slice(&bytes[at..at + width]);
                    u64::from_le_bytes(word)
                };
                if at + width > bytes.len() {
                    continue;
                }
                let value = match random.below(9) {
                    0 => 0,
                    1 => 1,
                    2 => held(bytes).wrapping_add(1),
                    3 => held(bytes).wrapping_sub(1),
                    4 => u64::MAX,
                    5 => [2, 3, 8, 16, 32, 17, 14][random.below(7)],
                    6 => 1 << random.below(64),
                    7 => (random.below(40) as u64) << (8 * random.below(4)),
                    _ => random.next(),
                };
                bytes[at..at + width].copy_from_slice(&value.to_le_bytes()[..width]);
            }
            6 if !bytes.is_empty() => bytes[place] = random.next() as u8,
            7 if !bytes.is_empty() => bytes[place] ^= 1 << random.below(8),
            8 => bytes.truncate(place),
            9 => bytes.insert(place, [0, b'/', 0xFF, b'A'][random.below(4)]),
            10 if !bytes.is_empty() => {
                bytes.remove(place);
            }
            _ => match random.below(5) {
                0 => question.records = random.below(question.records + 2),
                1 => question.version = random.below(27) as u32,
                2 => question.claims[0] ^= true,
                3 => question.claims[1] ^= true,
                _ => question.version ^= 1,
            },
        }
    }
}

// ------------------------------------------------------------ what is written --

fn pixels(random: &mut Random, depth: u8, (width, height): (u32, u32)) -> SourcePixels {
    let profile = match random.below(3) {
        0 => IccProfile::display_p3(),
        _ => IccProfile::srgb(),
    };
    let count = (width * height) as usize;
    match depth {
        8 => {
            let codes = (0..count * 4).map(|_| random.next() as u8).collect();
            let image = doctored_core::pixels::RgbaImage::from_raw(width, height, codes).unwrap();
            SourcePixels::Rgba8 {
                pixels: LayerRaster::new(image),
                profile,
            }
        }
        16 => {
            let codes = (0..count)
                .map(|_| std::array::from_fn(|_| random.next() as u16))
                .collect();
            let image = PrecisionImage::from_rgba16(width, height, codes, profile, None);
            SourcePixels::Rgba16(image.unwrap())
        }
        _ => {
            let samples = (0..count)
                .map(|_| [random.unit(), random.unit(), random.unit(), 1.0])
                .collect();
            let image = PrecisionImage::from_rgba32(width, height, samples, profile, None);
            SourcePixels::Rgba32F(Box::new(image.unwrap()))
        }
    }
}

/// A document's bindings of up to four masters, which a table of `owner`-bit depth may refuse: some share an original or a resource,
/// some carry no revision, link or attachment of their own.
pub fn bound(random: &mut Random, owner: u8) -> Vec<Bound> {
    let plain = random.below(3) == 0;
    let mut blobs: Vec<SourceBlob> = Vec::new();
    let mut assets: Vec<Arc<SourceAsset>> = Vec::new();
    for n in 0..random.below(5) {
        let depth = match plain {
            true => owner,
            false => [8, 16, 16, 32][random.below(4)],
        };
        let size = match random.below(12) {
            0 => (70, 300),
            _ => (1 + random.below(5) as u32, 1 + random.below(5) as u32),
        };
        let id = name(random, n);
        let revision_id = match plain || random.below(2) == 0 {
            true => id.clone(),
            false => name(random, n + 10),
        };
        let original = !plain && depth != 8 && random.below(4) > 0;
        let raw = original.then(|| {
            if blobs.is_empty() || random.below(3) > 0 {
                let long = if random.below(6) == 0 { 200_000 } else { 30 };
                blobs.push(Arc::new([bytes(random, long), vec![1]].concat()));
            }
            Arc::new(RawSource {
                encoded: blobs[random.below(blobs.len())].clone(),
                descriptor: original_descriptor(random),
            })
        });
        let attached = !plain && random.below(5) < 2;
        let attachment = attached.then(|| {
            let most = if random.below(6) == 0 { 16 } else { 3 };
            let count = 1 + random.below(most);
            let masks = (original && random.below(4) > 0).then_some(size);
            let (descriptor, resources) = attachment(random, count, masks);
            let resources: Vec<_> = resources.into_iter().map(Arc::new).collect();
            blobs.extend(resources.iter().cloned());
            Arc::new(SourceAttachment {
                descriptor,
                resources,
            })
        });
        assets.push(Arc::new(SourceAsset {
            id,
            revision_id,
            pixels: pixels(random, depth, size),
            raw,
            attachment,
            profile_refusal: None,
        }));
    }
    let mut out = Vec::new();
    for layer in 0..assets.len() + random.below(3) {
        let Some(asset) = assets.get(layer).or(assets.first()) else {
            break;
        };
        let transform = match random.below(4) {
            0 => SourceTransform::Projective([1.0, 0.0, 3.0, 0.0, 1.0, 2.0, 0.001, 0.0, 1.0]),
            _ => SourceTransform::Affine(std::array::from_fn(|_| {
                f64::from(random.unit()) * 5.0 - 2.0
            })),
        };
        let link = (!plain && random.below(3) == 0).then(|| {
            Arc::new(SourceLink {
                path: format!("/a path/é{}", "x".repeat(random.below(9))),
                sha256: digits(random),
            })
        });
        let filter = [
            GeometryFilter::Nearest,
            GeometryFilter::Bilinear,
            GeometryFilter::Bicubic,
            GeometryFilter::Lanczos3,
        ][random.below(4)];
        out.push(Bound {
            layer: layer * 2 + random.below(2),
            asset: asset.clone(),
            transform,
            filter,
            link,
        });
    }
    out
}
