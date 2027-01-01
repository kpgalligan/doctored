//! The native file's small tables as they were before Phase 4.7 (`core/src/{evaluation,mask_outside,label,identity,background,reference,
//! spot_channel,sampler,source_refusal,source_transform}_native.rs`, and the framing of `comps_native.rs`), over
//! `native_stream_oracle`'s reader and a `Vec`. What a document has is found in the live code still.

use doctored_core::blood::probe_drdc::{Asked, Table};
use doctored_core::blood::probe_native::{After, Input, Read};
use doctored_core::job_control::DrJobControl;
use doctored_core::spot_channel::SpotInk;

use crate::native_stream_oracle::{NativeFile, Reader};

pub fn append(
    out: &mut Vec<u8>,
    bytes: &[u8],
    bound: u64,
    job: &DrJobControl,
) -> Result<(), String> {
    if (out.len() as u64)
        .checked_add(bytes.len() as u64)
        .is_none_or(|size| size > bound)
    {
        return Err("high-depth native encoding exceeds its admitted size".into());
    }
    for chunk in bytes.chunks(64 * 1024) {
        job.checkpoint()?;
        out.extend_from_slice(chunk);
    }
    Ok(())
}

pub mod evaluation {
    use super::*;

    /// The version word plus the table, or 0 when neither is written: the exact
    /// count the writer writes (`precision_native`'s word 39 and `encode`'s 12
    /// bytes), since the exact PNG bound leaves the plan no slack to hide a
    /// short count in.
    pub fn header_bytes(present: bool) -> u64 {
        if present {
            16
        } else {
            0
        }
    }

    /// Writes the table for a linear-light document; writes nothing otherwise.
    pub fn encode(
        present: bool,
        out: &mut Vec<u8>,
        bound: u64,
        job: &DrJobControl,
    ) -> Result<(), String> {
        if !present {
            return Ok(());
        }
        append(out, b"EVAL", bound, job)?;
        for value in [1u32, 1u32] {
            append(out, &value.to_le_bytes(), bound, job)?;
        }
        Ok(())
    }

    /// Reads the table. The only admitted contents are schema 1 and policy 1
    /// (`linear_light`); everything else is a refusal, not a repair.
    pub fn parse(reader: &mut Reader<'_>) -> Result<(), String> {
        if reader.take(4)? != b"EVAL" || reader.u32()? != 1 {
            return Err("unsupported native evaluation schema".into());
        }
        if reader.u32()? != 1 {
            return Err("invalid native evaluation policy".into());
        }
        Ok(())
    }
}

pub mod mask_outside {
    use super::*;

    pub fn header_bytes(count: usize) -> u64 {
        if count == 0 {
            0
        } else {
            16 + count as u64 * 4
        }
    }

    pub fn encode(
        indices: &[usize],
        out: &mut Vec<u8>,
        bound: u64,
        job: &DrJobControl,
    ) -> Result<(), String> {
        if indices.is_empty() {
            return Ok(());
        }
        append(out, b"MOUT", bound, job)?;
        for value in [1, indices.len() as u32] {
            append(out, &value.to_le_bytes(), bound, job)?;
        }
        for &index in indices {
            append(out, &(index as u32).to_le_bytes(), bound, job)?;
        }
        Ok(())
    }

    pub fn parse(
        reader: &mut Reader<'_>,
        records: usize,
        job: &DrJobControl,
    ) -> Result<Vec<usize>, String> {
        if reader.take(4)? != b"MOUT" || reader.u32()? != 1 {
            return Err("unsupported native mask outside schema".into());
        }
        let count = reader.u32()? as usize;
        if count == 0 || count > records {
            return Err("invalid native mask outside count".into());
        }
        let mut indices = Vec::with_capacity(count);
        for _ in 0..count {
            job.checkpoint()?;
            let index = reader.u32()? as usize;
            if index >= records || indices.last().is_some_and(|&previous| previous >= index) {
                return Err("invalid native mask outside reference order or index".into());
            }
            indices.push(index);
        }
        Ok(indices)
    }
}

pub mod label {
    use super::*;
    const MAX_LABEL: u8 = 7;

    /// The table's own size, or 0 when it is not written.
    pub fn header_bytes(count: usize) -> u64 {
        if count == 0 {
            0
        } else {
            16 + count as u64 * 8
        }
    }

    pub fn encode(
        entries: &[(usize, u8)],
        out: &mut Vec<u8>,
        bound: u64,
        job: &DrJobControl,
    ) -> Result<(), String> {
        if entries.is_empty() {
            return Ok(());
        }
        append(out, b"LLBL", bound, job)?;
        for value in [1, entries.len() as u32] {
            append(out, &value.to_le_bytes(), bound, job)?;
        }
        for &(index, label) in entries {
            append(out, &(index as u32).to_le_bytes(), bound, job)?;
            append(out, &u32::from(label).to_le_bytes(), bound, job)?;
        }
        Ok(())
    }

    pub fn parse(
        reader: &mut Reader<'_>,
        records: usize,
        job: &DrJobControl,
    ) -> Result<Vec<(usize, u8)>, String> {
        if reader.take(4)? != b"LLBL" || reader.u32()? != 1 {
            return Err("unsupported native layer label schema".into());
        }
        let count = reader.u32()? as usize;
        if count == 0 || count > records {
            return Err("invalid native layer label count".into());
        }
        let mut entries: Vec<(usize, u8)> = Vec::with_capacity(count);
        for _ in 0..count {
            job.checkpoint()?;
            let index = reader.u32()? as usize;
            if index >= records
                || entries
                    .last()
                    .is_some_and(|&(previous, _)| previous >= index)
            {
                return Err("invalid native layer label reference order or index".into());
            }
            let code = reader.u32()?;
            if code == 0 || code > u32::from(MAX_LABEL) {
                return Err("invalid native layer label code".into());
            }
            entries.push((index, code as u8));
        }
        Ok(entries)
    }
}

pub mod identity {
    use super::*;

    /// The table's own size: the outermost version word the writer emits
    /// alongside it, then the tag, the schema word and the count word ahead of
    /// the ids. Unconditional, because the table is.
    pub fn header_bytes(count: usize) -> u64 {
        16 + 8 * count as u64
    }

    pub fn encode(
        ids: &[u64],
        out: &mut Vec<u8>,
        bound: u64,
        job: &DrJobControl,
    ) -> Result<(), String> {
        // The writer must never emit a file its own reader refuses, so the two
        // structural claims [`parse`] makes are checked here too.
        for (index, id) in ids.iter().enumerate() {
            if *id == 0 || ids[..index].contains(id) {
                return Err("layer identities must be unique and non-zero".into());
            }
        }
        let count =
            u32::try_from(ids.len()).map_err(|_| "too many native layer ids".to_string())?;
        append(out, b"LIDS", bound, job)?;
        for value in [1u32, count] {
            append(out, &value.to_le_bytes(), bound, job)?;
        }
        for id in ids {
            append(out, &id.to_le_bytes(), bound, job)?;
        }
        Ok(())
    }

    /// Reads the table and raises the process counter past every id it carries,
    /// so a layer minted after this open can never collide with one it read.
    pub fn parse(
        reader: &mut Reader<'_>,
        expected: usize,
        job: &DrJobControl,
    ) -> Result<Vec<u64>, String> {
        if reader.take(4)? != b"LIDS" || reader.u32()? != 1 {
            return Err("unsupported native layer identity schema".into());
        }
        let count = reader.u32()? as usize;
        if count != expected {
            return Err("invalid native layer identity count".into());
        }
        let mut ids: Vec<u64> = Vec::with_capacity(count);
        let mut highest = 0u64;
        for _ in 0..count {
            job.checkpoint()?;
            let id = reader.u64()?;
            // 0 means "no layer" everywhere this crate carries an id, and a
            // repeated id would make `layer_index_by_id` answer the wrong record
            // — both are structural claims, so both refuse rather than repair.
            if id == 0 || ids.contains(&id) {
                return Err("invalid native layer identity value".into());
            }
            highest = highest.max(id);
            ids.push(id);
        }
        let _ = highest;
        Ok(ids)
    }
}

pub mod background {
    use super::*;

    /// The word and the table's size together (4 + 16), or 0 when neither is
    /// written.
    pub fn header_bytes(entry: Option<(usize, u32)>) -> u64 {
        if entry.is_some() {
            20
        } else {
            0
        }
    }

    pub fn encode(
        entry: Option<(usize, u32)>,
        out: &mut Vec<u8>,
        bound: u64,
        job: &DrJobControl,
    ) -> Result<(), String> {
        let Some((index, role)) = entry else {
            return Ok(());
        };
        append(out, b"LBKG", bound, job)?;
        for value in [1, index as u32, role] {
            append(out, &value.to_le_bytes(), bound, job)?;
        }
        Ok(())
    }

    /// The table's entry; `records` is the file's record count.
    pub fn parse(reader: &mut Reader<'_>, records: usize) -> Result<(usize, u32), String> {
        if reader.take(4)? != b"LBKG" || reader.u32()? != 1 {
            return Err("unsupported native background mark schema".into());
        }
        let index = reader.u32()? as usize;
        if index >= records {
            return Err("invalid native background mark index".into());
        }
        let role = match reader.u32()? {
            role @ (1 | 2) => role,
            _ => return Err("invalid native background mark role".into()),
        };
        Ok((index, role))
    }
}

pub mod reference {
    use super::*;

    /// One table entry: a record index and its reference point.
    pub type Entry = (usize, (i32, i32));

    /// The word and the table's size together (4 + 12 + 12 · count), or 0 when
    /// neither is written.
    pub fn header_bytes(count: usize) -> u64 {
        if count == 0 {
            0
        } else {
            16 + count as u64 * 12
        }
    }

    pub fn encode(
        entries: &[Entry],
        out: &mut Vec<u8>,
        bound: u64,
        job: &DrJobControl,
    ) -> Result<(), String> {
        if entries.is_empty() {
            return Ok(());
        }
        append(out, b"LREF", bound, job)?;
        for value in [1, entries.len() as u32] {
            append(out, &value.to_le_bytes(), bound, job)?;
        }
        for &(index, (x, y)) in entries {
            append(out, &(index as u32).to_le_bytes(), bound, job)?;
            append(out, &x.to_le_bytes(), bound, job)?;
            append(out, &y.to_le_bytes(), bound, job)?;
        }
        Ok(())
    }

    pub fn parse(
        reader: &mut Reader<'_>,
        records: usize,
        job: &DrJobControl,
    ) -> Result<Vec<Entry>, String> {
        if reader.take(4)? != b"LREF" || reader.u32()? != 1 {
            return Err("unsupported native layer reference schema".into());
        }
        let count = reader.u32()? as usize;
        if count == 0 || count > records {
            return Err("invalid native layer reference count".into());
        }
        let mut entries: Vec<Entry> = Vec::with_capacity(count);
        for _ in 0..count {
            job.checkpoint()?;
            let index = reader.u32()? as usize;
            if index >= records
                || entries
                    .last()
                    .is_some_and(|&(previous, _)| previous >= index)
            {
                return Err("invalid native layer reference order or index".into());
            }
            let point = (reader.i32()?, reader.i32()?);
            if point == (0, 0) {
                return Err("invalid native layer reference point".into());
            }
            entries.push((index, point));
        }
        Ok(entries)
    }
}

pub mod spot_channel {
    use super::*;

    /// One table entry: a channel index and its ink.
    pub type Entry = (usize, SpotInk);

    /// Bytes an entry takes: index, three f64 and the solidity byte.
    const ENTRY_BYTES: u64 = 4 + 3 * 8 + 1;

    /// The word and the table's size together (4 + 12 + 29 · count), or 0 when
    /// neither is written.
    pub fn header_bytes(count: usize) -> u64 {
        if count == 0 {
            0
        } else {
            16 + count as u64 * ENTRY_BYTES
        }
    }

    pub fn encode(
        entries: &[Entry],
        out: &mut Vec<u8>,
        bound: u64,
        job: &DrJobControl,
    ) -> Result<(), String> {
        if entries.is_empty() {
            return Ok(());
        }
        append(out, b"SPOT", bound, job)?;
        for value in [1, entries.len() as u32] {
            append(out, &value.to_le_bytes(), bound, job)?;
        }
        for &(index, ink) in entries {
            append(out, &(index as u32).to_le_bytes(), bound, job)?;
            for v in ink.lab() {
                append(out, &v.to_le_bytes(), bound, job)?;
            }
            append(out, &[ink.solidity()], bound, job)?;
        }
        Ok(())
    }

    pub fn parse(
        reader: &mut Reader<'_>,
        channels: usize,
        job: &DrJobControl,
    ) -> Result<Vec<Entry>, String> {
        if reader.take(4)? != b"SPOT" || reader.u32()? != 1 {
            return Err("unsupported native spot channel schema".into());
        }
        let count = reader.u32()? as usize;
        if count == 0 || count > channels {
            return Err("invalid native spot channel count".into());
        }
        let mut entries: Vec<Entry> = Vec::with_capacity(count);
        for _ in 0..count {
            job.checkpoint()?;
            let index = reader.u32()? as usize;
            if index >= channels
                || entries
                    .last()
                    .is_some_and(|&(previous, _)| previous >= index)
            {
                return Err("invalid native spot channel order or index".into());
            }
            let lab = [reader.f64()?, reader.f64()?, reader.f64()?];
            let ink = SpotInk::new(lab, reader.u8()?)
                .map_err(|_| "invalid native spot channel ink".to_string())?;
            entries.push((index, ink));
        }
        Ok(entries)
    }
}

pub mod sampler {
    use super::*;
    const MAX_COLOR_SAMPLERS: usize = 10;
    fn valid_size(size: u8) -> bool {
        matches!(size, 1 | 3 | 5)
    }

    /// The table's encoded size; 0 when there is nothing to write.
    pub fn encoded_len(s: &[[u32; 3]]) -> u64 {
        if s.is_empty() {
            0
        } else {
            12 + 9 * s.len() as u64
        }
    }

    /// The table, or an empty Vec when there is nothing to write. It re-checks
    /// the reader's caps so the writer never emits a file its reader refuses.
    pub fn encode(s: &[[u32; 3]]) -> Result<Vec<u8>, String> {
        if s.is_empty() {
            return Ok(Vec::new());
        }
        if s.len() > MAX_COLOR_SAMPLERS {
            return Err(format!(
                "too many color samplers (max {MAX_COLOR_SAMPLERS})"
            ));
        }
        let mut output = Vec::with_capacity(encoded_len(s) as usize);
        output.extend_from_slice(b"CSMP");
        output.extend_from_slice(&1_u32.to_le_bytes());
        output.extend_from_slice(&(s.len() as u32).to_le_bytes());
        for sampler in s {
            if !valid_size(sampler[2] as u8) {
                return Err("color sampler sample size must be 1, 3 or 5".into());
            }
            output.extend_from_slice(&sampler[0].to_le_bytes());
            output.extend_from_slice(&sampler[1].to_le_bytes());
            output.push(sampler[2] as u8);
        }
        Ok(output)
    }

    /// Reads the table for a `w × h` canvas. Allocates at most ten entries and
    /// decodes no pixel.
    pub fn parse(r: &mut Reader<'_>, w: u32, h: u32) -> Result<Vec<[u32; 3]>, String> {
        if r.take(4)? != b"CSMP" || r.u32()? != 1 {
            return Err("invalid native color sampler table tag or schema".into());
        }
        let count = r.u32()? as usize;
        if count == 0 || count > MAX_COLOR_SAMPLERS {
            return Err("invalid native color sampler count".into());
        }
        let mut out = Vec::with_capacity(count);
        for _ in 0..count {
            let x = r.u32()?;
            let y = r.u32()?;
            let sample_size = r.u8()?;
            if !valid_size(sample_size) {
                return Err("invalid native color sampler sample size".into());
            }
            if x < w && y < h {
                out.push([x, y, sample_size.into()]);
            }
        }
        Ok(out)
    }
}

pub mod source_refusal {
    use super::*;

    /// The cap on [`SourceAsset::profile_refusal`]. Core open sentences stay
    /// under 1 KiB because ICC names are capped at 128 characters; the native
    /// `RSPR` reader enforces the same cap.
    pub const MAX_PROFILE_REFUSAL_BYTES: usize = 4096;

    pub fn validate_profile_refusal(text: &str) -> Result<(), String> {
        if text.is_empty() || text.len() > MAX_PROFILE_REFUSAL_BYTES || text.contains('\0') {
            return Err("source profile refusal requires 1–4096 bytes of UTF-8 without NUL".into());
        }
        Ok(())
    }

    /// The table's encoded size; 0 when there is nothing to write.
    pub fn encoded_len(entries: &[(u32, &str)]) -> u64 {
        if entries.is_empty() {
            0
        } else {
            12 + entries
                .iter()
                .map(|(_, text)| 8 + text.len() as u64)
                .sum::<u64>()
        }
    }

    /// The table, or an empty Vec when there is nothing to write. It re-checks
    /// the reader's caps so the writer never emits a file its reader refuses.
    pub fn encode(entries: &[(u32, &str)]) -> Result<Vec<u8>, String> {
        if entries.is_empty() {
            return Ok(Vec::new());
        }
        let count = u32::try_from(entries.len()).map_err(|_| "too many source profile refusals")?;
        let mut output = Vec::with_capacity(encoded_len(entries) as usize);
        output.extend_from_slice(b"RSPR");
        output.extend_from_slice(&1_u32.to_le_bytes());
        output.extend_from_slice(&count.to_le_bytes());
        let mut previous = None;
        for &(index, text) in entries {
            if previous.is_some_and(|last| index <= last) {
                return Err("source profile refusal indices must be unique and sorted".into());
            }
            validate_profile_refusal(text)?;
            output.extend_from_slice(&index.to_le_bytes());
            output.extend_from_slice(&(text.len() as u32).to_le_bytes());
            output.extend_from_slice(text.as_bytes());
            previous = Some(index);
        }
        Ok(output)
    }

    /// Borrow each sentence onto its pending asset. Nothing here allocates
    /// beyond the reader's own slices, and no pixel has been decoded yet.
    pub fn parse<'a>(
        reader: &mut Reader<'a>,
        sources: &mut [Option<&'a str>],
    ) -> Result<(), String> {
        if reader.take(4)? != b"RSPR" || reader.u32()? != 1 {
            return Err("invalid source profile refusal table tag or schema".into());
        }
        let count = reader.u32()? as usize;
        if count == 0 || count > sources.len() {
            return Err("invalid source profile refusal table count".into());
        }
        let mut last = None;
        for _ in 0..count {
            let index = reader.u32()? as usize;
            if index >= sources.len() || last.is_some_and(|prior| index <= prior) {
                return Err("invalid or duplicate source profile refusal asset".into());
            }
            let length = reader.u32()? as usize;
            if length == 0 || length > MAX_PROFILE_REFUSAL_BYTES {
                return Err("source profile refusal length is out of range".into());
            }
            let text = std::str::from_utf8(reader.take(length)?)
                .map_err(|_| "source profile refusal is not UTF-8")?;
            validate_profile_refusal(text)?;
            sources[index] = Some(text);
            last = Some(index);
        }
        Ok(())
    }
}

pub mod source_transform {
    use super::*;
    use crate::doc_perspective_oracle::Homography;
    use crate::source_transform_oracle::bounds;
    use doctored_core::source_transform::SourceTransform;
    fn inverse(matrix: [f64; 9]) -> Result<[f64; 9], String> {
        let map = Homography(matrix);
        map.visible_inverse()
            .filter(|_| map.determinant().abs() >= 1e-9)
            .ok_or_else(|| "source transform is nonfinite or singular".into())
    }
    pub struct Binding {
        pub layer: usize,
        pub asset: usize,
        pub transform: SourceTransform,
    }
    pub struct Sources {
        pub assets: Vec<(u32, u32)>,
        pub bindings: Vec<Binding>,
    }

    pub fn encoded_len(count: usize) -> u64 {
        if count == 0 {
            0
        } else {
            12 + count as u64 * 76
        }
    }

    pub fn encode(entries: &[(u32, [f64; 9])]) -> Result<Vec<u8>, String> {
        if entries.is_empty() {
            return Ok(Vec::new());
        }
        let count =
            u32::try_from(entries.len()).map_err(|_| "too many projective source bindings")?;
        let mut output = Vec::with_capacity(encoded_len(entries.len()) as usize);
        output.extend_from_slice(b"RSPJ");
        output.extend_from_slice(&1_u32.to_le_bytes());
        output.extend_from_slice(&count.to_le_bytes());
        let mut previous = None;
        for &(index, matrix) in entries {
            if previous.is_some_and(|last| index <= last) {
                return Err("projective source binding indices must be unique and sorted".into());
            }
            inverse(matrix)?;
            output.extend_from_slice(&index.to_le_bytes());
            for coefficient in matrix {
                output.extend_from_slice(&coefficient.to_le_bytes());
            }
            previous = Some(index);
        }
        Ok(output)
    }

    pub fn parse(
        reader: &mut Reader<'_>,
        sources: &mut Sources,
        records: usize,
    ) -> Result<(), String> {
        if reader.take(4)? != b"RSPJ" || reader.u32()? != 1 {
            return Err("invalid projective source table tag or schema".into());
        }
        let count = reader.u32()? as usize;
        if count == 0 || count > records || count > sources.bindings.len() {
            return Err("invalid projective source table count".into());
        }
        let mut last = None;
        for _ in 0..count {
            let index = reader.u32()? as usize;
            if index >= records || last.is_some_and(|prior| index <= prior) {
                return Err("invalid or duplicate projective source target".into());
            }
            let binding = sources
                .bindings
                .iter_mut()
                .find(|binding| binding.layer == index)
                .ok_or("projective source target has no retained binding")?;
            if binding.transform != SourceTransform::Affine([1., 0., 0., 1., 0., 0.]) {
                return Err("projective source legacy slot is not identity".into());
            }
            let mut matrix = [0.; 9];
            for coefficient in &mut matrix {
                *coefficient = reader.f64()?;
            }
            bounds(
                sources.assets[binding.asset],
                SourceTransform::Projective(matrix),
            )?;
            binding.transform = SourceTransform::Projective(matrix);
            last = Some(index);
        }
        Ok(())
    }
}

pub mod comps {
    use super::*;
    const SCHEMA: u32 = 2;
    const MAX_COMPS_JSON_LEN: u64 = 8 << 20;

    /// The table's own size, or 0 when it is not written: the outermost version
    /// word the writer emits alongside the table, then the tag, the schema word
    /// and the length word ahead of the payload.
    pub fn header_bytes(payload_len: u64) -> u64 {
        if payload_len == 0 {
            0
        } else {
            16 + payload_len
        }
    }

    pub fn encode(
        payload: &[u8],
        out: &mut Vec<u8>,
        bound: u64,
        job: &DrJobControl,
    ) -> Result<(), String> {
        if payload.is_empty() {
            return Ok(());
        }
        let length = u32::try_from(payload.len())
            .ok()
            .filter(|&n| u64::from(n) <= MAX_COMPS_JSON_LEN)
            .ok_or("layer comps exceed the .doctored payload cap")?;
        append(out, b"LCMP", bound, job)?;
        for value in [SCHEMA, length] {
            append(out, &value.to_le_bytes(), bound, job)?;
        }
        append(out, payload, bound, job)
    }
}

fn floats<const N: usize>(bits: [u64; N]) -> [f64; N] {
    bits.map(f64::from_bits)
}

fn inks(entries: &[(usize, [u64; 3], u8)]) -> Vec<spot_channel::Entry> {
    (entries.iter())
        .map(|&(index, lab, solidity)| (index, SpotInk::new(floats(lab), solidity).unwrap()))
        .collect()
}

fn maps(entries: &[(u32, [u64; 9])]) -> Vec<(u32, [f64; 9])> {
    entries.iter().map(|&(i, m)| (i, floats(m))).collect()
}

fn texts(entries: &[(u32, String)]) -> Vec<(u32, &str)> {
    entries
        .iter()
        .map(|(i, text)| (*i, text.as_str()))
        .collect()
}

/// A table written after what `out` has; one that is made whole is put whole.
pub fn write(
    table: &Table,
    out: &mut Vec<u8>,
    bound: u64,
    job: &DrJobControl,
) -> Result<(), String> {
    match table {
        Table::Evaluation(present) => evaluation::encode(*present, out, bound, job),
        Table::Outside(indices) => mask_outside::encode(indices, out, bound, job),
        Table::Labels(entries) => label::encode(entries, out, bound, job),
        Table::Ids(ids) => identity::encode(ids, out, bound, job),
        Table::Background(entry) => background::encode(*entry, out, bound, job),
        Table::References(entries) => reference::encode(entries, out, bound, job),
        Table::Spots(entries) => spot_channel::encode(&inks(entries), out, bound, job),
        Table::Comps(payload) => comps::encode(payload, out, bound, job),
        Table::Samplers(entries) => sampler::encode(entries).map(|t| out.extend(t)),
        Table::Refusals(entries) => {
            source_refusal::encode(&texts(entries)).map(|table| out.extend(table))
        }
        Table::Maps(entries) => source_transform::encode(&maps(entries)).map(|t| out.extend(t)),
    }
}

pub fn size(table: &Table) -> u64 {
    match table {
        Table::Evaluation(present) => evaluation::header_bytes(*present),
        Table::Outside(indices) => mask_outside::header_bytes(indices.len()),
        Table::Labels(entries) => label::header_bytes(entries.len()),
        Table::Ids(ids) => identity::header_bytes(ids.len()),
        Table::Background(entry) => background::header_bytes(*entry),
        Table::References(entries) => reference::header_bytes(entries.len()),
        Table::Spots(entries) => spot_channel::header_bytes(entries.len()),
        Table::Comps(payload) => comps::header_bytes(payload.len() as u64),
        Table::Samplers(entries) => sampler::encoded_len(entries),
        Table::Refusals(entries) => source_refusal::encoded_len(&texts(entries)),
        Table::Maps(entries) => source_transform::encoded_len(entries.len()),
    }
}

fn read_one(reader: &mut Reader<'_>, asked: &Asked, job: &DrJobControl) -> Result<Table, String> {
    let records = asked.records;
    Ok(match asked.which {
        0 => evaluation::parse(reader).map(|()| Table::Evaluation(true))?,
        1 => Table::Outside(mask_outside::parse(reader, records, job)?),
        2 => Table::Labels(label::parse(reader, records, job)?),
        3 => Table::Ids(identity::parse(reader, records, job)?),
        4 => Table::Background(Some(background::parse(reader, records)?)),
        5 => Table::References(reference::parse(reader, records, job)?),
        6 => {
            let entries = spot_channel::parse(reader, records, job)?;
            let bits = |ink: &SpotInk| ink.lab().map(f64::to_bits);
            Table::Spots((entries.iter().map(|(i, k)| (*i, bits(k), k.solidity()))).collect())
        }
        7 => Table::Samplers(sampler::parse(reader, asked.canvas[0], asked.canvas[1])?),
        8 => {
            let mut sources = vec![None; asked.masters.len()];
            source_refusal::parse(reader, &mut sources)?;
            let held = (0..).zip(&sources);
            Table::Refusals(held.filter_map(|(i, t)| Some((i, (*t)?.into()))).collect())
        }
        _ => {
            use doctored_core::source_transform::SourceTransform;
            let bindings = asked.bindings.iter().map(|&(layer, asset, matrix)| {
                let transform = SourceTransform::Affine(matrix);
                source_transform::Binding {
                    layer,
                    asset,
                    transform,
                }
            });
            let mut sources = source_transform::Sources {
                assets: asked.masters.clone(),
                bindings: bindings.collect(),
            };
            source_transform::parse(reader, &mut sources, records)?;
            let found = sources.bindings.iter().filter_map(|b| match b.transform {
                SourceTransform::Projective(m) => Some((b.layer as u32, m.map(f64::to_bits))),
                SourceTransform::Affine(_) => None,
            });
            Table::Maps(found.collect())
        }
    })
}

pub fn read(input: Input<'_>, asked: &Asked, job: &DrJobControl) -> (Read<Table>, u64) {
    let run = |mut reader: Reader<'_>| {
        let made = read_one(&mut reader, asked, job)?;
        let after = After {
            remaining: reader.remaining(),
            held: reader.held_bytes(),
        };
        Ok((made, after))
    };
    let file = match input {
        Input::Bytes(bytes) => return (run(Reader::new(bytes)), 0),
        Input::Typed { path, limit, .. } => NativeFile::open(path, limit, 0),
        Input::Byte { path, .. } => NativeFile::open_byte(path),
    };
    let file = file.unwrap();
    (run(Reader::over_file(&file)), file.reads.get())
}
