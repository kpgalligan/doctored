//! One metadata-only typed native capacity plan for construction, writing and
//! hypothetical geometry/mask edits. Serialized allocations count individually.
//!
//! # Reopen decode scratch
//! Before the banded reopen (below), the decode term `finish_plan` charged
//! for the largest raster PNG was `native_png_decode_scratch`, 27 B/px (was
//! 32): the reopen peak measured on 17°-turned 5700×3800 placed images, with
//! the reader's figure at ≥ 1.2589× it. The record (method, peaks, envelopes
//! and the header slack) is `precision_png`'s module doc, beside the
//! constant. Each PNG term is the exact stored length
//! (`native_png_encoded_bound`), so no per-plane slack hides a header term
//! that counts short.
//!
//! # Banded reopen
//! The reader decodes each 16-bit plane row by row into tiles
//! (`precision_png_rows`), so the reopen held the file, the decoded planes and
//! one band (the file's term is now the held term, below). `checked_plan`
//! tracks, over the planes, `banded` (the band figure
//! of a 16-bit plane, an 8-bit original's whole-plane figure, since
//! `image::load_from_memory` still decodes it whole) and `whole` (HEAD's
//! whole-plane figure), and its decode scratch is [`reopen_scratch`]: base =
//! `reopen_retained + held + banded + bookkeeping` (`encoded_bound` in place
//! of `held` before the streamed reader), plus a quarter; the cap at HEAD's
//! figure was dropped (it existed only to admit work at 2 GiB), and a float
//! document keeps HEAD's figure exactly. The
//! reader admits the same function over its own inputs, which the plan's
//! dominate, so H ≥ A. The record (method, peaks, figures) is
//! `precision_png_rows`' module doc: every case's max E sits below its base,
//! and the 6000×4000 turned placed image's envelope falls from 2,047,871,054
//! to 1,259,995,018.
//!
//! RS0 and RS1 (the shapes below, the source original the largest plane)
//! were re-measured banded: A covers 1.2799× and 1.2748× their max E, so
//! RS's shortfall (1.17–1.18× at HEAD, below) is gone for a 16-bit original.
//! An 8-bit original still decodes whole at 27 B/px and was not re-measured
//! as the largest plane.
//!
//! # Float reopen
//! A float document's reopen held the file and the decoded tiles, ≈ 32 B/px,
//! against a figure (`retained + file + whole + bookkeeping`) of ≈ 32 B/px,
//! below 5/4 (with the streamed reader it holds the tiles alone,
//! ≈ 16 B/px, against `retained + held + whole + bookkeeping` plus the
//! margin; re-measured below). [`reopen_scratch`] adds
//! `FLOAT_REOPEN_MARGIN_PER_PIXEL` (9, `REOPEN_MARGIN_PER_PIXEL` of `blood/float_native.blood`,
//! fitted: the smallest integer ≥ 8 covering ⌈1.25 × max E⌉ at both sizes; 8
//! misses by 2.7 MB at 24 MP) per float raster pixel, which the plan and the
//! reader sum over the same raster records. Measured with `precision_render`'s
//! `# Admission` method (E from before `open_native` of one
//! opaque float layer; A = the saved document's `reopen_retained_bytes +
//! decode_scratch_bytes`): 24 MP max E 771,834,456, A 986,110,324 (1.2776×);
//! 100 MP max E 3,209,873,688, A 4,102,110,324 (1.2780×).
//!
//! # Write term
//! `finish_plan`'s `write_scratch_bytes` was the file (`encoded_bound`), the
//! header, the largest writer transient (one row for a 16-bit plane) and
//! bookkeeping, plus a quarter: the banded writer
//! (`precision_png::put_native_png`) held nothing else beside the retained
//! tiles. The record (method, peaks, decision) is `precision_png`'s module
//! doc, `# Banded native write`. The file is now streamed and not held
//! (below).
//!
//! # Header and retained payloads counted twice
//! `finish_plan` charges header bytes (metadata, profiles, descriptors) and
//! retained payloads (a RAW original) in `reopen_retained` AND, through
//! the held term (`encoded_bound` before the streamed reader), in the decode
//! scratch. That is the reader's own figure: `parse` keeps every small take
//! (the header bytes, RAW and binary payloads among them; once the whole
//! file) alive until it returns, copies metadata (`Arc::from`) before any
//! layer PNG decodes, and copies RAW and binary payloads (`raw.materialize`)
//! in `decode_assets`, and its admission charges them in both `retained` and
//! `held_bytes`. Lowering the plan alone would let the writer produce files
//! the reader refuses, so the plan keeps it.
//! Measured (3 runs each, one case per process, E =
//! `/usr/bin/time -l` peak − `ri_phys_footprint` read just before
//! `open_native(path, REFERENCE_WORKING_BYTES, 0, None)`, bytes) on a 4000×3000
//! RGBA16 sRGB placed image (`retain`) without and with a 25,000,000-byte
//! xorshift RAW attached through `dr_precision_doc_attach_raw_source`, saved
//! with `save_native`; A is the reader's figure (from its refusal at a
//! probing `other_retained`), H the plan's `reopen_retained_bytes +
//! decode_scratch_bytes`. RL0, Rotate Canvas 17° (a 4704×4040 raster, the
//! largest plane): peaks 803,373,992 / 803,390,376 / 803,341,224 over pre
//! 1,245,472 / 1,261,856 / 1,245,472, max E 802,128,520, L 248,064,761, A
//! 1,015,522,379 (1.2660×), H 1,015,522,619; RL1, the same with the RAW:
//! peaks 853,443,544 / 853,427,160 / 853,443,544 over pre 1,245,472 /
//! 1,261,856 / 1,245,472, max E 852,198,072, L 273,065,040, A 1,065,584,354
//! (1.2504×), H 1,065,584,628; RS0, source `transform` [0.5, 0, 0, 0.5, 0,
//! 0] bicubic (a 2000×1500 raster, so the 4000×3000 source PNG is the
//! largest plane): peaks 482,575,032 / 482,722,488 / 482,443,960 over pre
//! 1,261,856 / 1,261,856 / 1,245,472, max E 481,460,632, L 120,019,144, A
//! 570,331,162 (1.1846×), H 570,331,370; RS1, the same with the RAW: peaks
//! 532,562,664 / 532,480,744 / 532,497,128 over pre 1,261,856 ×3, max E
//! 531,300,808, L 145,019,423, A 620,393,137 (1.1677×), H 620,393,379. The
//! baseline twin's peaks (1,311,008 / 1,278,240 / 1,294,624 and 1,278,240 /
//! 1,294,624 / 1,278,240) sit at pre. ΔE = E(with) − E(without) is
//! 50,069,552 for RL (2.0028× the payload) and 49,840,176 for RS (1.9936×):
//! the reader holds the RAW twice at its peak in both shapes, so the double
//! charge stays. (RS's A covers only 1.17–1.18× its peak: K = 27 was
//! measured with the layer raster as the largest plane.)
//!
//! # Caps
//! `checked_plan` refuses serialized planes past `MAX_DECODED_BYTES` and a
//! file bound past `MAX_NATIVE_BYTES`, both 8 GiB (once 1.6 GB and
//! 2 GiB; `precision_native`'s `# Size caps`). At an 8 GiB
//! working limit the reopen `admit` binds before either cap. With the
//! streamed reader (below) eight 100 MP 16-bit layers plan (a 6.4 GB file, a
//! reopen figure of 8,014,707,220 under the limit's 8,589,934,592) and a
//! ninth answers `too_large_to_reopen` (9,014,707,220); three 100 MP float
//! layers plan (7,506,291,504) and a fourth answers it. Before it, when the
//! figure charged the file, four 16-bit layers planned and a fifth was
//! refused. `tests/native_file_size.rs` holds the caps and the 8 GiB
//! answers.
//!
//! # Streamed reader and writer
//! The reader streams the file (`native_stream`): pixel payloads are spans,
//! recorded and read only when they decode, and every other byte is a small
//! take held until the parse returns. Its figure's `held` term is the bytes
//! `take` returned plus `NATIVE_STREAM_WINDOW_BYTES` (`Reader::held_bytes`,
//! the same over a slice); the plan's is `encoded_bound − streamed +
//! NATIVE_STREAM_WINDOW_BYTES`, `streamed` being every PNG bound, every f32
//! body (`w · h · 16`) and every mask or channel body (`2 · w · h`) it plans.
//! Because `encoded_bound − file ≥ streamed_planned − streamed_actual` (a
//! span's planned length is at least its actual one), H ≥ A. The writer
//! streams to the temporary file (`precision_native_write`): beside the
//! retained tiles it holds the pre-built tables and one scratch table (each
//! at most `header`), one writer transient and the sink's window, so
//! `write_scratch_bytes` = base + ⌈base/4⌉ with base = 2·header + transient +
//! `NATIVE_STREAM_WINDOW_BYTES` + bookkeeping, at both depths.
//!
//! Method (rules' admission method): Release through `make t`,
//! `MallocLargeCache=0`, one case per process, three runs and a baseline
//! twin; E = `ri_interval_max_phys_footprint` − pre after
//! `proc_reset_footprint_interval` (`RUSAGE_INFO_V4`), the result held until
//! E is read. A reopen's file is built and saved by a child process, so the
//! measured process never held the document (a freed document's tiles,
//! reused by the reopen, read E 99,057,736 for reopen16 in the same
//! process). H is the plan's figure; A is what the call admitted: a save's
//! `write_scratch_bytes`, a reopen's final reservation (`retained +
//! scratch`) read inside `precision_native::open_native_observed`'s hook.
//! `tests/native_file_size.rs`'s `stream_measure` (2026-10-11): base16,
//! save16, reopen16 a 6000×4000 16-bit document of two xorshift-noise
//! layers, a noise mask and a noise channel; base32, save32, reopen32 one
//! opaque formula float layer at 6000×4000, reopen32l at 10000×10000. Raw
//! output: `~/.claude/litecode/rasterize/lane-b-v1-rz-stream/measure/nfs/`.
//!
//! | case | H | A | E (three runs) | A / max E |
//! | --- | --- | --- | --- | --- |
//! | base16 | — | — | 0 ×3 | — |
//! | save16 | 11,863,460 | 11,863,460 | 1,261,568 ×3 | 9.40 |
//! | reopen16 | 614,083,830 | 614,083,328 | 482,705,768 / 482,722,152 / 482,689,384 | 1.2721 |
//! | base32 | — | — | 0 ×3 | — |
//! | save32 | 6,560,415 | 6,560,415 | 1,179,648 / 1,163,264 / 1,163,264 | 5.56 |
//! | reopen32 | 606,304,628 | 606,304,332 | 388,546,848 ×2 / 388,563,232 | 1.5604 |
//! | reopen32l | 2,506,304,628 | 2,506,304,332 | 1,609,974,912 / 1,609,991,296 ×2 | 1.5567 |
//!
//! Every case holds H ≥ A ≥ ⌈1.25 × max E⌉, so `NATIVE_STREAM_WINDOW_BYTES`
//! stays 4 MiB and `FLOAT_REOPEN_MARGIN_PER_PIXEL` stays 9 (raise-only: it is
//! shared with the byte reopen plan). The 16-bit reopen's E is the decoded
//! planes (480,000,000) plus 2.7 MB; the float reopen's the tiles plus
//! 4.5 MB (24 MP) and 9.99 MB (100 MP). `float_native`'s module doc holds
//! the placed-master shapes (`float_master_24mp.rs`), and
//! `float_above_cache_bound.rs`'s `O` floors are reopen32's and reopen32l's.
//!
//! `precision_native_plan.rs` owns hypothetical and actual raster/mask/channel capacity. The sums, the caps and their refusals are
//! Blood's (`blood/precision_native_plan.blood`, whose `checked_plan`, `finish_plan` and `reopen_scratch` are the ones named above);
//! the document's lengths and counts are taken here.
use crate::blood;
use crate::blood_host::refusable;
use crate::native_sources::{decoder_cap, Master};
use crate::precision_adjustment::AdjustmentAdmission;
use crate::precision_document::{Content, PrecisionDocument, PrecisionDocumentLayer};
use crate::precision_image::process_working_limit;
use crate::precision_native::{capacity, record_kind, PrecisionNativePlan};

/// A record by its kind and the bytes of its name and of its description (`Node` in `blood/precision_native_plan.blood`).
#[repr(C)]
pub(crate) struct Node {
    pub(crate) kind: u64,
    pub(crate) name: u64,
    pub(crate) description: u64,
}

/// What a document has beside its records, channels and packets (`Counts` there, which says what each is).
#[repr(C)]
#[derive(Clone, Default)]
pub(crate) struct Counts {
    pub(crate) form: u32,
    pub(crate) version: u32,
    pub(crate) light: [f32; 2],
    pub(crate) records: u64,
    pub(crate) guides: u64,
    pub(crate) locks: u64,
    pub(crate) closed: u64,
    pub(crate) labels: u64,
    pub(crate) references: u64,
    pub(crate) spots: u64,
    pub(crate) clipped: u64,
    pub(crate) outside: u64,
    pub(crate) blend_ifs: u64,
    pub(crate) blended: u64,
    pub(crate) comps: u64,
    pub(crate) profile: u64,
    pub(crate) extra: u64,
    pub(crate) cmyk: u64,
    pub(crate) gray: u64,
    pub(crate) overprints: u64,
    pub(crate) colors: u64,
    pub(crate) indices: u64,
    pub(crate) packed: u64,
    pub(crate) projective: u64,
    pub(crate) refusals: u64,
    pub(crate) refusal_bytes: u64,
    pub(crate) samplers: u64,
    pub(crate) variations: u64,
    pub(crate) paths: u64,
    pub(crate) paths_held: u64,
    pub(crate) sources: u64,
    pub(crate) warp: u64,
    pub(crate) words: u64,
}

/// Serialized raster extents followed by independent mask extents.
pub(crate) type NativeDimensions = (Vec<(u32, u32)>, Vec<(u32, u32)>);
/// Counts a mask's or a channel's plane against `total`, and answers its pixels.
pub(crate) fn scalar_capacity(dimensions: (u32, u32), total: &mut u64) -> Result<u64, String> {
    capacity(1, dimensions, total)
}
impl PrecisionDocument {
    pub(crate) fn native_dimensions(&self) -> NativeDimensions {
        fn walk(
            nodes: &[PrecisionDocumentLayer],
            r: &mut Vec<(u32, u32)>,
            m: &mut Vec<(u32, u32)>,
        ) {
            for node in nodes {
                if let Some(mask) = &node.mask {
                    m.push(mask.plane.dimensions());
                }
                match &node.content {
                    Content::Raster { image, .. } => r.push(image.dimensions()),
                    Content::CmykRaster { image, .. } => r.push(image.dimensions()),
                    Content::Group(c) | Content::PassThrough(c) => walk(c, r, m),
                    _ => {}
                }
            }
        }
        let (mut rasters, mut masks) = (Vec::new(), Vec::new());
        walk(&self.layers, &mut rasters, &mut masks);
        // A live vector mask's raster part is one more mask plane of its
        // record (`precision_vector_mask`), stored in the PATH table.
        masks.extend(
            self.vector_mask_raster_parts()
                .iter()
                .map(|(_, part)| part.plane.dimensions()),
        );
        (rasters, masks)
    }
    pub(crate) fn native_preflight(&self) -> Result<PrecisionNativePlan, String> {
        for channel in self.channels() {
            channel.metadata().validate()?;
        }
        for index in 0..self.layer_count() {
            let layer = self.layer(index).ok_or("invalid typed layer")?;
            crate::precision_layer_blend::validate(layer.blend_mode(), layer.blend_target())?;
            crate::precision_blend_if::validate(layer.blend_if(), self.is_cmyk())?;
            crate::precision_style::validate(
                layer.style().map(|s| &**s),
                layer.style_plane(self.dimensions()),
            )?;
            if let Some(text) = self.artwork_description(index) {
                crate::artwork_document::validate(text)?;
                let layer = self.layer(index).ok_or("invalid artwork layer")?;
                // A CMYK raster carries one too (#1's artwork batch).
                if (layer.source().is_none() && layer.cmyk_source().is_none())
                    || layer.retained_source.is_some()
                {
                    return Err("artwork descriptions require ordinary raster layers".into());
                }
            }
        }
        crate::native_sources::precision_sources(self)?.validate_fallbacks(|index| {
            let layer = self.layer(index)?;
            Some((layer.source()?.dimensions(), layer.offset()))
        })?;
        let (r, m) = self.native_dimensions();
        self.native_geometry_plan(
            self.dimensions(),
            &r,
            &m,
            self.channels.len(),
            false,
            0,
            self.is_float(),
        )
    }
    /// Geometry supplies every eventual serialized raster/mask extent, including
    /// hidden/shared records, before allocating destination pixels. Channels use
    /// the new canvas dimensions. Unknown new channel names use the full cap.
    pub(crate) fn native_fits_geometry(
        &self,
        canvas: (u32, u32),
        rasters: &[(u32, u32)],
        masks: &[(u32, u32)],
        channel_count: usize,
    ) -> Result<(), String> {
        self.native_geometry_plan(
            canvas,
            rasters,
            masks,
            channel_count,
            true,
            0,
            self.is_float(),
        )
        .map(|_| ())
    }
    /// [`Self::native_fits_geometry`] with these records charged as a 32-bit
    /// float document's (`precision_conversion_float`): raw 16 B/px rasters
    /// against `MAX_DECODED_BYTES`, the float header and the float reopen
    /// against the process working limit. Its refusals are the plan's own
    /// sentences (`too_large_to_reopen(true)`, `too_large_to_save(true)`).
    pub(crate) fn native_fits_geometry_as_float(
        &self,
        canvas: (u32, u32),
        rasters: &[(u32, u32)],
        masks: &[(u32, u32)],
        channel_count: usize,
    ) -> Result<(), String> {
        self.native_geometry_plan(canvas, rasters, masks, channel_count, true, 0, true)
            .map(|_| ())
    }
    pub(crate) fn preflight_raster_addition(
        &self,
        dimensions: (u32, u32),
        name: &str,
    ) -> Result<(), String> {
        crate::precision_document::scalar_and_name(name, 1.0)?;
        let mut extra = 0;
        refusable(|refusal| blood::typed_addition(self.records, name.len(), &mut extra, refusal))?;
        let (mut r, m) = self.native_dimensions();
        r.push(dimensions);
        self.native_geometry_plan(
            self.dimensions(),
            &r,
            &m,
            self.channels.len(),
            false,
            extra,
            self.is_float(),
        )
        .map(|_| ())
    }
    /// `float` charges the records as a 32-bit float document's; every caller
    /// but [`Self::native_fits_geometry_as_float`] passes `self.is_float()`.
    #[allow(clippy::too_many_arguments)]
    fn native_geometry_plan(
        &self,
        canvas: (u32, u32),
        rasters: &[(u32, u32)],
        masks: &[(u32, u32)],
        channel_count: usize,
        hypothetical: bool,
        extra_header: u64,
        float: bool,
    ) -> Result<PrecisionNativePlan, String> {
        let (size, planes) = ([canvas.0, canvas.1], [rasters.len(), masks.len()]);
        refusable(|refusal| {
            blood::typed_counts_fit(&size, planes[0], planes[1], channel_count, refusal)
        })?;
        // The comp payload is built ONCE, exactly as the writer builds it,
        // so the plan charges the bytes that will actually be written.
        let comps = crate::comps_native::payload(self.layer_comps(), |id| {
            Some(self.layer(self.layer_index_by_id(id)?)?.name().to_string())
        })?;
        let mut admission = AdjustmentAdmission::default();
        let mut nodes = Vec::with_capacity(self.records);
        self.plan_nodes(&self.layers, &mut nodes, &mut admission)?;
        let sources = crate::native_sources::precision_sources(self)?;
        let warp = crate::warp_native::typed_capacity(self)?;
        let counts = self.plan_counts(&sources, comps.len(), warp.0, extra_header, hypothetical);
        // `float` charges them as a float document's even where this one is not.
        let form = counts.form & !FLOAT | if float { FLOAT } else { 0 };
        let counts = [Counts { form, ..counts }];
        let channels = self.channels();
        let names: Vec<_> = channels.iter().map(|c| c.name().len()).collect();
        let provenances: Vec<_> = (channels.iter())
            .map(|c| c.metadata().provenance_len())
            .collect();
        let packets = packet_lengths(&self.metadata);
        let styles = crate::precision_style_native::precision_entries(self);
        let styles: Vec<_> = styles.iter().map(|(_, json, _)| json.len()).collect();
        let descriptions: Vec<_> = (crate::artwork_native::precision_entries(self).iter())
            .map(|(_, text)| text.len())
            .collect();
        let duotone = self.gray_policy().and_then(|policy| policy.duotone());
        let inks: Vec<_> = (duotone.iter())
            .flat_map(|inks| inks.inks())
            .map(|ink| ink.name.len())
            .collect();
        let mut header = 0;
        refusable(|refusal| {
            blood::typed_header(
                &counts,
                &nodes,
                &names,
                &provenances,
                &packets,
                &styles,
                &descriptions,
                &inks,
                masks.len(),
                channel_count,
                &mut header,
                refusal,
            )
        })?;
        // Source profiles may differ from the document's profile. Header bytes
        // count their serialized blobs once; three extra copies conservatively
        // account parsed TRCs just as for the captured document profile.
        let beside = [
            header,
            admission.total()? + sources.extra_nonpixel_retained(),
            self.profile.bytes().len() as u64,
            warp.1,
        ];
        let planes = (rasters, &sources.masters()[..]);
        finish_plan(
            canvas,
            planes,
            masks,
            channel_count,
            beside,
            storage(float, self.is_cmyk()),
            process_working_limit(),
        )
    }

    /// Lists the records from the bottom, each group after its children, and charges what preparing its adjustments holds.
    fn plan_nodes(
        &self,
        layers: &[PrecisionDocumentLayer],
        nodes: &mut Vec<Node>,
        admission: &mut AdjustmentAdmission,
    ) -> Result<(), String> {
        for layer in layers {
            let mut node = Node {
                kind: record_kind(&layer.content).into(),
                name: layer.name.len() as u64,
                description: 0,
            };
            match &layer.content {
                Content::Raster { .. } | Content::CmykRaster { .. } => {}
                // A CMYK record's retention and its preparation, the
                // reader's own charge (`AdjustmentAdmission::record_bytes`).
                Content::CmykAdjustment(state) => {
                    node.description = state.description().len() as u64;
                    admission.prepared = admission
                        .prepared
                        .checked_add(state.retained_bytes())
                        .ok_or("native adjustment retention overflow")?;
                    admission.peak = admission.peak.max(
                        crate::cmyk_adjust_layer::CmykAdjustmentState::prepare_scratch_bytes(
                            state.description(),
                        ),
                    );
                }
                Content::Adjustment(state) => {
                    node.description = state.description().len() as u64;
                    admission.plan_add(state, &self.profile)?;
                }
                Content::Group(children) | Content::PassThrough(children) => {
                    self.plan_nodes(children, nodes, admission)?;
                }
            }
            nodes.push(node);
        }
        Ok(())
    }

    /// What the document has of what a header counts: `comps` and `warp` are the bytes of those tables, `extra` a caller's.
    fn plan_counts(
        &self,
        sources: &crate::native_sources::SourceTable,
        comps: usize,
        warp: u64,
        extra: u64,
        hypothetical: bool,
    ) -> Counts {
        let (light, gray) = (self.global_light(), self.gray_policy());
        let settings: Vec<_> = self.channels().iter().map(|c| c.metadata()).collect();
        let form = [
            hypothetical,
            self.is_float(),
            self.evaluation() == crate::doc_evaluation::Evaluation::LinearLight,
            crate::background_native::precision_entry(self).is_some(),
            self.lab_policy().is_some(),
            crate::blend_if_channels_native::styles_multichannel16(self),
            crate::precision_channel_metadata::stated(&settings),
        ];
        let absent = u64::MAX;
        let projective = crate::source_transform_native::entries(&sources.bindings);
        let refusals = crate::source_refusal_native::entries(&sources.assets);
        let guides = crate::precision_guide_native::precision_entries(self);
        let (paths, masks) = (&self.paths.entries, self.vector_mask_table());
        let indexed = self.indexed_policy();
        let blended = crate::precision_blend_native::precision_modes(self);
        let blended = crate::precision_blend_native::claimed(&blended);
        Counts {
            form: (form.iter().rev()).fold(0, |bits, &on| bits << 1 | u32::from(on)),
            version: sources.version(),
            light: [light.angle, light.altitude],
            records: self.records as u64,
            guides: guides.map_or(absent, |(_, guides)| guides.len() as u64),
            locks: crate::precision_lock_native::precision_entries(self).len() as u64,
            closed: crate::precision_group_open_native::precision_entries(self).len() as u64,
            labels: crate::label_native::precision_entries(self).len() as u64,
            references: crate::reference_native::precision_entries(self).len() as u64,
            spots: crate::spot_channel_native::precision_entries(self).len() as u64,
            clipped: crate::precision_clip_native::precision_indices(self).len() as u64,
            outside: crate::mask_outside_native::precision_indices(self).len() as u64,
            blend_ifs: crate::precision_blend_if_native::precision_entries(self).len() as u64,
            blended: blended.map_or(0, |(_, count)| count as u64),
            comps: comps as u64,
            profile: self.profile.bytes().len() as u64,
            extra,
            cmyk: (self.cmyk_policy()).map_or(absent, |p| p.profile_bytes().len() as u64),
            gray: gray.map_or(absent, |p| p.bytes().len() as u64),
            overprints: (gray.and_then(|p| p.duotone()))
                .map_or(0, |inks| inks.overprints().len() as u64),
            colors: indexed.map_or(0, |p| p.palette().len() as u64),
            indices: indexed.map_or(0, |p| p.indices().len() as u64),
            packed: (self.bitmap_policy()).map_or(absent, |p| p.packed().len() as u64),
            projective: projective.len() as u64,
            refusals: refusals.len() as u64,
            refusal_bytes: refusals.iter().map(|(_, text)| text.len() as u64).sum(),
            samplers: self.color_samplers.len() as u64,
            variations: crate::generated_native::encoded_len(&self.generated_entries()),
            // The table's own bytes are charged by its JSON records alone
            // (sample size 0): the raster-part planes are mask planes of
            // `masks`, which the plan charges with every other. The
            // transient is charged WITH the planes: the writer builds the whole
            // table, planes included, beside the file.
            paths: crate::path_native::encoded_bound(paths, &masks, 0),
            paths_held: crate::path_native::transient_bound(paths, &masks, 2),
            sources: sources.header_bytes(),
            warp,
            words: self.words_alone(sources).len() as u64,
        }
    }
}

/// [`Counts`]' bit of a float document.
const FLOAT: u32 = 2;

/// The bytes of the packets there are.
fn packet_lengths(metadata: &crate::metadata::Metadata) -> Vec<usize> {
    let packets = [&metadata.exif, &metadata.xmp, &metadata.iptc];
    let packets = packets.into_iter().flatten();
    packets.map(|packet| packet.len()).collect()
}

/// A one-raster conversion uses the SAME native plan before allocating pixels.
/// The fixed header counts the default `Background` raster; the `channel_count`
/// saved channels the conversion carries are counted as canvas-sized planes.
pub(crate) fn flattened_plan(
    dimensions: (u32, u32),
    profile: &crate::icc::IccProfile,
    metadata: &crate::metadata::Metadata,
    channel_count: usize,
) -> Result<PrecisionNativePlan, String> {
    let (packets, mut header) = (packet_lengths(metadata), 0);
    let profile = profile.bytes().len();
    refusable(|refusal| blood::typed_flattened(profile, &packets, &mut header, refusal))?;
    finish_plan(
        dimensions,
        (&[dimensions], &[]),
        &[],
        channel_count,
        [header, 0, profile as u64, 0],
        storage(false, false),
        process_working_limit(),
    )
}

/// A file's raster planes and its embedded originals.
type NativeColorPlanes<'a> = (&'a [(u32, u32)], &'a [Master]);

/// The plan of `rasters` (layer planes, 16-bit or, with `float`, raw f32)
/// beside embedded `originals` (extent, depth 8, 16 or 32), with no header,
/// masks or channels, under the process working limit. A black-box seam: a
/// placed-image shape near the plan's limits cannot otherwise be reached
/// without allocating it.
#[doc(hidden)]
pub fn native_color_plan(
    canvas: (u32, u32),
    rasters: &[(u32, u32)],
    originals: &[((u32, u32), u8)],
    float: bool,
) -> Result<PrecisionNativePlan, String> {
    let originals: Vec<_> = (originals.iter())
        .map(|&(dimensions, depth)| Master::new(dimensions, depth.into()))
        .collect();
    let limit = process_working_limit();
    let storage = storage(float, false);
    finish_plan(
        canvas,
        (rasters, &originals),
        &[],
        0,
        [0; 4],
        storage,
        limit,
    )
}

/// The reopen's scratch beside `retained` (`# Banded reopen`; `reopen_scratch` in `blood/precision_native_plan.blood`): `held` is
/// what the streamed reader holds beside the decoded planes, `banded` and `whole` the largest plane's decode by rows and whole.
/// Returns figure − `retained`. Monotone in every input, so the plan's figure
/// (built from inputs that dominate the reader's) covers the reader's.
pub(crate) fn reopen_scratch(
    retained: u64,
    held: u64,
    banded: u64,
    whole: u64,
    float: bool,
    float_raster_pixels: u64,
    cmyk: bool,
) -> Result<u64, String> {
    let (held, mut out) = ([retained, held, banded, whole], 0);
    let storage = storage(float, cmyk);
    refusable(|refusal| {
        blood::typed_reopen_scratch(&held, storage, float_raster_pixels, &mut out, refusal)
    })?;
    Ok(out)
}

/// What a document's rasters are stored as, for Blood.
pub(crate) fn storage(float: bool, cmyk: bool) -> u32 {
    u32::from(float) | u32::from(cmyk) << 1
}

/// The plan under a working `limit`, every refusal one of its two plain sentences. `beside` is the header, what preparing the
/// adjustments and the sources holds, the profile's bytes and the WARP originals'.
pub(crate) fn finish_plan(
    canvas: (u32, u32),
    (rasters, originals): NativeColorPlanes<'_>,
    masks: &[(u32, u32)],
    channel_count: usize,
    beside: [u64; 4],
    storage: u32,
    limit: u64,
) -> Result<PrecisionNativePlan, String> {
    let sizes =
        |sizes: &[(u32, u32)]| -> Vec<[u32; 2]> { sizes.iter().map(|&size| size.into()).collect() };
    let limits = [limit, decoder_cap()];
    let mut out = [0; 5];
    refusable(|refusal| {
        blood::typed_plan(
            &[canvas.0, canvas.1],
            &sizes(rasters),
            originals,
            &sizes(masks),
            channel_count,
            &beside,
            storage,
            &limits,
            &mut out,
            refusal,
        )
    })?;
    let [encoded_bound, serialized_pixel_bytes, reopen_retained_bytes, decode_scratch_bytes, write_scratch_bytes] =
        out;
    Ok(PrecisionNativePlan {
        encoded_bound,
        serialized_pixel_bytes,
        reopen_retained_bytes,
        decode_scratch_bytes,
        write_scratch_bytes,
    })
}
