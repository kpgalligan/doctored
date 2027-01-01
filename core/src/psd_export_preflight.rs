//! The depth-agnostic PSD export preflight: the pixel-free inventory both
//! document types fill in, the worst-case file arithmetic, the fixed refusal
//! order and the loss/observation inventory.
//!
//! The contract is "never silent": anything the chosen container cannot hold
//! either refuses the export with a reason, or appears in the report's
//! `losses`/`observations` before a single byte is written. Nothing here reads
//! a pixel, so a host can build it while a save panel is open. `psd_export`
//! and `psd_export16` own the record walks that turn an admitted document into
//! bytes.
//!
//! The same picture is written into one of three containers
//! (`psd_framing::LayeredContainer`: PSD, PSB, a layered TIFF). They share the
//! records and so every loss and observation; only the side limit, the file
//! limit, the row-table width in the worst-case size and the sentences that
//! name the format differ, and a PSD refused for a side or for size names PSB.
//!
//! An adjustment layer never refuses. One with a Photoshop record
//! (`psd_adjustment::encode`) is written as that record; any other is BAKED:
//! written as a canvas-sized pixel layer holding the document's picture up to
//! and including it (`psd_export_bake`), reported as a loss per layer, with
//! `bake_scratch_bytes` the working memory the stamp needs: three canvas-sized
//! RGBA planes at the document's depth, a multiplier MEASURED at 24 MP (the
//! stamp's accumulator, its result and the planes split from it; 2 missed the
//! 1.25 margin on the peak footprint at both depths and 3 holds it).
//! The preflight stays pixel-free: a baked entry's planes are the canvas.
//!
//! `psd_export_preflight` is the ONE depth-agnostic preflight (`PsdExportMode`, `PsdExportReport`,
//! `ExportInventory`/`ExportEntry`, refusal order, loss/observation inventory, worst-case size).
//! Only the first general-limitation sentence and the `sample_bytes` multiplier differ by depth; a
//! float document is written at 32 bits through the same preflight (`sample_bytes` 4), a
//! layered TIFF included (a 32-bit Gray one refused), with the layered mode's fill,
//! baked-style and unrecorded-adjustment records refused by name (`psd_export_float`), report
//! `depth` 32. The per-mode preflight, the record walk that mirrors the importer's
//! (each group's closing divider before its contents, its folder record after them, a fifth -2
//! channel for masks; both writers emit a locked record's `lspf` immediately before its `lclr`),
//! and the byte serializer (PackBits with a proven `w + ceil(w/128)` row bound, image resources
//! 1039/1005, the white-matted composite preview). `BLEND_KEYS` of `blood/psd_layer_records.blood` is the ONE
//! key table, read forwards by import and backwards by [`blend_key`]. Anything
//! the classic RGB format cannot hold at that depth is refused with a reason or reported — never
//! dropped silently; a document past Doctored's own reopen envelope is a reported loss, never a
//! refusal.
//!
//! The rules, the arithmetic and every sentence are Blood's (`blood/psd_export_preflight.blood`, `psd_export_words.blood`,
//! `psd_export_plans.blood`). Here the walks tell what they find ([`Entries`]: each name once, in one buffer), and the report
//! becomes JSON.

use std::cell::RefCell;

use serde_json::{json, Value};

use crate::blend::BlendMode;
use crate::blood;
use crate::blood_host::{Hosted, Lists, TakeLists};
use crate::metadata::Resolution;
use crate::psd_adjustment::Encoded;
use crate::psd_framing::LayeredContainer;
use crate::psd_layer_effects::{channel_list, knockout_clause, knockout_keys};

pub(crate) const UNKNOWN_MODE: &str = "unknown PSD export mode; use 0 (layers) or 1 (flattened)";

/// The name a closing section divider carries in every classic writer.
pub(crate) const CLOSER_NAME: &str = "</Layer group>";

/// The limits of this export, stated once. They describe what the writer does,
/// not what this document contains. The first sentence follows the document's
/// own depth and the chosen container: there is no cross-depth export.
pub(crate) fn general_limitations(container: LayeredContainer, depth: u16) -> Vec<String> {
    limitations(container, depth, false)
}

/// The CMYK export's general limits (#1 phase 3 and the styles batch,
/// `psd_export_cmyk`): its own first two sentences, then the RGB list's
/// channel, mask, container and reopen sentences (nothing is baked and there
/// is no warp to lose).
pub(crate) fn cmyk_general_limitations(container: LayeredContainer) -> Vec<String> {
    limitations(container, 16, true)
}

fn limitations(container: LayeredContainer, depth: u16, cmyk: bool) -> Vec<String> {
    // Taking a list refuses nothing.
    Lists::taken(|context| {
        blood::psd_general_limitations(container as u32, depth.into(), cmyk, context)
    })
    .map_or_else(|_| Vec::new(), |(_, lists)| lists.texts())
}

/// The general limit a mode's report has in place of one of the RGB list's.
#[derive(Clone, Copy)]
pub(crate) enum ModeLimit {
    Gray = 0,
    /// A 32-bit Grayscale document's.
    Gray32 = 1,
    Duotone = 2,
    Lab = 3,
    /// A Lab export's second, whose adjustment records a Lab file does not carry.
    LabStyles = 4,
}

pub(crate) fn mode_limitation(limit: ModeLimit, container: LayeredContainer) -> String {
    Lists::text(|context| blood::psd_mode_limitation(limit as u32, container as u32, context))
}

/// Which picture the file carries: the editable stack, or one flattened
/// composite raster.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PsdExportMode {
    Layers = 0,
    Flattened = 1,
}

impl PsdExportMode {
    pub(crate) fn from_c(mode: i32) -> Option<Self> {
        match mode {
            0 => Some(Self::Layers),
            1 => Some(Self::Flattened),
            _ => None,
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Layers => "layers",
            Self::Flattened => "flattened",
        }
    }
}

/// The preflight answer for ONE mode: whether it can be written at all, what
/// will not travel with the file, and how large the file can get.
pub(crate) struct PsdExportReport {
    pub refusal: Option<String>,
    pub losses: Vec<String>,
    pub observations: Vec<String>,
    pub layer_count: usize,
    pub group_count: usize,
    pub worst_case_bytes: u64,
    /// The working memory the adjustment stamps of this export need beyond
    /// the file itself: three canvas-sized RGBA planes at the document's
    /// depth when any entry bakes, else 0.
    pub bake_scratch_bytes: u64,
    /// What an 8- or 16-bit save holds BESIDE its one file buffer: the
    /// record list, the resources, a PSD's pre-encoded spot rows, and the
    /// pattern tail's blocks and their encoding — `worst_case_bytes` less
    /// its flat-picture term, plus the tail once more in the layered mode.
    /// Not in the report JSON; [`Self::working_plan`] reads it.
    pub held_bytes: u64,
}

/// The matted composite planes a PSD or PSB builds before it writes them
/// (`psd_export_encode::composite_planes8` / `composite_planes16`: four
/// planes of `width · height · sample_bytes`); 0 for a layered TIFF, whose
/// strip is streamed into the file a row at a time.
pub(crate) fn rgb_composite_scratch(
    container: LayeredContainer,
    width: u32,
    height: u32,
    sample_bytes: u64,
) -> u64 {
    let (tiff, mut out) = (container == LayeredContainer::Tiff, 0);
    blood::psd_composite_scratch(tiff, width, height, sample_bytes, &mut out);
    out
}

/// A save's report and what its mode adds, as the plans take them (`blood/psd_export_plans.blood`).
#[repr(C)]
#[derive(Default)]
pub(crate) struct PlanRecord {
    pub worst_case_bytes: u64,
    pub held_bytes: u64,
    pub bake_scratch_bytes: u64,
    pub wide_bytes: u64,
    /// An RGB save's composite planes, or a CMYK stack's own scratch.
    pub scratch: u64,
    pub width: u64,
    pub height: u64,
    pub sample_bytes: u64,
}

impl PsdExportReport {
    /// The report's own numbers, for a mode's plan.
    pub(crate) fn plan(&self) -> PlanRecord {
        PlanRecord {
            worst_case_bytes: self.worst_case_bytes,
            held_bytes: self.held_bytes,
            bake_scratch_bytes: self.bake_scratch_bytes,
            ..PlanRecord::default()
        }
    }

    /// The working memory an RGB 8- or 16-bit layered save needs: the
    /// file (`worst_case_bytes`, laid into one buffer), what it holds beside
    /// it (`held_bytes`), the composite planes a PSD builds
    /// (`composite_bytes`: [`rgb_composite_scratch`]),
    /// the adjustment stamps, the wide-colour encoder (`wide_bytes`, 0 at 8
    /// bits) and the bookkeeping (`psd_export_plans.working_plan`).
    pub(crate) fn working_plan(&self, composite_bytes: u64, wide_bytes: u64) -> u64 {
        let plan = PlanRecord {
            scratch: composite_bytes,
            wide_bytes,
            ..self.plan()
        };
        let mut out = 0;
        blood::psd_working_plan(&[plan], &mut out);
        out
    }

    pub(crate) fn json(
        &self,
        container: LayeredContainer,
        mode: PsdExportMode,
        depth: u16,
    ) -> Value {
        json!({
            "format": container.name(),
            "container": container.name(),
            "bake_scratch_bytes": self.bake_scratch_bytes,
            "mode": mode.name(),
            "depth": depth,
            "available": self.refusal.is_none(),
            "refusal": self.refusal,
            "losses": self.losses,
            "observations": self.observations,
            "general_limitations": general_limitations(container, depth),
            "layer_count": self.layer_count,
            "group_count": self.group_count,
            "worst_case_bytes": self.worst_case_bytes,
        })
    }
}

/// The PSD file key for one native blend mode, read backwards out of the ONE
/// key table the importer uses. Pass Through is the folder-only key; a mode
/// with no classic key falls back to Normal, which is exactly what the
/// importer would have produced for an unrecognized key anyway.
pub(crate) fn blend_key(mode: BlendMode) -> [u8; 4] {
    let mut key = [0; 4];
    blood::psd_blend_key(mode.to_c(), &mut key);
    key
}

/// One mask as the preflight sees it: its extent and the properties a PSD mask
/// cannot hold. `vector` is a live vector mask the record walks write as its
/// rendered raster (no `vmsk`): one with a raster part, or one a PSD path
/// cannot hold (`psd_typed_exchange::baked_vector_masks` at high depth).
pub(crate) struct ExportMask {
    pub width: u32,
    pub height: u32,
    pub density: f32,
    pub feather: f32,
    pub linked: bool,
    pub vector: bool,
}

/// The layer style ONE entry carries, as the preflight sees it: which effects
/// render, the fill opacity and Blend If channel beside them, whether the
/// layer's enabled mask shapes those effects, whether other layers clip to
/// this one, why the style must be BAKED instead of written (`None` = it is
/// written as `lfx2`/`iOpa`/blending ranges), whether an `lfx2` descriptor is
/// written at all (the record walks' own `style.has_enabled_effects()`, which
/// a Blend If-only, fill-opacity-only or all-disabled style fails), and what
/// those blocks cost.
pub(crate) struct ExportStyle {
    pub effects: Vec<String>,
    pub fill_opacity: f32,
    /// Every Blend If range's channel, primary first; empty = none.
    pub blend_if: Vec<crate::style::BlendIfChannel>,
    /// The style's `knockout`, written as Photoshop's own `knko` record
    /// whenever the style itself is written and the value is not `None`
    /// (12E-3c). A BAKED style writes neither key and reports the narrowed
    /// per-layer loss instead, because the bake clears both
    /// (`psd_export_rasterize`).
    pub knockout: crate::style::Knockout,
    /// The style's `blend_interior_as_group`, written as Photoshop's own
    /// `infx` record under the same rule.
    pub blend_interior: bool,
    pub masked: bool,
    pub clip_base: bool,
    pub bake: Option<String>,
    pub writes_effects: bool,
    pub block_bytes: u64,
}

/// Why an ENABLED mask cannot travel beside a preserved style; re-exported
/// from the ONE codec so both depths ask it the same way.
pub(crate) use crate::psd_layer_effects::mask_bake_reason;

/// The adjustment ONE entry is: its Doctored op, and the Photoshop record
/// `psd_adjustment` writes for it — `None` when this build writes no record
/// for it, in which case the layer is BAKED into a pixel layer. `place` is
/// where the layer sits, for the reason a baked one cannot be followed exactly
/// (`psd_export_words.bake_inexact`); `None` for a CMYK document's, which bakes nothing.
pub(crate) struct ExportAdjustment<'a> {
    pub op: &'a str,
    pub encoded: Option<Encoded>,
    pub place: Option<Place<'a>>,
}

/// An adjustment layer's place: whether it is clipped, and the nearest
/// enclosing group that is not Normal or Pass Through at 100 % with no
/// enabled mask, no rendered style and unclipped.
#[derive(Clone, Copy)]
pub(crate) struct Place<'a> {
    pub clipped: bool,
    pub inside: Option<&'a str>,
}

/// Whether an entry's record is its adjustment STAMP (`psd_export_bake`): an
/// adjustment with no Photoshop record (`encoded` is `None`), or one whose
/// layer style Photoshop cannot hold (its `bake` is `Some`) — a
/// pixel-less record has no pixels to rasterize a style into. The ONE
/// predicate both record walks, both inventories and `bake_scratch_bytes`
/// ask, so the preflight forecasts the record the writer produces.
pub(crate) fn stamps(
    adjustment: Option<&ExportAdjustment<'_>>,
    style: Option<&ExportStyle>,
) -> bool {
    adjustment.is_some_and(|a| a.encoded.is_none() || style.is_some_and(|s| s.bake.is_some()))
}

/// One record of the document, without a single pixel: what it is, what it
/// carries, and every property the classic format would drop.
pub(crate) struct ExportEntry<'a> {
    pub name: &'a str,
    pub group: bool,
    pub visible: bool,
    pub clipped: bool,
    pub blend: BlendMode,
    pub opacity: f32,
    pub offset: (i32, i32),
    /// The size in PIXELS of each of its colour/alpha planes: four, or a CMYK
    /// document's five. A folder's are empty.
    pub plane: (u64, u64),
    pub mask: Option<ExportMask>,
    pub adjustment: Option<ExportAdjustment<'a>>,
    pub style: Option<ExportStyle>,
    pub described: bool,
    pub retained_source: bool,
    pub warp: bool,
    /// The entry carries a lock. Layered export writes it as `lspf`, so it is
    /// read only by `psd_export_words.is_single_plain_raster`: the flattened mode writes no
    /// `lspf`, and flattening a locked layer loses that lock.
    pub locked: bool,
    pub link_group: bool,
}

/// The whole document as the preflight sees it — the ONE shape both the byte
/// and the typed document fill in, so neither depth can drift from the other.
pub(crate) struct ExportInventory {
    pub width: u32,
    pub height: u32,
    /// 1 for an 8-bit document, 2 for a 16-bit one, 4 for a 32-bit float
    /// one.
    pub sample_bytes: u64,
    /// A CMYK document (#1 phase 3, `psd_export_cmyk`): every raster and
    /// the composite carry five planes (four inks and alpha), and the
    /// general limitations are the CMYK ones.
    pub cmyk: bool,
    /// A Grayscale document (#1 phase 3b, `psd_export_gray`): the
    /// composite carries ONE plane (the white-matted gray, as Photoshop
    /// writes it) and the embedded profile is its Gray one.
    pub gray: bool,
    /// A Lab Color document (#1 Lab phase 3b, `psd_export_lab`): the
    /// composite carries THREE planes (L, a, b matted over Lab white, as
    /// Photoshop writes them) and no profile is embedded (`profile_bytes`
    /// 0): L\*a\*b\* values are CIE D50 by definition.
    pub lab: bool,
    pub profile_bytes: u64,
    /// The layered mode's document tail (the pattern table,
    /// `psd_patterns::tail_bytes_with`): an upper bound, 0 without a pattern.
    pub tail_bytes: u64,
    pub profile_name: String,
    pub resolution: Resolution,
    /// Every channel, alpha and spot.
    pub channels: usize,
    /// The spot channels among them (`psd_spot`), and their names' UTF-16
    /// units in total.
    pub spot_channels: u64,
    pub spot_name_units: u64,
    pub has_guides: bool,
    /// Some colour sampler's sample size is not 1: PSD 1073 stores no
    /// per-sampler size, so Photoshop reads every sampler at its own Sample
    /// Size (`psd_samplers`). The samplers themselves are written.
    pub sampler_sizes_lost: bool,
    /// The document's layer comps.
    pub comps: usize,
    /// Of them, the comps the LAYERED mode writes (resource 1065 and each
    /// record's `cmls`, `psd_comps`): every one. The flattened mode writes
    /// no comp.
    pub comps_written: usize,
    /// Of the written comps, how many record something a setting is written
    /// without (`psd_comp_limits::Narrowed`): a style the effects codec
    /// cannot write, an appearance on a record whose pixels hold it, and
    /// a Blend If, knockout or interior flag that is not the layer's own.
    pub comps_narrowed: crate::psd_comp_limits::Narrowed,
    pub has_metadata: bool,
    pub nondefault_global_light: bool,
    /// D13 (`psd_background`, `BottomExport::Unwritable`): the bottom
    /// satisfies D5 and a WRITTEN knockout reaches it (a baked one writes no
    /// `knko`), but it cannot be written as a Background record (a
    /// transparent pixel, a mask or a description), so the file stores an
    /// ordinary layer — disclosed once per file, never silently.
    pub background_unwritable: bool,
    /// Bottom-first, in the layered mode's own order, with the sentences of
    /// the paths no writer writes ([`Entries::set_path_losses`]).
    pub entries: Entries,
}

/// Where a text is in [`Entries`]' buffer, or none.
#[repr(C)]
#[derive(Clone, Copy)]
struct TextAt {
    start: u64,
    end: u64,
}

const NO_TEXT: TextAt = TextAt {
    start: u64::MAX,
    end: u64::MAX,
};

/// One [`ExportEntry`] as Blood takes it: `psd_export_preflight.EntryRecord` has what each text and each bit of `flags` is.
#[repr(C)]
pub(crate) struct EntryRecord {
    name: TextAt,
    op: TextAt,
    kind: TextAt,
    unwritten: TextAt,
    inside: TextAt,
    effects: TextAt,
    blend_if: TextAt,
    knockout: TextAt,
    knockout_keys: TextAt,
    bake: TextAt,
    planes: u64,
    width: u64,
    height: u64,
    mask_width: u32,
    mask_height: u32,
    block_bytes: u64,
    offset: [i32; 2],
    opacity: f32,
    density: f32,
    feather: f32,
    fill_opacity: f32,
    blend: i32,
    flags: u32,
    key: [u8; 4],
    unused: u32,
}

/// The walks' entries, told as they are found, with every text they name.
#[derive(Default)]
pub(crate) struct Entries {
    records: Vec<EntryRecord>,
    texts: Vec<u8>,
    /// Where the paths' sentences begin among the texts, and where each ends.
    paths_from: usize,
    path_ends: Vec<usize>,
}

impl Entries {
    fn text(&mut self, text: &str) -> TextAt {
        let start = self.texts.len() as u64;
        self.texts.extend_from_slice(text.as_bytes());
        TextAt {
            start,
            end: self.texts.len() as u64,
        }
    }

    fn maybe(&mut self, text: Option<&str>) -> TextAt {
        text.map_or(NO_TEXT, |text| self.text(text))
    }

    /// Takes the sentences of the document's paths each writer writes as resources 1025 and
    /// 2000–2997 in both modes (`psd_paths`): one per path it cannot.
    pub(crate) fn set_path_losses(&mut self, losses: Vec<String>) {
        self.paths_from = self.texts.len();
        for loss in losses {
            self.text(&loss);
            self.path_ends.push(self.texts.len());
        }
    }

    /// Takes the next entry, whose planes are `planes`.
    pub(crate) fn push(&mut self, entry: ExportEntry<'_>, planes: u64) {
        let stamped = stamps(entry.adjustment.as_ref(), entry.style.as_ref());
        let (adjustment, style) = (entry.adjustment.as_ref(), entry.style.as_ref());
        let encoded = adjustment.and_then(|a| a.encoded.as_ref());
        let mask = entry.mask.as_ref();
        let place = adjustment.and_then(|a| a.place).filter(|_| stamped);
        let set = |on: bool, bit: u32| u32::from(on) << bit;
        let flags = set(entry.group, 0)
            | set(entry.visible, 1)
            | set(entry.clipped, 2)
            | set(mask.is_some(), 3)
            | set(mask.is_some_and(|m| m.linked), 4)
            | set(mask.is_some_and(|m| m.vector), 5)
            | set(adjustment.is_some(), 6)
            | set(encoded.is_some(), 7)
            | set(stamped, 8)
            | set(style.is_some(), 9)
            | set(style.is_some_and(|s| s.masked), 10)
            | set(style.is_some_and(|s| s.clip_base), 11)
            | set(style.is_some_and(|s| s.writes_effects), 12)
            | set(entry.described, 13)
            | set(entry.retained_source, 14)
            | set(entry.warp, 15)
            | set(entry.locked, 16)
            | set(entry.link_group, 17)
            | set(place.is_some_and(|p| p.clipped), 18);
        // An adjustment's block, and the companion it may have: signature, key,
        // length and body.
        let blocks = encoded.map_or(0, |encoded| {
            let companion = encoded.companion.as_ref().map(|(_, body)| body.len());
            12 + encoded.body.len() as u64 + companion.map_or(0, |len| 12 + len as u64)
        });
        let blend_if = style
            .filter(|s| !s.blend_if.is_empty())
            .map(|s| channel_list(&s.blend_if));
        let knockout = style.and_then(|s| knockout_clause(s.knockout, s.blend_interior));
        let keys = style
            .filter(|_| knockout.is_some())
            .map(|s| knockout_keys(s.knockout, s.blend_interior));
        let record = EntryRecord {
            name: self.text(entry.name),
            op: self.maybe(adjustment.map(|a| a.op)),
            kind: self.maybe(encoded.map(|e| e.kind)),
            unwritten: self.maybe(encoded.and_then(|e| e.unwritten)),
            inside: self.maybe(place.and_then(|p| p.inside)),
            effects: self.maybe(style.map(|s| s.effects.join(", ")).as_deref()),
            blend_if: self.maybe(blend_if.as_deref()),
            knockout: self.maybe(knockout.as_deref()),
            knockout_keys: self.maybe(keys.as_deref()),
            bake: self.maybe(style.and_then(|s| s.bake.as_deref())),
            planes,
            width: entry.plane.0,
            height: entry.plane.1,
            mask_width: mask.map_or(0, |m| m.width),
            mask_height: mask.map_or(0, |m| m.height),
            block_bytes: blocks + style.map_or(0, |s| s.block_bytes),
            offset: [entry.offset.0, entry.offset.1],
            opacity: entry.opacity,
            density: mask.map_or(1.0, |m| m.density),
            feather: mask.map_or(0.0, |m| m.feather),
            fill_opacity: style.map_or(1.0, |s| s.fill_opacity),
            blend: entry.blend.to_c(),
            flags,
            key: encoded.map_or([0; 4], |e| e.key),
            unused: 0,
        };
        self.records.push(record);
    }
}

/// An [`ExportInventory`] but for its entries, as Blood takes it.
#[repr(C)]
pub(crate) struct InventoryRecord {
    width: u32,
    height: u32,
    sample_bytes: u64,
    profile_bytes: u64,
    tail_bytes: u64,
    profile_name: TextAt,
    resolution: [TextAt; 2],
    channels: u64,
    spot_channels: u64,
    spot_name_units: u64,
    comps: u64,
    comps_written: u64,
    refused: u64,
    rasterized: u64,
    keys: u64,
    flags: u32,
    unused: u32,
}

/// An inventory's first three flags: its colour mode, as the spot-channel rule asks for it too.
pub(crate) fn mode_flags(cmyk: bool, gray: bool, lab: bool) -> u32 {
    u32::from(cmyk) | u32::from(gray) << 1 | u32::from(lab) << 2
}

impl ExportInventory {
    /// The inventory's record, its own texts put after the entries'.
    fn told(&mut self) -> InventoryRecord {
        let flags = mode_flags(self.cmyk, self.gray, self.lab)
            | u32::from(self.has_guides) << 3
            | u32::from(self.sampler_sizes_lost) << 4
            | u32::from(self.has_metadata) << 5
            | u32::from(self.nondefault_global_light) << 6
            | u32::from(self.background_unwritable) << 7;
        InventoryRecord {
            width: self.width,
            height: self.height,
            sample_bytes: self.sample_bytes,
            profile_bytes: self.profile_bytes,
            tail_bytes: self.tail_bytes,
            profile_name: self.entries.text(&self.profile_name),
            // Rust's own form of a float.
            resolution: [self.resolution.x, self.resolution.y]
                .map(|v| self.entries.text(&v.to_string())),
            channels: self.channels as u64,
            spot_channels: self.spot_channels,
            spot_name_units: self.spot_name_units,
            comps: self.comps as u64,
            comps_written: self.comps_written as u64,
            refused: self.comps_narrowed.refused as u64,
            rasterized: self.comps_narrowed.rasterized as u64,
            keys: self.comps_narrowed.keys as u64,
            flags,
            unused: 0,
        }
    }
}

/// The file a spot-channel save writes: a layered container (PSD, PSB, the
/// layered TIFF) or the flat TIFF (#1 1c-2a, `tiff_spot`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SpotFile {
    Layered(LayeredContainer),
    FlatTiff,
}

/// The one rule of which files carry spot channels, by its inputs: the preflight and the save
/// refusals for spot channels elsewhere (`spot_channel::PSD_REFUSAL`,
/// `spot_channel::TIFF_REFUSAL`) all ask it, so a file the writer can carry
/// is never refused. A PSD or PSB at 8 or 16 bits, not Lab; a TIFF, flat or
/// layered (#1 1c-2b: the layered file's composite carries them as the
/// flat file's trailing extra samples), of an RGB or CMYK document (not
/// Gray, Duotone or Lab) at 8 or 16 bits.
pub(crate) fn spots_written_for(lab: bool, gray: bool, sample_bytes: u64, file: SpotFile) -> bool {
    let container = match file {
        SpotFile::Layered(container) => container,
        SpotFile::FlatTiff => LayeredContainer::Tiff,
    };
    let mut out = false;
    blood::psd_spots_written(
        mode_flags(false, gray, lab),
        sample_bytes,
        container as u32,
        &mut out,
    );
    out
}

/// The sentence a layered export of a document whose spot channels
/// [`spots_written_for`] does not carry refuses with: the TIFF's
/// (`spot_channel::TIFF_REFUSAL`) for the layered TIFF, else the PSD's.
pub(crate) fn spot_refusal(container: LayeredContainer) -> &'static str {
    match container {
        LayeredContainer::Tiff => crate::spot_channel::TIFF_REFUSAL,
        _ => crate::spot_channel::PSD_REFUSAL,
    }
}

/// How many spot channels a file whose picture takes `composite_planes`
/// planes can declare: Adobe's 56-channel cap less those planes.
pub(crate) fn spots_capacity(composite_planes: usize) -> usize {
    let mut out = 0;
    blood::psd_spots_capacity(composite_planes, &mut out);
    out
}

/// The bytes `written` spot channels can take: each plane's RLE worst case
/// and 512 bytes of its resource entries, and the 1045 names at two bytes a
/// UTF-16 unit.
pub(crate) fn spot_bytes(
    written: u64,
    name_units: u64,
    row_bytes: u64,
    height: u64,
    large: bool,
) -> u64 {
    let mut out = 0;
    blood::psd_spot_bytes(written, name_units, row_bytes, height, large, &mut out);
    out
}

/// What a preflight is asked: the mode and the container by their codes, and the limits.
#[repr(C)]
pub(crate) struct Request {
    layers: u32,
    container: u32,
    max_file_bytes: u64,
    import_envelope_bytes: u64,
}

/// A report's numbers, as Blood answers them.
#[repr(C)]
#[derive(Default)]
pub(crate) struct ReportRecord {
    layer_count: u64,
    group_count: u64,
    worst_case_bytes: u64,
    bake_scratch_bytes: u64,
    held_bytes: u64,
}

/// The preflight for one container and mode at the supplied limits.
pub(crate) fn preflight(
    mut inventory: ExportInventory,
    container: LayeredContainer,
    mode: PsdExportMode,
    max_file_bytes: u64,
    import_envelope_bytes: u64,
) -> PsdExportReport {
    let of = inventory.told();
    let request = Request {
        layers: u32::from(mode == PsdExportMode::Layers),
        container: container as u32,
        max_file_bytes,
        import_envelope_bytes,
    };
    let envelope =
        crate::precision_image::gib_text(crate::psd_layer_pixels::import_envelope_bytes());
    let (mut numbers, entries) = ([ReportRecord::default()], &inventory.entries);
    let said: [RefCell<Vec<String>>; 3] = Default::default();
    let takes = said.each_ref().map(|said| {
        move |given: Lists| {
            let text = String::from_utf8(given.bytes).unwrap_or_default();
            said.borrow_mut().push(text);
        }
    });
    let hosts = takes.each_ref().map(|take| Hosted::<TakeLists>::new(take));
    let answer = blood::psd_preflight(
        &[of],
        &entries.records,
        &entries.texts,
        &entries.path_ends,
        entries.paths_from,
        &[request],
        envelope.as_bytes(),
        &mut numbers,
        &hosts.each_ref().map(Hosted::context),
    );
    for host in hosts {
        // Taking a text refuses nothing; a panic of it goes on here.
        let _ = host.settle(answer);
    }
    let [mut refusal, losses, observations] = said.map(RefCell::into_inner);
    let [numbers] = numbers;
    PsdExportReport {
        refusal: refusal.pop(),
        losses,
        observations,
        layer_count: numbers.layer_count as usize,
        group_count: numbers.group_count as usize,
        worst_case_bytes: numbers.worst_case_bytes,
        bake_scratch_bytes: numbers.bake_scratch_bytes,
        held_bytes: numbers.held_bytes,
    }
}

/// The refusals of a record's walk that name its layer, by their places in `psd_export_words.layer_refusal`; `word` is a fill's kind or an
/// adjustment's op.
#[derive(Clone, Copy)]
pub(crate) enum LayerRefusal {
    BakeEmpty = 0,
    BakeOutside = 1,
    FloatFill = 2,
    FloatStyle = 3,
    FloatAdjustment = 4,
    Float = 5,
    GrayFill = 6,
}

pub(crate) fn layer_refusal(which: LayerRefusal, name: &str, word: &str) -> String {
    Lists::text(|context| {
        blood::psd_layer_refusal(which as u32, name.as_bytes(), word.as_bytes(), context)
    })
}
