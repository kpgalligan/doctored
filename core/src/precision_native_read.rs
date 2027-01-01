//! Version-11/12/13 native borrowed-record validation followed by typed decoding.
//! This uses the shared bounded `native_stream::Reader` (over a caller's slice or a streamed file;
//! pixel payloads are spans read only when they decode), never the byte pixel decoder.
//!
//! Shared writer/reader capacity and complete operator/record preflight precede pixel decode. In
//! the banded reopen the reader decodes each 16-bit plane row by row straight into tiles
//! (`precision_png_rows.rs`), and the reopen decode term is
//! `precision_native_plan::reopen_scratch`: base = retained + held (the reader's small takes and
//! window, `Reader::held_bytes`; once the whole file) + the band (`native_png_band_scratch`, 16
//! rows of `8·w + 1` bytes plus 4 MiB) + bookkeeping, plus a quarter, with no cap at the 27 B/px
//! whole-plane figure (`precision_png::NATIVE_DECODE_BYTES_PER_PIXEL`, now the float figure and
//! still the 8-bit original's decode); the envelope, the reader and the asset inspector all read
//! it, its record is `precision_png_rows.rs`'s module doc, and an interlaced native plane is
//! refused (no Doctored writer emits one).
//!
//! The records, the words and every refusal of them are read in Blood (`blood/precision_native_read.blood`), what the tables may
//! say of the records is checked there too (`blood/precision_native_attach.blood`), and each table is its own module's. Here are the
//! order of the tables, what only Rust can find in one (a `LayerStyle`, a description's JSON), and the document
//! (`precision_native_records.rs` has its layers).
use std::sync::Arc;

use crate::blood;
use crate::blood_host::refusable;
use crate::drdc::{Reader, Words};
use crate::icc::IccProfile;
use crate::job_control::JobContext;
use crate::metadata::{Metadata, Resolution};
use crate::native_sources::{Master, PendingSources};
use crate::native_stream::Payload;
use crate::precision_adjustment::AdjustmentAdmission;
use crate::precision_document::{PrecisionDocument, PrecisionDocumentLayer};
use crate::precision_image::{admit, BOOKKEEPING_BYTES};
use crate::precision_mask::PrecisionChannel;
use crate::precision_native_plan::reopen_scratch;

use super::records::{plane, Pending, Plan, Records, Table};

/// A file up to its first record.
struct Head<'a> {
    words: Words,
    /// The version, the canvas's width and height, and how many records its root has and there are.
    numbers: [u32; 5],
    profile: &'a [u8],
    resolution: Resolution,
    packets: [Option<&'a [u8]>; 3],
}

/// The magic, the chain of words, the body's version and its header.
fn read_head<'a>(reader: &mut Reader<'a>) -> Result<Head<'a>, String> {
    let (mut numbers, mut ppi, mut places) = ([0; 5], [0.0; 2], [0; 4]);
    let (takes, [words]) = reader.lend(|context, cursor, [words], refusal| {
        blood::typed_read_head(
            context,
            cursor,
            &mut numbers,
            &mut ppi,
            &mut places,
            words,
            refusal,
        )
    })?;
    let [profile, packets @ ..] = places;
    let ([x, y], version) = (ppi, numbers[0]);
    Ok(Head {
        words: Words {
            words: words.counts.iter().map(|&word| word as u32).collect(),
            version,
        },
        numbers,
        profile: takes[profile],
        resolution: Resolution { x, y },
        packets: packets.map(|place| takes.get(place).copied()),
    })
}

/// The channels, each its name and its plane, the version of the source table that is next, or 0, and whether the descriptions'
/// follows it.
type Channels<'a> = (Vec<(&'a str, Payload<'a>)>, u32, bool);

fn read_channels<'a>(
    reader: &mut Reader<'a>,
    head: &[u32; 5],
    plan: &mut [Plan; 1],
    job: JobContext<'_>,
) -> Result<Channels<'a>, String> {
    let mut after = [0; 2];
    let (takes, [list]) = reader.lend(|context, cursor, [list], refusal| {
        let job = blood::host(&job);
        blood::typed_read_channels(context, cursor, head, plan, &mut after, job, list, refusal)
    })?;
    let channels = list.counts.as_chunks::<3>().0.iter();
    let channels = channels.map(|&[name, at, len]| {
        // Blood has found it to be UTF-8.
        let name = std::str::from_utf8(takes[name]).unwrap_or_default();
        (name, reader.span(at as u64, len as u64))
    });
    Ok((channels.collect(), after[0], after[1] != 0))
}

/// The claims of the words that `drb_typed_claim` checks.
#[derive(Clone, Copy)]
enum Claim {
    /// A Blend If on a CMYK plate.
    Plates,
    Stacked,
    /// An alpha channel or a vector mask, in a CMYK document.
    Channels,
    Warp,
}

fn claim(which: Claim, words: &Words, carries: bool) -> Result<(), String> {
    refusable(|refusal| blood::typed_claim(which as u32, &words.words, carries, refusal))
        .map(|_| ())
}

/// Each entry of a table with no value, a record's index alone.
fn bare(indices: Vec<usize>) -> impl Iterator<Item = (usize, [u32; 2])> {
    indices.into_iter().map(|index| (index, [0; 2]))
}

/// A style as its table gives it to a record: its pad, and `EFFECTS` and `KEYED` of `blood/precision_native_attach.blood`.
fn style_value(style: &crate::style::LayerStyle) -> [u32; 2] {
    let keyed = style.knockout != crate::style::Knockout::None || style.blend_interior_as_group;
    let marks = u32::from(style.has_enabled_effects()) << 5 | u32::from(keyed) << 6;
    [style.pad(), marks]
}

/// The typed reader, over a caller's slice or a streamed file
/// (`native_stream`); both parse and admit identically. Words 70, 68 and 66
/// and their `SOCT`/`SOSM` tables, written until 2026-10-10 for smart
/// objects, are bounds-checked and skipped (`native_sources`' module doc):
/// every binding of an asset with contents is dropped and its record opens
/// with its stored pixels. `after_preflight` runs once the final admission
/// is reserved, before any adjustment is prepared or pixel decodes
/// (`precision_native::open_native_observed`).
pub(crate) fn parse_within(
    mut reader: Reader<'_>,
    limit: u64,
    other_retained: u64,
    job: JobContext<'_>,
    after_preflight: Option<&mut dyn FnMut()>,
) -> Result<PrecisionDocument, String> {
    job.check()?;
    // Inspection retains only bounded record descriptors, small takes and
    // spans: the reader's held bytes (`native_stream`).
    admit(
        reader.held_bytes(),
        BOOKKEEPING_BYTES,
        other_retained,
        limit,
    )?;
    job.reserve(reader.held_bytes() + BOOKKEEPING_BYTES)?;
    let head = read_head(&mut reader)?;
    let (words, profile_bytes) = (&head.words, head.profile);
    let [_, width, height, _, declared] = head.numbers;
    let (dimensions, declared) = ((width, height), declared as usize);
    let float = words.has(crate::float_native::PRECISION_VERSION);
    let has_ids = words.has(crate::identity_native::PRECISION_VERSION);
    let has_cmyk = words.words.iter().any(crate::cmyk_native::is_word);
    let mut plan = [Plan::default()];
    let mut records = Records::read(&mut reader, &head.numbers, &words.words, &mut plan, job)?;
    let (channels, source_version, described) =
        read_channels(&mut reader, &head.numbers, &mut plan, job)?;
    let float_masters = words.has(crate::float_native::MASTER_VERSION);
    let float_raw_masters = words.has(crate::float_native::RAW_MASTER_VERSION);
    let mut sources = match source_version {
        0 => PendingSources::default(),
        version => PendingSources::parse(
            &mut reader,
            declared,
            version,
            float_masters,
            float_raw_masters,
        )?,
    };
    // Word 67 claims a float master the source table must hold (`float_native`).
    words.claim(
        crate::float_native::MASTER_VERSION,
        sources.float_master_pixels() != 0,
    )?;
    // Word 78 claims one of them carries a camera original.
    words.claim(
        crate::float_native::RAW_MASTER_VERSION,
        sources.float_raw_master_present(),
    )?;
    // Word 79's claim, both directions, before any payload decodes.
    let (pool_bytes, most_resources) = sources.raw_locals_claim();
    words.claim(
        crate::raw_locals_native::VERSION,
        crate::raw_locals_native::claim(pool_bytes, most_resources),
    )?;
    let has_large = words.has(crate::large_description_native::WORD);
    let descriptions = if described {
        // Word 102 (`large_description_native`) raises the entry cap to the
        // meta cap; without it an entry over 64 KiB keeps the size refusal.
        let cap = if has_large {
            crate::artwork_document::MAX_LARGE_DESCRIPTION
        } else {
            crate::artwork_document::MAX_DESCRIPTION
        };
        crate::artwork_native::parse(&mut reader, declared, cap)?
    } else {
        Vec::new()
    };
    let any_described = |test: fn(&str) -> bool| descriptions.iter().any(|(_, text)| test(text));
    // Word 102's claim, both directions: an entry over 64 KiB without the
    // word was refused by the cap above; the word without one is refused here.
    words.claim(
        crate::large_description_native::WORD,
        any_described(crate::large_description_native::is_large),
    )?;
    // Word 105's claim, both directions (`fill_align_native`), over the
    // parsed descriptions before any payload decodes.
    words.claim(
        crate::fill_align_native::WORD,
        any_described(crate::fill_align_native::describes_align),
    )?;
    // Each of them an ordinary raster's; and word 87's claim, both directions.
    let indices: Vec<_> = descriptions.iter().map(|&(index, _)| index).collect();
    let bound: Vec<_> = sources.bindings.iter().map(|b| b.layer).collect();
    refusable(|refusal| {
        blood::typed_described(&records.nodes, &indices, &bound, &words.words, refusal)
    })?;
    let channel_metadata = if words.has(crate::precision_channel_metadata::NATIVE_VERSION) {
        crate::precision_channel_metadata::parse(&mut reader, channels.len(), job)?
    } else {
        Vec::new()
    };
    let blend_word = (words.words.iter().copied())
        .find(|word| crate::precision_blend_native::VERSIONS.contains(word));
    if let Some(version) = blend_word {
        let modes = crate::precision_blend_native::parse(&mut reader, declared, version, job)?;
        let modes = modes
            .iter()
            .map(|&(index, mode)| (index, [mode.to_c() as u32, 0]));
        records.attach(Table::Modes, modes, version, dimensions)?;
    }
    if words.has(crate::mask_outside_native::PRECISION_VERSION) {
        let indices = crate::mask_outside_native::parse(&mut reader, declared, job)?;
        records.attach(Table::Outside, bare(indices), 0, dimensions)?;
    }
    if words.has(crate::precision_clip_native::PRECISION_VERSION) {
        let indices = crate::precision_clip_native::parse(&mut reader, declared, job)?;
        records.attach(Table::Clipped, bare(indices), 0, dimensions)?;
    }
    if words.has(crate::precision_blend_if_native::PRECISION_VERSION) {
        let multichannel = words.has(crate::blend_if_channels_native::WORD);
        let entries =
            crate::precision_blend_if_native::parse(&mut reader, declared, multichannel, job)?;
        let plates = (entries.iter()).any(|(_, b)| b.ranges().any(|r| r.channel.is_cmyk()));
        claim(Claim::Plates, words, plates)?;
        let indices = entries.iter().map(|&(index, _)| index).collect();
        records.attach(Table::BlendIfs, bare(indices), 0, dimensions)?;
        for (index, blend_if) in entries {
            records.set_blend_if(index, blend_if);
        }
    }
    if words.has(crate::precision_style_native::PRECISION_VERSION) {
        let samples = words.has(crate::pattern_samples_native::WORD);
        let entries = crate::precision_style_native::parse(&mut reader, declared, samples, job)?;
        let styles = (entries.iter()).map(|(index, style)| (*index, style_value(style)));
        records.attach(Table::Styles, styles, 0, dimensions)?;
        for (index, style) in entries {
            records.set_style(index, style);
        }
    }
    // Words 86, 85's channel half, 84 and 83 of a CMYK document, then word 50, over every record.
    refusable(|refusal| {
        blood::typed_structured(&records.nodes, &words.words, channels.len(), refusal)
    })?;
    // Words 62, 64 and 71, each by the one predicate the writer asks, over every description in the tree, and word 111, a
    // CMYK record's included.
    words.claim(
        crate::levels_native::PRECISION_VERSION,
        records.any_description(crate::levels_native::meta_carries),
    )?;
    words.claim(
        crate::curves_native::PRECISION_VERSION,
        records.any_description(crate::curves_native::meta_carries),
    )?;
    words.claim(
        crate::look_native::VERSION,
        records.any_description(crate::look_native::meta_carries),
    )?;
    words.claim(
        crate::gradient_map_method_native::WORD,
        records.any_adjustment(crate::gradient_map_method_native::describes_method),
    )?;
    // The EVALUATION table, after every prior tail. A bad schema, a policy
    // this build does not know or a trailing word refuses HERE, before any
    // PNG decodes — the policy is a claim about every pixel in the file.
    let has_evaluation = words.has(crate::evaluation_native::PRECISION_VERSION);
    if has_evaluation {
        crate::evaluation_native::parse(&mut reader)?;
    }
    // The FLOT table. Its operator and white point are admitted
    // by the same rule the editor's own `set_tone_map` applies.
    let tone_map = if float {
        Some(crate::float_native::parse(&mut reader)?)
    } else {
        None
    };
    // The LLBL table. A bad schema, a code this build does not
    // know or an index out of order refuses here, before any pixel decodes.
    if words.has(crate::label_native::PRECISION_VERSION) {
        let entries = crate::label_native::parse(&mut reader, declared, job)?;
        let labels = (entries.iter()).map(|&(index, code)| (index, [code.into(), 0]));
        records.attach(Table::Labels, labels, 0, dimensions)?;
    }
    // The LCMP table. Binding is by INDEX
    // + NAME and the pending nodes have no ids yet (the layers mint
    // them, and `adopt` then replaces them with the file's), so `rebind` runs
    // after construction.
    let (mut comps, comp_bindings) = if words.has(crate::comps_native::PRECISION_VERSION) {
        crate::comps_native::parse(&mut reader, declared, has_ids, job)?
    } else {
        (Vec::new(), Vec::new())
    };
    // The claims of the words about styles and descriptions, both
    // directions, over the records and the parsed comps, before any payload
    // decodes, each by its own module.
    claim(
        Claim::Stacked,
        words,
        records.any_style(crate::style_instances::is_stacked)
            || crate::style_instances::comps_stacked(&comps),
    )?;
    words.claim(
        crate::style_pattern::WORD,
        records.any_style(crate::style_pattern::holds_pattern)
            || crate::style_pattern::comps_pattern(&comps),
    )?;
    words.claim(
        crate::pattern_samples_native::WORD,
        records.any_style(crate::pattern_samples_native::holds_samples)
            || crate::pattern_samples_native::comps_samples(&comps)
            || any_described(crate::pattern_samples_native::describes_samples),
    )?;
    words.claim(
        crate::pattern_angle_native::WORD,
        records.any_style(crate::pattern_angle_native::holds_angle)
            || crate::pattern_angle_native::comps_angle(&comps),
    )?;
    words.claim(
        crate::gradient_smoothness_native::WORD,
        records.any_style(crate::gradient_smoothness_native::holds_smoothness)
            || crate::gradient_smoothness_native::comps_smoothness(&comps)
            || any_described(crate::gradient_smoothness_native::describes_smoothness),
    )?;
    words.claim(
        crate::gradient_midpoint_native::WORD,
        records.any_style(crate::gradient_midpoint_native::holds_midpoints)
            || crate::gradient_midpoint_native::comps_midpoints(&comps)
            || any_described(crate::gradient_midpoint_native::describes_midpoints),
    )?;
    words.claim(
        crate::gradient_options_native::WORD,
        records.any_style(crate::gradient_options_native::holds_options)
            || crate::gradient_options_native::comps_options(&comps),
    )?;
    words.claim(
        crate::stroke_pattern_native::WORD,
        records.any_style(crate::stroke_pattern_native::holds_stroke_pattern)
            || crate::stroke_pattern_native::comps_stroke_pattern(&comps),
    )?;
    words.claim(
        crate::contour_native::WORD,
        records.any_style(crate::contour_native::holds_contour)
            || crate::contour_native::comps_contour(&comps),
    )?;
    words.claim(
        crate::noise_native::WORD,
        records.any_style(crate::noise_native::holds_noise)
            || crate::noise_native::comps_noise(&comps),
    )?;
    words.claim(
        crate::texture_native::WORD,
        records.any_style(crate::texture_native::holds_texture)
            || crate::texture_native::comps_texture(&comps),
    )?;
    words.claim(
        crate::glow_gradient_native::WORD,
        records.any_style(crate::glow_gradient_native::holds_glow_gradient)
            || crate::glow_gradient_native::comps_glow_gradient(&comps),
    )?;
    words.claim(
        crate::wide_color_native::WORD,
        records.any_style(crate::wide_color_native::holds_wide)
            || crate::wide_color_native::comps_wide(&comps),
    )?;
    // A record's
    // own Blend If (`LBIF` schema 2 already refused without the word) or
    // a comp's recorded style.
    words.claim(
        crate::blend_if_channels_native::WORD,
        records.any_blend_if(|b| b.is_multichannel())
            || crate::blend_if_channels_native::comps_multichannel(&comps),
    )?;
    // The LLNK table. A bad tag or schema and a
    // count that is not the record count refuse here, before any pixel
    // decodes; reserved lock bits are MASKED rather than refused, so a file
    // from a newer build loads with the locks this build understands
    // (`doc_lock`'s module doc, `precision_lock_native`).
    if words.has(crate::precision_lock_native::PRECISION_VERSION) {
        let entries = crate::precision_lock_native::parse(&mut reader, declared, job)?;
        let locks = (entries.iter().enumerate()).map(|(i, &(locks, link))| (i, [locks, link]));
        records.attach(Table::Locks, locks, 0, dimensions)?;
    }
    // The LGDE table. A bad tag or schema, a
    // count past the cap and an unknown orientation byte refuse here, before
    // any pixel decodes; a nonsense POSITION is repaired rather than refused,
    // which is `drdc_read`'s standing split (`precision_guide_native`). The
    // chrome is assigned after construction, because a document is BUILT without it.
    let chrome = if words.has(crate::precision_guide_native::PRECISION_VERSION) {
        Some(crate::precision_guide_native::parse(
            &mut reader,
            width,
            height,
            job,
        )?)
    } else {
        None
    };
    if words.has(crate::source_transform_native::PRECISION_VERSION) {
        crate::source_transform_native::parse(&mut reader, &mut sources, declared)?;
    }
    let pending_warp = if words.has(crate::warp_native::PRECISION_VERSION) {
        claim(Claim::Warp, words, true)?;
        let (entries, original_bytes) =
            crate::warp_native::parse(&mut reader, declared, 2, super::MAX_DECODED_BYTES, |i| {
                records.nodes.get(i).map(Pending::fallback)
            })?;
        refusable(|refusal| blood::typed_warp_capacity(original_bytes, &mut plan, refusal))?;
        Some(entries)
    } else {
        None
    };
    preflight_sources(&sources, &records, &mut plan)?;
    // The LOPN table. A bad tag or schema, an empty,
    // unordered or out-of-range list and an index naming a non-group record
    // all refuse here, before any pixel decodes
    // (`precision_group_open_native`).
    if words.has(crate::precision_group_open_native::PRECISION_VERSION) {
        let entries = crate::precision_group_open_native::parse(&mut reader, declared, job)?;
        records.attach(Table::Closed, bare(entries), 0, dimensions)?;
    }
    // The RSPR table. It only attaches borrowed
    // text to the pending assets, so every refusal lands before any PNG
    // decodes; a word with no RSRC table fails its count check.
    if words.has(crate::source_refusal_native::PRECISION_VERSION) {
        crate::source_refusal_native::parse(&mut reader, &mut sources)?;
    }
    // The LGLT table. A bad tag or schema
    // refuses here, before any PNG decodes; the values are repaired through
    // `GlobalLight::sane` (`precision_light_native`).
    let light = if words.has(crate::precision_light_native::PRECISION_VERSION) {
        crate::precision_light_native::parse(&mut reader)?
    } else {
        crate::style::GlobalLight::default()
    };
    // The CSMP table. A bad tag, schema, count or
    // sample size refuses here, before any PNG decodes; an entry off the
    // canvas is dropped (`sampler_native`).
    let color_samplers = if words.has(crate::sampler_native::PRECISION_VERSION) {
        crate::sampler_native::parse(&mut reader, width, height)?
    } else {
        Vec::new()
    };
    // The SOCT table, then SOSM: skipped, every
    // binding of an asset with contents dropped (`native_sources`).
    let has_stack = words.has(crate::native_sources::STACK_MODE_PRECISION_WORD);
    if words.has(crate::native_sources::CONTENTS_PRECISION_WORD) {
        let (assets, float) = crate::native_sources::skip_contents_table(
            &mut reader,
            sources.assets.len(),
            words.has(crate::native_sources::FLOAT_CONTENTS_PRECISION_WORD),
            has_stack,
        )?;
        // Word 68 claims a kind-3 entry the table must hold.
        words.claim(crate::native_sources::FLOAT_CONTENTS_PRECISION_WORD, float)?;
        sources.drop_assets(&assets);
    }
    if has_stack {
        crate::native_sources::skip_stack_mode_table(&mut reader, declared)?;
    }
    // The PATH table. A bad tag, schema, length or
    // JSON, a refused shape and a broken list rule all refuse here, before
    // any PNG decodes (`path_native`).
    let paths = if words.has(crate::path_native::PRECISION_VERSION) {
        crate::path_native::parse(&mut reader, declared, 2)?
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
    // A vector mask's raster part is one more mask plane of its record,
    // and each record must also agree with the mask its record stores
    // (`precision_vector_mask`) — all before any PNG decodes.
    let parts: Vec<[u32; 2]> = paths.plane_dimensions().map(Into::into).collect();
    refusable(|refusal| blood::typed_mask_parts(&parts, &mut plan, refusal))?;
    for mask in &paths.masks {
        let stored = records.nodes.get(mask.layer).and_then(Pending::mask_size);
        if !crate::vector_mask_common::table_mask_agrees(mask, stored) {
            return Err(crate::vector_mask_common::TABLE_MISMATCH.into());
        }
    }
    let crate::path_native::ParsedTable {
        entries: paths,
        masks: vector_masks,
    } = paths;
    // Word 85's claim, both directions, before any payload decodes.
    let channelled = !channels.is_empty() || !vector_masks.is_empty();
    claim(Claim::Channels, words, channelled)?;
    // The GVAR table (`generated_native`): every entry names a generated, masked raster of its own
    // dimensions, and every picture's size, tag and cap is checked here,
    // before any payload decodes.
    let variations = if words.has(crate::generated_native::WORD) {
        let mut offered: Vec<_> = records.nodes.iter().map(Pending::candidate).collect();
        for &(index, text) in &descriptions {
            if let Some(Some(candidate)) = offered.get_mut(index) {
                candidate.tagged = crate::doc_gen_fill::check_tag(text).is_ok();
            }
        }
        crate::generated_native::parse(&mut reader, declared, has_cmyk, |index| {
            offered.get(index).copied().flatten()
        })?
    } else {
        Vec::new()
    };
    // The LREF table (`reference_native`): a bad schema, count, order, index or a (0, 0)
    // point refuses here, before any pixel decodes.
    if words.has(crate::reference_native::PRECISION_VERSION) {
        let entries = crate::reference_native::parse(&mut reader, declared, job)?;
        let points = (entries.iter()).map(|&(index, (x, y))| (index, [x as u32, y as u32]));
        records.attach(Table::References, points, 0, dimensions)?;
    }
    // The SPOT table
    // (`spot_channel_native`): a bad schema, count, order, index or ink
    // refuses here, before any pixel decodes. Applied in the channel build,
    // after CHPR's metadata.
    let spot_entries = if words.has(crate::spot_channel_native::WORD) {
        crate::spot_channel_native::parse(&mut reader, channels.len(), job)?
    } else {
        Vec::new()
    };
    // The LBKG table
    // (`background_native`): a bad schema, index or role refuses here,
    // before any pixel decodes. Bound to the record's final id below.
    let background_entry = if words.has(crate::background_native::WORD) {
        Some(crate::background_native::parse(&mut reader, declared)?)
    } else {
        None
    };
    // The CMYK table, the last one before LIDS (`cmyk_native`): a bad
    // schema, depth or profile refuses here, before any pixel decodes.
    let cmyk_policy = if has_cmyk {
        Some(crate::cmyk_native::parse(&mut reader)?)
    } else {
        None
    };
    // The GRAY table, in the CMYK table's place (`gray_native`): its depth
    // must agree with the storage and the body's profile must be its twin.
    let has_duotone = words.has(crate::duotone_native::WORD);
    let has_bitmap = words.has(crate::bitmap_native::WORD);
    let gray_policy = if words.has(crate::gray_native::WORD) || has_duotone || has_bitmap {
        // A Duotone document is 8 or 16 bits (`duotone_native`).
        if has_duotone {
            crate::duotone_native::check_storage(float)?;
        }
        let policy = crate::gray_native::parse(&mut reader)?;
        crate::gray_native::check(&policy, float, profile_bytes)?;
        // …and its DUOT table right after GRAY.
        let policy = if has_duotone {
            let inks = crate::duotone_native::parse(&mut reader)?;
            crate::duotone_native::check(&inks, float)?;
            policy.with_duotone(Some(Arc::new(inks)))
        } else {
            policy
        };
        Some(Arc::new(policy))
    } else {
        None
    };
    // The LAB table, in the same place (`lab_native`): u16 storage and the
    // body's profile byte-equal to the Lab twin.
    let lab_policy = if words.has(crate::lab_native::WORD) {
        let policy = crate::lab_native::parse(&mut reader)?;
        crate::lab_native::check(&policy, float, profile_bytes)?;
        Some(Arc::new(policy))
    } else {
        None
    };
    // The INDX table, in the same place (`indexed_native`): the palette, the
    // transparent index and the plane, checked against the body once the
    // document is built.
    let indexed_policy = if words.has(crate::indexed_native::WORD) {
        crate::native_modes::check(crate::indexed_native::WORD, &[float])?;
        Some(Arc::new(crate::indexed_native::parse(&mut reader)?))
    } else {
        None
    };
    // The BTMP table, after GRAY (`bitmap_native`): the packed plane,
    // checked against the body once the document is built.
    let bitmap_policy = if has_bitmap {
        crate::native_modes::check(crate::bitmap_native::WORD, &[float])?;
        Some(Arc::new(crate::bitmap_native::parse(&mut reader)?))
    } else {
        None
    };
    // The LIDS table, last of all and the ONE this format always writes
    // (`identity_native`). A bad schema, a count that is not
    // the record count and a zero or repeated id all refuse here.
    let ids = if has_ids {
        Some(crate::identity_native::parse(&mut reader, declared, job)?)
    } else {
        None
    };
    refusable(|refusal| blood::typed_finished(&plan, declared, reader.remaining(), refusal))?;
    let retained = {
        let packets: Vec<_> = head.packets.iter().flatten().map(|p| p.len()).collect();
        let texts: Vec<_> = descriptions.iter().map(|(_, text)| text.len()).collect();
        let provenances: Vec<_> = channel_metadata
            .iter()
            .map(|(_, text)| text.len())
            .collect();
        let held = [
            crate::generated_native::held_bytes(&variations),
            sources.nonpixel_retained_bound(),
            indexed_policy
                .as_ref()
                .map_or(0, |p| p.indices().len() as u64),
            bitmap_policy
                .as_ref()
                .map_or(0, |p| p.packed().len() as u64),
        ];
        let (profile, mut out) = (profile_bytes.len(), 0);
        blood::typed_retained(
            &plan,
            profile,
            &packets,
            &texts,
            &provenances,
            &held,
            &mut out,
        );
        out
    };
    let [Plan {
        band_scratch,
        decode_scratch,
        float_raster_pixels,
        ..
    }] = plan;
    let scratch = reopen_scratch(
        retained,
        reader.held_bytes(),
        band_scratch,
        decode_scratch,
        float,
        float_raster_pixels + sources.float_master_pixels(),
        has_cmyk,
    )?;
    admit(retained, scratch, other_retained, limit)?;
    job.reserve(retained + scratch)?;
    job.check()?;
    if let Some(hook) = after_preflight {
        hook();
    }
    sources.validate_raw_descriptors()?;
    for &(_, text) in &descriptions {
        job.check()?;
        crate::artwork_document::validate(text)?;
    }
    let profile =
        Arc::new(IccProfile::parse(profile_bytes).ok_or("invalid high-depth native RGB profile")?);
    let source_profiles = sources.profiles()?;
    let admission = |peak| AdjustmentAdmission {
        base: retained,
        scratch,
        other: other_retained,
        limit,
        prepared: 0,
        peak,
    };
    records.prepare(&profile, admission, job)?;
    let [exif, xmp, iptc] = head.packets.map(|packet| packet.map(Arc::from));
    let (metadata, resolution) = (Metadata { exif, xmp, iptc }, head.resolution);
    let mut layers = records.materialize(&profile, float, job)?;
    if let Some(entries) = pending_warp {
        crate::warp_native::attach_typed(entries, &mut layers, &profile)?;
    }
    let (assets, bindings) = sources.decode_assets(source_profiles, job)?;
    attach_sources(&mut layers, &bindings, &assets, &mut 0)?;
    crate::artwork_native::attach(&mut layers, &descriptions, &mut 0)?;
    crate::doc_gen_variations::attach_typed(&mut layers, variations, &profile);
    job.check()?;
    let channels = channels
        .into_iter()
        .enumerate()
        .map(|(index, (name, data))| {
            let mut channel = PrecisionChannel::new(name, plane(&data, dimensions, job)?)?;
            if let Some((metadata, text)) = channel_metadata.get(index) {
                channel.metadata = metadata.clone();
                if !text.is_empty() {
                    channel.metadata.provenance =
                        Some(crate::precision_channel_metadata::provenance(text)?);
                }
            }
            // SPOT after CHPR: the assignment above replaces the whole
            // metadata, whose `spot` CHPR never carries.
            if let Some(&(_, ink)) = spot_entries.iter().find(|(i, _)| *i == index) {
                channel.metadata.spot = Some(ink);
            }
            Ok(channel)
        })
        .collect::<Result<Vec<_>, String>>()?;
    let mut document = if let Some(policy) = cmyk_policy {
        // A CMYK document is built through the mode's gate with the policy the
        // CMYK table carried; it holds no evaluation policy.
        PrecisionDocument::build_cmyk(
            width,
            height,
            metadata,
            resolution,
            layers,
            channels,
            Arc::new(policy),
        )?
    } else if let Some(tone_map) = tone_map {
        // A FLOAT document is built through its own constructor with the map the
        // FLOT table carried: it is linear light by construction, so the
        // `with_evaluation` step below is skipped entirely rather than being
        // asked to switch a policy that is already fixed.
        PrecisionDocument::from_parts_float(
            width, height, profile, metadata, resolution, layers, channels, tone_map,
        )?
    } else {
        let document = PrecisionDocument::from_parts_and_channels(
            width, height, profile, metadata, resolution, layers, channels,
        )?;
        // The tables are built here, once, from the profile the file carried —
        // a profile the policy cannot decode refuses the OPEN rather than
        // producing a document whose every projection would refuse.
        if has_evaluation {
            document
                .with_evaluation(crate::doc_evaluation::Evaluation::LinearLight)?
                .ok_or("high-depth native evaluation policy could not be applied")?
        } else {
            document
        }
    };
    // The file's own ids REPLACE the freshly minted ones before anything
    // binds through them, so a comp entry and the host both see the
    // identity the document was saved with.
    if let Some(ids) = &ids {
        crate::identity_native::adopt(&mut document, ids)?;
    }
    bind_comps(&mut comps, &comp_bindings, &document);
    // The LBKG entry bound to the id the finished document's record holds.
    document.background = background_entry.and_then(|(index, role)| {
        let layer = document.layer_id(index)?;
        Some(crate::doc_background::BackgroundMark { layer, role })
    });
    document.comps = comps;
    // A file with no LGDE table leaves the built document's empty list and `(0, 0)`
    // origin exactly as they are.
    if let Some((origin, guides)) = chrome {
        document.guides = guides;
        document.ruler_origin = origin;
    }
    document.global_light = light;
    document.color_samplers = color_samplers;
    document.paths.set_entries(paths);
    // A raster-part plane is a small take of the PATH table
    // (`path_native::parse`), already held, so it converts as bytes.
    document.adopt_vector_masks(vector_masks, |data, dimensions| {
        plane(&Payload::Bytes(data), dimensions, job)
    })?;
    if let Some(policy) = lab_policy {
        return document.with_lab(policy);
    }
    // An Indexed file's body must be the
    // table's render (`indexed_native::check`).
    if let Some(policy) = indexed_policy {
        crate::indexed_native::check(&policy, &document, job)?;
        return document.with_indexed(policy);
    }
    let Some(policy) = gray_policy else {
        return Ok(document);
    };
    let document = document.with_gray(policy)?;
    // …and a Bitmap file is 8-bit Gray whose body must be the plane's
    // render (`bitmap_native::check`).
    match bitmap_policy {
        Some(policy) => {
            crate::bitmap_native::check(&policy, &document, job)?;
            document.with_bitmap(policy)
        }
        None => Ok(document),
    }
}

/// Binds parsed comp entries to the records the finished document holds.
fn bind_comps(
    comps: &mut [crate::doc_comps::LayerComp],
    bindings: &[Vec<crate::comps_native::CompBinding>],
    document: &PrecisionDocument,
) {
    crate::comps_native::rebind(
        comps,
        bindings,
        |index| {
            Some((
                document.layer_id(index)?,
                document.layer(index)?.name().to_string(),
            ))
        },
        |id| document.layer_index_by_id(id).is_some(),
    );
}

/// Inspect source headers and all postorder references before decoding any PNG.
fn preflight_sources(
    sources: &PendingSources<'_>,
    records: &Records<'_>,
    plan: &mut [Plan; 1],
) -> Result<(), String> {
    let (band, whole) = sources.inspect_pixels(&mut plan[0].decoded, super::MAX_DECODED_BYTES)?;
    let (mut numbers, mut ends) = (Vec::new(), Vec::new());
    for binding in &sources.bindings {
        numbers.extend_from_slice(binding.transform.numbers());
        ends.push(numbers.len());
    }
    let bound: Vec<_> = sources
        .bindings
        .iter()
        .map(|b| [b.layer, b.asset])
        .collect();
    let masters = sources.assets.iter();
    let masters: Vec<_> = masters
        .map(|a| Master::new(a.dimensions, a.depth.into()))
        .collect();
    refusable(|refusal| {
        let scratch = [band, whole];
        blood::typed_sources(
            &records.nodes,
            &bound,
            &numbers,
            &ends,
            &masters,
            &scratch,
            plan,
            refusal,
        )
    })
    .map(|_| ())
}

fn attach_sources(
    layers: &mut [PrecisionDocumentLayer],
    bindings: &[crate::native_sources::Binding],
    assets: &[Arc<crate::retained_source::SourceAsset>],
    index: &mut usize,
) -> Result<(), String> {
    use crate::precision_document::Content;
    for layer in layers {
        if let Content::Group(children) | Content::PassThrough(children) = &mut layer.content {
            attach_sources(
                Arc::make_mut(children).as_mut_slice(),
                bindings,
                assets,
                index,
            )?;
        }
        if let Some(binding) = bindings.iter().find(|b| b.layer == *index) {
            layer.retained_source = Some(crate::retained_source::RetainedSource16 {
                asset: assets[binding.asset].clone(),
                link: binding.link.clone(),
                transform: binding.transform,
                filter: binding.filter,
                rendered: layer
                    .source()
                    .ok_or("embedded source requires raster fallback")?
                    .clone(),
                rendered_offset: layer.offset(),
            });
        }
        *index += 1;
    }
    Ok(())
}
