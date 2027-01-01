//! The retained sources' tables of a native file as they were before Phase 4.6: `core/src/native_sources.rs`, its `_assets`, `_raw`
//! and `native_source_resources`, with what names a source, over `native_stream_oracle`'s reader. The descriptors' JSON, a master's
//! pixels and a RAW local's own check are the live code's, which the phase left where they were. Its comments moved with it.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use doctored_core::blood::probe_codecs::{pixel_count, png_sizes};
use doctored_core::blood::probe_native::{self as live, Trace};
use doctored_core::job_control::DrJobControl;
use doctored_core::precision_image::PrecisionStorage;
use doctored_core::precision_sampling::GeometryFilter;
use doctored_core::raw_source::{
    RawDescriptor, RawSource, MAX_RAW_BYTES, MAX_RAW_DESCRIPTOR_BYTES, MAX_RAW_TOTAL_BYTES,
    RAW_DESCRIPTOR_EXPANSION,
};
use doctored_core::source_asset::{SourceAsset, SourceLink};
use doctored_core::source_attachment::{
    AttachmentDescriptor, SourceAttachment, SourceBlob, ATTACHMENT_EXPANSION, MAX_ATTACHMENT_BYTES,
    MAX_ATTACHMENT_RESOURCES,
};
use doctored_core::source_transform::SourceTransform;

use crate::native_stream_oracle::{Payload, Reader};
use crate::source_transform_oracle::bounds as source_bounds;

const MAX_DRDC_LAYERS: u32 = 1024;
const MAX_DRDC_BLOB_LEN: u32 = 16 * 1024 * 1024;
const MAX_DRDC_PNG_LEN: u32 = 1024 * 1024 * 1024;
const MAX_DRDC_DECODED_BYTES: u64 = 1_600_000_000;
const NATIVE_FIXED: u64 = 4 * 1024 * 1024;

fn native_png_encoded_bound(dimensions: (u32, u32)) -> Result<u64, String> {
    png_sizes(dimensions).map(|sizes| sizes[0])
}

pub fn is_native_magic(head: &[u8]) -> bool {
    head.starts_with(b"DRDC") || head.starts_with(b"RZDC")
}

pub fn validate_id(id: &str) -> Result<(), String> {
    if id.is_empty()
        || id.len() > 128
        || !id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
    {
        return Err(
            "source identity must contain 1–128 ASCII letters, digits, hyphens or underscores"
                .into(),
        );
    }
    Ok(())
}

pub fn validate_parts(path: &str, sha256: &str) -> Result<(), String> {
    if !path.starts_with('/') || path.len() > 16 * 1024 || path.contains('\0') {
        return Err("source link requires an absolute path of at most 16 KiB without NUL".into());
    }
    if sha256.len() != 64
        || !sha256
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    {
        return Err(
            "source fingerprint requires exactly 64 lowercase hexadecimal SHA256 characters".into(),
        );
    }
    Ok(())
}

#[derive(Default)]
pub struct ResourceCapacity {
    pointers: HashSet<usize>,
    pub bytes: u64,
}
impl ResourceCapacity {
    pub fn add(&mut self, resource: &SourceBlob) -> Result<(), String> {
        if self.pointers.insert(Arc::as_ptr(resource) as usize) {
            self.add_length(resource.len() as u64)?;
        }
        Ok(())
    }
    pub fn add_length(&mut self, length: u64) -> Result<(), String> {
        if length == 0 || length > MAX_RAW_BYTES {
            return Err("source binary resource exceeds its nonempty 256 MiB limit".into());
        }
        self.bytes = self
            .bytes
            .checked_add(length)
            .ok_or("source resource byte overflow")?;
        if self.bytes > (1 << 30) {
            return Err(
                "retained RAW and source resources exceed the 1 GiB aggregate limit".into(),
            );
        }
        Ok(())
    }
}

pub const BYTE_SOURCE_VERSION: u32 = 14;
pub const PRECISION_SOURCE_VERSION: u32 = 15;
pub const BYTE_LINK_VERSION: u32 = 16;
pub const PRECISION_LINK_VERSION: u32 = 17;
pub const BYTE_RAW_VERSION: u32 = 18;
pub const PRECISION_RAW_VERSION: u32 = 19;
pub const BYTE_RESOURCE_VERSION: u32 = 21;
pub const PRECISION_RESOURCE_VERSION: u32 = 22;
pub const BYTE_FILTER_VERSION: u32 = 23;
pub const PRECISION_FILTER_VERSION: u32 = 24;
const MAX_SOURCE_PROFILE_BYTES: u64 = 4 * MAX_DRDC_BLOB_LEN as u64;

pub fn profile_capacity(bytes: usize, total: &mut u64) -> Result<(), String> {
    if bytes > MAX_DRDC_BLOB_LEN as usize {
        return Err("embedded source profile exceeds its byte limit".into());
    }
    *total = total
        .checked_add(bytes as u64)
        .ok_or("embedded source profile byte overflow")?;
    if *total > MAX_SOURCE_PROFILE_BYTES {
        return Err("embedded source profile aggregate exceeds 64 MiB".into());
    }
    Ok(())
}

pub struct PendingAsset<'a> {
    pub id: &'a str,
    pub revision_id: &'a str,
    pub depth: u8,
    pub profile: &'a [u8],
    pub dimensions: (u32, u32),
    pub png: Payload<'a>,
    pub profile_refusal: Option<&'a str>,
}
#[derive(Clone)]
pub struct Binding {
    pub layer: usize,
    pub asset: usize,
    pub transform: SourceTransform,
    pub filter: GeometryFilter,
    pub link: Option<Arc<SourceLink>>,
    pub dropped: bool,
}
struct PendingLink<'a> {
    path: &'a str,
    sha256: &'a str,
}
#[derive(Default)]
pub struct PendingSources<'a> {
    pub assets: Vec<PendingAsset<'a>>,
    pub bindings: Vec<Binding>,
    links: Vec<Option<PendingLink<'a>>>,
    raw: raw::PendingRawTable<'a>,
    binary: binary::PendingResources<'a>,
}

pub fn valid_id(id: &str) -> bool {
    validate_id(id).is_ok()
}

pub fn validate_binding(
    binding: &Binding,
    source: (u32, u32),
    fallback: (u32, u32),
    offset: (i32, i32),
) -> Result<(), String> {
    if source_bounds(source, binding.transform)? != (offset.0, offset.1, fallback.0, fallback.1) {
        return Err("invalid embedded source transform or fallback extent".into());
    }
    Ok(())
}
fn slot<'a>(reader: &mut Reader<'a>, cap: u32) -> Result<&'a [u8], String> {
    let len = reader.u32()?;
    if len > cap {
        return Err("embedded source slot exceeds its byte limit".into());
    }
    reader.take(len as usize)
}
fn identity<'a>(reader: &mut Reader<'a>) -> Result<&'a str, String> {
    let value = std::str::from_utf8(slot(reader, 128)?)
        .map_err(|_| "embedded source identity is not ASCII")?;
    if !valid_id(value) {
        return Err("invalid embedded source identity or revision".into());
    }
    Ok(value)
}

impl<'a> PendingSources<'a> {
    pub fn parse(
        reader: &mut Reader<'a>,
        records: usize,
        version: u32,
        float_masters: bool,
        float_raw_masters: bool,
    ) -> Result<Self, String> {
        if matches!(
            version,
            BYTE_RESOURCE_VERSION
                | PRECISION_RESOURCE_VERSION
                | BYTE_FILTER_VERSION
                | PRECISION_FILTER_VERSION
        ) {
            let base = reader.u32()?;
            if base
                != if matches!(version, BYTE_RESOURCE_VERSION | BYTE_FILTER_VERSION) {
                    BYTE_LINK_VERSION
                } else {
                    PRECISION_LINK_VERSION
                }
            {
                return Err("invalid binary source base-table version".into());
            }
            let mut sources = Self::parse(reader, records, base, float_masters, float_raw_masters)?;
            let (binary, filtered) = binary::PendingResources::parse(
                reader,
                &sources.assets,
                &sources.bindings,
                matches!(version, BYTE_FILTER_VERSION | PRECISION_FILTER_VERSION),
                float_raw_masters,
            )?;
            sources.binary = binary;
            for (binding, filtered) in sources.bindings.iter_mut().zip(filtered) {
                binding.dropped |= filtered;
            }
            return Ok(sources);
        }
        let has_raw = matches!(version, BYTE_RAW_VERSION | PRECISION_RAW_VERSION);
        let advanced = has_raw || matches!(version, BYTE_LINK_VERSION | PRECISION_LINK_VERSION);
        let owner_depth = match version {
            BYTE_SOURCE_VERSION | BYTE_LINK_VERSION | BYTE_RAW_VERSION => 8,
            PRECISION_SOURCE_VERSION | PRECISION_LINK_VERSION | PRECISION_RAW_VERSION => 16,
            _ => return Err("unsupported native source-table version".into()),
        };
        if reader.take(4)? != b"RSRC" {
            return Err("missing embedded source asset table".into());
        }
        let count = reader.u32()? as usize;
        if count == 0 || count > MAX_DRDC_LAYERS as usize {
            return Err("invalid embedded source asset count".into());
        }
        let mut assets = Vec::with_capacity(count);
        let mut identities = HashSet::new();
        let mut profile_bytes = 0;
        let mut raw = raw::PendingRawTable::default();
        for _ in 0..count {
            let id = identity(reader)?;
            let revision_id = if advanced { identity(reader)? } else { id };
            if !identities.insert((id, revision_id)) {
                return Err("duplicate embedded source identity and revision".into());
            }
            let depth = if advanced {
                let depth = reader.u8()?;
                if !(matches!(depth, 8 | 16) || (depth == 32 && float_masters))
                    || reader.take(3)? != [0, 0, 0]
                {
                    return Err("unsupported embedded source depth or flags".into());
                }
                depth
            } else {
                owner_depth
            };
            let profile = slot(reader, MAX_DRDC_BLOB_LEN)?;
            profile_capacity(profile.len(), &mut profile_bytes)?;
            let dimensions = (reader.u32()?, reader.u32()?);
            pixel_count(dimensions.0, dimensions.1)?;
            let len = reader.u64()?;
            if depth == 32 {
                let exact = (pixel_count(dimensions.0, dimensions.1)? as u64)
                    .checked_mul(16)
                    .ok_or("float native raster byte overflow")?;
                if len != exact {
                    return Err(
                        "float native raster byte length differs from its dimensions".into(),
                    );
                }
            } else if len > u64::from(MAX_DRDC_PNG_LEN) {
                return Err("embedded source PNG exceeds its byte limit".into());
            }
            let png = reader.take_payload(len)?;
            if has_raw {
                raw.parse_record(reader, depth, float_raw_masters)?;
            }
            assets.push(PendingAsset {
                id,
                revision_id,
                depth,
                profile,
                dimensions,
                png,
                profile_refusal: None,
            });
        }
        let count = reader.u32()? as usize;
        if count == 0 || count > records {
            return Err("invalid embedded source binding count".into());
        }
        let mut bindings = Vec::with_capacity(count);
        let mut links = Vec::with_capacity(count);
        let mut targets = HashSet::new();
        let mut used_assets = HashSet::new();
        for _ in 0..count {
            let layer = reader.u32()? as usize;
            let asset = reader.u32()? as usize;
            if layer >= records || asset >= assets.len() || !targets.insert(layer) {
                return Err("invalid or duplicate embedded source reference".into());
            }
            used_assets.insert(asset);
            let filter = match reader.u8()? {
                0 => GeometryFilter::Nearest,
                1 => GeometryFilter::Bilinear,
                2 => GeometryFilter::Bicubic,
                3 => GeometryFilter::Lanczos3,
                _ => return Err("unsupported embedded source sampling filter".into()),
            };
            if reader.take(3)? != [0, 0, 0] {
                return Err("unsupported embedded source flags".into());
            }
            let mut transform = [0.0; 6];
            for value in &mut transform {
                *value = reader.f64()?;
            }
            let link = if advanced {
                match reader.u8()? {
                    0 => None,
                    1 => {
                        let path = std::str::from_utf8(slot(reader, 16 * 1024)?)
                            .map_err(|_| "linked source path is not UTF-8")?;
                        let sha256 = std::str::from_utf8(reader.take(64)?)
                            .map_err(|_| "linked source fingerprint is not ASCII")?;
                        validate_parts(path, sha256)?;
                        Some(PendingLink { path, sha256 })
                    }
                    _ => return Err("invalid linked source presence flag".into()),
                }
            } else {
                None
            };
            bindings.push(Binding {
                layer,
                asset,
                transform: SourceTransform::Affine(transform),
                filter,
                link: None,
                dropped: false,
            });
            links.push(link);
        }
        if used_assets.len() != assets.len() {
            return Err("unreferenced embedded source asset".into());
        }
        if has_raw {
            raw.parse_payloads(reader)?;
        }
        Ok(Self {
            assets,
            bindings,
            links,
            raw,
            binary: binary::PendingResources::default(),
        })
    }
    pub fn float_master_pixels(&self) -> u64 {
        self.assets
            .iter()
            .filter(|a| a.depth == 32)
            .map(|a| u64::from(a.dimensions.0) * u64::from(a.dimensions.1))
            .sum()
    }
    pub fn float_raw_master_present(&self) -> bool {
        self.assets
            .iter()
            .enumerate()
            .any(|(index, a)| a.depth == 32 && (self.raw.has(index) || self.binary.has_raw(index)))
    }
    pub fn raw_locals_claim(&self) -> (u64, usize) {
        self.binary.raw_locals_claim()
    }
    pub fn validate_raw_descriptors(&self) -> Result<(), String> {
        self.raw.validate_descriptors()?;
        self.binary.validate_descriptors()
    }
    pub fn nonpixel_retained_bound(&self) -> u64 {
        self.assets
            .iter()
            .map(|a| {
                4 * a.profile.len() as u64
                    + a.id.len() as u64
                    + a.revision_id.len() as u64
                    + a.profile_refusal.map_or(0, |text| text.len() as u64)
            })
            .sum::<u64>()
            + self
                .links
                .iter()
                .flatten()
                .map(|l| l.path.len() as u64 + 64)
                .sum::<u64>()
            + self.raw.retained_bound()
            + self.binary.retained_bound()
    }
    pub fn drop_assets(&mut self, assets: &[usize]) {
        for binding in &mut self.bindings {
            binding.dropped |= assets.contains(&binding.asset);
        }
    }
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

pub const CONTENTS_BYTE_WORD: u32 = 65;
pub const CONTENTS_PRECISION_WORD: u32 = 66;
pub const FLOAT_CONTENTS_BYTE_WORD: u32 = 73;
pub const FLOAT_CONTENTS_PRECISION_WORD: u32 = 68;
pub const STACK_MODE_BYTE_WORD: u32 = 69;
pub const STACK_MODE_PRECISION_WORD: u32 = 70;
pub const CONTENTS_WORD_REFUSAL: &str = "invalid native smart object contents word";

pub fn skip_contents_table(
    reader: &mut Reader<'_>,
    asset_count: usize,
    float_contents: bool,
    aliases: bool,
) -> Result<(Vec<usize>, bool), String> {
    if reader.take(4)? != b"SOCT" || reader.u32()? != 1 {
        return Err("invalid smart object contents table tag or schema".into());
    }
    let count = reader.u32()? as usize;
    if count == 0 || count > asset_count {
        return Err("invalid smart object contents table count".into());
    }
    let mut assets: Vec<usize> = Vec::with_capacity(count);
    let mut full = Vec::with_capacity(count);
    let mut float = false;
    for _ in 0..count {
        let asset = reader.u32()? as usize;
        if asset >= asset_count || assets.last().is_some_and(|prior| asset <= *prior) {
            return Err("invalid or duplicate smart object contents asset".into());
        }
        let kind = reader.u32()?;
        if aliases && kind == 4 {
            let target = reader.u64()?;
            if !full.iter().any(|&f: &usize| f as u64 == target) {
                return Err("invalid smart object contents alias".into());
            }
        } else {
            if !(kind == 1 || kind == 2 || (float_contents && kind == 3)) {
                return Err("unsupported smart object contents kind".into());
            }
            let length = reader.u64()?;
            if length < 8 || length > reader.remaining() as u64 {
                return Err("smart object contents length is out of range".into());
            }
            if !is_native_magic(&reader.take_payload(length)?.head(4)?) {
                return Err("smart object contents are not a DRDC document".into());
            }
            float |= kind == 3;
            full.push(asset);
        }
        assets.push(asset);
    }
    Ok((assets, float))
}

pub fn skip_stack_mode_table(reader: &mut Reader<'_>, records: usize) -> Result<(), String> {
    if reader.take(4)? != b"SOSM" || reader.u32()? != 1 {
        return Err("invalid stack mode table tag or schema".into());
    }
    let count = reader.u32()? as usize;
    if count == 0 || count > records {
        return Err("invalid stack mode table count".into());
    }
    let mut last = None;
    for _ in 0..count {
        let index = reader.u32()? as usize;
        if index >= records || last.is_some_and(|prior| index <= prior) {
            return Err("invalid or duplicate stack mode record".into());
        }
        if reader.u32()? == 0 {
            return Err("invalid stack mode code".into());
        }
        last = Some(index);
    }
    Ok(())
}

pub fn append(out: &mut Trace, bytes: &[u8], bound: u64, job: &DrJobControl) -> Result<(), String> {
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
        job.checkpoint()?;
        out.put(chunk)?;
    }
    Ok(())
}
pub fn put_slot(
    out: &mut Trace,
    bytes: &[u8],
    bound: u64,
    job: &DrJobControl,
) -> Result<(), String> {
    let len = u32::try_from(bytes.len()).map_err(|_| "embedded source slot length overflow")?;
    append(out, &len.to_le_bytes(), bound, job)?;
    append(out, bytes, bound, job)
}
pub fn put_asset_header(
    out: &mut Trace,
    asset: &SourceAsset,
    advanced: bool,
    bound: u64,
    job: &DrJobControl,
) -> Result<(), String> {
    put_slot(out, asset.id.as_bytes(), bound, job)?;
    if advanced {
        put_slot(out, asset.revision_id.as_bytes(), bound, job)?;
        append(out, &[asset.depth() as u8, 0, 0, 0], bound, job)?;
    }
    put_slot(out, asset.profile().bytes(), bound, job)?;
    let dimensions = asset.dimensions();
    for v in [dimensions.0, dimensions.1] {
        append(out, &v.to_le_bytes(), bound, job)?;
    }
    Ok(())
}
pub fn put_bindings(
    out: &mut Trace,
    bindings: &[Binding],
    advanced: bool,
    bound: u64,
    job: &DrJobControl,
) -> Result<(), String> {
    append(out, &(bindings.len() as u32).to_le_bytes(), bound, job)?;
    for b in bindings {
        append(out, &(b.layer as u32).to_le_bytes(), bound, job)?;
        append(out, &(b.asset as u32).to_le_bytes(), bound, job)?;
        let filter = match b.filter {
            GeometryFilter::Nearest => 0,
            GeometryFilter::Bilinear => 1,
            GeometryFilter::Bicubic => 2,
            GeometryFilter::Lanczos3 => 3,
        };
        append(out, &[filter, 0, 0, 0], bound, job)?;
        let legacy = match b.transform {
            SourceTransform::Affine(matrix) => matrix,
            SourceTransform::Projective(_) => [1., 0., 0., 1., 0., 0.],
        };
        for v in legacy {
            append(out, &v.to_le_bytes(), bound, job)?;
        }
        if advanced {
            append(out, &[u8::from(b.link.is_some())], bound, job)?;
            if let Some(link) = &b.link {
                put_slot(out, link.path.as_bytes(), bound, job)?;
                append(out, link.sha256.as_bytes(), bound, job)?;
            }
        }
    }
    Ok(())
}

// ----------------------------------------------------------------- assets --

pub fn source_plane_capacity(
    dimensions: (u32, u32),
    depth: u8,
    total: &mut u64,
    cap: u64,
) -> Result<(), String> {
    if !matches!(depth, 8 | 16 | 32) {
        return Err("unsupported native source depth".into());
    }
    let bytes = pixel_count(dimensions.0, dimensions.1)? as u64 * (u64::from(depth) / 8) * 4;
    if image::Limits::default()
        .max_alloc
        .is_some_and(|cap| depth == 8 && bytes > cap)
    {
        return Err(too_large_to_keep(dimensions, depth));
    }
    *total = total
        .checked_add(bytes)
        .ok_or("native source pixel byte overflow")?;
    if *total > cap {
        return Err("embedded sources and layer fallbacks exceed the native pixel limit".into());
    }
    Ok(())
}

fn too_large_to_keep(dimensions: (u32, u32), depth: u8) -> String {
    let cap = if depth == 8 {
        image::Limits::default().max_alloc.unwrap_or(u64::MAX)
    } else {
        u64::from(MAX_DRDC_PNG_LEN)
    };
    format!(
        "A {} \u{d7} {} image is too large to keep at {depth} bits: one image holds at most about {} megapixels at that depth, so closing other documents will not help. Use a smaller image.",
        dimensions.0,
        dimensions.1,
        cap / (u64::from(depth) / 8 * 4) / 1_000_000
    )
}

pub fn single_image_capacity(dimensions: (u32, u32), depth: u8) -> Result<(), String> {
    source_plane_capacity(dimensions, depth, &mut 0, MAX_DRDC_DECODED_BYTES)?;
    if png_bound(dimensions, depth)? > u64::from(MAX_DRDC_PNG_LEN) {
        return Err(too_large_to_keep(dimensions, depth));
    }
    Ok(())
}

pub fn png_bound(dimensions: (u32, u32), depth: u8) -> Result<u64, String> {
    if depth == 16 {
        native_png_encoded_bound(dimensions)
    } else if depth == 8 {
        // RGBA8 contributes four data bytes plus a conservative byte per pixel
        // for filters/deflate expansion, with the established 1 MiB fixed margin.
        Ok(pixel_count(dimensions.0, dimensions.1)? as u64 * 5 + 1024 * 1024)
    } else if depth == 32 {
        // A float master's raw payload is exact: 16 bytes per pixel.
        Ok(pixel_count(dimensions.0, dimensions.1)? as u64 * 16)
    } else {
        Err("unsupported native source depth".into())
    }
}

pub fn byte_source_png_encode_scratch(dimensions: (u32, u32)) -> Result<u64, String> {
    Ok(pixel_count(dimensions.0, dimensions.1)? as u64 * 48
        + 16 * u64::from(dimensions.0)
        + NATIVE_FIXED)
}

pub struct SourceTable {
    pub assets: Vec<Arc<SourceAsset>>,
    pub bindings: Vec<Binding>,
    owner_depth: u8,
    pointers: HashMap<usize, usize>,
    keys: HashSet<(String, String)>,
    profile_bytes: u64,
    raw: raw::RawTable,
    binary: binary::ResourceTable,
}
impl SourceTable {
    pub fn new(owner_depth: u8) -> Self {
        Self {
            assets: Vec::new(),
            bindings: Vec::new(),
            owner_depth,
            pointers: HashMap::new(),
            keys: HashSet::new(),
            profile_bytes: 0,
            raw: raw::RawTable::default(),
            binary: binary::ResourceTable::default(),
        }
    }
    pub fn push(&mut self, asset: Arc<SourceAsset>, mut binding: Binding) -> Result<(), String> {
        if let Some(link) = &binding.link {
            validate_parts(&link.path, &link.sha256)?;
        }
        let pointer = Arc::as_ptr(&asset) as usize;
        let next = self.assets.len();
        let index = *self.pointers.entry(pointer).or_insert(next);
        if index == next {
            if !valid_id(&asset.id)
                || !valid_id(&asset.revision_id)
                || !self
                    .keys
                    .insert((asset.id.clone(), asset.revision_id.clone()))
            {
                return Err("invalid or duplicate embedded source identity and revision".into());
            }
            profile_capacity(asset.profile().bytes().len(), &mut self.profile_bytes)?;
            if !matches!(asset.depth(), 8 | 16 | 32)
                || asset
                    .rgba16()
                    .is_some_and(|image| image.storage() != PrecisionStorage::Rgba16Unorm)
                || asset
                    .rgba32()
                    .is_some_and(|image| image.storage() != PrecisionStorage::Rgba32Float)
            {
                return Err("embedded source requires genuine RGBA8 or RGBA16 storage".into());
            }
            // A camera original rides on a u16 master, or in a typed file on
            // a 32-bit float one (word 78, `float_native`); the byte format
            // has no word for the float pair and keeps refusing it.
            if asset.raw.is_some()
                && asset.depth() != 16
                && !(asset.depth() == 32 && self.owner_depth == 16)
            {
                return Err("retained RAW requires a genuine RGBA16 developed master".into());
            }
            self.raw.push(asset.raw.as_ref())?;
            self.binary.push(&asset)?;
            self.assets.push(asset);
        }
        binding.asset = index;
        self.bindings.push(binding);
        Ok(())
    }
    fn advanced(&self) -> bool {
        self.binary.present()
            || self.raw.present()
            || self
                .assets
                .iter()
                .any(|a| a.revision_id != a.id || a.depth() as u8 != self.owner_depth)
            || self.bindings.iter().any(|b| b.link.is_some())
    }
    pub fn version(&self) -> u32 {
        if self.binary.present() {
            return if self.owner_depth == 8 {
                BYTE_RESOURCE_VERSION
            } else {
                PRECISION_RESOURCE_VERSION
            };
        }
        if self.raw.present() {
            return if self.owner_depth == 8 {
                BYTE_RAW_VERSION
            } else {
                PRECISION_RAW_VERSION
            };
        }
        match (self.owner_depth, self.assets.is_empty(), self.advanced()) {
            (8, true, _) => 10,
            (16, true, _) => 13,
            (8, false, false) => BYTE_SOURCE_VERSION,
            (16, false, false) => PRECISION_SOURCE_VERSION,
            (8, false, true) => BYTE_LINK_VERSION,
            _ => PRECISION_LINK_VERSION,
        }
    }
    pub fn validate_fallbacks(
        &self,
        mut fallback: impl FnMut(usize) -> Option<((u32, u32), (i32, i32))>,
    ) -> Result<(), String> {
        for b in &self.bindings {
            let (dimensions, offset) =
                fallback(b.layer).ok_or("embedded source requires raster fallback")?;
            validate_binding(b, self.assets[b.asset].dimensions(), dimensions, offset)?;
        }
        Ok(())
    }
    pub fn pixel_count(&self) -> u64 {
        self.assets
            .iter()
            .map(|a| {
                let (w, h) = a.dimensions();
                u64::from(w) * u64::from(h) * u64::from(a.depth() as u8) / 8
            })
            .sum()
    }
    pub fn preflight(&self, fallback_pixels: u64) -> Result<u64, String> {
        let mut bytes = fallback_pixels
            .checked_mul(4)
            .ok_or("native fallback byte overflow")?;
        if bytes > MAX_DRDC_DECODED_BYTES {
            return Err(
                "embedded sources and layer fallbacks exceed the native pixel limit".into(),
            );
        }
        for asset in &self.assets {
            source_plane_capacity(
                asset.dimensions(),
                asset.depth() as u8,
                &mut bytes,
                MAX_DRDC_DECODED_BYTES,
            )?;
        }
        Ok(bytes)
    }
    pub fn header_bytes(&self) -> u64 {
        if self.assets.is_empty() {
            return 0;
        }
        let advanced = self.advanced();
        12 + if self.binary.present() {
            4 + self.binary.header_bytes()
        } else {
            self.raw.header_bytes()
        } + self
            .bindings
            .iter()
            .map(|b| {
                60 + if advanced {
                    1 + b.link.as_ref().map_or(0, |l| 68 + l.path.len() as u64)
                } else {
                    0
                }
            })
            .sum::<u64>()
            + self
                .assets
                .iter()
                .map(|a| {
                    24 + a.id.len() as u64
                        + a.profile().bytes().len() as u64
                        + if advanced {
                            8 + a.revision_id.len() as u64
                        } else {
                            0
                        }
                })
                .sum::<u64>()
    }
    pub fn extra_nonpixel_retained(&self) -> u64 {
        (if self.binary.present() {
            self.binary.extra_retained_bound()
        } else {
            self.raw.extra_retained_bound()
        }) + self
            .assets
            .iter()
            .map(|a| {
                3 * a.profile().bytes().len() as u64
                    + if self.advanced() {
                        0
                    } else {
                        a.revision_id.len() as u64
                    }
            })
            .sum::<u64>()
    }
    pub fn encode(&self, out: &mut Trace, bound: u64, job: &DrJobControl) -> Result<(), String> {
        if self.assets.is_empty() {
            return Ok(());
        }
        let advanced = self.advanced();
        if self.binary.present() {
            append(
                out,
                &(if self.owner_depth == 8 {
                    BYTE_LINK_VERSION
                } else {
                    PRECISION_LINK_VERSION
                })
                .to_le_bytes(),
                bound,
                job,
            )?;
        }
        append(out, b"RSRC", bound, job)?;
        append(out, &(self.assets.len() as u32).to_le_bytes(), bound, job)?;
        for (index, asset) in self.assets.iter().enumerate() {
            job.checkpoint()?;
            put_asset_header(out, asset, advanced, bound, job)?;
            live::put_pixels(out, asset, bound, job)?;
            if asset.depth() == 8 && out.position() > bound {
                return Err("embedded source encoding exceeds admitted byte bound".into());
            }
            if !self.binary.present() {
                self.raw.encode_record(index, out, bound, job)?;
            }
        }
        put_bindings(out, &self.bindings, advanced, bound, job)?;
        if self.binary.present() {
            self.binary.encode(out, bound, job)
        } else {
            self.raw.encode_payloads(out, bound, job)
        }
    }
}

mod raw {
    use super::*;

    pub fn payload_capacity(length: u64, total: &mut u64) -> Result<(), String> {
        if length == 0 || length > MAX_RAW_BYTES {
            return Err("retained RAW payload exceeds its nonempty 256 MiB limit".into());
        }
        *total = total
            .checked_add(length)
            .ok_or("retained RAW payload byte overflow")?;
        if *total > MAX_RAW_TOTAL_BYTES {
            return Err("retained RAW payload aggregate exceeds 512 MiB".into());
        }
        Ok(())
    }

    struct RawRecord {
        payload: usize,
        raw: Arc<RawSource>,
        descriptor_bytes: usize,
    }
    #[derive(Default)]
    pub struct RawTable {
        records: Vec<Option<RawRecord>>,
        payloads: Vec<Arc<Vec<u8>>>,
        pointers: HashMap<usize, usize>,
        payload_bytes: u64,
    }
    impl RawTable {
        pub fn push(&mut self, raw: Option<&Arc<RawSource>>) -> Result<(), String> {
            let record = if let Some(raw) = raw {
                raw.validate()?;
                let pointer = Arc::as_ptr(&raw.encoded) as usize;
                let next = self.payloads.len();
                let payload = *self.pointers.entry(pointer).or_insert(next);
                if payload == next {
                    payload_capacity(raw.encoded.len() as u64, &mut self.payload_bytes)?;
                    self.payloads.push(raw.encoded.clone());
                }
                Some(RawRecord {
                    payload,
                    raw: raw.clone(),
                    descriptor_bytes: raw.descriptor.encoded_len()?,
                })
            } else {
                None
            };
            self.records.push(record);
            Ok(())
        }
        pub fn present(&self) -> bool {
            !self.payloads.is_empty()
        }
        pub fn header_bytes(&self) -> u64 {
            if !self.present() {
                return 0;
            }
            self.records.len() as u64
                + self
                    .records
                    .iter()
                    .flatten()
                    .map(|r| 8 + r.descriptor_bytes as u64)
                    .sum::<u64>()
                + 8
                + 8 * self.payloads.len() as u64
                + self.payload_bytes
        }
        pub fn extra_retained_bound(&self) -> u64 {
            // The native header estimate already includes one descriptor copy.
            self.records
                .iter()
                .flatten()
                .map(|r| (RAW_DESCRIPTOR_EXPANSION - 1) * r.descriptor_bytes as u64)
                .sum()
        }
        pub fn encode_record(
            &self,
            index: usize,
            out: &mut Trace,
            bound: u64,
            job: &DrJobControl,
        ) -> Result<(), String> {
            if !self.present() {
                return Ok(());
            }
            let record = &self.records[index];
            append(out, &[u8::from(record.is_some())], bound, job)?;
            if let Some(record) = record {
                append(out, &(record.payload as u32).to_le_bytes(), bound, job)?;
                // Only the admitted writer creates one bounded descriptor copy.
                let descriptor = record.raw.descriptor.to_json()?;
                put_slot(out, descriptor.as_bytes(), bound, job)?;
            }
            Ok(())
        }
        pub fn encode_payloads(
            &self,
            out: &mut Trace,
            bound: u64,
            job: &DrJobControl,
        ) -> Result<(), String> {
            if !self.present() {
                return Ok(());
            }
            append(out, b"RRAW", bound, job)?;
            append(out, &(self.payloads.len() as u32).to_le_bytes(), bound, job)?;
            for payload in &self.payloads {
                append(out, &(payload.len() as u64).to_le_bytes(), bound, job)?;
                out.begin_blob(payload.len() as u64)?;
                append(out, payload, bound, job)?;
            }
            Ok(())
        }
    }

    struct PendingRawRecord<'a> {
        payload: usize,
        descriptor: &'a str,
    }
    #[derive(Default)]
    pub struct PendingRawTable<'a> {
        records: Vec<Option<PendingRawRecord<'a>>>,
        payloads: Vec<&'a [u8]>,
    }
    impl<'a> PendingRawTable<'a> {
        pub fn has(&self, index: usize) -> bool {
            self.records.get(index).is_some_and(Option::is_some)
        }
        pub fn parse_record(
            &mut self,
            reader: &mut Reader<'a>,
            depth: u8,
            float_masters: bool,
        ) -> Result<(), String> {
            let record = match reader.u8()? {
                0 => None,
                1 => {
                    if depth != 16 && !(depth == 32 && float_masters) {
                        return Err(
                            "retained RAW requires a genuine RGBA16 developed master".into()
                        );
                    }
                    let payload = reader.u32()? as usize;
                    let descriptor =
                        std::str::from_utf8(slot(reader, MAX_RAW_DESCRIPTOR_BYTES as u32)?)
                            .map_err(|_| "retained RAW descriptor is not UTF-8")?;
                    Some(PendingRawRecord {
                        payload,
                        descriptor,
                    })
                }
                _ => return Err("invalid retained RAW presence flag".into()),
            };
            self.records.push(record);
            Ok(())
        }
        pub fn parse_payloads(&mut self, reader: &mut Reader<'a>) -> Result<(), String> {
            if reader.take(4)? != b"RRAW" {
                return Err("missing retained RAW payload table".into());
            }
            let count = reader.u32()? as usize;
            if count == 0 || count > self.records.len() || count > MAX_DRDC_LAYERS as usize {
                return Err("invalid retained RAW payload count".into());
            }
            let mut total = 0;
            for _ in 0..count {
                let length = reader.u64()?;
                payload_capacity(length, &mut total)?;
                self.payloads.push(reader.take(length as usize)?);
            }
            let mut used = HashSet::new();
            for record in self.records.iter().flatten() {
                if record.payload >= count {
                    return Err("invalid retained RAW payload reference".into());
                }
                used.insert(record.payload);
            }
            if used.len() != count {
                return Err("unreferenced retained RAW payload".into());
            }
            Ok(())
        }
        pub fn validate_descriptors(&self) -> Result<(), String> {
            for record in self.records.iter().flatten() {
                // One bounded descriptor at a time, dropped before validating the
                // next. The typed reader calls this after whole-document admission,
                // which includes the shared recipe expansion bound, before pixels.
                RawDescriptor::parse(record.descriptor)?;
            }
            Ok(())
        }
        pub fn retained_bound(&self) -> u64 {
            self.payloads.iter().map(|p| p.len() as u64).sum::<u64>()
                + self
                    .records
                    .iter()
                    .flatten()
                    .map(|r| RAW_DESCRIPTOR_EXPANSION * r.descriptor.len() as u64)
                    .sum::<u64>()
        }
        pub fn materialize(
            &self,
            job: &DrJobControl,
        ) -> Result<Vec<Option<Arc<RawSource>>>, String> {
            let payloads = self
                .payloads
                .iter()
                .map(|payload| {
                    let mut owned = Vec::new();
                    owned
                        .try_reserve_exact(payload.len())
                        .map_err(|_| "could not allocate retained RAW payload")?;
                    for chunk in payload.chunks(64 * 1024) {
                        job.checkpoint()?;
                        owned.extend_from_slice(chunk);
                    }
                    Ok(Arc::new(owned))
                })
                .collect::<Result<Vec<_>, String>>()?;
            self.records
                .iter()
                .map(|record| {
                    job.checkpoint()?;
                    record
                        .as_ref()
                        .map(|record| {
                            Ok(Arc::new(RawSource {
                                encoded: payloads[record.payload].clone(),
                                descriptor: RawDescriptor::parse(record.descriptor)?,
                            }))
                        })
                        .transpose()
                })
                .collect()
        }
    }
}

mod binary {
    use super::*;

    const MAX_FILTER_DESCRIPTOR: usize = 64 * 1024;
    const MAX_STORED_FILTERS: usize = 16;

    struct Record {
        raw: Option<(Arc<RawSource>, usize)>,
        attachment: Option<(Arc<SourceAttachment>, Vec<usize>)>,
        descriptor_bytes: u64,
    }
    #[derive(Default)]
    pub struct ResourceTable {
        records: Vec<Record>,
        resources: Vec<SourceBlob>,
        indices: HashMap<usize, usize>,
        capacity: ResourceCapacity,
        present: bool,
    }
    impl ResourceTable {
        fn resource(&mut self, data: &SourceBlob) -> Result<usize, String> {
            let pointer = Arc::as_ptr(data) as usize;
            if let Some(index) = self.indices.get(&pointer) {
                return Ok(*index);
            }
            self.capacity.add(data)?;
            let index = self.resources.len();
            self.indices.insert(pointer, index);
            self.resources.push(data.clone());
            Ok(index)
        }
        pub fn push(&mut self, asset: &Arc<SourceAsset>) -> Result<(), String> {
            if asset.raw.is_some()
                && asset
                    .attachment
                    .as_ref()
                    .is_some_and(|a| a.descriptor.kind == "host_media")
            {
                return Err("host media cannot reinterpret a RAW source".into());
            }
            let mut descriptor_bytes = 0;
            let raw = if let Some(raw) = &asset.raw {
                raw.validate()?;
                descriptor_bytes += raw.descriptor.encoded_len()? as u64;
                Some((raw.clone(), self.resource(&raw.encoded)?))
            } else {
                None
            };
            let attachment = if let Some(attachment) = &asset.attachment {
                attachment.validate()?;
                live::local_masks(
                    &attachment.descriptor,
                    &attachment
                        .resources
                        .iter()
                        .map(|r| r.as_slice())
                        .collect::<Vec<_>>(),
                    asset.raw.is_some(),
                    asset.dimensions(),
                )?;
                self.present = true;
                descriptor_bytes += attachment.descriptor.encoded_len()? as u64;
                let references = attachment
                    .resources
                    .iter()
                    .map(|r| self.resource(r))
                    .collect::<Result<_, _>>()?;
                Some((attachment.clone(), references))
            } else {
                None
            };
            self.records.push(Record {
                raw,
                attachment,
                descriptor_bytes,
            });
            Ok(())
        }
        pub fn present(&self) -> bool {
            self.present
        }
        pub fn header_bytes(&self) -> u64 {
            16 + self.capacity.bytes
                + self.resources.len() as u64 * 8
                + self
                    .records
                    .iter()
                    .map(|r| {
                        2 + r.descriptor_bytes
                            + r.raw.as_ref().map_or(0, |_| 8)
                            + r.attachment
                                .as_ref()
                                .map_or(0, |(_, refs)| 8 + 4 * refs.len() as u64)
                    })
                    .sum::<u64>()
        }
        pub fn extra_retained_bound(&self) -> u64 {
            self.records
                .iter()
                .map(|r| r.descriptor_bytes * (ATTACHMENT_EXPANSION - 1))
                .sum::<u64>()
        }
        pub fn encode(
            &self,
            out: &mut Trace,
            bound: u64,
            job: &DrJobControl,
        ) -> Result<(), String> {
            append(out, b"ATCH", bound, job)?;
            append(out, &(self.records.len() as u32).to_le_bytes(), bound, job)?;
            for record in &self.records {
                append(out, &[u8::from(record.raw.is_some())], bound, job)?;
                if let Some((raw, reference)) = &record.raw {
                    append(out, &(*reference as u32).to_le_bytes(), bound, job)?;
                    put_slot(out, raw.descriptor.to_json()?.as_bytes(), bound, job)?;
                }
                append(out, &[u8::from(record.attachment.is_some())], bound, job)?;
                if let Some((attachment, references)) = &record.attachment {
                    put_slot(out, attachment.descriptor.to_json()?.as_bytes(), bound, job)?;
                    append(out, &(references.len() as u32).to_le_bytes(), bound, job)?;
                    for reference in references {
                        append(out, &(*reference as u32).to_le_bytes(), bound, job)?;
                    }
                }
            }
            append(out, b"RBIN", bound, job)?;
            append(
                out,
                &(self.resources.len() as u32).to_le_bytes(),
                bound,
                job,
            )?;
            for resource in &self.resources {
                append(out, &(resource.len() as u64).to_le_bytes(), bound, job)?;
                append(out, resource, bound, job)?;
            }
            Ok(())
        }
    }

    struct PendingRecord<'a> {
        dimensions: (u32, u32),
        raw: Option<(usize, &'a str)>,
        attachment: Option<(&'a str, Vec<usize>)>,
    }
    pub type MaterializedAttachments = (Option<Arc<RawSource>>, Option<Arc<SourceAttachment>>);
    #[derive(Default)]
    pub struct PendingResources<'a> {
        records: Vec<PendingRecord<'a>>,
        resources: Vec<&'a [u8]>,
        pool_bytes: u64,
    }
    fn text_slot<'a>(reader: &mut Reader<'a>, maximum: usize) -> Result<&'a str, String> {
        std::str::from_utf8(slot(reader, maximum as u32)?)
            .map_err(|_| "source descriptor is not UTF-8".into())
    }
    fn present(reader: &mut Reader<'_>) -> Result<bool, String> {
        match reader.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err("invalid source attachment presence flag".into()),
        }
    }
    impl<'a> PendingResources<'a> {
        pub fn has_raw(&self, index: usize) -> bool {
            self.records.get(index).is_some_and(|r| r.raw.is_some())
        }
        pub fn parse(
            reader: &mut Reader<'a>,
            assets: &[PendingAsset<'_>],
            bindings: &[Binding],
            has_live: bool,
            float_raw_masters: bool,
        ) -> Result<(Self, Vec<bool>), String> {
            if reader.take(4)? != b"ATCH" || reader.u32()? as usize != assets.len() {
                return Err("source attachment table must match asset count".into());
            }
            let mut records = Vec::with_capacity(assets.len());
            for asset in assets {
                let raw = if present(reader)? {
                    if asset.depth != 16 && !(asset.depth == 32 && float_raw_masters) {
                        return Err("retained RAW requires genuine u16 master".into());
                    }
                    Some((
                        reader.u32()? as usize,
                        text_slot(reader, MAX_RAW_DESCRIPTOR_BYTES)?,
                    ))
                } else {
                    None
                };
                let attachment = if present(reader)? {
                    let descriptor = text_slot(reader, MAX_ATTACHMENT_BYTES)?;
                    let count = reader.u32()? as usize;
                    if !(1..=MAX_ATTACHMENT_RESOURCES).contains(&count) {
                        return Err(
                            "source attachment reference count exceeds one to sixteen".into()
                        );
                    }
                    let mut references = Vec::with_capacity(count);
                    for _ in 0..count {
                        references.push(reader.u32()? as usize);
                    }
                    Some((descriptor, references))
                } else {
                    None
                };
                records.push(PendingRecord {
                    raw,
                    attachment,
                    dimensions: asset.dimensions,
                });
            }
            if reader.take(4)? != b"RBIN" {
                return Err("missing source binary resource pool".into());
            }
            let count = reader.u32()? as usize;
            let live_bound = if has_live {
                bindings.len() * MAX_STORED_FILTERS
            } else {
                0
            };
            if (!has_live && count == 0)
                || count > assets.len() * (MAX_ATTACHMENT_RESOURCES + 1) + live_bound
                || count
                    > MAX_DRDC_LAYERS as usize * (MAX_ATTACHMENT_RESOURCES + 1 + MAX_STORED_FILTERS)
            {
                return Err("invalid source binary resource count".into());
            }
            let mut capacity = ResourceCapacity::default();
            let mut resources = Vec::with_capacity(count);
            for _ in 0..count {
                let length = reader.u64()?;
                capacity.add_length(length)?;
                resources.push(reader.take(length as usize)?);
            }
            let mut used = HashSet::new();
            for record in &records {
                let references = record
                    .raw
                    .iter()
                    .map(|r| r.0)
                    .chain(record.attachment.iter().flat_map(|a| a.1.iter().copied()));
                for reference in references {
                    if reference >= count {
                        return Err("invalid source binary resource reference".into());
                    }
                    used.insert(reference);
                }
            }
            let mut filtered = vec![false; bindings.len()];
            if has_live {
                if reader.take(4)? != b"LFLT" || reader.u32()? as usize != bindings.len() {
                    return Err("live filter table must match retained binding count".into());
                }
                for flag in &mut filtered {
                    if present(reader)? {
                        text_slot(reader, MAX_FILTER_DESCRIPTOR)?;
                        let count = reader.u32()? as usize;
                        if count > MAX_STORED_FILTERS {
                            return Err("live filter mask reference count exceeds its bound".into());
                        }
                        for _ in 0..count {
                            let reference = reader.u32()?;
                            if reference != u32::MAX {
                                let reference = reference as usize;
                                if reference >= resources.len() {
                                    return Err("invalid live filter mask reference".into());
                                }
                                used.insert(reference);
                            }
                        }
                        *flag = true;
                    }
                }
                if !filtered.contains(&true) {
                    return Err("live-filter native version requires a live filter record".into());
                }
            }
            if used.len() != count {
                return Err("unreferenced source binary resource".into());
            }
            let pool_bytes = capacity.bytes;
            Ok((
                Self {
                    records,
                    resources,
                    pool_bytes,
                },
                filtered,
            ))
        }
        pub fn raw_locals_claim(&self) -> (u64, usize) {
            let most = self
                .records
                .iter()
                .filter_map(|r| r.attachment.as_ref().map(|a| a.1.len()))
                .max()
                .unwrap_or(0);
            (self.pool_bytes, most)
        }
        pub fn validate_descriptors(&self) -> Result<(), String> {
            for record in &self.records {
                if let Some((_, text)) = record.raw {
                    RawDescriptor::parse(text)?;
                }
                if let Some((text, references)) = &record.attachment {
                    let descriptor = AttachmentDescriptor::parse(text)?;
                    if record.raw.is_some() && descriptor.kind == "host_media" {
                        return Err("host media cannot reinterpret a RAW source".into());
                    }
                    if descriptor.resources.len() != references.len()
                        || descriptor
                            .resources
                            .iter()
                            .zip(references)
                            .any(|(info, reference)| {
                                info.byte_length != self.resources[*reference].len() as u64
                            })
                    {
                        return Err(
                            "source attachment manifest disagrees with binary references".into(),
                        );
                    }
                    live::local_masks(
                        &descriptor,
                        &references
                            .iter()
                            .map(|r| self.resources[*r])
                            .collect::<Vec<_>>(),
                        record.raw.is_some(),
                        record.dimensions,
                    )?;
                }
            }
            Ok(())
        }
        pub fn retained_bound(&self) -> u64 {
            self.resources.iter().map(|r| r.len() as u64).sum::<u64>()
                + self
                    .records
                    .iter()
                    .map(|r| {
                        r.raw.as_ref().map_or(0, |(_, s)| s.len() as u64)
                            + r.attachment.as_ref().map_or(0, |(s, _)| s.len() as u64)
                    })
                    .sum::<u64>()
                    * ATTACHMENT_EXPANSION
        }
        pub fn materialize(
            &self,
            job: &DrJobControl,
        ) -> Result<Vec<MaterializedAttachments>, String> {
            let mut referenced = vec![false; self.resources.len()];
            for record in &self.records {
                for index in record
                    .raw
                    .iter()
                    .map(|r| r.0)
                    .chain(record.attachment.iter().flat_map(|a| a.1.iter().copied()))
                {
                    referenced[index] = true;
                }
            }
            let resources = self
                .resources
                .iter()
                .zip(referenced)
                .map(|(resource, referenced)| {
                    if !referenced {
                        return Ok(None);
                    }
                    let mut bytes = Vec::with_capacity(resource.len());
                    for chunk in resource.chunks(64 * 1024) {
                        job.checkpoint()?;
                        bytes.extend_from_slice(chunk);
                    }
                    Ok(Some(Arc::new(bytes)))
                })
                .collect::<Result<Vec<_>, String>>()?;
            let blob = |index: usize| -> Result<SourceBlob, String> {
                resources[index]
                    .clone()
                    .ok_or_else(|| "invalid source binary resource reference".into())
            };
            let attachments = self
                .records
                .iter()
                .map(|record| {
                    job.checkpoint()?;
                    let raw = record
                        .raw
                        .map(|(index, text)| {
                            Ok::<_, String>(Arc::new(RawSource {
                                encoded: blob(index)?,
                                descriptor: RawDescriptor::parse(text)?,
                            }))
                        })
                        .transpose()?;
                    let attachment = record
                        .attachment
                        .as_ref()
                        .map(|(text, indices)| {
                            Ok::<_, String>(Arc::new(SourceAttachment {
                                descriptor: AttachmentDescriptor::parse(text)?,
                                resources: indices
                                    .iter()
                                    .map(|i| blob(*i))
                                    .collect::<Result<_, _>>()?,
                            }))
                        })
                        .transpose()?;
                    Ok((raw, attachment))
                })
                .collect::<Result<Vec<_>, String>>()?;
            Ok(attachments)
        }
    }
}

// ------------------------------------------------------- what the tests ask --

/// `work` over the reader of `input`, past its first bytes, and the reader after it, as `live::parse` answers it.
fn over<T>(
    input: live::Input,
    from: u64,
    work: impl FnOnce(&mut Reader) -> Result<T, String>,
) -> (live::Read<T>, u64) {
    use crate::native_stream_oracle::NativeFile;
    let run = |mut reader: Reader| {
        reader.take_payload(from)?;
        let made = work(&mut reader)?;
        let after = live::After {
            remaining: reader.remaining(),
            held: reader.held_bytes(),
        };
        Ok((made, after))
    };
    let (file, path, cut) = match input {
        live::Input::Bytes(bytes) => return (run(Reader::new(bytes)), 0),
        live::Input::Typed { path, limit, cut } => (NativeFile::open(path, limit, 0), path, cut),
        live::Input::Byte { path, cut } => (NativeFile::open_byte(path), path, cut),
    };
    let file = match file {
        Ok(file) => file,
        Err(why) => return (Err(why), 0),
    };
    if let Some(length) = cut {
        let file = std::fs::OpenOptions::new().write(true).open(path);
        file.and_then(|file| file.set_len(length)).unwrap();
    }
    (run(Reader::over_file(&file)), file.reads.get())
}

fn parsed<'a>(reader: &mut Reader<'a>, q: live::Question) -> Result<PendingSources<'a>, String> {
    PendingSources::parse(reader, q.records, q.version, q.claims[0], q.claims[1])
}

fn owned(link: Option<&Arc<SourceLink>>) -> Option<(String, String)> {
    link.map(|link| (link.path.clone(), link.sha256.clone()))
}

impl PendingSources<'_> {
    fn tables(&self) -> Result<live::Tables, String> {
        let assets = self.assets.iter().map(|a| {
            Ok(live::AssetRead {
                id: a.id.into(),
                revision: a.revision_id.into(),
                depth: a.depth,
                profile: a.profile.to_vec(),
                dimensions: a.dimensions,
                pixels: a.png.head(a.png.len() as usize)?,
            })
        });
        let assets = assets.collect::<Result<_, String>>()?;
        let (pool, most) = self.raw_locals_claim();
        let descriptors = self.validate_raw_descriptors();
        let originals = self.originals(&DrJobControl::default()).and_then(|made| {
            let each = made.into_iter().map(|(raw, attachment)| {
                let raw = match raw {
                    Some(raw) => Some((raw.encoded.to_vec(), raw.descriptor.to_json()?)),
                    None => None,
                };
                let attachment = match attachment {
                    Some(a) => Some((
                        a.resources.iter().map(|r| r.to_vec()).collect(),
                        a.descriptor.to_json()?,
                    )),
                    None => None,
                };
                Ok((raw, attachment))
            });
            each.collect()
        });
        Ok(live::Tables {
            assets,
            kept: (self.materialize_bindings().iter())
                .map(|b| (b.layer, owned(b.link.as_ref())))
                .collect(),
            bindings: (self.bindings.iter().zip(&self.links))
                .map(|(b, link)| live::BindingRead {
                    layer: b.layer,
                    asset: b.asset,
                    transform: match b.transform {
                        SourceTransform::Affine(matrix) => matrix.map(f64::to_bits),
                        SourceTransform::Projective(_) => [0; 6],
                    },
                    filter: b.filter as u8,
                    link: link.as_ref().map(|l| (l.path.into(), l.sha256.into())),
                    dropped: b.dropped,
                })
                .collect(),
            originals,
            descriptors,
            sizes: [
                self.nonpixel_retained_bound(),
                self.float_master_pixels(),
                pool,
                most as u64,
            ],
            float_original: self.float_raw_master_present(),
        })
    }

    /// The start of `decode_assets`, and what it gives each asset of them.
    fn originals(
        &self,
        job: &DrJobControl,
    ) -> Result<Vec<binary::MaterializedAttachments>, String> {
        let raw = self.raw.materialize(job)?;
        let binary = self.binary.materialize(job)?;
        let of = |index: usize| {
            (
                binary
                    .get(index)
                    .and_then(|r| r.0.clone())
                    .or_else(|| raw.get(index).cloned().flatten()),
                binary.get(index).and_then(|r| r.1.clone()),
            )
        };
        Ok((0..self.assets.len()).map(of).collect())
    }
}

pub fn parse(input: live::Input, q: live::Question) -> (live::Read<live::Tables>, u64) {
    over(input, q.from, |reader| parsed(reader, q)?.tables())
}

/// The parse with nothing copied out of it: how many assets and what the table holds.
pub fn parse_alone(input: live::Input, q: live::Question) -> (live::Read<(usize, u64)>, u64) {
    over(input, q.from, |reader| {
        let made = parsed(reader, q)?;
        Ok((made.assets.len(), made.nonpixel_retained_bound()))
    })
}

pub fn copies(input: &[u8], q: live::Question, job: &DrJobControl) -> Result<usize, String> {
    let (made, _) = over(live::Input::Bytes(input), q.from, |reader| {
        Ok(parsed(reader, q)?.originals(job)?.len())
    });
    made.map(|(count, _)| count)
}

pub fn skip_contents(
    input: live::Input,
    assets: usize,
    float: bool,
    aliases: bool,
) -> (live::Read<(Vec<usize>, bool)>, u64) {
    over(input, 0, |reader| {
        skip_contents_table(reader, assets, float, aliases)
    })
}

pub fn skip_stack(input: live::Input, records: usize) -> (live::Read<()>, u64) {
    over(input, 0, |reader| skip_stack_mode_table(reader, records))
}

fn table(depth: u8, bound: &[live::Bound]) -> Result<SourceTable, String> {
    let mut table = SourceTable::new(depth);
    for b in bound {
        table.push(
            b.asset.clone(),
            Binding {
                layer: b.layer,
                asset: 0,
                transform: b.transform,
                filter: b.filter,
                link: b.link.clone(),
                dropped: false,
            },
        )?;
    }
    Ok(table)
}

pub fn table_sizes(
    depth: u8,
    bound: &[live::Bound],
    fallback: u64,
) -> Result<live::TableSizes, String> {
    let table = table(depth, bound)?;
    Ok((
        table.version(),
        table.header_bytes(),
        table.extra_nonpixel_retained(),
        table.pixel_count(),
        table.preflight(fallback),
    ))
}

pub fn encode(
    depth: u8,
    bound: &[live::Bound],
    out: &mut Trace,
    most: u64,
    job: &DrJobControl,
) -> Result<(), String> {
    table(depth, bound)?.encode(out, most, job)
}

pub fn raw_capacity(bytes: u64, total: &mut u64) -> Result<(), String> {
    raw::payload_capacity(bytes, total)
}
