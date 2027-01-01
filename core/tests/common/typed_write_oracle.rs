//! The typed native file as `core/src/precision_native_write.rs` laid it out before Phase 4.18: what it put, piece by piece and in
//! order, between a document's planes and its tables. A piece is one `append`, before which the writer polled.

use doctored_core::blood::probe_typed::{Body, Pieced, RecordFacts};

/// The writer's own pieces.
#[derive(Default)]
struct Out(Pieced);

impl Out {
    fn append(&mut self, bytes: &[u8]) {
        // An `append` of nothing put nothing.
        if !bytes.is_empty() {
            self.0.push(bytes.to_vec());
        }
    }
    fn put_blob(&mut self, bytes: &[u8]) {
        self.append(&(bytes.len() as u32).to_le_bytes());
        self.append(bytes);
    }
}

/// The words in the order the writer's `if`s stood in, with the run each belongs to: a run ends where a table is made that may be
/// refused (GVAR, PATH, CSMP, LCMP).
const ORDER: [(usize, &[u32]); 5] = [
    (
        0,
        &[
            82, 83, 84, 85, 86, 87, 88, 106, 109, 110, 107, 108, 116, 115, 114, 113, 112, 111, 105,
            104, 103, 102, 101, 100, 99, 98, 97, 96, 95, 94, 93,
        ],
    ),
    (1, &[92, 91, 90, 89, 79]),
    (2, &[75, 71, 78, 67, 64, 62]),
    (3, &[60, 58, 57, 55, 54, 52, 47, 48, 50]),
    (
        4,
        &[
            44, 42, 40, 39, 36, 35, 32, 29, 26, 27, 30, 31, 33, 34, 37, 25,
        ],
    ),
];

/// Every word a file may have, in that order.
pub fn all() -> Vec<u32> {
    (ORDER.iter())
        .flat_map(|(_, words)| words.iter().copied())
        .collect()
}

pub fn words(carried: &[u32]) -> Vec<Pieced> {
    let run = |&(run, words): &(usize, &[u32])| {
        let mut out = Out::default();
        if run == 0 {
            out.append(b"DRDC");
            out.append(&46_u32.to_le_bytes());
        }
        for word in words.iter().filter(|word| carried.contains(word)) {
            out.append(&word.to_le_bytes());
        }
        out.0
    };
    ORDER.iter().map(run).collect()
}

pub fn body(b: &Body<'_>) -> (Pieced, Pieced, bool) {
    let mut out = Out::default();
    let pooled = matches!(b.sources, 22 | 24);
    let version = if pooled {
        b.sources
    } else if b.described {
        20
    } else {
        b.sources
    };
    let [width, height, roots, records] = b.numbers;
    for value in [version, b.storage, 1, width, height, roots, records] {
        out.append(&value.to_le_bytes());
    }
    out.put_blob(b.profile);
    for value in b.ppi {
        out.append(&value.to_le_bytes());
    }
    for packet in b.packets {
        out.append(&[u8::from(packet.is_some())]);
        if let Some(bytes) = packet {
            out.put_blob(bytes);
        }
    }
    let mut prefix = Out::default();
    if b.described && !pooled {
        prefix.append(&b.sources.to_le_bytes());
    }
    (out.0, prefix.0, b.described || pooled)
}

pub fn record(f: &RecordFacts, name: &[u8], description: Option<&[u8]>) -> [Pieced; 2] {
    let [visible, masked, enabled, linked] = f.flags;
    let mut out = Out::default();
    out.append(&[f.kind as u8, u8::from(visible), 0, 0]);
    out.append(&f.opacity.to_le_bytes());
    out.put_blob(name);
    out.append(&f.offset[0].to_le_bytes());
    out.append(&f.offset[1].to_le_bytes());
    out.append(&[u8::from(masked)]);
    if masked {
        out.append(&[u8::from(enabled), u8::from(linked), 0, 0]);
        for value in f.mask_offset {
            out.append(&value.to_le_bytes());
        }
        for value in f.mask_size {
            out.append(&value.to_le_bytes());
        }
        for value in [f.density, f.feather] {
            out.append(&value.to_le_bytes());
        }
        out.append(&plane_bytes(f.mask_size));
    }
    let mut content = Out::default();
    match (f.kind, description) {
        (0, _) => {
            for value in f.size {
                content.append(&value.to_le_bytes());
            }
        }
        (3, Some(text)) => content.put_blob(text),
        _ => content.append(&(f.length as u32).to_le_bytes()),
    }
    [out.0, content.0]
}

/// `PrecisionPlane::storage_bytes`.
fn plane_bytes([width, height]: [u32; 2]) -> [u8; 8] {
    (u64::from(width) * u64::from(height) * 2).to_le_bytes()
}

pub fn channel(name: &[u8], size: [u32; 2]) -> Pieced {
    let mut out = Out::default();
    out.put_blob(name);
    out.append(&plane_bytes(size));
    out.0
}
