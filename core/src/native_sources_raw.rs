//! Opaque original RAW payloads, independently shared across developed revisions.
//!
//! The native reader never invokes a camera decoder. It preflights every RAW
//! descriptor, reference and encoded length, then copies the original bytes only
//! after document admission. Rendering uses the separately saved RGBA16 master
//! and layer fallback. The descriptor captures effective host development state;
//! reading it does not grant permission to reinterpret any saved pixels.
//!
//! `native_sources_raw.rs` adds deduplicated original payloads in byte v18 / typed v19; earlier
//! compatible writers/readers stay available.
use super::{put, NONE};
use crate::blood;
use crate::blood_host::refusable;
use crate::job_control::JobContext;
use crate::native_stream::NativeSink;
use crate::raw_source::{RawDescriptor, RawSource};
use std::collections::HashMap;
use std::sync::Arc;

pub(crate) fn payload_capacity(length: u64, total: &mut u64) -> Result<(), String> {
    refusable(|refusal| blood::native_raw_capacity(length, total, refusal)).map(|_| ())
}

struct RawRecord {
    payload: usize,
    raw: Arc<RawSource>,
}
#[derive(Default)]
pub(super) struct RawTable {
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
    /// How many payloads there are, and their bytes.
    pub fn payloads(&self) -> [u64; 2] {
        [self.payloads.len() as u64, self.payload_bytes]
    }
    pub fn encode_record(
        &self,
        index: usize,
        out: &mut dyn NativeSink,
        bound: u64,
        job: JobContext<'_>,
    ) -> Result<(), String> {
        if !self.present() {
            return Ok(());
        }
        let Some(record) = &self.records[index] else {
            return put_raw_record(out, None, bound, job);
        };
        // Only the admitted writer creates one bounded descriptor copy.
        let descriptor = record.raw.descriptor.to_json()?;
        put_raw_record(out, Some((record.payload, &descriptor)), bound, job)
    }
    pub fn encode_payloads(
        &self,
        out: &mut dyn NativeSink,
        bound: u64,
        job: JobContext<'_>,
    ) -> Result<(), String> {
        if !self.present() {
            return Ok(());
        }
        let lengths: Vec<_> = self.payloads.iter().map(|p| p.len()).collect();
        let own: Vec<_> = self.payloads.iter().map(|p| p.as_slice()).collect();
        put(
            out,
            |fields| blood::native_raw_payloads(&lengths, fields),
            &own,
            bound,
            job,
        )
    }
}

/// An asset's camera original in either table: the place of its payload and its descriptor.
pub(super) fn put_raw_record(
    out: &mut dyn NativeSink,
    original: Option<(usize, &str)>,
    bound: u64,
    job: JobContext<'_>,
) -> Result<(), String> {
    let (payload, descriptor) = original.unwrap_or((NONE, ""));
    let layout = |fields| blood::native_raw_record(payload, descriptor.len(), fields);
    put(out, layout, &[descriptor.as_bytes()], bound, job)
}

struct PendingRawRecord<'a> {
    payload: usize,
    descriptor: &'a str,
}
#[derive(Default)]
pub(super) struct PendingRawTable<'a> {
    records: Vec<Option<PendingRawRecord<'a>>>,
    payloads: Vec<&'a [u8]>,
}
impl<'a> PendingRawTable<'a> {
    /// Whether asset `index` carries a RAW record.
    pub fn has(&self, index: usize) -> bool {
        self.records.get(index).is_some_and(Option::is_some)
    }
    /// The table Blood read: each asset's payload and descriptor, and the payloads.
    pub fn of(records: Vec<Option<(usize, &'a str)>>, payloads: Vec<&'a [u8]>) -> Self {
        let record = |(payload, descriptor)| PendingRawRecord {
            payload,
            descriptor,
        };
        Self {
            records: records.into_iter().map(|r| r.map(record)).collect(),
            payloads,
        }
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
    /// Adds each descriptor's length and each payload's.
    pub fn lengths(&self, descriptors: &mut Vec<usize>, payloads: &mut Vec<usize>) {
        descriptors.extend(self.records.iter().flatten().map(|r| r.descriptor.len()));
        payloads.extend(self.payloads.iter().map(|p| p.len()));
    }
    pub fn materialize(&self, job: JobContext<'_>) -> Result<Vec<Option<Arc<RawSource>>>, String> {
        let payloads = self
            .payloads
            .iter()
            .map(|payload| {
                let mut owned = Vec::new();
                owned
                    .try_reserve_exact(payload.len())
                    .map_err(|_| "could not allocate retained RAW payload")?;
                for chunk in payload.chunks(64 * 1024) {
                    job.check()?;
                    owned.extend_from_slice(chunk);
                }
                Ok(Arc::new(owned))
            })
            .collect::<Result<Vec<_>, String>>()?;
        self.records
            .iter()
            .map(|record| {
                job.check()?;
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
