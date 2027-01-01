//! The typed `.rz` writer: `precision_native`'s format, written in
//! order to a [`NativeSink`] — the temporary file `save_native` renames into
//! place, or the caller's `Vec` in `encode_native` — so the encoded file is
//! never assembled in memory. Its admission (`admit_native_write`) runs
//! before the temporary file exists; its figure is the plan's
//! `write_scratch_bytes` (`precision_native_plan`'s `# Streamed reader and
//! writer`).
//!
//! What stands between the planes, a record at a time, and the order of the conditional words are Blood's
//! (`blood/precision_native_write.blood`), and so are the tables' layouts.

use crate::blood;
use crate::job_control::JobContext;
use crate::native_sources::SourceTable;
use crate::native_stream::{put_words, NativeSink};
use crate::precision_codec::put_native_png;
use crate::precision_document::{Content, PrecisionDocument, PrecisionDocumentLayer};
use crate::precision_image::admit;

use super::{PrecisionNativePlan, STORAGE_TAG};

/// The table scratch's up-front capacity: one `append` chunk.
const TABLE_SCRATCH_BYTES: usize = 64 * 1024;

impl PrecisionDocument {
    /// The typed save's admission, before any byte is written (and before
    /// `save_atomically` creates the temporary file): the plan, then the
    /// document's retained bytes beside its `write_scratch_bytes`, which the
    /// job reserves.
    pub(crate) fn admit_native_write(
        &self,
        limit: u64,
        other_retained: u64,
        job: JobContext<'_>,
    ) -> Result<PrecisionNativePlan, String> {
        job.check()?;
        let plan = self.native_preflight()?;
        // The writer enforces the reader's GRAY checks (`gray_native::check`:
        // 32 ⇔ float, body profile = the twin), so a drifted Gray document
        // refuses its save by name instead of writing a file it cannot reopen.
        if let Some(policy) = self.gray_policy() {
            crate::gray_native::check(policy, self.is_float(), self.profile.bytes())?;
            // …and the reader's DUOT checks (`duotone_native::check`: u16
            // storage, a description the reader accepts).
            if let Some(inks) = policy.duotone() {
                crate::duotone_native::check(inks, self.is_float())?;
            }
        }
        // …and the reader's LAB checks (`lab_native::check`: u16 storage,
        // body profile = the Lab twin), by the same rule.
        if let Some(policy) = self.lab_policy() {
            crate::lab_native::check(policy, self.is_float(), self.profile.bytes())?;
        }
        // …and the reader's INDX checks (`indexed_native::check`: u16
        // storage, one raster at the origin, its pixels the plane's render).
        if let Some(policy) = self.indexed_policy() {
            crate::indexed_native::check(policy, self, job)?;
        }
        // …and the reader's BTMP checks (`bitmap_native::check`: 8-bit Gray
        // in u16 storage, one raster at the origin, no alpha channel, its
        // pixels the plane's render).
        if let Some(policy) = self.bitmap_policy() {
            crate::bitmap_native::check(policy, self, job)?;
        }
        admit(
            self.retained_bytes(),
            plan.write_scratch_bytes,
            other_retained,
            limit,
        )?;
        job.reserve(plan.write_scratch_bytes)?;
        Ok(plan)
    }

    /// Writes the document to `out` in the format's order, every byte under
    /// `plan.encoded_bound`. Records, channels and the source table stream
    /// straight to `out`; each small table is encoded into one reused scratch
    /// `Vec` (its encoder keeps its `&mut Vec<u8>` signature) and then
    /// appended, so beside the retained tiles the writer holds the pre-built
    /// tables, that scratch, one row and the sink's window
    /// (`precision_native_plan`'s write term).
    pub(crate) fn write_native(
        &self,
        plan: &PrecisionNativePlan,
        out: &mut dyn NativeSink,
        job: JobContext<'_>,
    ) -> Result<(), String> {
        job.check()?;
        let sources = crate::native_sources::precision_sources(self)?;
        let projective = crate::source_transform_native::entries(&sources.bindings);
        let warp = crate::warp_native::encode_typed(self)?;
        // Reserved once so the encoders' small exact `append` reservations
        // reuse its capacity instead of reallocating per append; a table
        // past it still grows (exactly) to its own size. The reservation is
        // one 64 KiB chunk, inside the write term's `BOOKKEEPING_BYTES`.
        let mut scratch = Vec::new();
        scratch
            .try_reserve_exact(TABLE_SCRATCH_BYTES)
            .map_err(|_| "could not allocate high-depth native output")?;
        let bound = plan.encoded_bound;
        let (sources_version, channels) = (sources.version(), self.channels());
        let ids = crate::identity_native::precision_ids(self);
        let settings: Vec<_> = channels.iter().map(|c| c.metadata()).collect();
        let cmyk = self.cmyk_policy().map(|policy| &**policy);
        let gray = self.gray_policy().map(|policy| &**policy);
        let duotone = gray.and_then(|policy| policy.duotone()).map(|inks| &**inks);
        let bitmap = self.bitmap_policy().map(|policy| &**policy);
        let lab = self.lab_policy().map(|policy| &**policy);
        let indexed = self.indexed_policy().map(|policy| &**policy);
        let background = crate::background_native::precision_entry(self);
        let spots = crate::spot_channel_native::precision_entries(self);
        let references = crate::reference_native::precision_entries(self);
        let light = self.global_light();
        let refusals = crate::source_refusal_native::entries(&sources.assets);
        let closed = crate::precision_group_open_native::precision_entries(self);
        let locks = crate::precision_lock_native::precision_entries(self);
        // Built ONCE here and handed to the encoder, as the plan charges it.
        let guides = crate::precision_guide_native::precision_entries(self);
        let labels = crate::label_native::precision_entries(self);
        let float = self.is_float();
        let linear_light = self.evaluation() == crate::doc_evaluation::Evaluation::LinearLight;
        let styles = crate::precision_style_native::precision_entries(self);
        let blend_if = crate::precision_blend_if_native::precision_entries(self);
        let clipped = crate::precision_clip_native::precision_indices(self);
        let outside = crate::mask_outside_native::precision_indices(self);
        let blended = crate::precision_blend_native::precision_modes(self);
        // The conditional words, each written only when the document needs it: a document that needs none of them has exactly the
        // prior writer's bytes. Their order in the file, and which have a table and where, is Blood's (`WORDS`).
        let mut carried = self.words_alone(&sources);
        // The mode's word, of which a document has one: a Duotone and a Bitmap document are Gray ones too.
        carried.extend(cmyk.map(|_| crate::cmyk_native::version(self)));
        carried.extend(gray.map(|_| match (duotone, bitmap) {
            (Some(_), _) => crate::duotone_native::WORD,
            (None, Some(_)) => crate::bitmap_native::WORD,
            (None, None) => crate::gray_native::WORD,
        }));
        carried.extend(crate::precision_blend_native::claimed(&blended).map(|(word, _)| word));
        for (word, carries) in [
            (crate::lab_native::WORD, lab.is_some()),
            (crate::indexed_native::WORD, indexed.is_some()),
            (crate::background_native::WORD, background.is_some()),
            (crate::spot_channel_native::WORD, !spots.is_empty()),
            (
                crate::reference_native::PRECISION_VERSION,
                !references.is_empty(),
            ),
            (
                crate::precision_light_native::PRECISION_VERSION,
                light != crate::style::GlobalLight::default(),
            ),
            (
                crate::source_refusal_native::PRECISION_VERSION,
                !refusals.is_empty(),
            ),
            (
                crate::precision_group_open_native::PRECISION_VERSION,
                !closed.is_empty(),
            ),
            (crate::warp_native::PRECISION_VERSION, !warp.is_empty()),
            (
                crate::source_transform_native::PRECISION_VERSION,
                !projective.is_empty(),
            ),
            (
                crate::precision_lock_native::PRECISION_VERSION,
                !locks.is_empty(),
            ),
            (
                crate::precision_guide_native::PRECISION_VERSION,
                guides.is_some(),
            ),
            (crate::label_native::PRECISION_VERSION, !labels.is_empty()),
            (crate::float_native::PRECISION_VERSION, float),
            (crate::evaluation_native::PRECISION_VERSION, linear_light),
            (
                crate::precision_style_native::PRECISION_VERSION,
                !styles.is_empty(),
            ),
            (
                crate::precision_blend_if_native::PRECISION_VERSION,
                !blend_if.is_empty(),
            ),
            (
                crate::precision_clip_native::PRECISION_VERSION,
                !clipped.is_empty(),
            ),
            (
                crate::mask_outside_native::PRECISION_VERSION,
                !outside.is_empty(),
            ),
            (
                crate::precision_channel_metadata::NATIVE_VERSION,
                crate::precision_channel_metadata::stated(&settings),
            ),
        ] {
            carried.extend(carries.then_some(word));
        }
        // The words in the runs `WORDS` has them in, each up to a table that is made there.
        let mut run = 0;
        let mut words = |out: &mut dyn NativeSink, carried: &[u32]| {
            let words = |fields, _| blood::typed_words(carried, run, fields);
            let put = append_fields(out, words, &[], bound, job);
            run += 1;
            put
        };
        words(out, &carried)?;
        let variations = crate::generated_native::encode(&self.generated_entries())?;
        carried.extend((!variations.is_empty()).then_some(crate::generated_native::WORD));
        words(out, &carried)?;
        let paths = crate::path_native::encode(&self.paths.entries, &self.vector_mask_table(), 2)?;
        carried.extend((!paths.is_empty()).then_some(crate::path_native::PRECISION_VERSION));
        words(out, &carried)?;
        let samplers = crate::sampler_native::encode(&self.color_samplers)?;
        carried.extend((!samplers.is_empty()).then_some(crate::sampler_native::PRECISION_VERSION));
        words(out, &carried)?;
        // The payload is built ONCE here and handed to the encoder, which is the same
        // quantity `precision_native_plan` charges.
        let comps = crate::comps_native::payload(&self.comps, |id| {
            Some(self.layer(self.layer_index_by_id(id)?)?.name().to_string())
        })?;
        carried.extend((!comps.is_empty()).then_some(crate::comps_native::PRECISION_VERSION));
        words(out, &carried)?;

        let descriptions = crate::artwork_native::precision_entries(self);
        let described = !descriptions.is_empty();
        let storage = if float {
            crate::float_native::STORAGE_TAG_FLOAT
        } else if cmyk.is_some() {
            crate::cmyk_native::STORAGE_TAG_CMYK
        } else {
            STORAGE_TAG
        };
        let numbers = [
            self.width,
            self.height,
            self.layers.len() as u32,
            self.records as u32,
        ];
        let (profile, metadata) = (self.profile.bytes(), &self.metadata);
        let packets = [&metadata.exif, &metadata.xmp, &metadata.iptc].map(Option::as_deref);
        let lengths = packets.map(|packet| packet.map_or(usize::MAX, <[u8]>::len));
        let own: Vec<&[u8]> = std::iter::once(&profile[..])
            .chain(packets.into_iter().flatten())
            .collect();
        let ppi = [self.resolution.x, self.resolution.y];
        let head = |fields, _| {
            blood::typed_body_head(
                sources_version,
                described,
                storage,
                &numbers,
                profile.len(),
                &ppi,
                &lengths,
                fields,
            )
        };
        append_fields(out, head, &own, bound, job)?;
        put_records(&self.layers, out, bound, job, &mut 0, self.records, float)?;
        let count = |fields, _| blood::native_count(channels.len(), fields);
        append_fields(out, count, &[], bound, job)?;
        for channel in channels {
            let (name, plane) = (channel.name().as_bytes(), channel.plane());
            let size = <[u32; 2]>::from(plane.dimensions());
            let start = |fields, _| blood::typed_channel_start(name.len(), &size, fields);
            append_fields(out, start, &[name], bound, job)?;
            put_plane(out, plane, bound, job)?;
        }
        let prefix = |fields, _| blood::typed_source_prefix(sources_version, described, fields);
        append_fields(out, prefix, &[], bound, job)?;
        sources.encode(out, bound, job)?;
        let mut pooled = false;
        blood::typed_pooled(sources_version, &mut pooled);
        if described || pooled {
            table(out, &mut scratch, bound, job, |t, room| {
                crate::artwork_native::encode(&descriptions, t, room, job)
            })?;
        }
        table(out, &mut scratch, bound, job, |t, room| {
            crate::precision_channel_metadata::encode(&settings, t, room, job)
        })?;
        table(out, &mut scratch, bound, job, |t, room| {
            crate::precision_blend_native::encode(&blended, t, room, job)
        })?;
        table(out, &mut scratch, bound, job, |t, room| {
            crate::mask_outside_native::encode(&outside, t, room, job)
        })?;
        table(out, &mut scratch, bound, job, |t, room| {
            crate::precision_clip_native::encode(&clipped, t, room, job)
        })?;
        table(out, &mut scratch, bound, job, |t, room| {
            crate::precision_blend_if_native::encode(&blend_if, t, room, job)
        })?;
        table(out, &mut scratch, bound, job, |t, room| {
            crate::precision_style_native::encode(&styles, t, room, job)
        })?;
        table(out, &mut scratch, bound, job, |t, room| {
            crate::evaluation_native::encode(linear_light, t, room, job)
        })?;
        table(out, &mut scratch, bound, job, |t, room| {
            crate::float_native::encode(self.tone_map(), t, room, job)
        })?;
        table(out, &mut scratch, bound, job, |t, room| {
            crate::label_native::encode(&labels, t, room, job)
        })?;
        table(out, &mut scratch, bound, job, |t, room| {
            crate::comps_native::encode(&comps, t, room, job)
        })?;
        table(out, &mut scratch, bound, job, |t, room| {
            crate::precision_lock_native::encode(&locks, t, room, job)
        })?;
        table(out, &mut scratch, bound, job, |t, room| {
            crate::precision_guide_native::encode(&guides, t, room, job)
        })?;
        append(
            out,
            &crate::source_transform_native::encode(&projective)?,
            bound,
            job,
        )?;
        append(out, &warp, bound, job)?;
        table(out, &mut scratch, bound, job, |t, room| {
            crate::precision_group_open_native::encode(&closed, t, room, job)
        })?;
        append(
            out,
            &crate::source_refusal_native::encode(&refusals)?,
            bound,
            job,
        )?;
        table(out, &mut scratch, bound, job, |t, room| {
            crate::precision_light_native::encode(light, t, room, job)
        })?;
        append(out, &samplers, bound, job)?;
        append(out, &paths, bound, job)?;
        append(out, &variations, bound, job)?;
        table(out, &mut scratch, bound, job, |t, room| {
            crate::reference_native::encode(&references, t, room, job)
        })?;
        table(out, &mut scratch, bound, job, |t, room| {
            crate::spot_channel_native::encode(&spots, t, room, job)
        })?;
        table(out, &mut scratch, bound, job, |t, room| {
            crate::background_native::encode(background, t, room, job)
        })?;
        table(out, &mut scratch, bound, job, |t, room| {
            crate::cmyk_native::encode(cmyk, t, room, job)
        })?;
        table(out, &mut scratch, bound, job, |t, room| {
            crate::gray_native::encode(gray, t, room, job)
        })?;
        table(out, &mut scratch, bound, job, |t, room| {
            crate::duotone_native::encode(duotone, t, room, job)
        })?;
        table(out, &mut scratch, bound, job, |t, room| {
            crate::lab_native::encode(lab, t, room, job)
        })?;
        table(out, &mut scratch, bound, job, |t, room| {
            crate::indexed_native::encode(indexed, t, room, job)
        })?;
        table(out, &mut scratch, bound, job, |t, room| {
            crate::bitmap_native::encode(bitmap, t, room, job)
        })?;
        table(out, &mut scratch, bound, job, |t, room| {
            crate::identity_native::encode(&ids, t, room, job)
        })?;
        job.check()
    }
}

impl PrecisionDocument {
    /// The words with no table that the document needs, which the plan counts and the writer writes.
    pub(crate) fn words_alone(&self, sources: &SourceTable) -> Vec<u32> {
        let (paths, assets) = (&self.paths.entries, &sources.assets);
        [
            (
                crate::subpath_ops_native::WORD,
                crate::subpath_ops_native::carries(paths, &self.vector_mask_table()),
            ),
            (
                crate::pattern_samples_native::WORD,
                crate::pattern_samples_native::styles_samples16(self),
            ),
            (
                crate::clipping_path_native::WORD,
                crate::clipping_path_native::carries(paths),
            ),
            (
                crate::gradient_map_method_native::WORD,
                crate::gradient_map_method_native::precision_carries(self),
            ),
            (
                crate::fill_align_native::WORD,
                crate::fill_align_native::descriptions_align16(self),
            ),
            (
                crate::gradient_midpoint_native::WORD,
                crate::gradient_midpoint_native::styles_midpoints16(self),
            ),
            (
                crate::gradient_smoothness_native::WORD,
                crate::gradient_smoothness_native::styles_smoothness16(self),
            ),
            (
                crate::large_description_native::WORD,
                crate::large_description_native::descriptions_large16(self),
            ),
            (
                crate::blend_if_channels_native::WORD,
                crate::blend_if_channels_native::styles_multichannel16(self),
            ),
            (
                crate::wide_color_native::WORD,
                crate::wide_color_native::styles_wide16(self),
            ),
            (
                crate::glow_gradient_native::WORD,
                crate::glow_gradient_native::styles_glow_gradient16(self),
            ),
            (
                crate::texture_native::WORD,
                crate::texture_native::styles_texture16(self),
            ),
            (
                crate::noise_native::WORD,
                crate::noise_native::styles_noise16(self),
            ),
            (
                crate::contour_native::WORD,
                crate::contour_native::styles_contour16(self),
            ),
            (
                crate::stroke_pattern_native::WORD,
                crate::stroke_pattern_native::styles_stroke_pattern16(self),
            ),
            (
                crate::gradient_options_native::WORD,
                crate::gradient_options_native::styles_options16(self),
            ),
            (
                crate::pattern_angle_native::WORD,
                crate::pattern_angle_native::styles_angle16(self),
            ),
            (
                crate::style_pattern::WORD,
                crate::style_pattern::styles_pattern16(self),
            ),
            // A CMYK document claims its stacked styles with its own word 88.
            (
                crate::style_instances::WORD,
                !self.is_cmyk() && crate::style_instances::styles_stacked16(self),
            ),
            (
                crate::raw_locals_native::VERSION,
                crate::raw_locals_native::carries(assets.iter().map(|a| &**a)),
            ),
            (
                crate::look_native::VERSION,
                crate::look_native::precision_carries(self),
            ),
            (
                crate::float_native::RAW_MASTER_VERSION,
                crate::float_native::raw_masters_present(assets),
            ),
            (
                crate::float_native::MASTER_VERSION,
                crate::float_native::masters_present(assets),
            ),
            (
                crate::curves_native::PRECISION_VERSION,
                crate::curves_native::precision_carries(self),
            ),
            (
                crate::levels_native::PRECISION_VERSION,
                crate::levels_native::precision_carries(self),
            ),
            (
                crate::precision_style_knockout::TYPED_VERSION,
                crate::precision_style_knockout::styles_carry_keys16(self),
            ),
        ]
        .into_iter()
        .filter_map(|(word, carries)| carries.then_some(word))
        .collect()
    }
}

/// A record but for its pixels and its texts (`Record` in `blood/precision_native_write.blood`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Record {
    pub(crate) kind: u32,
    pub(crate) flags: u32,
    pub(crate) opacity: f32,
    pub(crate) offset: [i32; 2],
    pub(crate) mask_offset: [i32; 2],
    pub(crate) mask_size: [u32; 2],
    pub(crate) density: f32,
    pub(crate) feather: f32,
    pub(crate) size: [u32; 2],
    pub(crate) length: u64,
}

/// The kind of a record with this content.
pub(crate) fn record_kind(content: &Content) -> u32 {
    match content {
        Content::Raster { .. } | Content::CmykRaster { .. } => 0,
        Content::Group(_) => 1,
        Content::PassThrough(_) => 2,
        Content::Adjustment(_) | Content::CmykAdjustment(_) => 3,
    }
}

impl Record {
    fn of(layer: &PrecisionDocumentLayer) -> Self {
        let (size, length) = match &layer.content {
            Content::Raster { image, .. } => (image.dimensions(), 0),
            Content::CmykRaster { image, .. } => (image.dimensions(), 0),
            _ => match description(&layer.content) {
                Some(text) => ((0, 0), text.len()),
                None => ((0, 0), layer.children().map_or(0, <[_]>::len)),
            },
        };
        let mut record = Self {
            kind: record_kind(&layer.content),
            flags: u32::from(layer.visible),
            opacity: layer.opacity,
            offset: layer.offset().into(),
            size: size.into(),
            length: length as u64,
            ..Self::default()
        };
        if let Some(mask) = &layer.mask {
            let held = mask.properties();
            record.flags |= 2 | u32::from(mask.enabled()) << 2 | u32::from(held.linked) << 3;
            record.mask_offset = held.offset.into();
            record.mask_size = mask.plane().dimensions().into();
            record.density = held.density;
            record.feather = held.feather;
        }
        record
    }
}

/// An adjustment's description.
fn description(content: &Content) -> Option<&str> {
    match content {
        Content::Adjustment(state) => Some(state.description()),
        Content::CmykAdjustment(state) => Some(state.description()),
        _ => None,
    }
}

/// Writes `layers` and what is inside them, each record before its children; `finished` of the document's `total` are written, and
/// `float` is the document's.
fn put_records(
    layers: &[PrecisionDocumentLayer],
    out: &mut dyn NativeSink,
    bound: u64,
    job: JobContext<'_>,
    finished: &mut usize,
    total: usize,
    float: bool,
) -> Result<(), String> {
    for layer in layers {
        job.check()?;
        let (record, name) = ([Record::of(layer)], layer.name.as_bytes());
        let start = |fields, _| blood::typed_record_start(&record, name.len(), fields);
        append_fields(out, start, &[name], bound, job)?;
        if let Some(mask) = &layer.mask {
            put_plane(out, mask.plane(), bound, job)?;
        }
        let text = description(&layer.content).map(str::as_bytes);
        let own: Vec<_> = text.into_iter().collect();
        let content = |fields, _| blood::typed_record_content(&record, fields);
        append_fields(out, content, &own, bound, job)?;
        match &layer.content {
            Content::Raster { image, .. } if float => {
                crate::float_native::put_samples(out, image, bound, job)?
            }
            Content::Raster { image, .. } => put_native_png(
                out,
                image,
                bound,
                job.range(
                    *finished as f64 / total as f64,
                    (*finished + 1) as f64 / total as f64,
                ),
            )?,
            Content::CmykRaster { image, .. } => {
                crate::cmyk_native::put_raster(out, image, bound, job)?
            }
            Content::Group(children) | Content::PassThrough(children) => {
                put_records(children, out, bound, job, finished, total, float)?
            }
            Content::Adjustment(_) | Content::CmykAdjustment(_) => {}
        }
        *finished += 1;
        job.report(*finished as f64 / total as f64, 6)?;
    }
    Ok(())
}

/// Appends `bytes` to `out` in 64 KiB chunks, polling `job` before each,
/// refusing past `bound`. Every typed table encoder writes through it: the
/// sixteen that keep a `&mut Vec<u8>` (coerced here), and the streamed
/// records, channels and sources.
pub(crate) fn append(
    out: &mut dyn NativeSink,
    bytes: &[u8],
    bound: u64,
    job: JobContext<'_>,
) -> Result<(), String> {
    if out
        .position()
        .checked_add(bytes.len() as u64)
        .is_none_or(|size| size > bound)
    {
        return Err("high-depth native encoding exceeds its admitted size".into());
    }
    if !out.reserve(bytes.len()) {
        return Err("could not allocate high-depth native output".into());
    }
    for chunk in bytes.chunks(64 * 1024) {
        job.check()?;
        out.put(chunk)?;
    }
    Ok(())
}

/// Puts a record laid out in Blood through [`append`].
pub(crate) fn append_fields(
    out: &mut dyn NativeSink,
    layout: impl FnOnce(u64, u64) -> i32,
    own: &[&[u8]],
    bound: u64,
    job: JobContext<'_>,
) -> Result<(), String> {
    crate::native_stream::put_fields(out, layout, own, |out, bytes| {
        append(out, bytes, bound, job)
    })
}

/// One small table: encoded into `scratch` under the room left before
/// `bound`, then appended to `out`. `scratch` is cleared first and reused,
/// so the writer holds at most the largest table (≤ the plan's header).
fn table(
    out: &mut dyn NativeSink,
    scratch: &mut Vec<u8>,
    bound: u64,
    job: JobContext<'_>,
    encode: impl FnOnce(&mut Vec<u8>, u64) -> Result<(), String>,
) -> Result<(), String> {
    scratch.clear();
    encode(scratch, bound.saturating_sub(out.position()))?;
    append(out, scratch, bound, job)
}

/// A typed plane's samples ([`put_plane_samples`]), whose byte length its record ends with,
/// first offered to the sink as tiles (`NativeSink::raster`,
/// which only the tile pool's skeleton sink takes), else announced as one
/// payload.
fn put_plane(
    out: &mut dyn NativeSink,
    plane: &crate::precision_mask::PrecisionPlane,
    bound: u64,
    job: JobContext<'_>,
) -> Result<(), String> {
    if out.raster(crate::native_stream::RasterRef::Gray16Raw(
        plane.tile_plane(),
    ))? {
        return Ok(());
    }
    out.begin_blob(plane.storage_bytes())?;
    put_plane_samples(out, plane.runs(), bound, job)
}

/// A typed plane's row-major samples, little endian, staged and appended
/// 4096 samples at a time with one poll per block — the bytes and the
/// cadence of the contiguous plane's walk, read from the tiles' runs
/// (13B-4). The ONE writer of them, shared by [`put_plane`] and the tile
/// pool's rebuild (`doc_tile_pool`).
pub(crate) fn put_plane_samples<'a>(
    out: &mut dyn NativeSink,
    runs: impl Iterator<Item = &'a [u16]>,
    bound: u64,
    job: JobContext<'_>,
) -> Result<(), String> {
    let (mut staged, mut bytes) = ([0_u16; 4096], Vec::with_capacity(8192));
    let mut filled = 0;
    let mut put = |out: &mut dyn NativeSink, staged: &[u16]| {
        bytes.clear();
        put_words(&mut bytes, staged);
        append(out, &bytes, bound, job)
    };
    for &sample in runs.flatten() {
        if filled == 0 {
            job.check()?;
        }
        staged[filled] = sample;
        filled += 1;
        if filled == staged.len() {
            put(out, &staged)?;
            filled = 0;
        }
    }
    if filled > 0 {
        put(out, &staged[..filled])?;
    }
    Ok(())
}
