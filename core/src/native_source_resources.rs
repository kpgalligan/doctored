//! One binary pool for RAW/generic resources in v21/v22 (native_sources.rs).
//! The prior advanced RSRC body keeps only pixels/bindings. ATCH owns per-asset
//! descriptors/references; RBIN owns each immutable allocation once. All records
//! are borrowed and preflighted before any pixel decode or payload copy.
//!
//! byte v21 / typed v22 reuse advanced RSRC16/17 pixels/bindings and add per-asset ATCH records
//! plus one deduplicated RBIN pool for RAW and generic resources together. Typed22 also carries
//! ADSC, including its empty form. A byte23/typed24 file (written until 2026-10-10) appends the
//! per-binding LFLT table of live-filter descriptors and RZLM mask references into the same pool.
//! The reader still range-checks every LFLT mask reference and counts it as used, so the pool's
//! every-entry-used check holds, then reports which bindings had a present slot: those are dropped
//! (`native_sources`' module doc), and the blobs only they referenced are never copied. All
//! refs/descriptors/caps preflight before pixel decode; materialization preserves RAW/resource
//! aliases. RAW-only18/19, artwork-only20 and earlier compatible writers remain unchanged.
use super::raw::put_raw_record;
use super::{put, NONE};
use crate::blood;
use crate::job_control::JobContext;
use crate::native_stream::NativeSink;
use crate::raw_source::{RawDescriptor, RawSource};
use crate::source_asset::SourceAsset;
use crate::source_attachment::{
    AttachmentDescriptor, ResourceCapacity, SourceAttachment, SourceBlob,
};
use std::collections::HashMap;
use std::sync::Arc;

struct Record {
    raw: Option<(Arc<RawSource>, usize)>,
    attachment: Option<(Arc<SourceAttachment>, Vec<usize>)>,
    /// `lengths`'s of it.
    lengths: [usize; 3],
}
#[derive(Default)]
pub(super) struct ResourceTable {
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
        let mut lengths = [NONE, NONE, 0];
        let raw = if let Some(raw) = &asset.raw {
            raw.validate()?;
            lengths[0] = raw.descriptor.encoded_len()?;
            Some((raw.clone(), self.resource(&raw.encoded)?))
        } else {
            None
        };
        let attachment = if let Some(attachment) = &asset.attachment {
            attachment.validate()?;
            crate::raw_local_attachment::validate(
                &attachment.descriptor,
                attachment.resources.iter().map(|r| r.as_slice()),
                asset.raw.is_some(),
                asset.dimensions(),
            )?;
            self.present = true;
            lengths[1] = attachment.descriptor.encoded_len()?;
            lengths[2] = attachment.resources.len();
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
            lengths,
        });
        Ok(())
    }
    pub fn present(&self) -> bool {
        self.present
    }
    /// Each record's camera original's descriptor's length, its attachment's and how many references that has.
    pub fn lengths(&self) -> Vec<[usize; 3]> {
        self.records.iter().map(|record| record.lengths).collect()
    }
    /// How many resources the pool has, and their bytes.
    pub fn pool(&self) -> [u64; 2] {
        [self.resources.len() as u64, self.capacity.bytes]
    }
    pub fn encode(
        &self,
        out: &mut dyn NativeSink,
        bound: u64,
        job: JobContext<'_>,
    ) -> Result<(), String> {
        let assets = self.records.len();
        put(
            out,
            |fields| blood::native_attachments_head(assets, fields),
            &[],
            bound,
            job,
        )?;
        for record in &self.records {
            // One descriptor copy at a time.
            match &record.raw {
                Some((raw, reference)) => {
                    let descriptor = raw.descriptor.to_json()?;
                    put_raw_record(out, Some((*reference, &descriptor)), bound, job)?;
                }
                None => put_raw_record(out, None, bound, job)?,
            }
            let (descriptor, references) = match &record.attachment {
                Some((attachment, references)) => {
                    (attachment.descriptor.to_json()?, references.as_slice())
                }
                None => (String::new(), &[][..]),
            };
            let length = match record.attachment {
                Some(_) => descriptor.len(),
                None => NONE,
            };
            let layout = |fields| blood::native_attachment_record(length, references, fields);
            put(out, layout, &[descriptor.as_bytes()], bound, job)?;
        }
        let lengths: Vec<_> = self.resources.iter().map(|r| r.len()).collect();
        let own: Vec<_> = self.resources.iter().map(|r| r.as_slice()).collect();
        put(
            out,
            |fields| blood::native_pool(&lengths, fields),
            &own,
            bound,
            job,
        )
    }
}

struct PendingRecord<'a> {
    dimensions: (u32, u32),
    raw: Option<(usize, &'a str)>,
    attachment: Option<(&'a str, Vec<usize>)>,
}
/// An asset's dimensions, its camera original's place in the pool with its descriptor, and its attachment's descriptor and references.
pub(super) type Read<'a> = (
    (u32, u32),
    Option<(usize, &'a str)>,
    Option<(&'a str, Vec<usize>)>,
);
pub(crate) type MaterializedAttachments = (Option<Arc<RawSource>>, Option<Arc<SourceAttachment>>);
#[derive(Default)]
pub(super) struct PendingResources<'a> {
    records: Vec<PendingRecord<'a>>,
    resources: Vec<&'a [u8]>,
    /// The pool's byte total, as `ResourceCapacity` summed it.
    pool_bytes: u64,
}
impl<'a> PendingResources<'a> {
    /// Whether asset `index` carries a RAW record.
    pub fn has_raw(&self, index: usize) -> bool {
        self.records.get(index).is_some_and(|r| r.raw.is_some())
    }
    /// The tables Blood read: each asset's dimensions, camera original and attachment, and the pool.
    pub fn of(records: Vec<Read<'a>>, resources: Vec<&'a [u8]>) -> Self {
        let record = |(dimensions, raw, attachment)| PendingRecord {
            dimensions,
            raw,
            attachment,
        };
        Self {
            records: records.into_iter().map(record).collect(),
            pool_bytes: resources.iter().map(|r| r.len() as u64).sum(),
            resources,
        }
    }
    /// What word 79 claims (`raw_locals_native::claim`): the pool's byte
    /// total and the largest attachment's reference count.
    pub(super) fn raw_locals_claim(&self) -> (u64, usize) {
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
                crate::raw_local_attachment::validate(
                    &descriptor,
                    references.iter().map(|r| self.resources[*r]),
                    record.raw.is_some(),
                    record.dimensions,
                )?;
            }
        }
        Ok(())
    }
    /// Adds each descriptor's length and each resource's.
    pub fn lengths(&self, descriptors: &mut Vec<usize>, payloads: &mut Vec<usize>) {
        for record in &self.records {
            descriptors.extend(record.raw.iter().map(|(_, text)| text.len()));
            descriptors.extend(record.attachment.iter().map(|(text, _)| text.len()));
        }
        payloads.extend(self.resources.iter().map(|r| r.len()));
    }
    /// Copies each pool entry an ATCH record references, once; an entry
    /// only a skipped LFLT slot referenced is left behind.
    pub fn materialize(&self, job: JobContext<'_>) -> Result<Vec<MaterializedAttachments>, String> {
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
                let mut bytes = crate::precision_image::reserved_vec(resource.len())?;
                for chunk in resource.chunks(64 * 1024) {
                    job.check()?;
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
                job.check()?;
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
