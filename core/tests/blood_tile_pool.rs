//! SHA-256, the tile pool's key, sample layout and shuffle, and the pool itself over its packs and index, in `blood/`
//! against the Rust they replaced (`common/{sha256,tile_pool_codec,tile_pool}_oracle.rs`).

use std::collections::{HashMap, HashSet};
use std::path::Path;

use doctored_core::blood::probe_records as live;
use doctored_core::sha256::{digest, Sha256};
use doctored_core::tile_pool::{key, Key, Pool, PoolSample, PACK_LIMIT};

use crate::random_bits::Random;
use crate::sha256_oracle as sha;
use crate::tile_pool_codec_oracle as codec;
use crate::tile_pool_oracle as pool;

fn bytes(random: &mut Random, len: usize) -> Vec<u8> {
    (0..len).map(|_| random.next() as u8).collect()
}

// ---------------------------------------------------------------- SHA-256 --

#[test]
fn every_short_message_has_the_same_digest() {
    let mut random = Random(3721);
    let message = bytes(&mut random, 700);
    for len in 0..=message.len() {
        for fill in [None, Some(0), Some(0xFF)] {
            let data = fill.map_or_else(|| message[..len].to_vec(), |fill| vec![fill; len]);
            assert_eq!(digest(&data), sha::digest(&data), "{len} bytes of {fill:?}");
        }
    }
    let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    assert_eq!(hex(&digest(b"abc")), abc);
}

#[test]
fn long_messages_and_split_updates_have_the_same_digest() {
    let mut random = Random(3722);
    for len in [4096, 65_535, 1 << 20, (1 << 20) + 65, 9_999_999] {
        let data = bytes(&mut random, len);
        assert_eq!(digest(&data), sha::digest(&data), "{len}");
    }
    // Every cut of three blocks in two, then random cuts, each hasher copied and finished on the way.
    let data = bytes(&mut random, 192);
    let want = sha::digest(&data);
    for cut in 0..=data.len() {
        assert_eq!(live::digest_of(&[&data[..cut], &data[cut..]]), want);
    }
    for _ in 0..20_000 {
        let (mut got, mut want) = (Sha256::new(), sha::Sha256::new());
        for _ in 0..random.below(8) {
            let len = [0, 1, 55, 56, 63, 64, 65, random.below(300)][random.below(8)];
            let part = bytes(&mut random, len);
            got.update(&part);
            want.update(&part);
            if random.below(3) == 0 {
                assert_eq!(got.clone().finish(), want.clone().finish());
            }
        }
        assert_eq!(got.finish(), want.finish());
    }
}

// --------------------------------------------------------------- the codec --

/// `samples` laid after what `out` holds, and read back, both ways.
fn same_layout<T: PoolSample + codec::PoolSample>(samples: &[T], bits: impl Fn(&T) -> Vec<u32>) {
    let (mut got, mut want) = (vec![9u8, 8], vec![9u8, 8]);
    <T as PoolSample>::put_le(samples, &mut got);
    <T as codec::PoolSample>::put_le(samples, &mut want);
    assert_eq!(got, want);
    let size = <T as PoolSample>::BYTES;
    assert_eq!(size, <T as codec::PoolSample>::BYTES);
    let laid = &want[2..];
    for short in 0..size.min(laid.len() + 1) {
        let laid = &laid[..laid.len() - short];
        let got: Vec<_> = <T as PoolSample>::from_le(laid).iter().map(&bits).collect();
        let want = laid
            .chunks_exact(size)
            .map(<T as codec::PoolSample>::from_le);
        assert_eq!(got, want.map(|v| bits(&v)).collect::<Vec<_>>());
    }
}

#[test]
fn samples_are_laid_and_read_the_same() {
    let mut random = Random(3723);
    let words: Vec<u16> = (0..=u16::MAX).collect();
    same_layout(&words, |&v| vec![v.into()]);
    for len in (0..40).chain([4096]) {
        let word = |random: &mut Random| random.next() as u16;
        let raw = bytes(&mut random, len);
        same_layout(&raw, |&v| vec![v.into()]);
        let pixels: Vec<[u8; 4]> = (0..len)
            .map(|_| (random.next() as u32).to_le_bytes())
            .collect();
        same_layout(&pixels, |p| p.map(u32::from).to_vec());
        let pixels: Vec<[u16; 4]> = (0..len)
            .map(|_| std::array::from_fn(|_| word(&mut random)))
            .collect();
        same_layout(&pixels, |p| p.map(u32::from).to_vec());
        let pixels: Vec<[u16; 5]> = (0..len)
            .map(|_| std::array::from_fn(|_| word(&mut random)))
            .collect();
        same_layout(&pixels, |p| p.map(u32::from).to_vec());
        // Any bits: a stored NaN keeps its own.
        let pixels: Vec<[f32; 4]> = (0..len)
            .map(|_| {
                std::array::from_fn(|_| match random.below(3) {
                    0 => random.component(),
                    1 => f32::from_bits(0x7F80_0001 | (random.next() as u32 & 0x807F_FFFF)),
                    _ => f32::from_bits(random.next() as u32),
                })
            })
            .collect();
        same_layout(&pixels, |p| p.map(f32::to_bits).to_vec());
    }
}

#[test]
fn keys_and_shuffles_are_the_same() {
    let mut random = Random(3724);
    for round in 0..3000 {
        let len = if round % 100 == 0 {
            70_000
        } else {
            random.below(200)
        };
        let data = bytes(&mut random, len);
        let (tag, w, h) = (
            random.next() as u8,
            random.next() as u32,
            random.next() as u32,
        );
        assert_eq!(key(tag, w, h, &data), codec::key(tag, w, h, &data));
        for element in [1, 2, 3, 4, 8, 300] {
            let planes = live::pool_shuffle(&data, element);
            assert_eq!(planes, codec::shuffle(&data, element));
            let back = live::pool_unshuffle(&data, element);
            assert_eq!(back, codec::unshuffle(&data, element));
            if len % element == 0 {
                assert_eq!(live::pool_unshuffle(&planes, element), data);
            }
        }
    }
}

// ---------------------------------------------------------------- the pool --

/// The live pool's directory and the oracle's, their names of one length.
struct Both {
    _folder: tempfile::TempDir,
    dirs: [std::path::PathBuf; 2],
    live: Pool,
    want: pool::Pool,
}

impl Both {
    fn new() -> Self {
        let folder = tempfile::tempdir().expect("a folder");
        let dirs = ["live", "want"].map(|name| folder.path().join(name));
        Both {
            live: Pool::open(&dirs[0]).expect("a pool"),
            want: pool::Pool::open(&dirs[1]).expect("a pool"),
            _folder: folder,
            dirs,
        }
    }

    /// An error of the live pool as the oracle's would name its files.
    fn told<T>(&self, answer: Result<T, String>) -> Result<T, String> {
        let [live, want] = [0, 1].map(|i| self.dirs[i].display().to_string());
        answer.map_err(|why| why.replace(&live, &want))
    }

    fn reopen(&mut self) -> bool {
        let got = Pool::open(&self.dirs[0]);
        match (self.told(got), pool::Pool::open(&self.dirs[1])) {
            (Ok(live), Ok(want)) => {
                (self.live, self.want) = (live, want);
                true
            }
            (got, want) => {
                assert_eq!(got.err(), want.err());
                false
            }
        }
    }

    fn append(&mut self, key: &Key, data: &[u8], element: usize) -> bool {
        let tag = [1, codec::TAG_BLOB][usize::from(data.len().is_multiple_of(5))];
        let got = self.live.append(key, tag, data, element);
        let got = self.told(got);
        assert_eq!(got, self.want.append(key, tag, data, element));
        got.expect("an append")
    }

    /// Every file is the same: packs byte for byte, the index as its header and its entries, which a rewrite leaves in a
    /// map's order.
    fn same_files(&self) {
        let [got, want] = [0, 1].map(|i| files(&self.dirs[i]));
        for (got, want) in got.iter().zip(&want) {
            assert_eq!((&got.0, got.1.len()), (&want.0, want.1.len()));
            assert_eq!(got.2.len(), want.2.len(), "{}", got.0);
            assert!(got == want, "{} differs", got.0);
        }
        assert_eq!(got.len(), want.len());
        self.same_info();
        let stats = format!("{:?}", self.live.stats());
        assert_eq!(stats, format!("{:?}", self.want.stats()));
    }

    fn same_info(&self) {
        let (got, want) = (self.live.info(), self.want.info());
        assert_eq!(
            [got.tiles, got.packs, got.stored_bytes, got.live_bytes],
            [want.tiles, want.packs, want.stored_bytes, want.live_bytes]
        );
    }

    /// `edit` made to both copies of a file, an index first put in one order.
    fn damage(&self, name: &str, edit: impl Fn(&mut Vec<u8>)) {
        for dir in &self.dirs {
            let path = dir.join(name);
            if let Ok(mut bytes) = std::fs::read(&path) {
                if name == "pool.index" && bytes.len() > 8 {
                    bytes[8..].as_chunks_mut::<49>().0.sort();
                }
                edit(&mut bytes);
                std::fs::write(&path, bytes).expect("a write");
            }
        }
    }
}

fn files(dir: &Path) -> Vec<(String, Vec<u8>, Vec<Vec<u8>>)> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).expect("a pool") {
        let entry = entry.expect("an entry");
        let name = entry.file_name().to_string_lossy().into_owned();
        let bytes = std::fs::read(entry.path()).expect("a file");
        if name == "pool.index" && bytes.len() > 8 {
            let mut entries: Vec<_> = bytes[8..].chunks(49).map(<[u8]>::to_vec).collect();
            entries.sort();
            out.push((name, bytes[..8].to_vec(), entries));
        } else {
            out.push((name, bytes, Vec::new()));
        }
    }
    out.sort();
    out
}

/// A payload deflate shrinks, one it shrinks only shuffled, or noise.
fn payload(random: &mut Random) -> Vec<u8> {
    let len = random.below(400);
    match random.below(3) {
        0 => vec![random.next() as u8; len],
        1 => (0..len / 2)
            .flat_map(|i| [random.next() as u8, (i / 64) as u8])
            .collect(),
        _ => bytes(random, len),
    }
}

#[test]
fn a_pool_leaves_the_same_files_and_answers() {
    let mut random = Random(3725);
    let (mut fetched, mut damaged, mut refused, mut collected) = (0, 0, 0, 0);
    for round in 0..300 {
        let mut both = Both::new();
        let mut known: HashMap<Key, (Vec<u8>, usize)> = HashMap::new();
        for _ in 0..25 {
            for _ in 0..random.below(8) {
                let data = payload(&mut random);
                let key = key(1, data.len() as u32, 1, &data);
                let element = [1, 2, 4][random.below(3)];
                both.append(&key, &data, element);
                known.insert(key, (data, element));
            }
            match random.below(9) {
                0 | 1 => {
                    let got = both.live.flush();
                    assert_eq!(both.told(got), both.want.flush());
                }
                2 => {
                    let live: HashSet<Key> = known
                        .keys()
                        .filter(|_| random.below(3) == 0)
                        .copied()
                        .collect();
                    // The moves of a compaction follow a map's order, so the files are compared before it alone.
                    let moved = both.live.collect(&live).is_ok();
                    assert_eq!(moved, both.want.collect(&live).is_ok());
                    if !moved {
                        // A damaged payload stopped both, each after the moves its own order made.
                        known.clear();
                        break;
                    }
                    let numbers = |dir: &Path| {
                        let named = files(dir).into_iter();
                        named
                            .map(|(name, bytes, entries)| (name, bytes.len(), entries.len()))
                            .collect::<Vec<_>>()
                    };
                    assert_eq!(numbers(&both.dirs[0]), numbers(&both.dirs[1]));
                    collected += 1;
                    known.retain(|key, _| {
                        let held = both.live.contains(key);
                        assert_eq!(held, both.want.contains(key));
                        held
                    });
                    // From here the two pools hold their payloads at places of their own.
                    break;
                }
                3 => {
                    let cut = random.below(60);
                    both.damage("pool.index", |bytes| {
                        let len = bytes.len().saturating_sub(cut);
                        bytes.truncate(len);
                    });
                    damaged += 1;
                }
                4 => {
                    // An entry's pack, its offset, its length or its codec; or the header.
                    let (which, field, edge) = (random.below(40), random.below(6), random.below(5));
                    let noise = random.next();
                    both.damage("pool.index", |bytes| {
                        let entries = bytes.len().saturating_sub(8) / 49;
                        if entries == 0 {
                            return;
                        }
                        let at = 8 + which % entries * 49;
                        let value = [0u64, 8, u64::MAX, u64::MAX - 9, noise][edge];
                        match field {
                            0 => bytes[at + 32] ^= 1 << (noise % 3),
                            1 | 2 => {
                                bytes[at + 36..at + 44].copy_from_slice(&value.to_le_bytes());
                            }
                            3 => bytes[at + 44..at + 48]
                                .copy_from_slice(&(value as u32).to_le_bytes()),
                            4 => bytes[at + 48] = noise as u8 % 5,
                            _ if noise % 4 < 3 => bytes[noise as usize % 8] ^= 1,
                            _ => {}
                        }
                    });
                    damaged += 1;
                }
                5 => {
                    let cut = random.below(300);
                    both.damage("pack-00000001", |bytes| {
                        let len = bytes.len().saturating_sub(cut);
                        bytes.truncate(len);
                    });
                    damaged += 1;
                }
                _ => {}
            }
            both.same_files();
            if random.below(3) == 0 && !both.reopen() {
                refused += 1;
                break;
            }
            both.same_files();
        }
        for (key, (data, element)) in &known {
            let size = (data.len() as u32, 1);
            let got = both.live.fetch(key, 1, size, *element, data.len());
            let got = both.told(got);
            let want = both.want.fetch(key, 1, size, *element, data.len());
            assert_eq!(got, want, "round {round}");
            fetched += usize::from(got.as_ref() == Ok(data));
            assert_eq!(both.live.contains(key), both.want.contains(key));
        }
    }
    assert!(
        fetched > 1000 && damaged > 100 && refused > 3 && collected > 50,
        "{fetched} {damaged} {refused} {collected}"
    );
}

#[test]
fn an_index_past_one_batch_reads_the_same() {
    let mut both = Both::new();
    for i in 0..1300u32 {
        let data = i.to_le_bytes();
        both.append(&key(1, 4, 1, &data), &data, 1);
        if i % 500 == 3 {
            let got = both.live.flush();
            assert_eq!(both.told(got), both.want.flush());
        }
    }
    let got = both.live.flush();
    assert_eq!(both.told(got), both.want.flush());
    for entry in [0, 511, 512, 1023, 1024, 1294] {
        assert!(both.reopen());
        both.same_files();
        both.damage("pool.index", |bytes| bytes[8 + entry * 49 + 48] = 3);
    }
    assert!(both.reopen());
    both.same_files();
    assert!(both.live.info().tiles < 1300);
}

#[test]
fn a_full_pack_gives_way_at_the_same_byte() {
    let mut random = Random(3726);
    for room in [0, 1, 40, 41, 200] {
        for len in [39, 40, 41, 42] {
            let mut both = Both::new();
            let first = bytes(&mut random, 30);
            both.append(&key(1, 30, 1, &first), &first, 1);
            assert_eq!((both.live.flush(), both.want.flush()), (Ok(()), Ok(())));
            // A pack that is nearly all hole.
            for dir in &both.dirs {
                let pack = std::fs::OpenOptions::new()
                    .write(true)
                    .open(dir.join("pack-00000001"))
                    .expect("a pack");
                pack.set_len(PACK_LIMIT - room).expect("a length");
            }
            assert!(both.reopen());
            // Noise is stored raw, so its length is the payload's own.
            for _ in 0..2 {
                let data = bytes(&mut random, len);
                both.append(&key(1, len as u32, 1, &data), &data, 1);
                both.same_info();
            }
            let lengths = |dir: &Path| {
                ["pack-00000001", "pack-00000002"]
                    .map(|name| std::fs::metadata(dir.join(name)).map_or(0, |m| m.len()))
            };
            assert_eq!(lengths(&both.dirs[0]), lengths(&both.dirs[1]));
            assert_eq!(lengths(&both.dirs[0])[1] == 0, 2 * len as u64 <= room);
        }
    }
}
