//! Native record preflight and decoding. All record and PNG dimensions are
//! validated before allocating any decoded pixel or mask planes.
//!
//! The reader streams the file (13C-2b): [`parse_native`] drives
//! `native_stream::Reader` over an open `NativeFile`, so each layer PNG, raw
//! mask and channel PNG is a span of the file, read only when it decodes.
//! A plane in the writer's form decodes row by row into tiles
//! (`png_rows8_read`); any other stored PNG, and a version 2–9 mask over
//! `MAX_PIXELS` (which the tile store refuses), decodes whole as before.
//!
//! The records, what is refused in them, the chain of words and what a word claims are read and checked in Blood
//! (`blood/drdc_read.blood`, `blood/native_words.blood`, and each table in its module's); what the PNG crate says of a plane, the JSON,
//! the layers and the decoding are here.

use std::io::Read;
use std::sync::Arc;

use super::*;
use crate::blend::BlendMode;
use crate::blood_host::{refusable, Lists};
use crate::cancel_io::Polled;
use crate::codecs_picture::{Picture, PictureLimits};
use crate::doc::{GrayRaster, LayerRaster};
use crate::doc_channel::Channel;
use crate::doc_guide::{normalized, Guide};
use crate::icc::IccProfile;
use crate::metadata::Metadata;
use crate::native_sources::{Master, PendingSources};
use crate::native_stream::{NativeFile, Payload};
use crate::pixels::{GrayImage, RgbaImage};
use crate::png_rows8_read::{decode_gray8, decode_rgba8, raw_gray8, writer_form};
use crate::style::{GlobalLight, LayerStyle};

/// What stands for a slot that is absent (`NONE` in `blood/native_sources.blood`).
const NONE: usize = usize::MAX;

/// A file's words, and its body's version, at either depth.
pub(crate) struct Words {
    pub(crate) words: Vec<u32>,
    pub(crate) version: u32,
}

impl Words {
    pub(crate) fn has(&self, word: u32) -> bool {
        self.words.contains(&word)
    }

    /// Checks `word` against what the file holds (`blood/native_words.blood`).
    pub(crate) fn claim(&self, word: u32, carries: bool) -> Result<(), String> {
        claim(word, self.has(word), carries)
    }

    /// Refuses bytes after the table of `word` when it is the file's last.
    fn ended(&self, word: u32, r: &Reader<'_>) -> Result<(), String> {
        refusable(|refusal| blood::native_ended(&self.words, word, r.remaining(), refusal))
            .map(|_| ())
    }
}

/// Parses a DRDC file of version 1 to 9 (version 1 predates layer masks
/// and layer meta, which default to absent; versions 1 and 2 predate the
/// clipped flag, which defaults to false; versions 1 to 3 predate the layer
/// style and the global light, which default to absent / (120°, 30°);
/// versions 1 to 4 predate the channel list, which defaults to empty;
/// versions 1 to 5 predate the document tail, so the resolution defaults to
/// 72 x 72 ppi, the colour profile to the built-in sRGB and the three
/// metadata packets to absent; versions 1 to 6 predate group structure,
/// locks and links, so every record loads as an unlocked, unlinked, open
/// RASTER entry at depth 0 — a flat stack, exactly what those files hold;
/// versions 1 to 7 predate the guide block, so a file of those versions loads
/// with no guides and its ruler origin at the canvas's top-left).
/// Corrupt or truncated input produces `Err`, never a panic; unknown
/// blend-mode values fall back to Normal, unknown LOCK bits are masked off,
/// opacity is clamped, the light and the resolution are sanitized, the four
/// document blobs are length-capped but otherwise uninterpreted, a style
/// is read LENIENTLY (`LayerStyle::from_json_lenient`: a style from a newer
/// build keeps the effects this build knows; only a structurally malformed
/// style — or an identity — loads as no style), a non-finite ruler-origin
/// component becomes 0.0, a guide with a non-finite position is dropped, an
/// out-of-canvas guide position or origin component is CLAMPED to the nearest
/// canvas edge, and the guide list is then re-sorted and de-duplicated into
/// the model's canonical form (`doc_guide::normalized`).
///
/// **Why the reader CLAMPS an out-of-canvas guide where `DrDocument::crop`
/// DROPS one.** The two are not in conflict: a guide that leaves a CROP
/// window was cut out of the picture by a deliberate user op, and keeping it
/// would leave a line that is invisible, unclickable and undeletable; a
/// nonsense position in a crafted file is a broken VALUE, and this reader's
/// standing rule is to put a broken value at the nearest legal one rather
/// than throw away the author's claim that a guide exists there.
///
/// What is REFUSED rather than repaired, because each is a RELATION between
/// stored quantities and a guess would be silent data loss: a mask length
/// that matches neither the layer nor the canvas, or that matches the wrong
/// one for the entry's kind (see [`DrDocument::write_native`]'s deferred
/// mask construction); a kind byte other than 0 or 1; a depth past
/// `doc_group::MAX_GROUP_DEPTH`; a malformed depth SEQUENCE, caught by one
/// `doc_group::validate_structure` walk after the records are read; a guide
/// ORIENTATION byte other than 0 or 1 and a guide COUNT over
/// `doc_guide::MAX_GUIDES`, which are the guide block's two structural
/// claims; and a file whose isolated groups declare more canvas area than
/// `MAX_GROUP_CANVAS_PIXELS` of `blood/drdc_capacity.blood`, checked as soon as the records are read,
/// before decoding. PNG dimensions and all record structure are inspected in
/// a first pass; pixel decoding starts only after the complete file fits.
///
/// Words 73, 69 and 65 and their `SOCT`/`SOSM` tables, written until
/// 2026-10-10 for smart objects, are bounds-checked and skipped
/// (`native_sources`' module doc): every binding of an asset with contents
/// is dropped and its layer opens with its stored pixels.
///
/// `job` reports progress per layer and per channel plane (each report a
/// checkpoint), and each plane's PNG decoder reads its span of `file`
/// through `cancel_io::Polled`; the caller settles a cancel to exactly
/// `operation cancelled`.
pub(crate) fn parse_native(file: &NativeFile, job: JobContext<'_>) -> Result<DrDocument, String> {
    let mut r = Reader::over_file(file);
    let Head {
        words,
        canvas,
        count,
        global_light,
    } = read_head(&mut r)?;
    let (version, [width, height]) = (words.version, canvas);
    // The identity wrapper (`identity_native`), the only word that is always written. A file WITHOUT it is
    // every file an earlier build wrote, and it mints fresh ids exactly as
    // this reader always did.
    let has_ids = words.has(crate::identity_native::BYTE_VERSION);
    let holds_sources = matches!(
        version,
        crate::native_sources::BYTE_SOURCE_VERSION
            | crate::native_sources::BYTE_LINK_VERSION
            | crate::native_sources::BYTE_RAW_VERSION
            | crate::native_sources::BYTE_RESOURCE_VERSION
            | crate::native_sources::BYTE_FILTER_VERSION
    );
    let mut layers = Vec::with_capacity(count);
    // The layers' pixels, and their masks'.
    let mut totals = [0; 2];
    // The placeholders are private to this parse. Metadata/structure can be
    // checked without allocating decoded planes; every placeholder is replaced
    // before the document is returned. Stored planes are spans of the file.
    let pending = (
        Arc::new(RgbaImage::new(0, 0)),
        Arc::new(GrayImage::new(0, 0)),
    );
    let mut layer_planes = Vec::with_capacity(count);
    for _ in 0..count {
        let (layer, planes) = read_layer(&mut r, version, canvas, &mut totals, &pending)?;
        layer_planes.push(planes);
        layers.push(layer);
    }
    // ONE walk over the finished records: a malformed depth sequence is a
    // relation between stored values, so it is refused like a mask length and
    // never repaired. Without it a child with no enclosing group would simply
    // DISAPPEAR from every projection, export and save with no error anywhere.
    if !validate_structure(&layers) {
        return Err("malformed layer group structure".to_string());
    }
    capacity::group_pixels(isolated_group_pixels(&layers, width, height))?;
    // D10, both directions and BEFORE the first PNG decode: word 49 is the
    // file's claim that some record's style carries a non-default knockout
    // key, and a claim that does not match the records is a broken RELATION,
    // never something to repair (`style_knockout`). Words 61, 63 and 71 by the same rule.
    words.claim(
        crate::style_knockout::BYTE_VERSION,
        crate::style_knockout::styles_carry_keys(&layers),
    )?;
    words.claim(
        crate::levels_native::BYTE_VERSION,
        crate::levels_native::byte_carries(&layers),
    )?;
    words.claim(
        crate::curves_native::BYTE_VERSION,
        crate::curves_native::byte_carries(&layers),
    )?;
    words.claim(
        crate::look_native::VERSION,
        crate::look_native::byte_carries(&layers),
    )?;
    let mut channels = Vec::new();
    let mut channel_planes = Vec::new();
    if version >= 5 {
        let mut count = 0;
        r.lend(|context, cursor, [], refusal| {
            blood::drdc_read_channel_list(context, cursor, &canvas, &mut count, refusal)
        })?;
        channels = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let (channel, png) = read_channel(&mut r, canvas, &pending.1)?;
            channel_planes.push(png);
            channels.push(channel);
        }
    }
    // Version 6: the document tail.
    let (resolution, profile, metadata) = if version >= 6 {
        read_tail(&mut r, holds_sources)?
    } else {
        (
            Resolution::default(),
            IccProfile::srgb(),
            Metadata::default(),
        )
    };
    // Version 8: the ruler origin and the guide list, closing the file.
    let (ruler_origin, guides) = if version >= 8 {
        read_guides(&mut r, canvas)?
    } else {
        ((0.0, 0.0), Vec::new())
    };
    let float_masters = words.has(crate::float_native::BYTE_MASTER_VERSION);
    let mut sources = if holds_sources {
        // No byte word admits a camera original on a float master (word 78
        // is typed only, `float_native`), so the claim is always false here.
        PendingSources::parse(&mut r, layers.len(), version, float_masters, false)?
    } else {
        PendingSources::default()
    };
    // Word 72 claims a float master the source table must hold.
    words.claim(
        crate::float_native::BYTE_MASTER_VERSION,
        sources.float_master_pixels() != 0,
    )?;
    // Word 79's claim, both directions, before any PNG decodes.
    let (pool_bytes, most_resources) = sources.raw_locals_claim();
    words.claim(
        crate::raw_locals_native::VERSION,
        crate::raw_locals_native::claim(pool_bytes, most_resources),
    )?;
    if words.has(crate::mask_outside_native::BYTE_VERSION) {
        let indices = crate::mask_outside_native::parse(&mut r, layers.len(), JobContext::NONE)?;
        for index in indices {
            let layer = &mut layers[index];
            if layer.mask.is_none() {
                return Err("native mask outside reference has no mask".into());
            }
            layer.mask_properties.outside_coverage = 255;
        }
        words.ended(crate::mask_outside_native::BYTE_VERSION, &r)?;
    }
    // The EVALUATION table, after every prior tail. A bad schema, a policy
    // this build does not know, a trailing word or a profile the policy
    // cannot decode all refuse HERE — before the first PNG is decoded —
    // because the policy is a claim about every pixel in the file.
    let linear_light = if words.has(crate::evaluation_native::BYTE_VERSION) {
        crate::evaluation_native::parse(&mut r)?;
        words.ended(crate::evaluation_native::BYTE_VERSION, &r)?;
        Some(Arc::new(crate::doc_evaluation::ByteTransfer::for_profile(
            &profile,
        )?))
    } else {
        None
    };
    // The LABEL table, after every prior tail, EVAL included. A bad schema, a
    // code this build does not know, an index out of order and a trailing
    // word all refuse HERE — before the first PNG is decoded — like every
    // other conditional table. A file without the word loads with label 0 on
    // every entry, which is what every document before this version holds.
    if words.has(crate::label_native::BYTE_VERSION) {
        let entries = crate::label_native::parse(&mut r, layers.len(), JobContext::NONE)?;
        for (index, code) in entries {
            layers[index].label = code;
        }
        words.ended(crate::label_native::BYTE_VERSION, &r)?;
    }
    // The COMP table, after every prior tail, LLBL included. A bad schema, a
    // length this build refuses, malformed JSON, a bad or repeated reference
    // and a trailing word all refuse HERE — before the first PNG is decoded
    // — like every other conditional table. Binding is by the PERSISTED ID
    // at schema 2 and by INDEX + NAME at schema 1 (`comps_native`), and it
    // runs only once the records carry their FINAL ids — the file's when
    // LIDS is present, the freshly minted ones otherwise — which is why the
    // parse and the rebind are separated by the identity table below. A
    // schema-2 payload in a file with no LIDS is refused outright: its ids
    // would be meaningless.
    let parsed_comps = if words.has(crate::comps_native::BYTE_VERSION) {
        Some(crate::comps_native::parse(
            &mut r,
            layers.len(),
            has_ids,
            JobContext::NONE,
        )?)
    } else {
        None
    };
    if words.has(crate::source_transform_native::BYTE_VERSION) {
        crate::source_transform_native::parse(&mut r, &mut sources, layers.len())?;
    }
    let pending_warp = if words.has(crate::warp_native::BYTE_VERSION) {
        let (entries, original_bytes) =
            crate::warp_native::parse(&mut r, layers.len(), 1, MAX_DRDC_DECODED_BYTES, |index| {
                let layer = layers.get(index)?;
                let (offset, dims) = layer_planes.get(index).map(|p| (layer.offset, p.1))?;
                Some(crate::warp_native::Fallback {
                    pixels: (layer.kind == LayerKind::Raster).then_some((offset, dims)),
                    mask: layer.mask.as_ref().map(|_| {
                        (
                            layer.mask_properties.offset,
                            layer_planes[index].3,
                            layer.mask_properties.linked,
                            layer.mask_properties.outside_coverage,
                        )
                    }),
                })
            })?;
        let masters = sources.assets.iter();
        let masters: Vec<_> = masters
            .map(|asset| Master::new(asset.dimensions, asset.depth.into()))
            .collect();
        refusable(|refusal| {
            blood::drdc_warp_capacity(
                original_bytes,
                &totals,
                &canvas,
                channels.len(),
                &masters,
                refusal,
            )
        })?;
        Some(entries)
    } else {
        None
    };
    // The RSPR table, after WARP and before LIDS. It only attaches borrowed
    // text to the pending assets, so every refusal lands before any PNG
    // decodes; a word with no RSRC table fails its count check.
    if words.has(crate::source_refusal_native::BYTE_VERSION) {
        crate::source_refusal_native::parse(&mut r, &mut sources)?;
    }
    // The CSMP table, after RSPR and before LIDS. A bad tag, schema, count or
    // sample size refuses here, before any PNG decodes; an entry off the
    // canvas is dropped (`sampler_native`).
    let color_samplers = if words.has(crate::sampler_native::BYTE_VERSION) {
        crate::sampler_native::parse(&mut r, width, height)?
    } else {
        Vec::new()
    };
    // The SOCT table, after CSMP and before LIDS, then SOSM: skipped, every
    // binding of an asset with contents dropped (`native_sources`).
    let has_stack = words.has(crate::native_sources::STACK_MODE_BYTE_WORD);
    if words.has(crate::native_sources::CONTENTS_BYTE_WORD) {
        let (assets, float) = crate::native_sources::skip_contents_table(
            &mut r,
            sources.assets.len(),
            words.has(crate::native_sources::FLOAT_CONTENTS_BYTE_WORD),
            has_stack,
        )?;
        // Word 73 claims a kind-3 entry the table must hold.
        words.claim(crate::native_sources::FLOAT_CONTENTS_BYTE_WORD, float)?;
        sources.drop_assets(&assets);
    }
    if has_stack {
        crate::native_sources::skip_stack_mode_table(&mut r, layers.len())?;
    }
    // The PATH table, before GVAR and LREF. A bad tag, schema, length or
    // JSON, a refused shape and a broken list rule all refuse here, before
    // any PNG decodes (`path_native`).
    let paths = if words.has(crate::path_native::BYTE_VERSION) {
        crate::path_native::parse(&mut r, layers.len(), 1)?
    } else {
        crate::path_native::ParsedTable::empty()
    };
    // Word 114's claim, both ways (`clipping_path_native`).
    words.claim(
        crate::clipping_path_native::WORD,
        crate::clipping_path_native::carries(&paths.entries),
    )?;
    // Word 116's claim, both ways (`subpath_ops_native`).
    words.claim(
        crate::subpath_ops_native::WORD,
        crate::subpath_ops_native::carries(&paths.entries, &paths.masks),
    )?;
    // The GVAR table, after PATH and before LREF (`generated_native`): every
    // entry names a generated, masked raster of its own dimensions, checked
    // before any PNG decodes.
    let variations = if words.has(crate::generated_native::WORD) {
        crate::generated_native::parse(&mut r, layers.len(), false, |index| {
            let layer = layers.get(index)?;
            let (_, dims, mask, mask_dims) = layer_planes.get(index)?;
            (layer.kind == LayerKind::Raster).then(|| crate::generated_native::Candidate {
                raster: *dims,
                tagged: layer
                    .meta
                    .as_deref()
                    .is_some_and(|m| crate::doc_gen_fill::check_tag(m).is_ok()),
                mask: (*mask).map(|_| (*mask_dims, layer.mask_properties.offset)),
            })
        })?
    } else {
        Vec::new()
    };
    // The LREF table, before SPOT and LIDS. A bad schema, count, order,
    // index or a (0, 0) point refuses here, before any PNG decodes
    // (`reference_native`).
    if words.has(crate::reference_native::BYTE_VERSION) {
        let entries = crate::reference_native::parse(&mut r, layers.len(), JobContext::NONE)?;
        for (index, reference) in entries {
            layers[index].reference = reference;
        }
    }
    // The SPOT table, after LREF and before LIDS. A bad schema, count,
    // order, index or ink refuses here, before any PNG decodes
    // (`spot_channel_native`).
    if words.has(crate::spot_channel_native::WORD) {
        let entries = crate::spot_channel_native::parse(&mut r, channels.len(), JobContext::NONE)?;
        for (index, ink) in entries {
            channels[index].spot = Some(ink);
        }
    }
    // The LBKG table, after SPOT and before LIDS: a bad schema, index or
    // role refuses here, before any PNG decodes (`background_native`). It
    // binds to the record's final id below, once LIDS is read.
    let background_entry = if words.has(crate::background_native::WORD) {
        Some(crate::background_native::parse(&mut r, layers.len())?)
    } else {
        None
    };
    // A vector mask's raster part is one more mask plane of its layer, and
    // each record must agree with the mask its layer stores
    // (`doc_vector_mask`) — both before the first PNG decodes.
    if version >= 10 {
        let parts: Vec<[u32; 2]> = paths.plane_dimensions().map(Into::into).collect();
        refusable(|refusal| blood::drdc_mask_pixels(totals[1], &parts, refusal))?;
    }
    for mask in &paths.masks {
        let stored = layer_planes
            .get(mask.layer)
            .and_then(|plane| plane.2.map(|_| plane.3));
        if !crate::vector_mask_common::table_mask_agrees(mask, stored) {
            return Err(crate::vector_mask_common::TABLE_MISMATCH.into());
        }
    }
    // The IDENTITY table, after every prior tail, LCMP included, and the ONE
    // table this format always writes (`identity_native`). A bad schema, a
    // count that is not the record count, a zero or repeated id and a
    // trailing word all refuse HERE, before the first PNG is decoded. A file
    // without the word keeps the ids `Layer::new` minted while reading it.
    if has_ids {
        let ids = crate::identity_native::parse(&mut r, layers.len(), JobContext::NONE)?;
        for (layer, id) in layers.iter_mut().zip(ids) {
            layer.id = id;
        }
        words.ended(crate::identity_native::BYTE_VERSION, &r)?;
    }
    let comps = if let Some((mut comps, bindings)) = parsed_comps {
        crate::comps_native::rebind(
            &mut comps,
            &bindings,
            |index| layers.get(index).map(|l| (l.id, l.name.clone())),
            |id| layers.iter().any(|l| l.id == id),
        );
        words.ended(crate::comps_native::BYTE_VERSION, &r)?;
        comps
    } else {
        Vec::new()
    };
    // The claims of the words about styles and descriptions, both directions and BEFORE the first PNG
    // decode, over the records and the parsed comps, each by its own module.
    words.claim(
        crate::style_instances::WORD,
        crate::style_instances::pending_stacked(&layers, &comps),
    )?;
    words.claim(
        crate::style_pattern::WORD,
        crate::style_pattern::pending_pattern(&layers, &comps),
    )?;
    words.claim(
        crate::pattern_angle_native::WORD,
        crate::pattern_angle_native::pending_angle(&layers, &comps),
    )?;
    words.claim(
        crate::gradient_options_native::WORD,
        crate::gradient_options_native::pending_options(&layers, &comps),
    )?;
    words.claim(
        crate::stroke_pattern_native::WORD,
        crate::stroke_pattern_native::pending_stroke_pattern(&layers, &comps),
    )?;
    words.claim(
        crate::contour_native::WORD,
        crate::contour_native::pending_contour(&layers, &comps),
    )?;
    words.claim(
        crate::noise_native::WORD,
        crate::noise_native::pending_noise(&layers, &comps),
    )?;
    words.claim(
        crate::texture_native::WORD,
        crate::texture_native::pending_texture(&layers, &comps),
    )?;
    words.claim(
        crate::glow_gradient_native::WORD,
        crate::glow_gradient_native::pending_glow_gradient(&layers, &comps),
    )?;
    words.claim(
        crate::wide_color_native::WORD,
        crate::wide_color_native::pending_wide(&layers, &comps),
    )?;
    words.claim(
        crate::blend_if_channels_native::WORD,
        crate::blend_if_channels_native::pending_multichannel(&layers, &comps),
    )?;
    // One way only: a byte
    // meta has always been opaque up to the meta cap, so a large meta without
    // the word reads as it always did; the word without one is refused.
    if words.has(crate::large_description_native::WORD) {
        words.claim(
            crate::large_description_native::WORD,
            crate::large_description_native::pending_large(&layers),
        )?;
    }
    words.claim(
        crate::gradient_smoothness_native::WORD,
        crate::gradient_smoothness_native::pending_smoothness(&layers, &comps),
    )?;
    words.claim(
        crate::gradient_midpoint_native::WORD,
        crate::gradient_midpoint_native::pending_midpoints(&layers, &comps),
    )?;
    words.claim(
        crate::fill_align_native::WORD,
        crate::fill_align_native::pending_align(&layers),
    )?;
    words.claim(
        crate::gradient_map_method_native::WORD,
        crate::gradient_map_method_native::byte_carries(&layers),
    )?;
    words.claim(
        crate::pattern_samples_native::WORD,
        crate::pattern_samples_native::pending_samples(&layers, &comps),
    )?;
    if holds_sources {
        words.ended(crate::native_sources::BYTE_SOURCE_VERSION, &r)?;
    }
    let layer_dims: Vec<(u32, u32)> = layer_planes.iter().map(|p| p.1).collect();
    sources.preflight_byte(&layers, &layer_dims, totals[0])?;
    let source_profiles = sources.profiles()?;
    // All aggregate capacities, structure, masks, channel dimensions and tail
    // slots passed before the first PNG decode or raw mask allocation.
    let planes = (layers.len() + channels.len()).max(1) as f64;
    for (index, (layer, (png, dims, mask, mask_dims))) in
        layers.iter_mut().zip(layer_planes).enumerate()
    {
        job.report(index as f64 / planes, 1)?;
        layer.pixels = layer_pixels(&png, dims, job)?;
        layer.mask = mask
            .map(|raw| mask_plane(&raw, mask_dims, job))
            .transpose()?;
    }
    let first_channel = layers.len();
    for (index, (channel, png)) in channels.iter_mut().zip(channel_planes).enumerate() {
        job.report((first_channel + index) as f64 / planes, 1)?;
        channel.data = channel_plane(&png, (width, height), job)
            .map_err(|e| format!("failed to decode channel plane: {e}"))?;
    }
    sources.materialize_byte(&mut layers, &profile, source_profiles)?;
    if let Some(entries) = pending_warp {
        crate::warp_native::attach_byte(entries, &mut layers, &profile)?;
    }
    crate::doc_gen_variations::attach_byte(&mut layers, variations, &profile);
    // The vector-mask records, bound to the layers' final ids and to the
    // mask planes just built: each stored mask is the plane its record baked.
    let vector_masks = crate::doc_vector_mask_carry::adopted_records(&layers, paths.masks)?;
    let background = background_entry.map(|(index, role)| crate::doc_background::BackgroundMark {
        layer: layers[index].id,
        role,
    });
    Ok(crate::doc::DocumentView {
        width,
        height,
        layers,
        global_light,
        channels,
        guides,
        ruler_origin,
        color_samplers,
        paths: crate::doc_path::DocPaths {
            entries: Arc::new(paths.entries),
            vector_masks: Arc::new(vector_masks),
        },
        profile,
        metadata,
        resolution,
        linear_light,
        comps,
        background,
    }
    .into())
}

/// A file up to its first layer.
struct Head {
    words: Words,
    canvas: [u32; 2],
    count: usize,
    global_light: GlobalLight,
}

/// The magic, the chain of words, the body's version and the header (`blood/drdc_read.blood`).
fn read_head(r: &mut Reader<'_>) -> Result<Head, String> {
    let (mut header, mut light) = ([0; 4], [0.0; 2]);
    let (_, [words]) = r.lend(|context, cursor, [words], refusal| {
        blood::drdc_read_head(
            context,
            cursor,
            DRDC_VERSION,
            &mut header,
            &mut light,
            words,
            refusal,
        )
    })?;
    let [version, width, height, count] = header;
    // Version 4 document fields; lenient on values, like opacity.
    let [angle, altitude] = light;
    let global_light = match version {
        ..4 => GlobalLight::default(),
        _ => GlobalLight { angle, altitude }.sane(),
    };
    Ok(Head {
        words: Words {
            words: words.counts.iter().map(|&word| word as u32).collect(),
            version,
        },
        canvas: [width, height],
        count: count as usize,
        global_light,
    })
}

/// A record's stored planes: its PNG, the pixels' size, its mask and the mask's size.
type Planes<'a> = (Payload<'a>, (u32, u32), Option<Payload<'a>>, (u32, u32));

/// Text of a file, lenient on UTF-8 (lossy).
fn lossy(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// The next layer's record, with placeholders for its planes, and the planes as the file has them. `totals` are the pixels of the
/// layers so far, and of their masks.
fn read_layer<'a>(
    r: &mut Reader<'a>,
    version: u32,
    canvas: [u32; 2],
    totals: &mut [u64; 2],
    (pending_pixel, pending_mask): &(Arc<RgbaImage>, Arc<GrayImage>),
) -> Result<(Layer, Planes<'a>), String> {
    let (mut record, mut held) = ([LayerRecord::default()], [0; 3]);
    let (takes, []) = r.lend(|context, cursor, [], refusal| {
        blood::drdc_read_layer_start(context, cursor, &mut record, &mut held, refusal)
    })?;
    let [name, at, len] = held;
    let name = lossy(takes[name]);
    let png = r.span(at as u64, len as u64);
    let dims = png_dimensions(&png, "layer pixels")?;
    let mut held = [0; 4];
    let (takes, []) = r.lend(|context, cursor, [], refusal| {
        let size = [dims.0, dims.1];
        blood::drdc_read_layer_rest(
            context,
            cursor,
            version,
            &canvas,
            &size,
            totals,
            &mut record,
            &mut held,
            refusal,
        )
    })?;
    let [at, len, meta, style] = held;
    let mask_raw = (len != NONE).then(|| r.span(at as u64, len as u64));
    let [record] = record;
    let [visible, masked, mask_enabled, clipped, group, open, linked] =
        std::array::from_fn(|bit| record.flags >> bit & 1 != 0);
    let mut mask_properties = crate::doc_mask::MaskProperties::at(record.mask_offset.into());
    mask_properties.linked = linked;
    mask_properties.density = record.density;
    mask_properties.feather = record.feather;
    let style = takes
        .get(style)
        .and_then(|json| LayerStyle::from_json_lenient(&String::from_utf8_lossy(json)).ok())
        // A byte document has no plates: a CMYK-channel Blend If (a
        // file this build's setter never writes) is dropped (#1).
        .map(|s| s.without_cmyk_blend_if())
        .filter(|s| !s.is_identity())
        .map(Arc::new);
    let layer = Layer {
        // A fresh identity per entry: layer ids are deliberately NOT
        // persisted, so a reopened document mints its own (`doc_identity`).
        id: crate::doc_identity::mint_layer_id(),
        retained_source: None,
        warp: None,
        generated: None,
        pixels: LayerRaster::shared(Arc::clone(pending_pixel)),
        offset: record.offset.into(),
        name,
        opacity: record.opacity,
        blend: BlendMode::from_c(record.blend as i32).unwrap_or(BlendMode::Normal),
        visible,
        mask: masked.then(|| GrayRaster::shared(Arc::clone(pending_mask))),
        mask_enabled,
        mask_properties,
        meta: takes.get(meta).map(|text| lossy(text).into()),
        clipped,
        style,
        kind: match group {
            true => LayerKind::Group,
            false => LayerKind::Raster,
        },
        depth: record.depth as u16,
        locks: record.locks,
        link: record.link,
        open,
        // Labels live in the conditional LLBL tail, never in a record,
        // so every entry starts unlabelled (`label_native`).
        label: 0,
        // Likewise the LREF tail (`reference_native`).
        reference: (0, 0),
    };
    Ok((layer, (png, dims, mask_raw, record.mask_size.into())))
}

/// The next channel's record, with a placeholder for its plane, and the plane's PNG.
fn read_channel<'a>(
    r: &mut Reader<'a>,
    canvas: [u32; 2],
    pending: &Arc<GrayImage>,
) -> Result<(Channel, Payload<'a>), String> {
    let (mut overlay_color, mut overlay_opacity) = ([0; 3], 0.0);
    let (mut color_indicates_selected, mut held) = (false, [0; 3]);
    let (takes, []) = r.lend(|context, cursor, [], refusal| {
        blood::drdc_read_channel(
            context,
            cursor,
            &mut overlay_color,
            &mut overlay_opacity,
            &mut color_indicates_selected,
            &mut held,
            refusal,
        )
    })?;
    let [name, at, len] = held;
    let png = r.span(at as u64, len as u64);
    let (width, height) = png_dimensions(&png, "channel plane")?;
    refusable(|refusal| blood::drdc_channel_plane(&[width, height], &canvas, refusal))?;
    // Through `Channel::new`, so the loaded channel gets a fresh
    // identity: `Channel::id` is a host-facing handle for as long as a
    // document is open, never a persisted property (see its doc).
    let channel = Channel {
        overlay_color,
        overlay_opacity,
        color_indicates_selected,
        ..Channel::new(&lossy(takes[name]), GrayRaster::shared(Arc::clone(pending)))
    };
    Ok((channel, png))
}

/// The document tail: the resolution, the profile and the metadata packets.
fn read_tail(
    r: &mut Reader<'_>,
    holds_sources: bool,
) -> Result<(Resolution, Arc<IccProfile>, Metadata), String> {
    let (mut ppi, mut places) = ([0.0; 2], [0; 4]);
    let (takes, []) = r.lend(|context, cursor, [], refusal| {
        blood::drdc_read_tail(context, cursor, &mut ppi, &mut places, refusal)
    })?;
    let [icc, exif, xmp, iptc] = places.map(|place| takes.get(place).copied());
    // An absent slot is the built-in sRGB (the writer elides it); a
    // present blob that no longer parses as an RGB profile falls back to
    // it too, rather than refusing a file whose pixels are fine.
    let parsed = icc.map(|bytes| IccProfile::parse(bytes).map(Arc::new));
    if holds_sources && matches!(parsed, Some(None)) {
        // A retained master and its fallback are interpreted in distinct
        // captured profiles. New source-bearing files cannot silently
        // reinterpret a corrupt fallback profile as sRGB. Older byte files
        // retain their established repair policy.
        return Err("invalid embedded-source document RGB profile".to_string());
    }
    Ok((
        Resolution {
            x: ppi[0],
            y: ppi[1],
        },
        parsed.flatten().unwrap_or_else(IccProfile::srgb),
        Metadata {
            exif: exif.map(Arc::from),
            xmp: xmp.map(Arc::from),
            iptc: iptc.map(Arc::from),
        },
    ))
}

/// The guide block: the ruler origin and the guides in the model's order.
fn read_guides(r: &mut Reader<'_>, canvas: [u32; 2]) -> Result<((f64, f64), Vec<Guide>), String> {
    let mut origin = [0.0; 2];
    let (_, [list]) = r.lend(|context, cursor, [list], refusal| {
        blood::drdc_read_guides(context, cursor, &canvas, &mut origin, list, refusal)
    })?;
    Ok((origin.into(), normalized(guides_of(list))))
}

/// The guides of a list as Blood hands it over (`Guides.handed` in `blood/drdc_read.blood`), for both depths' tables.
pub(crate) fn guides_of(list: Lists) -> Vec<Guide> {
    // Through `Guide::new`, so the loaded guide gets a fresh
    // identity: `Guide::id` is a host-facing handle for as long as a
    // document is open, never a persisted property (see its doc).
    // Room for as many as the file states, which the document's plans count.
    let mut guides = Vec::with_capacity(list.counts.iter().sum());
    for (&code, position) in list.bytes.iter().zip(list.numbers) {
        let orientation = GuideOrientation::from_c(code.into());
        guides.extend(orientation.map(|orientation| Guide::new(orientation, position)));
    }
    guides
}

/// Read PNG dimensions without inflating its pixels. Match the decoder's
/// existing allocation limit while inspecting any auxiliary PNG chunks too.
fn png_dimensions(png: &Payload<'_>, what: &str) -> Result<(u32, u32), String> {
    let picture = Picture::read(png.reader(), PictureLimits::default())
        .map_err(|e| format!("failed to inspect {what}: {e}"))?;
    let info = picture.info();
    capacity::decoded_bytes(info.bytes)?;
    Ok(info.size())
}

/// Whether a plane of `dimensions` takes a row path: the tile store refuses
/// a plane of zero area or over `MAX_PIXELS` (`tile_store::sample_count`),
/// and only the whole arms keep a contiguous fallback for one.
fn tiles_fit((w, h): (u32, u32)) -> bool {
    w > 0 && h > 0 && u64::from(w) * u64::from(h) <= MAX_PIXELS
}

/// `png` opened to be decoded whole through `image`, polled as it reads its span: a
/// stored PNG that is not in the writer's form.
fn whole<'a>(png: &Payload<'a>, job: JobContext<'a>) -> Result<Picture<'a>, String> {
    Picture::read(Polled::new(png.reader(), job), PictureLimits::default())
}

/// One layer plane (the module doc): the writer's form by rows into tiles,
/// else the whole decode, one decoded buffer at a time (`drdc_reopen_plan`),
/// tiled by `LayerRaster::unseeded` or kept contiguous over `MAX_PIXELS`.
fn layer_pixels(
    png: &Payload<'_>,
    dims: (u32, u32),
    job: JobContext<'_>,
) -> Result<LayerRaster, String> {
    let prefix = |e: String| format!("failed to decode layer pixels: {e}");
    if tiles_fit(dims) {
        if let Some(form) = writer_form(png, 4, job).map_err(prefix)? {
            return decode_rgba8(png, form, dims, job)
                .map(LayerRaster::from_tile_plane)
                .map_err(prefix);
        }
    }
    let picture = whole(png, job).map_err(prefix)?;
    let (width, height) = picture.info().size();
    let pixels = picture.rgba8().map_err(prefix)?;
    let pixels = RgbaImage::from_raw(width, height, pixels)
        .filter(|pixels| pixels.dimensions() == dims)
        .ok_or("decoded layer dimensions changed after preflight")?;
    Ok(LayerRaster::unseeded(pixels))
}

/// One raw mask of `dims`: by rows into tiles when the tile store takes its
/// size, else read whole into `GrayRaster::new`, whose contiguous fallback
/// keeps it. Only a version 2–9 mask can be over `MAX_PIXELS` (a layer- or
/// canvas-sized one, which `capacity::mask_dimensions` never bounded).
fn mask_plane(
    raw: &Payload<'_>,
    dims: (u32, u32),
    job: JobContext<'_>,
) -> Result<GrayRaster, String> {
    if tiles_fit(dims) {
        return raw_gray8(raw, dims, job).map(GrayRaster::from_tile_plane);
    }
    let len = usize::try_from(raw.len()).map_err(|_| "invalid layer mask")?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(len)
        .map_err(|_| "could not allocate native input")?;
    Polled::new(raw.reader(), job)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    GrayImage::from_raw(dims.0, dims.1, bytes)
        .map(GrayRaster::new)
        .ok_or_else(|| "invalid layer mask".to_string())
}

/// One channel plane at the canvas's `dimensions` (within `MAX_PIXELS`):
/// the writer's form by rows into tiles, else the whole decode's
/// `to_luma8`.
fn channel_plane(
    png: &Payload<'_>,
    dimensions: (u32, u32),
    job: JobContext<'_>,
) -> Result<GrayRaster, String> {
    if let Some(form) = writer_form(png, 1, job)? {
        return decode_gray8(png, form, dimensions, job).map(GrayRaster::from_tile_plane);
    }
    let picture = whole(png, job)?;
    let (width, height) = picture.info().size();
    let gray = GrayImage::from_raw(width, height, picture.gray8()?);
    Ok(GrayRaster::new(gray.expect("a decoded picture's gray")))
}
