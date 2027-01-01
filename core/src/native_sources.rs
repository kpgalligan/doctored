//! Native immutable source assets and per-layer dependency records.
//!
//! Byte v14 / typed v15 use `RSRC`, u32 asset count, then each asset's
//! u32 ASCII identity length/identity, u32 ICC length/bytes, u32 width/height,
//! u64 PNG length/PNG. Original depth equals document depth. Each binding is
//! u32 postorder layer index, u32 asset index, u8 filter (nearest/bilinear/
//! bicubic/Lanczos3=0/1/2/3), three zero reserved bytes and six f64 affine
//! coefficients. Old assets migrate with revision_id=identity and no links.
//!
//! Byte v16 / typed v17 insert an ASCII revision slot and four bytes
//! (actual original depth 8/16, three reserved zeros) after each asset identity.
//! After each binding's affine they append u8 linked 0/1; a linked binding adds
//! a u32 UTF-8 absolute-path slot (at most 16 KiB, no NUL) and 64 lowercase ASCII
//! hex SHA256 bytes. Paths/fingerprints describe the last explicitly accepted
//! dependency; the core never reads them. Cached original PNGs and usable
//! fallback records are always embedded, even for linked dependencies.
//!
//! Shared assets deduplicate by immutable allocation identity; distinct content
//! revisions may share a stable source identity. Duplicate(identity,revision)
//! asset records and duplicate binding targets refuse. All profiles, original
//! depths, references, dependency fields and capacities preflight before pixels
//! decode. Source-free byte/typed files keep v10/v13; legacy-compatible retained
//! assets may continue writing v14/v15 without losing any model state.
//!
//! Byte v18 / typed v19 retain v16/v17 framing and append after each asset PNG
//! a u8 RAW-present flag. A RAW asset adds u32 encoded-payload index and a u32
//! UTF-8 descriptor slot (64 KiB maximum), containing versioned effective recipe
//! and decoder identity. Its developed master must be genuine RGBA16. After the
//! bindings comes `RRAW`, u32 payload count, then u64 byte length and untouched
//! original encoded RAW bytes per payload (256 MiB each, 512 MiB aggregate).
//! Payload allocation identity deduplicates originals across recipe revisions.
//! No decoder is consulted on reopen: both developed master and fallback retain
//! their saved samples even when the original camera decoder is unavailable.
//!
//! Byte v21 / typed v22 begin the source tail with u32 base version16/17,
//! followed by the unchanged advanced RSRC pixel/binding body (without RRAW).
//! `ATCH`, u32 asset count, then exactly one positional record per asset:
//! u8 RAW presence; when present u32 RBIN reference + u32 JSON length/RAW JSON;
//! u8 generic presence; when present u32 JSON length/envelope + u32 reference
//! count + ordered u32 RBIN references. `RBIN`, u32 blob count, then repeated
//! u64 length/verbatim bytes completes the source tail. One pool deduplicates
//! RAW and generic resource allocations together. Every reference is in range,
//! every pool entry is used, manifest lengths match, and the shared aggregate
//! is 1 GiB (formerly 512 MiB; 256MiB/blob). An attachment holds one to 16
//! references (formerly four); a pool over 512 MiB or an attachment over
//! four needs word 79 (`raw_locals_native`). Generic resourceIDs are unique;
//! references may alias.
//! SHA256 is host-verified metadata, as in older RAW files: the core validates
//! syntax/length/framing, never invokes a codec or cryptographic interpretation.
//! The host must check original bytes before explicit re-decode. Unknown generic
//! kinds/state versions retain cached pixels without authorizing interpretation.
//! Typed22 appends ADSC even with zero descriptions; artwork-free source tables
//! and existing v20 wrappers retain the older compatible writers when possible.
//! `raw_local_masks` reserves a known generic attachment contract: state v1
//! lists ordered node IDs and matching full-RAW dimensions; each resource is
//! `RZLM`, u32LE version1/width/height and exactly width*height u16LE samples.
//! Known mask records are preflighted before PNG decode and share RBIN storage
//! with mask handles. Unknown state/binary versions stay opaque and preserve
//! cached rendering; materializing or editing their coverage explicitly refuses.
//!
//! Byte v23 / typed v24 (written until 2026-10-10, read still) reuse the
//! v21/v22 prefix, RSRC and ATCH, and the same RBIN pool, and append `LFLT`
//! after RBIN: u32 binding count (exactly RSRC's binding count), then one
//! positional u8 presence slot per binding. A present slot adds u32 UTF-8 JSON
//! length/descriptor (at most 64 KiB), u32 mask-ref count (at most 16) and
//! that many u32 RBIN references; UINT32_MAX means unmasked. At least one slot
//! is present. Typed24 ends with ADSC even when empty.
//!
//! Smart objects, Stack Mode and live filters were removed on 2026-10-10
//! (`designs/convert-to-smart-object-status.md`). Their words and tables are
//! still READ, never written: words 65/66 (and 73/68, float contents) and
//! the `SOCT` table, words 69/70 and the `SOSM` table, and the v23/v24 `LFLT`
//! table are bounds-checked and skipped ([`skip_contents_table`],
//! [`skip_stack_mode_table`], `native_source_resources`). A binding whose
//! asset had contents, or whose `LFLT` slot was present, is DROPPED
//! ([`Binding::dropped`]): its layer keeps its stored pixels, as a
//! `rasterize` source edit leaves them, and the nested documents and filter
//! masks are discarded undecoded.
//!
//! An asset's profile-refusal sentence is not in any of these bodies:
//! it rides in the conditional `RSPR` table (`source_refusal_native.rs`,
//! words 56/57), keyed by the positional RSRC asset index, which attaches it
//! to [`PendingAsset::profile_refusal`] before any PNG decodes.
//!
//! An asset's advanced depth byte may be 32 (in a typed or a byte file): a
//! 32-bit float master, whose u64 length/payload slot holds `w · h · 16`
//! raw LE f32 RGBA bytes instead of a PNG
//! (`float_native::put_samples`). It is admitted only when the file declares
//! word 67 (typed) or 72 (byte) (`float_native`, `float_masters`), and its
//! length must equal `w · h · 16` exactly. Such an asset carries a RAW record
//! (the v19 flag or the v22 `ATCH` slot) only when the typed file also
//! declares word 78 (`float_raw_masters`): a 32-bit float (linear)
//! Camera RAW development. No byte file does.
//!
//! `native_sources*.rs` stores deduplicated assets/bindings in byte v16 or typed v17 when needed;
//! compatible v14/v15 and source-free v10/v13 writers remain.
//!
//! The tables' layout, their checks and refusals and the sizes are Blood's, both ways (`blood/native_sources.blood` with its
//! `_assets` and `_raw`, `blood/native_source_resources.blood`). Here and in the files beside this one: what a table names (the
//! file's slices, the masters, the descriptors' JSON), which allocations are one, the decoders and the sink.
use std::sync::Arc;

use crate::blood;
use crate::blood_host::refusable;
use crate::drdc::Reader;
use crate::icc::IccProfile;
use crate::job_control::JobContext;
use crate::native_stream::{put_fields, NativeSink, Payload};
use crate::precision_sampling::GeometryFilter;
use crate::retained_source::{SourceAsset, SourceLink};

#[path = "native_sources_assets.rs"]
mod assets;
#[path = "native_source_resources.rs"]
mod binary;
#[path = "native_sources_byte.rs"]
mod byte;
#[path = "native_sources_precision.rs"]
mod precision;
#[path = "native_sources_raw.rs"]
mod raw;
pub(crate) use assets::{
    byte_source_png_encode_scratch, decoder_cap, png_bound as source_png_encoded_bound,
    put_source_png8, single_image_capacity, source_plane_capacity, Master, SourceTable,
};
pub(crate) use byte::byte_sources;
pub(crate) use precision::precision_sources;
pub(crate) use raw::payload_capacity as raw_capacity;

pub(crate) const BYTE_SOURCE_VERSION: u32 = 14;
pub(crate) const PRECISION_SOURCE_VERSION: u32 = 15;
pub(crate) const BYTE_LINK_VERSION: u32 = 16;
pub(crate) const PRECISION_LINK_VERSION: u32 = 17;
pub(crate) const BYTE_RAW_VERSION: u32 = 18;
pub(crate) const PRECISION_RAW_VERSION: u32 = 19;
pub(crate) const BYTE_RESOURCE_VERSION: u32 = 21;
pub(crate) const PRECISION_RESOURCE_VERSION: u32 = 22;
pub(crate) const BYTE_FILTER_VERSION: u32 = 23;
pub(crate) const PRECISION_FILTER_VERSION: u32 = 24;

/// What stands in a list handed to Blood, or by it, for a length, an index or a take that is absent (`NONE` in
/// `blood/native_sources.blood`).
const NONE: usize = usize::MAX;

pub(crate) fn profile_capacity(bytes: usize, total: &mut u64) -> Result<(), String> {
    refusable(|refusal| blood::native_profile_capacity(bytes, total, refusal)).map(|_| ())
}

pub(crate) struct PendingAsset<'a> {
    pub id: &'a str,
    pub revision_id: &'a str,
    pub depth: u8,
    pub profile: &'a [u8],
    pub dimensions: (u32, u32),
    /// The PNG or f32 body, a span (`native_stream`).
    pub png: Payload<'a>,
    /// Attached by `source_refusal_native::parse`; `None` without RSPR.
    pub profile_refusal: Option<&'a str>,
}
#[derive(Clone)]
pub(crate) struct Binding {
    pub layer: usize,
    pub asset: usize,
    pub transform: crate::source_transform::SourceTransform,
    pub filter: GeometryFilter,
    pub link: Option<Arc<SourceLink>>,
    /// Read from a record that carried removed state (smart-object contents
    /// or a live filter, module doc): validated with the file, then never
    /// materialized, so its layer opens as a plain raster. Always false on
    /// the writer side.
    pub dropped: bool,
}
struct PendingLink<'a> {
    path: &'a str,
    sha256: &'a str,
}
#[derive(Default)]
pub(crate) struct PendingSources<'a> {
    pub assets: Vec<PendingAsset<'a>>,
    pub bindings: Vec<Binding>,
    links: Vec<Option<PendingLink<'a>>>,
    raw: raw::PendingRawTable<'a>,
    binary: binary::PendingResources<'a>,
}

pub(crate) fn valid_id(id: &str) -> bool {
    crate::retained_source::validate_id(id).is_ok()
}

pub(crate) fn validate_binding(
    binding: &Binding,
    source: (u32, u32),
    fallback: (u32, u32),
    offset: (i32, i32),
) -> Result<(), String> {
    let master = Master::new(source, 0);
    let (matrix, place) = (binding.transform.numbers(), [offset.0, offset.1]);
    let size = [fallback.0, fallback.1];
    refusable(|refusal| blood::native_binding_check(&[master], matrix, &place, &size, refusal))
        .map(|_| ())
}

impl<'a> PendingSources<'a> {
    /// Borrow every pixel/profile/dependency payload before allocating its state.
    /// `float_masters` is word 67's (typed) or 72's (byte) claim: only then
    /// may an asset be depth 32. `float_raw_masters` is typed word 78's: only
    /// then may a depth-32 asset carry a RAW record (the byte reader passes
    /// false).
    pub fn parse(
        reader: &mut Reader<'a>,
        records: usize,
        version: u32,
        float_masters: bool,
        float_raw_masters: bool,
    ) -> Result<Self, String> {
        let form = u32::from(float_masters) | u32::from(float_raw_masters) << 1;
        let (takes, [assets, bindings, payloads, references]) =
            reader.lend(|context, cursor, [a, b, p, r], refusal| {
                blood::native_sources_parse(
                    context, cursor, records, version, form, a, b, p, r, refusal,
                )
            })?;
        // Blood has found each of these to be UTF-8.
        let text = |place: usize| std::str::from_utf8(takes[place]).unwrap_or_default();
        let pooled = matches!(
            version,
            BYTE_RESOURCE_VERSION
                | PRECISION_RESOURCE_VERSION
                | BYTE_FILTER_VERSION
                | PRECISION_FILTER_VERSION
        );
        // Without a table of them there are no records, and so no checkpoint for each.
        let has_raw = matches!(version, BYTE_RAW_VERSION | PRECISION_RAW_VERSION);
        let payloads: Vec<_> = payloads.counts.iter().map(|&place| takes[place]).collect();
        let mut out = Self::default();
        let (mut raw, mut binary) = (Vec::new(), Vec::new());
        let mut references = references.counts.into_iter();
        for asset in assets.counts.as_chunks::<12>().0 {
            let &[id, revision, depth, profile, width, height, at, len, payload, original, attached, count] =
                asset;
            let dimensions = (width as u32, height as u32);
            out.assets.push(PendingAsset {
                id: text(id),
                revision_id: text(revision),
                depth: depth as u8,
                profile: takes[profile],
                dimensions,
                png: reader.span(at as u64, len as u64),
                profile_refusal: None,
            });
            let original = (payload != NONE).then(|| (payload, text(original)));
            if pooled {
                let attachment = (attached != NONE)
                    .then(|| (text(attached), references.by_ref().take(count).collect()));
                binary.push((dimensions, original, attachment));
            } else if has_raw {
                raw.push(original);
            }
        }
        for (binding, matrix) in
            (bindings.counts.as_chunks::<6>().0.iter()).zip(bindings.numbers.as_chunks::<6>().0)
        {
            let &[layer, asset, filter, path, sha256, dropped] = binding;
            out.bindings.push(Binding {
                layer,
                asset,
                transform: crate::source_transform::SourceTransform::Affine(*matrix),
                filter: FILTERS[filter],
                link: None,
                dropped: dropped != 0,
            });
            out.links.push((path != NONE).then(|| PendingLink {
                path: text(path),
                sha256: text(sha256),
            }));
        }
        if pooled {
            out.binary = binary::PendingResources::of(binary, payloads);
        } else {
            out.raw = raw::PendingRawTable::of(raw, payloads);
        }
        Ok(out)
    }
    pub fn profiles(&self) -> Result<Vec<Arc<IccProfile>>, String> {
        self.assets
            .iter()
            .map(|a| {
                IccProfile::parse(a.profile)
                    .map(Arc::new)
                    .ok_or_else(|| "invalid embedded source RGB profile".into())
            })
            .collect()
    }
    /// Σ `w · h` over the 32-bit float masters: the reopen
    /// charges them as float rasters.
    pub fn float_master_pixels(&self) -> u64 {
        let masters = self
            .assets
            .iter()
            .map(|a| Master::new(a.dimensions, a.depth.into()));
        assets::pixels(masters)[1]
    }
    /// Whether some 32-bit float master carries a RAW record, in either
    /// table: what typed word 78 claims (`float_native`).
    pub fn float_raw_master_present(&self) -> bool {
        self.assets
            .iter()
            .enumerate()
            .any(|(index, a)| a.depth == 32 && (self.raw.has(index) || self.binary.has_raw(index)))
    }
    /// Word 79's claim over the parsed pool (`raw_locals_native`): its byte
    /// total and the largest attachment's resource count; (0, 0) without one.
    pub(crate) fn raw_locals_claim(&self) -> (u64, usize) {
        self.binary.raw_locals_claim()
    }
    pub fn validate_raw_descriptors(&self) -> Result<(), String> {
        self.raw.validate_descriptors()?;
        self.binary.validate_descriptors()
    }
    pub fn nonpixel_retained_bound(&self) -> u64 {
        let names: Vec<_> = (self.assets.iter())
            .map(|a| {
                let refusal = a.profile_refusal.map_or(0, str::len);
                [a.profile.len(), a.id.len(), a.revision_id.len(), refusal]
            })
            .collect();
        let links: Vec<_> = self.links.iter().flatten().map(|l| l.path.len()).collect();
        // A file has one of the two tables.
        let (mut descriptors, mut payloads) = (Vec::new(), Vec::new());
        self.raw.lengths(&mut descriptors, &mut payloads);
        self.binary.lengths(&mut descriptors, &mut payloads);
        let mut out = 0;
        blood::native_sources_retained(&names, &links, &descriptors, &payloads, &mut out);
        out
    }
    /// Drops every binding of an asset in `assets` (a skipped `SOCT`
    /// entry's, module doc).
    pub fn drop_assets(&mut self, assets: &[usize]) {
        for binding in &mut self.bindings {
            binding.dropped |= assets.contains(&binding.asset);
        }
    }
    /// Each binding's link as the file has it, a dropped binding's too.
    pub(crate) fn links(&self) -> impl Iterator<Item = Option<(&'a str, &'a str)>> + '_ {
        self.links
            .iter()
            .map(|link| link.as_ref().map(|l| (l.path, l.sha256)))
    }
    /// Only after complete native admission: dependencies are metadata, never I/O.
    /// A dropped binding is left out (module doc).
    pub fn materialize_bindings(&self) -> Vec<Binding> {
        self.bindings
            .iter()
            .zip(&self.links)
            .filter(|(binding, _)| !binding.dropped)
            .map(|(binding, link)| {
                let mut out = binding.clone();
                out.link = link.as_ref().map(|l| {
                    Arc::new(SourceLink {
                        path: l.path.into(),
                        sha256: l.sha256.into(),
                    })
                });
                out
            })
            .collect()
    }
}

/// Byte word 65 / typed word 66: the file holds a `SOCT` table (module doc).
pub(crate) const CONTENTS_BYTE_WORD: u32 = 65;
pub(crate) const CONTENTS_PRECISION_WORD: u32 = 66;
/// Byte word 73 / typed word 68: some `SOCT` entry is kind 3, float contents.
pub(crate) const FLOAT_CONTENTS_BYTE_WORD: u32 = 73;
pub(crate) const FLOAT_CONTENTS_PRECISION_WORD: u32 = 68;
/// Byte word 69 / typed word 70: the file holds a `SOSM` table after `SOCT`.
pub(crate) const STACK_MODE_BYTE_WORD: u32 = 69;
pub(crate) const STACK_MODE_PRECISION_WORD: u32 = 70;
/// The refusal of a contents or stack-mode word whose companion is missing.
pub(crate) const CONTENTS_WORD_REFUSAL: &str = "invalid native smart object contents word";

/// Skips the `SOCT` table, checking its framing: a float entry is allowed only under `float_contents`, and an alias only under
/// `aliases`. Answers each entry's asset index and whether some entry was float contents.
pub(crate) fn skip_contents_table(
    reader: &mut Reader<'_>,
    asset_count: usize,
    float_contents: bool,
    aliases: bool,
) -> Result<(Vec<usize>, bool), String> {
    let form = u32::from(float_contents) | u32::from(aliases) << 1;
    let mut float = false;
    let (_, [assets]) = reader.lend(|context, cursor, [assets], refusal| {
        blood::native_contents_skip(
            context,
            cursor,
            asset_count,
            form,
            assets,
            &mut float,
            refusal,
        )
    })?;
    Ok((assets.counts, float))
}

/// Skips the `SOSM` table of a file with `records` layers.
pub(crate) fn skip_stack_mode_table(reader: &mut Reader<'_>, records: usize) -> Result<(), String> {
    reader
        .lend(|context, cursor, [], refusal| {
            blood::native_stack_skip(context, cursor, records, refusal)
        })
        .map(|_| ())
}

/// The filters in the order of their stored codes.
const FILTERS: [GeometryFilter; 4] = [
    GeometryFilter::Nearest,
    GeometryFilter::Bilinear,
    GeometryFilter::Bicubic,
    GeometryFilter::Lanczos3,
];

pub(crate) fn append(
    out: &mut dyn NativeSink,
    bytes: &[u8],
    bound: u64,
    job: JobContext<'_>,
) -> Result<(), String> {
    if out
        .position()
        .checked_add(bytes.len() as u64)
        .is_none_or(|n| n > bound)
    {
        return Err("embedded source encoding exceeds admitted byte bound".into());
    }
    if !out.reserve(bytes.len()) {
        return Err("could not allocate embedded source output".into());
    }
    for chunk in bytes.chunks(64 * 1024) {
        job.check()?;
        out.put(chunk)?;
    }
    Ok(())
}
/// Puts a record laid out in Blood through [`append`].
fn put(
    out: &mut dyn NativeSink,
    layout: impl FnOnce(u64) -> i32,
    own: &[&[u8]],
    bound: u64,
    job: JobContext<'_>,
) -> Result<(), String> {
    let layout = |fields, _| layout(fields);
    put_fields(out, layout, own, |out, bytes| {
        append(out, bytes, bound, job)
    })
}
pub(crate) fn put_asset_header(
    out: &mut dyn NativeSink,
    asset: &SourceAsset,
    advanced: bool,
    bound: u64,
    job: JobContext<'_>,
) -> Result<(), String> {
    let (id, revision) = (asset.id.as_bytes(), asset.revision_id.as_bytes());
    let profile = asset.profile().bytes();
    let lengths = [id.len(), revision.len(), profile.len()];
    let (width, height) = asset.dimensions();
    let layout = |fields| {
        blood::native_asset_header(&lengths, &[width, height], asset.depth(), advanced, fields)
    };
    let own: &[&[u8]] = match advanced {
        true => &[id, revision, profile],
        false => &[id, profile],
    };
    put(out, layout, own, bound, job)
}
pub(crate) fn put_bindings(
    out: &mut dyn NativeSink,
    bindings: &[Binding],
    advanced: bool,
    bound: u64,
    job: JobContext<'_>,
) -> Result<(), String> {
    put(
        out,
        |fields| blood::native_count(bindings.len(), fields),
        &[],
        bound,
        job,
    )?;
    for b in bindings {
        // The filters are declared in the order of their codes, `FILTERS`' order.
        let filter = b.filter as u32;
        let path = b.link.as_ref().map_or(NONE, |link| link.path.len());
        let matrix = b.transform.numbers();
        let layout = |fields| {
            blood::native_binding(b.layer, b.asset, filter, matrix, path, advanced, fields)
        };
        let own = b
            .link
            .as_ref()
            .map(|link| [link.path.as_bytes(), link.sha256.as_bytes()]);
        let own = own.as_ref().map_or(&[][..], |own| own);
        put(out, layout, own, bound, job)?;
    }
    Ok(())
}
