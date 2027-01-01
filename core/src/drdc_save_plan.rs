//! The 8-bit native writer's capacity plan: an upper bound of the
//! bytes `DrDocument::write_native` writes (`encoded_bound`; the reopen plan
//! reads it as the file), the part of it the writer streams plane by plane
//! (`streamed_bound`), and the peak scratch the save needs beside the
//! document (`write_scratch_bytes`, which the host admits for the 8-bit `.rz`
//! save, snapshot and recovery write). Metadata only: it reads stored
//! dimensions and lengths, never `referenced_bytes` or the contiguous-view
//! cache, so the figure is the same with views live or evicted. It imposes no
//! cap of its own and does not run `native_save_preflight` (the save does,
//! first).
//!
//! # Formula
//! `encoded_bound` W mirrors the writer's order: 256 fixed bytes (magic, base
//! version, size, count, light, channel count, resolution, origin, guide
//! count, blob flags), 4 per conditional version word (13 words, a deliberate
//! over-count), per layer `64 + name + byte_png_bound(dims, 4)` plus the mask
//! (`64 + raw`), meta and style slots (`5 + len`), per channel `32 + name +
//! byte_png_bound(canvas, 1)`, the ICC and metadata blobs, `9·guides`, the
//! source table (`header_bytes + 16 + Σ source_png_encoded_bound`), every
//! tail table through its own module's `header_bytes` / `encoded_len`, and
//! the path table through `path_native::encoded_bound` plus its own word,
//! the variations table through `generated_native::encoded_len` plus its
//! own word, and word 79 through `raw_locals_native::header_bytes`.
//!
//! The held tables beside it: the WARP payload V, the GVAR table, the sampler, comps,
//! refusal and projective tables (the last two counted twice: their encoded
//! Vec is built and then appended), `32·layers` for the id/label/outside
//! lists, the largest style JSON, 128 KiB for the descriptor transients, and
//! the sources' `extra_nonpixel_retained` (descriptor expansion and three
//! profile copies, as the typed plan charges it), and the path table's
//! `path_native::transient_bound` (its JSON text, its Vec and the JSON tree;
//! 0 without a path).
//!
//! # Streamed writer (13C-2a)
//! The writer streams the file to its sink (`native_stream::FileSink`, or
//! the tile pool's skeleton sink), so the file is not a term. `S`
//! (`streamed_bound`) is the plane terms inside W: each layer's and
//! channel's `byte_png_bound`, each mask's raw bytes and each source asset's
//! `source_png_encoded_bound`. Every other byte of the file is in `W − S`:
//! the small fields and the tail tables encoded in place pass through the
//! writer's one scratch `Vec`, put before each plane, while each
//! length-prefixed slot (the ICC profile, the metadata packets, a layer's
//! meta and style) and each table built before the body (WARP, CSMP, PATH,
//! GVAR, already in `held`) goes to the sink from its own buffer, so the
//! `Vec` never takes a copy of a large payload. Each
//! 8-bit plane with `c` channels (4: a layer or an 8-bit asset; 1: a channel)
//! is encoded row by row (`png_rows8`), holding `T_k = 5·(c·w + 1) + 1 MiB`
//! (`byte_plane_transient`: three rows, a 64 KiB output block and one
//! row's overshoot, the stored pass's IDAT window); a 16-bit asset's `T_k` is
//! `native_png_encode_scratch`, a float master's 0. `T = max T_k`, and
//! `write_scratch_bytes = (W − S) + held + T + NATIVE_STREAM_WINDOW_BYTES +
//! BOOKKEEPING_BYTES + SAVE_OVERHEAD_BYTES`. A sink that cannot rewrite (the
//! skeleton) gets each PNG measured first, never staged, so the recovery
//! write holds the same rows. `tests/native_save_plan8_45mp.rs` counts the
//! live heap a save adds at gate M's sizes against this figure and against
//! its own row bound. `SAVE_OVERHEAD_BYTES` was measured beside the former
//! writer and is kept until 13C-6 measures this one.
//!
//! # Former writer's per-plane peak model (record)
//! Before 13C-2a the writer assembled the file in a Vec reserved at W and
//! encoded each plane whole through `image`'s `PngEncoder`. An 8-bit plane
//! with `c` channels, `px = w·h`, and G its W term:
//! `f = c·px + h` (the filtered stream), `Cm = ⌈3f/2⌉ + 4096` (fdeflate's
//! UltraFast output, literal codes ≤ 12 bits), `Sm = f + 5·⌈f/65535⌉ + 11`
//! (the stored-only fallback), `K = c·px` (the transient contiguous copy the
//! encoder read), `R = 2·(c·w + 1)` (png's two rows), and
//! `X = max(K + R + 2·Cm, K + R + Cm + 2·Sm, K + Sm + G, 2·G) + 1 MiB`;
//! `T_k = X − G`, and `write_scratch_bytes = W + held + T +
//! BOOKKEEPING_BYTES + SAVE_OVERHEAD_BYTES`, with no added margin. Gate M
//! below measured that writer.
//!
//! # Gate M (the former writer)
//! E = `ri_interval_max_phys_footprint` − the footprint read after
//! `proc_reset_footprint_interval`, around `dr_doc_save_native`; one case per
//! process, `MallocLargeCache=0`, three runs plus a baseline twin (every
//! twin 0), views live and after `dr_mixed_resources_evict_caches`; Apple M2
//! Max, release. S1: File ▸ New's white 8256×5504 Background plus a placed
//! RGB-noise layer (alpha 255); S2: one noise raster; S2p: S1 without the
//! Background; S3: two 7500×7500 noise layers; S4: S1 plus a
//! 64,000,000-byte incompressible resource on the placed layer; S5: S1 with
//! four-channel noise. Max E over both view states, the plan (`est`) and
//! `est` ÷ max E; `need` = est + the document's own bytes:
//!
//! | case | max E | file | encoded_bound | est | ÷ max E | need |
//! |---|---|---|---|---|---|---|
//! | S1 | 744,637,016 | 364,461,702 | 682,675,302 | 1,309,312,114 | 1.758 | 1,672,863,772 |
//! | S2 | 561,971,704 | 181,783,673 | 227,209,622 | 853,838,698 | 1.519 | 1,035,618,445 |
//! | S2p | 743,752,304 | 363,569,876 | 455,466,004 | 1,082,102,784 | 1.455 | 1,263,883,552 |
//! | S3 | 920,666,856 | 450,049,657 | 562,508,671 | 1,329,662,005 | 1.444 | 1,779,687,713 |
//! | S4 | 728,597,080 | 428,461,979 | 746,675,579 | 1,373,372,316 | 1.885 | 1,800,924,600 |
//! | S5 | 795,493,000 | 364,461,702 | 682,675,302 | 1,309,312,114 | 1.646 | 1,672,863,772 |
//!
//! `est` and `referenced − views` are identical live and evicted in every
//! case. The peaks were measured with the reserving writer, which the
//! margin's removal does not change. `est` includes the sources'
//! `extra_nonpixel_retained`, added after the measurement (+7,704 B for S1,
//! S2p and S5, +67,629 B for S4; the ratios are unchanged to three places).
//!
//! This module is the byte writer's capacity plan, which the host admits
//! (`dr_doc_native_save_scratch_bytes`; this module doc holds the formula and gate M).
//!
//! The sums are Blood's (`blood/drdc_save_plan.blood`); a document's lengths and counts are taken here.
use crate::blood;
use crate::blood_host::refusable;
use crate::doc::DrDocument;
use crate::native_sources::SourceTable;

/// A layer's sizes (`LayerSize` in `blood/drdc_save_plan.blood`).
#[repr(C)]
pub(crate) struct LayerSize {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) name: u64,
    pub(crate) mask: u64,
    pub(crate) meta: u64,
    pub(crate) style: u64,
}

/// What the document has beside its layers, channels and masters (`Counts` there).
#[repr(C)]
pub(crate) struct Counts {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) profile: u64,
    pub(crate) guides: u64,
    pub(crate) sources: u64,
    pub(crate) sources_held: u64,
    pub(crate) comps: u64,
    pub(crate) projective: u64,
    pub(crate) refusals: u64,
    pub(crate) samplers: u64,
    pub(crate) warp: u64,
    pub(crate) paths: u64,
    pub(crate) paths_held: u64,
    pub(crate) variations: u64,
    pub(crate) streamed: u64,
    pub(crate) words: u64,
}

/// The byte writer's capacity plan: the file's bound, its streamed part, and
/// what the host admits.
pub struct NativeSavePlan {
    pub encoded_bound: u64,
    /// The plane terms inside `encoded_bound` (the module doc's `S`).
    pub streamed_bound: u64,
    pub write_scratch_bytes: u64,
}

/// A layer (channels 4) or channel (channels 1) PNG: px·(channels + 1) + 4096.
/// Bounds the written PNG (≤ stored-only size + framing); the spare byte per
/// pixel is file-length slack only.
pub(crate) fn byte_png_bound(dimensions: (u32, u32), channels: u32) -> Result<u64, String> {
    let ((width, height), mut out) = (dimensions, 0);
    refusable(|refusal| blood::byte_png_bound(width, height, channels, &mut out, refusal))?;
    Ok(out)
}

/// An empty Vec with exactly `bytes` of capacity reserved (the path,
/// variation and generated-picture tables' buffers), or Err when the
/// allocation fails.
pub(crate) fn reserved(bytes: u64) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    usize::try_from(bytes)
        .ok()
        .and_then(|bytes| buf.try_reserve_exact(bytes).ok())
        .ok_or_else(|| "could not allocate the native document buffer".to_string())?;
    Ok(buf)
}

impl DrDocument {
    /// The 8-bit native writer's plan: the file's bound, its streamed part
    /// and the peak scratch beside the document (the module doc's formula).
    /// Depends only on stored dimensions and lengths, never on cached views.
    pub fn native_save_plan(&self) -> Result<NativeSavePlan, String> {
        Ok(self.native_plans()?.save)
    }

    /// [`Self::native_save_plan`] over the writer's `sources` table. Called
    /// by `native_plans` only, which computes both plans once.
    pub(crate) fn save_plan_with(&self, sources: &SourceTable) -> Result<NativeSavePlan, String> {
        let length = |text: Option<usize>| text.map_or(u64::MAX, |n| n as u64);
        let layers: Vec<_> = (self.layers.iter())
            .map(|layer| {
                let (width, height) = layer.pixels.dimensions();
                LayerSize {
                    width,
                    height,
                    name: layer.name.len() as u64,
                    mask: layer.mask.as_ref().map_or(u64::MAX, |mask| mask.byte_len()),
                    meta: length(layer.meta.as_ref().map(|meta| meta.len())),
                    style: length(layer.style.as_ref().map(|style| style.to_json().len())),
                }
            })
            .collect();
        let channels: Vec<_> = self.channels.iter().map(|c| c.name.len()).collect();
        let meta = &self.metadata;
        let packets = [&meta.exif, &meta.xmp, &meta.iptc].into_iter().flatten();
        let packets: Vec<_> = packets.map(|packet| packet.len()).collect();
        let profile = match self.profile.is_builtin_srgb() {
            true => 0,
            false => self.profile.bytes().len() as u64,
        };
        let comps = crate::comps_native::payload(&self.comps, |id| {
            Some(self.layers.get(self.layer_index_by_id(id)?)?.name.clone())
        })?;
        let projective = crate::source_transform_native::entries(&sources.bindings);
        let refusals = crate::source_refusal_native::entries(&sources.assets);
        // Word 74's PATH table by its bound,
        // the raster-part planes of live vector masks included.
        let (paths, masks) = (&self.paths.entries, self.vector_mask_table());
        let linear_light = self.evaluation() == crate::doc_evaluation::Evaluation::LinearLight;
        let streamed = [
            crate::identity_native::header_bytes(self.layers.len()),
            crate::mask_outside_native::header_bytes(
                crate::mask_outside_native::byte_indices(self).len(),
            ),
            crate::evaluation_native::header_bytes(linear_light),
            crate::label_native::header_bytes(crate::label_native::byte_entries(self).len()),
            crate::reference_native::header_bytes(
                crate::reference_native::byte_entries(self).len(),
            ),
            crate::spot_channel_native::header_bytes(
                crate::spot_channel_native::byte_entries(&self.channels).len(),
            ),
            crate::background_native::header_bytes(crate::background_native::byte_entry(self)),
        ];
        let counts = Counts {
            width: self.width,
            height: self.height,
            profile,
            guides: self.guides.len() as u64,
            sources: sources.header_bytes(),
            sources_held: sources.extra_nonpixel_retained(),
            comps: comps.len() as u64,
            projective: crate::source_transform_native::encoded_len(projective.len()),
            refusals: crate::source_refusal_native::encoded_len(&refusals),
            samplers: crate::sampler_native::encoded_len(&self.color_samplers),
            warp: crate::warp_native::byte_capacity(self)?.0,
            paths: crate::path_native::encoded_bound(paths, &masks, 1),
            paths_held: crate::path_native::transient_bound(paths, &masks, 1),
            variations: crate::generated_native::encoded_len(&self.generated_entries()),
            streamed: streamed.iter().sum(),
            words: self.words_alone(sources).len() as u64,
        };
        let mut out = [0; 3];
        refusable(|refusal| {
            blood::drdc_save_plan(
                &layers,
                &channels,
                &packets,
                &sources.masters(),
                &[counts],
                &mut out,
                refusal,
            )
        })?;
        let [encoded_bound, streamed_bound, write_scratch_bytes] = out;
        Ok(NativeSavePlan {
            encoded_bound,
            streamed_bound,
            write_scratch_bytes,
        })
    }

    /// The plan's `write_scratch_bytes`: what the host admits for the 8-bit
    /// native save, snapshot and recovery write
    /// (`dr_doc_native_save_scratch_bytes`).
    pub fn native_save_scratch_bytes(&self) -> Result<u64, String> {
        Ok(self.native_save_plan()?.write_scratch_bytes)
    }
}
