//! The `color_lookup` adjustment end to end: the Adobe Cube LUT (`.cube`)
//! parser, the stored table, tetrahedral (and linear) evaluation, the strength
//! lerp, and the ONE memo that keeps a big table from being re-parsed on
//! every composite.
//!
//! # Where the table lives, and the storage cap
//!
//! The table is stored IN THE LAYER'S META, base64 of little-endian f32 in
//! red-fastest order, with a hard storage cap of **3D size 33, 1D size
//! 1024**; a larger `.cube` is resampled down to the cap by
//! [`parse_cube_file`], which reports the file's own size as `source_size`
//! so a host can say "resampled from 64".
//!
//! Why a cap at all: the meta travels in `.rz` and in every `get_document`
//! reply, and 33^3 is the industry delivery size. Film-emulation packs are
//! smooth by construction, so the resample is invisible. The 16 MiB
//! `MAX_DRDC_META_LEN` is not the binding constraint — 33^3 is about 575 KB
//! of base64.
//!
//! # The memo, and why it does not violate purity
//!
//! `Adjustment::from_meta` runs on EVERY `composite_layer_into` call, so a
//! 33^3 table would otherwise mean a serde_json scan of a ~575 KB string
//! plus a base64 decode into 431 KB of floats on every render, export,
//! thumbnail and brush dab. Three things fix that, all here:
//!
//! 1. [`CubeLut::table`] is an `Arc<Vec<f32>>` and `Adjustment` derives
//!    `Clone`, so handing back a parsed adjustment is a refcount bump.
//! 2. [`memoized`] keeps [`MEMO_CAPACITY`] entries keyed on the WHOLE meta
//!    string: a cheap sampled prehash (length, the first and last 64 bytes,
//!    every 4096th byte) narrows the candidates and a full `==` on the
//!    string confirms, so a collision is impossible rather than merely
//!    unlikely. A poisoned lock falls through to a normal parse — never a
//!    panic, never an `unwrap`.
//! 3. `from_meta` consults it only when the meta is longer than
//!    [`MEMO_MIN_META_LEN`], so the twenty other ops pay one integer
//!    comparison and nothing else.
//!
//! The memo is transparent — same input, same output, never observable — so
//! it is not the kind of hidden state the core's purity rule forbids.
//!
//! # The format (Adobe Cube LUT Specification 1.0)
//!
//! Plain ASCII, one directive or one data row per line; `#` starts a comment
//! and blank lines are ignored. `TITLE "..."` is optional. Exactly one of
//! `LUT_1D_SIZE n` / `LUT_3D_SIZE n` may appear and it must precede the
//! data. `DOMAIN_MIN r g b` / `DOMAIN_MAX r g b` default to `0 0 0` and
//! `1 1 1`; `LUT_1D_INPUT_RANGE min max` / `LUT_3D_INPUT_RANGE min max` are
//! the Resolve-era spelling of the same bounds on all three channels. Data
//! rows are three whitespace-separated floats, `n` of them for a 1D LUT and
//! `n^3` for a 3D one, with **red changing fastest**
//! (`i = r + g*n + b*n^2`). Values are NOT clamped by the spec (an HDR LUT
//! carries values above 1); the clamp happens on the way into 8 bits.
//!
//! Lookup is tetrahedral (linear for 1D) over
//! `t_c = clamp((v_c - min_c) / (max_c - min_c), 0, 1) * (n - 1)`; see
//! `split` and `sample_3d` of `blood/adjust_lut.blood`. Photoshop 26.10.0 interpolates a 3D look
//! tetrahedrally at 16 and at 32 bits (receipt `float-adjust-473/take3`,
//! CL-interp: `tetrahedral` 0.017 tolerance units at 16 bits and 0.004 at 32,
//! `trilinear` 7.75 and 7.5). A zero-width domain is the divide-by-zero
//! landmine and is refused at parse, as is a corner the stored form cannot
//! hold (`adjust_lut.domain_number`) — the domain is the one thing about a file a
//! caller cannot re-derive, so it is never quantized into something else.
//!
//! # 32 bits
//!
//! A 32-bit float document runs the SAME [`CubeLut::apply`] on its stored
//! linear values (`adjust_float`'s `FloatForm::ColorLookup`), for every
//! table: 3D or 1D, any domain, entries inside or outside 0…1, a device link
//! or an abstract look baked into a table (decision A). `axis` takes an input outside
//! the table's domain to its nearest end, the lookup interpolates the stored
//! entries as they are (an entry above 1 is reached, not clipped), and the
//! strength lerp runs on the stored values; the destructive apply equals the
//! layer. For a 3D table with a 0…1 domain and entries in 0…1 this is the
//! form Photoshop 26.10.0 renders a device-link look in (receipt
//! `float-adjust-473/take3`, tetrahedral, an input above 1 taken as 1 and
//! one below 0 as 0). The sheet's unloaded table (`no_lut`) passes through.
//!
//! The lookup, the resample and the stored table's bytes are `blood/adjust_lut.blood`'s, a file's text `blood/cube_file.blood`'s and base64
//! `blood/base64.blood`'s. The parameters' JSON, the file, the memo and the table's memory are here.

use std::sync::{Arc, Mutex, OnceLock};

use serde_json::{Map, Value};

use crate::adjust::Adjustment;
use crate::adjust_parse::{int_in, num_in, numbers, string_enum, text};
use crate::blood;
use crate::blood_host::refusable;
use crate::cache_registry::{retain, CacheClass, Ticket};
use crate::native_stream::laid;

/// Largest `.cube` file this build will read, checked BEFORE reading it: a
/// `LUT_3D_SIZE 256` file is 16.7 M rows of text, and refusing by size is
/// how every other reader in this crate keeps a hostile file from becoming
/// an allocation.
const MAX_CUBE_BYTES: u64 = 64 * 1024 * 1024;

/// The largest size a file may declare (`cube_file.MAX_FILE_1D`).
const MAX_FILE_1D: i64 = 65536;

/// Sizes this build STORES in a layer's meta (the module doc's cap).
const MAX_STORED_1D: i64 = 1024;
pub(crate) const MAX_STORED_3D: i64 = 33;

/// Longest `title` kept, in characters — display only, so a long one is
/// truncated by the file parser rather than failing the whole read.
const MAX_TITLE_CHARS: usize = 128;

/// Meta shorter than this skips the memo entirely (module doc).
pub(crate) const MEMO_MIN_META_LEN: usize = 64 * 1024;

/// How many parsed adjustments the memo holds.
///
/// It must be at least as large as the number of Color Lookup layers ONE
/// COMPOSITE walks, because `Adjustment::from_meta` runs per layer per
/// `composite_layer_into` and the layers are visited in the same order every
/// time: with a capacity below that, the entry evicted is always the one the
/// next lookup asks for, so every layer re-parses its ~575 KB meta on every
/// render, export, thumbnail and live stroke tick — a cache that is worse
/// than none. (Measured on a 64x64 canvas at capacity 2: 0.07 ms of marginal
/// cost per layer up to two layers, then 1.5 ms per layer from the third on,
/// and it never comes back down.) 16 is well past the number of Color Lookup
/// layers a document carries in practice and costs at most a few MB, since
/// each entry is a meta string plus an `Arc` to a table the layer already
/// holds.
const MEMO_CAPACITY: usize = 16;

/// A [`CubeLut`] but for its entries, as Blood takes it.
#[repr(C)]
pub struct LutRecord {
    size: usize,
    domain_min: [f32; 3],
    domain_max: [f32; 3],
    strength: f32,
    three_d: u32,
}

/// What a `.cube` file declares but for its table (`cube_file.CubeFacts`, which says what `odd` is).
#[repr(C)]
#[derive(Default)]
pub struct CubeFacts {
    domain_min: [f64; 3],
    domain_max: [f64; 3],
    title: [usize; 2],
    size: usize,
    source_size: usize,
    corner: f64,
    odd: u32,
    three_d: u32,
    has_title: u32,
    unused: u32,
}

/// A parsed lookup table. `table` holds `size` (1D) or `size^3` (3D) RGB
/// triples, red fastest.
#[derive(Clone)]
pub(crate) struct CubeLut {
    three_d: bool,
    size: usize,
    domain_min: [f32; 3],
    domain_max: [f32; 3],
    table: Arc<Vec<f32>>,
    strength: f32,
    /// 1D, 2 nodes, the default domain and entries exactly `[0,0,0, 1,1,1]`:
    /// the table the sheet writes while it shows "No LUT loaded".
    no_lut: bool,
}

impl CubeLut {
    fn record(&self) -> [LutRecord; 1] {
        [LutRecord {
            size: self.size,
            domain_min: self.domain_min,
            domain_max: self.domain_max,
            strength: self.strength,
            three_d: u32::from(self.three_d),
        }]
    }

    pub(crate) fn validate_precision(&self) -> Result<(), String> {
        refusable(|refusal| blood::lut_precision(&self.record(), &self.table, refusal)).map(drop)
    }

    /// Parses the `color_lookup` params per the schema row in `adjust`.
    /// `kind`, `size` and `table` are REQUIRED; `source_size` is accepted
    /// and ignored by the math (it is what the FILE declared, kept so a host
    /// can report "resampled from 64" and so an edit round trip is not
    /// refused for an unknown key).
    pub(crate) fn parse(params: &Map<String, Value>) -> Option<CubeLut> {
        let three_d = string_enum(params, "kind", &["1d", "3d"], None)? == 1;
        let max = if three_d {
            MAX_STORED_3D
        } else {
            MAX_STORED_1D
        };
        let size = int_in(params, "size", 2..=max, None)? as usize;
        // Validated and then discarded: `source_size` is what the FILE
        // declared, for display, and must be ACCEPTED or an edit round trip
        // of a resampled LUT would be refused for an unknown key.
        int_in(params, "source_size", 2..=MAX_FILE_1D, Some(size as i64))?;
        let domain_min = triple(numbers(params, "domain_min", 3, &[0.0, 0.0, 0.0])?)?;
        let domain_max = triple(numbers(params, "domain_max", 3, &[1.0, 1.0, 1.0])?)?;
        if !domain_max.iter().zip(&domain_min).all(|(hi, lo)| hi > lo) {
            return None;
        }
        if let Some(title) = text(params, "title")? {
            if title.chars().count() > MAX_TITLE_CHARS {
                return None;
            }
        }
        // An abstract look's kept profile (`icc_lookup::ABSTRACT_KEY`): never
        // read by the math, but a non-string is malformed.
        text(params, crate::icc_lookup::ABSTRACT_KEY)?;
        let encoded = text(params, "table")??;
        let bytes = base64_decode(encoded)?;
        let entries = node_count(three_d, size).checked_mul(3)?;
        if bytes.len() != entries.checked_mul(4)? {
            return None;
        }
        let (mut table, mut finite) = (vec![0.0; entries], false);
        blood::lut_read_stored(&bytes, &mut table, &mut finite);
        if !finite {
            return None;
        }
        let default_domain = domain_min == [0.0; 3] && domain_max == [1.0; 3];
        Some(CubeLut {
            three_d,
            size,
            domain_min,
            domain_max,
            no_lut: !three_d
                && size == 2
                && default_domain
                && table == [0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
            table: Arc::new(table),
            strength: num_in(params, "strength", 0.0..=1.0, 1.0)?,
        })
    }

    /// [`Self::apply`] of every colour of a run, in one call.
    pub(crate) fn apply_run(&self, rgb: &mut [[f32; 3]]) {
        blood::lut_apply(&self.record(), &self.table, rgb.as_flattened_mut());
    }

    /// One straight RGB triple, lerped from the original by `strength`
    /// (1 = the LUT alone, 0 = the identity). THE Color Lookup entry at every
    /// depth: 8 and 16 bits hand it encoded values in [0, 1], a 32-bit float
    /// document its stored linear values of any sign or magnitude (module
    /// doc, "32 bits"), which `axis` clamps into the table's domain.
    pub(crate) fn apply(&self, mut rgb: [f32; 3]) -> [f32; 3] {
        blood::lut_apply(&self.record(), &self.table, &mut rgb);
        rgb
    }
}

/// `size` for a 1D table, `size^3` for a 3D one.
fn node_count(three_d: bool, size: usize) -> usize {
    if three_d {
        size * size * size
    } else {
        size
    }
}

/// A 3-element f64 list narrowed to finite f32.
fn triple(values: Vec<f64>) -> Option<[f32; 3]> {
    let mut out = [0.0f32; 3];
    for (slot, v) in out.iter_mut().zip(values) {
        *slot = v as f32;
        if !slot.is_finite() {
            return None;
        }
    }
    Some(out)
}

// ------------------------------------------------------------ .cube file --

/// Reads the Adobe Cube LUT at `path` and returns the params object a
/// `color_lookup` adjustment stores, as a JSON string. A table larger than
/// this build stores is resampled down to the cap and `source_size` reports
/// what the FILE declared. Every failure is an `Err` naming the path and
/// what was wrong; nothing panics.
///
/// A leading UTF-8 BOM is dropped before the text is read. `String::from_utf8`
/// keeps it as a U+FEFF character, where it glues itself to the first token —
/// so a perfectly good file saved by a Windows tool (Notepad, `Out-File` and
/// several LUT exporters all write one) was refused with
/// "`\u{feff}LUT_3D_SIZE` is not a number", a message that blames the one
/// directive the file got right.
pub(crate) fn parse_cube_file(path: &str) -> Result<String, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("failed to read {path}: {e}"))?;
    if meta.len() > MAX_CUBE_BYTES {
        return Err(format!(
            "{path} is too large to read as a cube LUT ({} bytes, max {MAX_CUBE_BYTES})",
            meta.len()
        ));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("failed to read {path}: {e}"))?;
    let source = String::from_utf8(bytes)
        .map_err(|_| format!("failed to read {path}: not a valid UTF-8 cube LUT"))?;
    cube_params(&source).map_err(|reason| format!("failed to read {path}: {reason}"))
}

/// [`parse_cube_file`]'s answer for a file's text.
pub(crate) fn cube_params(source: &str) -> Result<String, String> {
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    Ok(read_cube(source)?.params_json())
}

/// The params object for a 3D table this crate BUILT rather than read from a
/// `.cube` file — an ICC look baked by `icc_lookup` — through the same
/// [`CubeFile::params_json`] writer, so the stored shape has one author.
/// `size` is stored and `source_size` reported (the grid the source itself
/// declared, at least `size`); the domain is the default [0, 1]; `title` is
/// truncated to [`MAX_TITLE_CHARS`] and omitted when empty. `table` holds
/// `size³` RGB triples, red fastest.
pub(crate) fn lookup_params_json(
    title: &str,
    size: usize,
    source_size: usize,
    table: &[f32],
) -> String {
    let title: String = title.chars().take(MAX_TITLE_CHARS).collect();
    let mut stored = vec![0; base64_len(4 * table.len())];
    blood::lut_stored(table, &mut stored);
    CubeFile {
        three_d: true,
        size,
        source_size,
        domain_min: [0.0; 3],
        domain_max: [1.0; 3],
        table: ascii(stored),
        title: (!title.is_empty()).then_some(title),
    }
    .params_json()
}

/// Everything one `.cube` file declares, each domain corner (`adjust_lut.domain_number`) and the table in their stored form.
struct CubeFile {
    three_d: bool,
    size: usize,
    source_size: usize,
    domain_min: [f64; 3],
    domain_max: [f64; 3],
    table: String,
    title: Option<String>,
}

impl CubeFile {
    /// The stored params object.
    fn params_json(self) -> String {
        let mut params = Map::new();
        params.insert(
            "kind".into(),
            Value::String(if self.three_d { "3d" } else { "1d" }.into()),
        );
        params.insert("size".into(), Value::from(self.size));
        params.insert("source_size".into(), Value::from(self.source_size));
        params.insert("domain_min".into(), Value::from(self.domain_min.to_vec()));
        params.insert("domain_max".into(), Value::from(self.domain_max.to_vec()));
        params.insert("table".into(), Value::String(self.table));
        if let Some(title) = self.title {
            params.insert("title".into(), Value::String(title));
        }
        Value::Object(params).to_string()
    }
}

/// Parses the text of a `.cube` file and resamples it to the storage cap.
fn read_cube(source: &str) -> Result<CubeFile, String> {
    let mut facts = [CubeFacts::default()];
    let read = |context, refusal| blood::cube_read(source.as_bytes(), &mut facts, context, refusal);
    let table = laid(read)?.bytes;
    let [facts] = facts;
    let [start, end] = facts.title;
    // `{:e}` because the values that reach here are enormous by
    // definition, and a 90-digit literal is not a message.
    let unheld = |what| {
        let corner = facts.corner;
        format!("{what} {corner:e} is outside the range a stored domain can hold")
    };
    let misread = |why| {
        let (line, field) = (facts.source_size, &source[start..end]);
        format!("line {line}: `{field}` is not {why}")
    };
    match facts.odd {
        0 => {}
        1 => return Err(unheld("DOMAIN_MIN")),
        2 => return Err(unheld("DOMAIN_MAX")),
        3 => return Err(misread("a number")),
        _ => return Err(misread("finite")),
    }
    Ok(CubeFile {
        three_d: facts.three_d != 0,
        size: facts.size,
        source_size: facts.source_size,
        domain_min: facts.domain_min,
        domain_max: facts.domain_max,
        table: ascii(table),
        title: (facts.has_title != 0).then(|| source[start..end].to_owned()),
    })
}

// ------------------------------------------------------------- the memo --

/// One memo slot's payload: the meta it was parsed from and the parsed
/// adjustment, held by the resident-cache registry (13B-6: the slot keeps a
/// `cache_registry::Ticket`, so the registry's byte bound covers the tables
/// and may evict one; an evicted slot is a miss and parses again).
type MemoPayload = (String, Adjustment);

/// One memo slot: the sampled prehash, the meta's length and the payload's
/// ticket.
type MemoEntry = (u64, usize, Ticket<MemoPayload>);

static MEMO: OnceLock<Mutex<Vec<MemoEntry>>> = OnceLock::new();

/// Visits retained LUT payloads under the memo lock. The ordinary parser's
/// poison policy is unchanged; diagnostics recover the lock to count/evict it.
pub(crate) fn record_cached_resources(inventory: &mut crate::resources::Inventory) {
    let Some(memo) = MEMO.get() else { return };
    let payloads: Vec<_> = memo
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .filter_map(|(_, _, ticket)| ticket.peek())
        .collect();
    for payload in &payloads {
        record_payload(payload, inventory);
    }
    // The pins outlive the walk: an eviction cannot free an address the
    // inventory still keys on.
    for payload in payloads {
        inventory.pin(payload);
    }
}

/// One slot's allocations (the report's `lut_cache`, and its registry size).
fn record_payload((meta, adjustment): &MemoPayload, inventory: &mut crate::resources::Inventory) {
    inventory.string(meta, "lut_cache", true);
    match adjustment {
        Adjustment::ColorLookup(lut) => {
            inventory.object(&**lut, "lut_cache", true);
            inventory.object(&*lut.table, "lut_cache", true);
            inventory.vec(&lut.table, "lut_cache", true);
        }
        Adjustment::Curves(value) => inventory.object(&**value, "lut_cache", true),
        Adjustment::HueSaturation(value) => {
            inventory.counted(&**value, "lut_cache", true);
            inventory.vec(value.table(), "lut_cache", true);
        }
        Adjustment::ColorBalance(value) => inventory.object(&**value, "lut_cache", true),
        Adjustment::BlackAndWhite(value) => inventory.counted(&**value, "lut_cache", true),
        Adjustment::SelectiveColor(value) => inventory.object(&**value, "lut_cache", true),
        Adjustment::ShadowsHighlights(value) => inventory.object(&**value, "lut_cache", true),
        Adjustment::GradientMap(value) => {
            inventory.object(&**value, "lut_cache", true);
            value.record_cached_resources(inventory);
        }
        // Every remaining parsed variant is inline. Calibrated's optional
        // pipeline is bound after memo lookup, never retained in this cache.
        _ => {}
    }
}

/// Drops disposable parsed tables; concurrent interpreters keep their Arcs.
pub(crate) fn evict_cached_resources() {
    if let Some(memo) = MEMO.get() {
        memo.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
    }
}

/// Whether slot `entry` holds `meta` (prehash `key`): the prehash and length
/// narrow, a full string comparison confirms. An evicted slot holds nothing.
fn holds(entry: &MemoEntry, key: u64, meta: &str) -> bool {
    entry.0 == key && entry.1 == meta.len() && entry.2.peek().is_some_and(|p| p.0 == meta)
}

/// [`Adjustment::from_meta`]'s memoized path for a big meta (module doc).
/// Transparent: the same string always yields the same adjustment, and a
/// poisoned lock simply parses again.
pub(crate) fn memoized(meta: &str, parse: fn(&str) -> Option<Adjustment>) -> Option<Adjustment> {
    let memo = MEMO.get_or_init(|| Mutex::new(Vec::new()));
    let key = prehash(meta);
    if let Ok(mut entries) = memo.lock() {
        // Slots whose tables the registry evicted go first: they hold nothing.
        entries.retain(|(_, _, ticket)| ticket.is_live());
        if let Some(i) = entries.iter().position(|entry| holds(entry, key, meta)) {
            // Moved to the back, so eviction is genuinely LEAST RECENTLY
            // USED: a document whose layers outnumber the memo then keeps
            // the ones it is actually walking rather than the ones it
            // happened to parse first.
            let hit = entries.remove(i);
            let parsed = hit.2.get().map(|payload| payload.1.clone());
            entries.push(hit);
            if parsed.is_some() {
                return parsed;
            }
        }
    }
    // Parsed OUTSIDE the lock: two documents opening at once should not
    // serialize on each other. Registered outside it too (`cache_registry`).
    let parsed = parse(meta)?;
    let payload = Arc::new((meta.to_string(), parsed.clone()));
    let mut sizing = crate::resources::Inventory::default();
    record_payload(&payload, &mut sizing);
    let ticket = retain(CacheClass::Lut, &payload, sizing.cache_bytes());
    if let Ok(mut entries) = memo.lock() {
        if !entries.iter().any(|entry| holds(entry, key, meta)) {
            while entries.len() >= MEMO_CAPACITY {
                entries.remove(0);
            }
            entries.push((key, meta.len(), ticket));
        }
    }
    Some(parsed)
}

/// FNV-1a over the length, the first and last 64 bytes, and every 4096th
/// byte — cheap on a 575 KB string, and only ever a candidate filter: a hit
/// is confirmed by a full string comparison.
fn prehash(meta: &str) -> u64 {
    fn mix(hash: u64, b: u8) -> u64 {
        (hash ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    }
    let bytes = meta.as_bytes();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes.len().to_le_bytes() {
        hash = mix(hash, b);
    }
    for &b in &bytes[..bytes.len().min(64)] {
        hash = mix(hash, b);
    }
    for &b in &bytes[bytes.len().saturating_sub(64)..] {
        hash = mix(hash, b);
    }
    for i in (0..bytes.len()).step_by(4096) {
        hash = mix(hash, bytes[i]);
    }
    hash
}

// ----------------------------------------------------------- base64 ------

/// The characters of `len` bytes.
fn base64_len(len: usize) -> usize {
    len.div_ceil(3) * 4
}

/// What Blood wrote in the base64 alphabet, as text.
fn ascii(text: Vec<u8>) -> String {
    String::from_utf8(text).unwrap_or_default()
}

/// Standard base64 with padding — a few lines rather than a new dependency
/// (`core/Cargo.toml` is deliberately untouched by this feature).
pub(crate) fn base64_encode(bytes: &[u8]) -> String {
    let mut out = vec![0; base64_len(bytes.len())];
    blood::base64_encode(bytes, &mut out);
    ascii(out)
}

/// The inverse. ASCII whitespace is skipped (a host may wrap the string);
/// any other character outside the alphabet, or a length that is not a whole
/// number of 4-character groups, is `None`.
pub(crate) fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = vec![0; s.len() / 4 * 3];
    let (mut len, mut found) = (0, false);
    blood::base64_decode(s.as_bytes(), &mut out, &mut len, &mut found);
    out.truncate(len);
    found.then_some(out)
}

impl CubeLut {
    pub(crate) fn is_identity(&self) -> bool {
        self.strength == 0.0 || self.no_lut
    }
    pub(crate) fn record_resources(&self, inventory: &mut crate::resources::Inventory) {
        inventory.object(&*self.table, "precision_adjustment", false);
        inventory.vec(&self.table, "precision_adjustment", false);
    }
}
