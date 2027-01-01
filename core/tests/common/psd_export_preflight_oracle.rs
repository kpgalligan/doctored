//! `core/src/psd_export_preflight.rs` as it was before Blood took it (`blood/psd_export_{preflight,words,plans}.blood`), with the sentences
//! and the plans of `core/src/psd_export_{gray,lab,float,rasterize}.rs`: the parity tests' oracle.

use doctored_core::blood::probe_psd::BlendMode;
use doctored_core::metadata::Resolution;

use crate::psd_export_encode_oracle::plane_worst_case;
use crate::psd_framing_replaced_oracle::LayeredContainer;
use crate::psd_layer_effects_oracle::{channel_list, knockout_clause, knockout_keys};
use crate::psd_layer_pixels_oracle::{peak_forecast, PeakInputs};

/// The Photoshop record of an adjustment.
pub struct Encoded {
    pub key: [u8; 4],
    pub kind: &'static str,
    pub body: Vec<u8>,
    pub unwritten: Option<&'static str>,
    pub companion: Option<([u8; 4], Vec<u8>)>,
}

/// What the written comps' settings do not hold, by kind.
#[derive(Clone, Copy, Default)]
pub struct Narrowed {
    pub refused: usize,
    pub rasterized: usize,
    pub keys: usize,
}

/// The blend keys in `map_psd_blend`'s order.
pub const PSD_BLEND_KEYS: [[u8; 4]; 27] = [
    *b"norm", *b"diss", *b"dark", *b"mul ", *b"idiv", *b"lbrn", *b"dkCl", *b"lite", *b"scrn",
    *b"div ", *b"lddg", *b"lgCl", *b"over", *b"sLit", *b"hLit", *b"vLit", *b"lLit", *b"pLit",
    *b"hMix", *b"diff", *b"smud", *b"fsub", *b"fdiv", *b"hue ", *b"sat ", *b"colr", *b"lum ",
];

pub fn gib_text(bytes: u64) -> String {
    const GIB: u64 = 1024 * 1024 * 1024;
    if bytes.is_multiple_of(GIB) {
        format!("{}", bytes / GIB)
    } else {
        format!("{:.1}", bytes as f64 / GIB as f64)
    }
}

/// The refusal a styled layer whose grown rectangle is past the editing limit
/// carries, in the preflight and in the bake alike.
pub fn oversize_refusal(name: &str, width: u64, height: u64) -> String {
    format!(
        "Layer “{name}” with its rasterized style is {width} x {height} pixels, past the 100 MP layer limit; reduce the effect sizes or export the flattened composite."
    )
}

/// The first general limitation of a Gray export, in place of the RGB one;
/// `thirty_two` for a 32-bit Gray document (phase 3c).
pub fn first_limitation_gray(container: LayeredContainer, thirty_two: bool) -> &'static str {
    if thirty_two {
        return match container {
            LayeredContainer::Psb => "A 32-bit Grayscale document is written as a 32-bit Grayscale large-document PSB with Raw (uncompressed) channels and the linear (gamma 1.0) twin of its Gray profile embedded, as Photoshop embeds at 32 bits; a 32-bit Grayscale document is never written as RGB.",
            _ => "A 32-bit Grayscale document is written as a 32-bit Grayscale classic PSD with Raw (uncompressed) channels and the linear (gamma 1.0) twin of its Gray profile embedded, as Photoshop embeds at 32 bits; a TIFF with layers is not written at 32 bits, and a 32-bit Grayscale document is never written as RGB.",
        };
    }
    match container {
        LayeredContainer::Psd => "A Grayscale document is written as a Grayscale classic PSD at its declared depth (8 or 16 bits) with its Gray profile embedded, with PackBits (RLE) channel compression; ZIP is not written, and a Grayscale document is never written as RGB.",
        LayeredContainer::Psb => "A Grayscale document is written as a Grayscale large-document PSB at its declared depth (8 or 16 bits) with its Gray profile embedded, with PackBits (RLE) channel compression; ZIP is not written, and a Grayscale document is never written as RGB.",
        LayeredContainer::Tiff => "A Grayscale document is written as a Grayscale TIFF at its declared depth (8 or 16 bits): an uncompressed flat one-channel image of the gray composited over white with Photoshop's layer block beside it, its channels PackBits (RLE) compressed, and its Gray profile embedded.",
    }
}

/// The first general limitation of a Lab export, in place of the RGB one.
pub fn first_limitation_lab(container: LayeredContainer) -> &'static str {
    match container {
        LayeredContainer::Psd => "A Lab Color document is written as a Lab Color classic PSD at its declared depth (8 or 16 bits), its L*a*b* values stored as Photoshop stores them and no profile embedded, with PackBits (RLE) channel compression; ZIP is not written, and a Lab Color document is never written as RGB.",
        LayeredContainer::Psb => "A Lab Color document is written as a Lab Color large-document PSB at its declared depth (8 or 16 bits), its L*a*b* values stored as Photoshop stores them and no profile embedded, with PackBits (RLE) channel compression; ZIP is not written, and a Lab Color document is never written as RGB.",
        LayeredContainer::Tiff => "A Lab Color document is written as a Lab Color TIFF at its declared depth (8 or 16 bits): an uncompressed flat CIELab image of the composite over Lab white with Photoshop's layer block beside it, its channels PackBits (RLE) compressed, and no profile embedded.",
    }
}

/// The second general limitation of a Lab export, in place of the RGB one,
/// whose adjustment records a Lab file does not carry (module doc).
pub const STYLES_AND_ADJUSTMENTS: &str = "Layer styles are rasterized into their layer's pixels only when Photoshop's own dialog or a PSD mask cannot hold them, and are otherwise written as Photoshop layer effects with their colours in L*a*b* and blending options (lfx2, lfxs on a group, iOpa, blending ranges on Lightness, a and b) with the document's global light; either way they are reported per layer, and the effect setting Doctored does not model (the glows' technique) is not written. Every adjustment layer is written as a pixel layer holding the picture up to that layer, reported per layer: no Photoshop Lab adjustment record is written. No Photoshop type descriptor is written. Knockout and Blend interior effects as group are written as Photoshop's own knko and infx records whenever the style itself is written, and only when they are not at their defaults.";

/// A Duotone document's first general limitation (#1 Duotone phase 1b).
pub const DUOTONE_LIMITATION: &str = "A Duotone document is written as a Duotone PSD or PSB (colour mode 8) at 8 bits, Photoshop's Duotone depth (a 16-bit document from an 8-bit copy, the document unchanged): its gray channel as a Grayscale file's, with PackBits (RLE) channel compression, and its inks as Photoshop's duotone specification. Inks unchanged since the file was opened keep its duotone data byte for byte.";

/// The name a closing section divider carries in every classic writer.
pub const CLOSER_NAME: &str = "</Layer group>";

/// The limits of this export, stated once. They describe what the writer does,
/// not what this document contains. The first sentence follows the document's
/// own depth and the chosen container: there is no cross-depth export.
pub fn general_limitations(container: LayeredContainer, depth: u16) -> Vec<&'static str> {
    use LayeredContainer::{Psb, Psd, Tiff};
    let mut out = vec![match (depth, container) {
        (16, Psd) => "Only 16-bit RGB classic PSD is written for a 16-bit document, with PackBits (RLE) channel compression. ZIP, grayscale and CMYK output are not available, and a 16-bit document is never written as 8-bit.",
        (16, Psb) => "Only 16-bit RGB large-document PSB is written for a 16-bit document, with PackBits (RLE) channel compression. ZIP, grayscale and CMYK output are not available, and a 16-bit document is never written as 8-bit.",
        (16, Tiff) => "Only a 16-bit RGB TIFF is written for a 16-bit document: an uncompressed flat image with Photoshop's layer block beside it, its channels PackBits (RLE) compressed. Grayscale and CMYK output are not available, and a 16-bit document is never written as 8-bit.",
        (8, Psd) => "Only 8-bit RGB classic PSD is written, with PackBits (RLE) channel compression. 16-bit, ZIP, grayscale and CMYK output are not available.",
        (8, Psb) => "Only 8-bit RGB large-document PSB is written, with PackBits (RLE) channel compression. 16-bit, ZIP, grayscale and CMYK output are not available.",
        (8, Tiff) => "Only an 8-bit RGB TIFF is written: an uncompressed flat image with Photoshop's layer block beside it, its channels PackBits (RLE) compressed. 16-bit, grayscale and CMYK output are not available.",
        (32, Psd) => "Only 32-bit RGB classic PSD is written for a 32-bit float document: linear-light float samples in the document's own primaries under its profile's linear (gamma 1.0) twin, uncompressed (Raw) channels and layer records in Photoshop's Lr32 block. A style or adjustment layer that 8 and 16 bits would rasterize refuses the layered mode instead, and a 32-bit document is never written at a lower depth.",
        (32, Psb) => "Only 32-bit RGB large-document PSB is written for a 32-bit float document: linear-light float samples in the document's own primaries under its profile's linear (gamma 1.0) twin, uncompressed (Raw) channels and layer records in Photoshop's Lr32 block. A style or adjustment layer that 8 and 16 bits would rasterize refuses the layered mode instead, and a 32-bit document is never written at a lower depth.",
        _ => "Only a 32-bit RGB TIFF is written for a 32-bit float document: a flat image of linear-light float samples with Photoshop's layer block beside it, layer records in Photoshop's Lr32 block, uncompressed (Raw) channels, Macintosh byte order, under the profile's linear (gamma 1.0) twin. A style or adjustment layer that 8 and 16 bits would rasterize refuses the layered mode instead, and a 32-bit document is never written at a lower depth.",
    }];
    // Index 1 must stay the styles sentence: the Lab report replaces
    // `general_limitations[1]` by position (`psd_export_lab::lab_psd_report_json`).
    out.extend_from_slice(&[
        "Layer styles are rasterized into their layer's pixels only when Photoshop's own dialog or a PSD mask cannot hold them, and are otherwise written as Photoshop layer effects and blending options (lfx2, lfxs on a group, iOpa, blending ranges) with the document's global light; either way they are reported per layer, and the effect setting Doctored does not model (the glows' technique) is not written. Invert, Threshold, Posterize, Levels, Curves, Color Balance, Hue/Saturation, Photo Filter, Exposure, Vibrance, Black & White, Channel Mixer, Selective Color and Brightness/Contrast (without saturation) adjustment layers are written as Photoshop adjustment records with their parameters mapped onto Photoshop's own arithmetic, and every other adjustment layer is written as a pixel layer holding the picture up to that layer, reported per layer; editable text, shapes and RAW layers are written as pixels only. No Photoshop type descriptor is written. Knockout and Blend interior effects as group are written as Photoshop's own knko and infx records whenever the style itself is written, and only when they are not at their defaults.",
        "Alpha channels, guides, the ruler origin, link groups, EXIF/XMP/IPTC packets and capture packets are not written; layer comps are written only in the layered mode, with their names, comments and per-layer visibility; spot channels are written to a PSD or PSB in RGB, CMYK, Grayscale or Duotone at 8 or 16 bits, and to a TIFF in RGB or CMYK at 8 or 16 bits.",
        "Layer and group masks are written as ordinary absolute 20-byte masks with their samples, outside default and enabled state. Mask density, feather and PSD link state are not written. The document's paths are written as Photoshop paths (the work path and each saved path by name); in the layered mode a vector mask with no raster mask beside it is written as its path (vmsk), and every other vector mask as its rendered mask.",
        "Persisted warp fields and their pre-warp source planes are not written; PSD receives the current rendered planes only.",
        match container {
            Psd => "The classic format limits every side to 30000 pixels and the file to 2 GiB; the large-document format (PSB) holds up to 300000 pixels per side and has no such file limit.",
            Psb => "The large-document format limits every side to 300000 pixels.",
            Tiff => "A layered TIFF limits every side to 30000 pixels and the file to 4 GiB; the large-document format (PSB) holds more.",
        },
        "Doctored's own layered reopen has a decode envelope, Doctored's working-memory limit, which can be smaller than what this format and Photoshop allow; a file past it reopens here as its flattened composite only.",
    ]);
    out
}

/// The CMYK export's general limits (#1 phase 3 and the styles batch,
/// `psd_export_cmyk`): its own first two sentences, then the RGB list's
/// channel, mask, container and reopen sentences (nothing is baked and there
/// is no warp to lose).
pub fn cmyk_general_limitations(container: LayeredContainer) -> Vec<&'static str> {
    use LayeredContainer::{Psb, Psd, Tiff};
    let shared = general_limitations(container, 16);
    let mut out = vec![
        match container {
            Psd => "A CMYK document is written as a CMYK classic PSD at its declared depth (8 or 16 bits), its inks stored as Photoshop stores them, with PackBits (RLE) channel compression; ZIP is not written.",
            Psb => "A CMYK document is written as a CMYK large-document PSB at its declared depth (8 or 16 bits), its inks stored as Photoshop stores them, with PackBits (RLE) channel compression; ZIP is not written.",
            Tiff => "A CMYK document is written as a CMYK TIFF at its declared depth (8 or 16 bits): an uncompressed flat image of straight ink and alpha with Photoshop's layer block beside it, its channels PackBits (RLE) compressed.",
        },
        "Adjustment layers are written as Photoshop's own CMYK adjustment records (levl, curv, hue2, brit, blnc, selc, mixr, phfl, nvrt, post, thrs, grdm), and layer styles as lfx2 (lfxs on a group) with their colours in ink, iOpa, knko and infx; a kind or a style Photoshop cannot hold refuses the layered export by name, since a CMYK document's export bakes nothing.",
    ];
    out.extend([shared[2], shared[3], shared[5], shared[6]]);
    out
}

/// Which picture the file carries: the editable stack, or one flattened
/// composite raster.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PsdExportMode {
    Layers = 0,
    Flattened = 1,
}

/// The preflight answer for ONE mode: whether it can be written at all, what
/// will not travel with the file, and how large the file can get.
pub struct PsdExportReport {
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
pub fn rgb_composite_scratch(
    container: LayeredContainer,
    width: u32,
    height: u32,
    sample_bytes: u64,
) -> u64 {
    if container == LayeredContainer::Tiff {
        return 0;
    }
    (4 * sample_bytes)
        .saturating_mul(u64::from(width))
        .saturating_mul(u64::from(height))
}

impl PsdExportReport {
    /// The working memory an RGB or Lab 8- or 16-bit layered save needs: the
    /// file (`worst_case_bytes`, laid into one buffer), what it holds beside
    /// it (`held_bytes`), the composite planes a PSD builds
    /// (`composite_bytes`: [`rgb_composite_scratch`], Lab's three planes),
    /// the adjustment stamps, the wide-colour encoder (`wide_bytes`, 0 at 8
    /// bits) and `BOOKKEEPING_BYTES`. The megabyte covers what stays bounded
    /// whatever the canvas: the save's one colour transform
    /// (`StyleEnv::colors_for`), the record headers, the one encoded
    /// composite row in flight (`packbits_row`), a Lab strip row's matting
    /// chunk and the 16-bit RGB layered TIFF's one encoded row
    /// (`Strip::Rows`, 8 B a pixel grown by doubling: at most 262,144 B at
    /// the layered TIFF's 30,000-pixel side, `LayeredContainer::max_side`).
    /// A Lab layered TIFF charges its own row (`lab_save_plan`). Saturating.
    pub fn working_plan(&self, composite_bytes: u64, wide_bytes: u64) -> u64 {
        self.worst_case_bytes
            .saturating_add(self.held_bytes)
            .saturating_add(composite_bytes)
            .saturating_add(self.bake_scratch_bytes)
            .saturating_add(wide_bytes)
            .saturating_add(1024 * 1024)
    }
}

/// The PSD file key for one native blend mode, read backwards out of the ONE
/// key table the importer uses. Pass Through is the folder-only key; a mode
/// with no classic key falls back to Normal, which is exactly what the
/// importer would have produced for an unrecognized key anyway.
pub fn blend_key(mode: BlendMode) -> [u8; 4] {
    if mode == BlendMode::PassThrough {
        return *b"pass";
    }
    PSD_BLEND_KEYS
        .iter()
        .enumerate()
        .find(|(index, _)| {
            doctored_core::blood::probe_psd_styles::map_psd_blend(*index as i32 + 1) == mode
        })
        .map(|(_, key)| *key)
        .unwrap_or(*b"norm")
}

/// One mask as the preflight sees it: its extent and the properties a PSD mask
/// cannot hold. `vector` is a live vector mask the record walks write as its
/// rendered raster (no `vmsk`): one with a raster part, or one a PSD path
/// cannot hold (`psd_typed_exchange::baked_vector_masks` at high depth).
pub struct ExportMask {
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
pub struct ExportStyle {
    pub effects: Vec<String>,
    pub fill_opacity: f32,
    /// Every Blend If range's channel, primary first; empty = none.
    pub blend_if: Vec<doctored_core::style::BlendIfChannel>,
    /// The style's `knockout`, written as Photoshop's own `knko` record
    /// whenever the style itself is written and the value is not `None`
    /// (12E-3c). A BAKED style writes neither key and reports the narrowed
    /// per-layer loss instead, because the bake clears both
    /// (`psd_export_rasterize`).
    pub knockout: doctored_core::style::Knockout,
    /// The style's `blend_interior_as_group`, written as Photoshop's own
    /// `infx` record under the same rule.
    pub blend_interior: bool,
    pub masked: bool,
    pub clip_base: bool,
    pub bake: Option<String>,
    pub writes_effects: bool,
    pub block_bytes: u64,
}

impl ExportStyle {
    /// The style's contents as both sentences name them: the effects, then
    /// the fill opacity, then the Blend If channel, each only when it is
    /// there. `join` separates the last clause.
    fn clause(&self, join: &str) -> String {
        let mut out = self.effects.join(", ");
        if self.fill_opacity < 1.0 {
            if !out.is_empty() {
                out.push_str(", ");
            }
            out.push_str(&format!("fill opacity {:.0} %", self.fill_opacity * 100.0));
        }
        if !self.blend_if.is_empty() {
            if !out.is_empty() {
                out.push_str(join);
            }
            out.push_str(&format!("Blend If on {}", channel_list(&self.blend_if)));
        }
        out
    }
}

/// The adjustment ONE entry is: its Doctored op, and the Photoshop record
/// `psd_adjustment` writes for it — `None` when this build writes no record
/// for it, in which case the layer is BAKED into a pixel layer. `inexact` is
/// the structural reason a baked layer cannot be followed exactly
/// ([`bake_inexact`]); it is `None` for a written record.
pub struct ExportAdjustment {
    pub op: String,
    pub encoded: Option<Encoded>,
    pub inexact: Option<String>,
}

/// Whether an entry's record is its adjustment STAMP (`psd_export_bake`): an
/// adjustment with no Photoshop record (`encoded` is `None`), or one whose
/// layer style Photoshop cannot hold (its `bake` is `Some`) — a
/// pixel-less record has no pixels to rasterize a style into. The ONE
/// predicate both record walks, both inventories and `bake_scratch_bytes`
/// ask, so the preflight forecasts the record the writer produces.
pub fn stamps(adjustment: Option<&ExportAdjustment>, style: Option<&ExportStyle>) -> bool {
    adjustment.is_some_and(|a| a.encoded.is_none() || style.is_some_and(|s| s.bake.is_some()))
}

/// Why a baked adjustment's stamp cannot reproduce the document exactly, in
/// the words that follow "It is": the layer is clipped, or `group` names the
/// nearest enclosing group that is not Normal or Pass Through at 100 % with no
/// enabled mask, no rendered style and unclipped. `None` when neither holds.
pub fn bake_inexact(clipped: bool, group: Option<&str>) -> Option<String> {
    let inside = group.map(|name| {
        format!(
            "inside group “{name}”, which has its own blend mode, opacity, mask, style or clipping"
        )
    });
    match (clipped, inside) {
        (true, Some(inside)) => Some(format!("clipped to the layer beneath it and {inside}")),
        (true, None) => Some("clipped to the layer beneath it".into()),
        (false, inside) => inside,
    }
}

/// The loss a baked adjustment layer reports: why it is a pixel layer, what
/// that layer holds, and — when `inexact` — where the file can differ.
fn bake_loss(name: &str, adjustment: &ExportAdjustment) -> String {
    let op = adjustment.op.as_str();
    let mut sentence = match op {
        // A written record whose STYLE forced the stamp ([`stamps`]).
        _ if adjustment.encoded.is_some() => format!("Adjustment layer “{name}” ({op}) has a layer style Photoshop cannot hold on an adjustment record, so it is written as a pixel layer with the style rasterized."),
        "gradient_map" => format!("Adjustment layer “{name}” (gradient_map) is written as a pixel layer, not as Photoshop's Gradient Map record (grdm): the published format gives that record's field sizes without their units, so this build does not write it."),
        "color_lookup" => format!("Adjustment layer “{name}” (color_lookup) is written as a pixel layer, not as Photoshop's Color Lookup record (clrL): the published format does not describe that record's contents, so this build does not write it."),
        _ => format!("Adjustment layer “{name}” ({op}) has no Photoshop record and is written as a pixel layer."),
    };
    sentence.push_str(" It holds this document's picture up to and including that layer. The layers beneath it stay in the file but no longer show through it, and where they are partly transparent the baked layer adds its own coverage.");
    if let Some(reason) = &adjustment.inexact {
        sentence.push_str(&format!(" It is {reason}, which a baked layer cannot follow exactly, so this file can look different there; the flattened mode is exact."));
    }
    sentence
}

/// One record of the document, without a single pixel: what it is, what it
/// carries, and every property the classic format would drop.
pub struct ExportEntry {
    pub name: String,
    pub group: bool,
    pub visible: bool,
    pub clipped: bool,
    pub blend: BlendMode,
    pub opacity: f32,
    pub offset: (i32, i32),
    /// The four colour/alpha planes, in PIXELS. A folder's are empty.
    pub planes: Vec<(u64, u64)>,
    pub mask: Option<ExportMask>,
    pub adjustment: Option<ExportAdjustment>,
    pub style: Option<ExportStyle>,
    pub described: bool,
    pub retained_source: bool,
    pub warp: bool,
    /// The entry carries a lock. Layered export writes it as `lspf`, so it is
    /// read only by [`is_single_plain_raster`]: the flattened mode writes no
    /// `lspf`, and flattening a locked layer loses that lock.
    pub locked: bool,
    pub link_group: bool,
}

/// The whole document as the preflight sees it — the ONE shape both the byte
/// and the typed document fill in, so neither depth can drift from the other.
pub struct ExportInventory {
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
    pub comps_narrowed: Narrowed,
    /// The document's paths each writer writes as resources 1025 and
    /// 2000–2997 in both modes (`psd_paths`): one sentence per path it cannot.
    pub path_losses: Vec<String>,
    pub has_metadata: bool,
    pub nondefault_global_light: bool,
    /// D13 (`psd_background`, `BottomExport::Unwritable`): the bottom
    /// satisfies D5 and a WRITTEN knockout reaches it (a baked one writes no
    /// `knko`), but it cannot be written as a Background record (a
    /// transparent pixel, a mask or a description), so the file stores an
    /// ordinary layer — disclosed once per file, never silently.
    pub background_unwritable: bool,
    /// Bottom-first, in the layered mode's own order.
    pub entries: Vec<ExportEntry>,
}

/// One plane's dimensions in pixels, used by the pixel-free worst-case
/// arithmetic.
type Plane = (u64, u64);

/// What one record costs before any pixels are read: its name in UTF-16 units
/// and the planes it will carry.
struct RecordCost {
    name_units: u64,
    planes: Vec<Plane>,
    /// The adjustment block a carried entry adds: signature, key, length
    /// and body.
    block_bytes: u64,
}

fn name_units(name: &str) -> u64 {
    name.encode_utf16().count() as u64
}

/// The record costs of one export, in file order.
fn export_costs(inventory: &ExportInventory, mode: PsdExportMode) -> Vec<RecordCost> {
    if mode == PsdExportMode::Flattened {
        // The one composite record writes its alpha beside the colour planes,
        // also for Grayscale and Lab, whose merged composite carries none
        // (`channels_gray`, `channels_lab`, `channels_gray32`).
        let planes = composite_planes(inventory) + usize::from(inventory.gray || inventory.lab);
        return vec![RecordCost {
            name_units: name_units("Composite"),
            planes: vec![(u64::from(inventory.width), u64::from(inventory.height)); planes],
            block_bytes: 0,
        }];
    }
    // A Grayscale record writes two colour/alpha planes (alpha and gray,
    // `channels_gray`, `channels_gray32`, a closer's `placeholder_channels`),
    // so each entry's are its first two; every other mode keeps its own.
    let mut out = Vec::new();
    for entry in &inventory.entries {
        if entry.group {
            out.push(RecordCost {
                name_units: name_units(CLOSER_NAME),
                planes: vec![(0, 0); if inventory.gray { 2 } else { 4 }],
                block_bytes: 0,
            });
        }
        let mut planes = entry.planes.clone();
        if inventory.gray {
            planes.truncate(2);
        }
        if let Some(mask) = &entry.mask {
            planes.push((u64::from(mask.width), u64::from(mask.height)));
        }
        out.push(RecordCost {
            name_units: name_units(&entry.name),
            planes,
            block_bytes: entry
                .adjustment
                .as_ref()
                .and_then(|adjustment| adjustment.encoded.as_ref())
                .map_or(0, |encoded| {
                    12 + encoded.body.len() as u64
                        + encoded
                            .companion
                            .as_ref()
                            .map_or(0, |(_, body)| 12 + body.len() as u64)
                })
                + entry.style.as_ref().map_or(0, |style| style.block_bytes),
        });
    }
    out
}

/// The composite's planes: R, G, B, A — or C, M, Y, K, A for CMYK, the
/// one white-matted Gray for Grayscale, or L, a, b over Lab white for Lab.
fn composite_planes(inventory: &ExportInventory) -> usize {
    if inventory.cmyk {
        5
    } else if inventory.gray {
        1
    } else if inventory.lab {
        3
    } else {
        4
    }
}

/// True when this export writes the document's spot channels (`psd_spot`):
/// a PSD or PSB of an RGB, CMYK, Grayscale or Duotone document at 8 or 16
/// bits, a layered TIFF of an RGB or CMYK one (`tiff_spot`).
fn spots_written(inventory: &ExportInventory, container: LayeredContainer) -> bool {
    spots_written_for(
        inventory.lab,
        inventory.gray,
        inventory.sample_bytes,
        SpotFile::Layered(container),
    )
}

/// The file a spot-channel save writes: a layered container (PSD, PSB, the
/// layered TIFF) or the flat TIFF (#1 1c-2a, `tiff_spot`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpotFile {
    Layered(LayeredContainer),
    FlatTiff,
}

/// [`spots_written`]'s one rule, by its inputs: the preflight and the save
/// refusals for spot channels elsewhere (`spot_channel::PSD_REFUSAL`,
/// `spot_channel::TIFF_REFUSAL`) all ask it, so a file the writer can carry
/// is never refused. A PSD or PSB at 8 or 16 bits, not Lab; a TIFF, flat or
/// layered (#1 1c-2b: the layered file's composite carries them as the
/// flat file's trailing extra samples), of an RGB or CMYK document (not
/// Gray, Duotone or Lab) at 8 or 16 bits.
pub fn spots_written_for(lab: bool, gray: bool, sample_bytes: u64, file: SpotFile) -> bool {
    match file {
        SpotFile::Layered(LayeredContainer::Tiff) | SpotFile::FlatTiff => {
            !lab && !gray && sample_bytes <= 2
        }
        SpotFile::Layered(_) => !lab && sample_bytes <= 2,
    }
}

/// How many spot channels a file whose picture takes `composite_planes`
/// planes can declare: Adobe's 56-channel cap less those planes.
pub fn spots_capacity(composite_planes: usize) -> usize {
    crate::psd_framing_replaced_oracle::MAX_PSD_CHANNELS.saturating_sub(composite_planes)
}

/// The bytes `written` spot channels can take: each plane's RLE worst case
/// and 512 bytes of its resource entries, and the 1045 names at two bytes a
/// UTF-16 unit.
pub fn spot_bytes(written: u64, name_units: u64, row_bytes: u64, height: u64, large: bool) -> u64 {
    written
        .saturating_mul(plane_worst_case(row_bytes, height, large).saturating_add(512))
        .saturating_add(name_units.saturating_mul(2))
}

/// The spot channels this export writes (the first [`spots_capacity`]).
fn spots_in_file(inventory: &ExportInventory, container: LayeredContainer) -> u64 {
    if !spots_written(inventory, container) {
        return 0;
    }
    inventory
        .spot_channels
        .min(spots_capacity(composite_planes(inventory)) as u64)
}

/// The preflight for one container and mode at the supplied limits.
pub fn preflight(
    inventory: &ExportInventory,
    container: LayeredContainer,
    mode: PsdExportMode,
    max_file_bytes: u64,
    import_envelope_bytes: u64,
) -> PsdExportReport {
    let layers = mode == PsdExportMode::Layers;
    let large = container.large();
    let sample_bytes = inventory.sample_bytes;
    let row = |width: u64| width.saturating_mul(sample_bytes);
    let costs = export_costs(inventory, mode);
    let mut worst_case = inventory.profile_bytes.saturating_add(256);
    // The flat picture: a PSD's RLE composite preview, whose worst case also
    // bounds a TIFF's uncompressed strip of the same planes (four, or five
    // for CMYK).
    let flat_picture = plane_worst_case(
        row(u64::from(inventory.width)),
        u64::from(inventory.height),
        large,
    )
    .saturating_mul(composite_planes(inventory) as u64);
    worst_case = worst_case.saturating_add(flat_picture);
    if container == LayeredContainer::Tiff {
        // The directory, the block header and the out-of-line tag values, and
        // the profile a second time: a TIFF carries it in tag 34675 as well
        // as in resource 1039 inside tag 34377.
        worst_case = worst_case
            .saturating_add(512)
            .saturating_add(inventory.profile_bytes);
    }
    if layers {
        // The pattern table after the global layer mask (or beside the TIFF's
        // `Layr`/`Lr16` block): only the layered mode writes one.
        worst_case = worst_case.saturating_add(inventory.tail_bytes);
    }
    // The spot channels' planes after the composite, and their resources.
    worst_case = worst_case.saturating_add(spot_bytes(
        spots_in_file(inventory, container),
        inventory.spot_name_units,
        row(u64::from(inventory.width)),
        u64::from(inventory.height),
        large,
    ));
    let mut metadata_bytes = 0u64;
    let mut encoded = 0u64;
    for cost in &costs {
        // 28: a record's `fxrp` (12 framing + two f64, `psd_pattern_fill`),
        // which any record may carry.
        let record = (512 + 28 + 2 * cost.name_units).saturating_add(cost.block_bytes);
        metadata_bytes = metadata_bytes.saturating_add(record);
        worst_case = worst_case.saturating_add(record);
        for &(w, h) in &cost.planes {
            let plane = plane_worst_case(row(w), h, large);
            encoded = encoded.max(plane);
            worst_case = worst_case.saturating_add(plane);
        }
    }

    let group_count = if layers {
        inventory.entries.iter().filter(|e| e.group).count()
    } else {
        0
    };
    let layer_count = if layers {
        inventory.entries.len() - group_count
    } else {
        1
    };

    let mut report = PsdExportReport {
        refusal: export_refusal(inventory, container, mode, worst_case, max_file_bytes),
        losses: Vec::new(),
        observations: Vec::new(),
        layer_count,
        group_count,
        worst_case_bytes: worst_case,
        // Three canvases of four samples. The multiplier is measured, not
        // derived: at 24 MP the bake's peak footprint exceeds its no-bake
        // twin's by 292 MB (8-bit) and 585 MB (16-bit), and with the baked
        // record's own planes already in `worst_case` this term has to be
        // at least 2.8 canvases for the plan to hold 1.25x that. One baked
        // layer is stamped at a time, so the term does not grow with the
        // number of baked layers (`core/examples/psd_bake_admission.rs`).
        bake_scratch_bytes: if layers
            && inventory
                .entries
                .iter()
                .any(|entry| stamps(entry.adjustment.as_ref(), entry.style.as_ref()))
        {
            (3 * 4 * sample_bytes)
                .saturating_mul(u64::from(inventory.width))
                .saturating_mul(u64::from(inventory.height))
        } else {
            0
        },
        // Every term of the worst case but the flat picture is something the
        // save also holds outside the file (the records it copies in, the
        // resources, a PSD's encoded spot rows), and the pattern tail is held
        // twice: its blocks and their encoding. A PSD's or PSB's spot rows are
        // one `Vec` each (`psd_spot::SpotPlanes`) in a list that grows by
        // doubling, so beside the rows' own bytes (in `spot_bytes`) it holds
        // under two `Vec` headers a row; a TIFF reads its planes in place.
        held_bytes: worst_case
            .saturating_sub(flat_picture)
            .saturating_add(if layers { inventory.tail_bytes } else { 0 })
            .saturating_add(if container == LayeredContainer::Tiff {
                0
            } else {
                spots_in_file(inventory, container)
                    .saturating_mul(u64::from(inventory.height))
                    .saturating_mul(2 * std::mem::size_of::<Vec<u8>>() as u64)
            }),
    };
    if layers {
        layer_losses(inventory, container, &mut report.losses);
    } else {
        flattened_losses(inventory, container, &mut report.losses);
    }
    export_observations(inventory, container, mode, &mut report.observations);

    let mut pixels = group_count as u64;
    let mut mask_pixels = 0u64;
    let mut largest = 0u64;
    if layers {
        for entry in &inventory.entries {
            if !entry.group {
                let (w, h) = entry.planes.first().copied().unwrap_or((0, 0));
                let count = w.saturating_mul(h);
                pixels = pixels.saturating_add(count);
                largest = largest.max(count);
            }
            if let Some(mask) = &entry.mask {
                let count = u64::from(mask.width) * u64::from(mask.height);
                mask_pixels = mask_pixels.saturating_add(count);
                largest = largest.max(count);
            }
        }
    } else {
        let count = u64::from(inventory.width) * u64::from(inventory.height);
        pixels = count;
        largest = count;
    }
    let peak = peak_forecast(PeakInputs {
        source_bytes: worst_case,
        metadata_bytes,
        pixels,
        mask_pixels,
        largest,
        encoded,
        canvas_pixels: u64::from(inventory.width) * u64::from(inventory.height),
        sample_bytes,
        planes: if inventory.cmyk { 5 } else { 4 },
    });
    if peak > import_envelope_bytes {
        report.losses.push(format!(
            "This file will exceed Doctored's own {} GiB layered import envelope; Doctored will reopen only its flattened composite. Photoshop is not affected.",
            gib_text(doctored_core::blood::probe_psd_export::import_envelope_bytes())
        ));
    }
    report
}

/// The first reason this mode cannot be written at all, in a fixed order so a
/// host always sees the most fundamental one. Every sentence names the
/// container, and a PSD or TIFF refused for a side or for size names PSB.
fn export_refusal(
    inventory: &ExportInventory,
    container: LayeredContainer,
    mode: PsdExportMode,
    worst_case: u64,
    max_file_bytes: u64,
) -> Option<String> {
    let max_side = container.max_side();
    // "the classic PSD format stores at most 30000 pixels per side", and the
    // route past it when there is one.
    let (stores, route) = match container {
        LayeredContainer::Psd => (
            format!("the classic PSD format stores at most {max_side} pixels per side"),
            " Export it as a Large Document (PSB), which stores up to 300000.",
        ),
        LayeredContainer::Psb => (
            format!("the PSB format stores at most {max_side} pixels per side"),
            "",
        ),
        LayeredContainer::Tiff => (
            format!("a layered TIFF stores at most {max_side} pixels per side"),
            " Export it as a Large Document (PSB), which stores up to 300000.",
        ),
    };
    if inventory.width > max_side || inventory.height > max_side {
        return Some(format!(
            "This canvas is {} x {} pixels; {stores}.{route}",
            inventory.width, inventory.height
        ));
    }
    if worst_case > max_file_bytes {
        return Some(match container {
            LayeredContainer::Psd => format!(
                "This document could need up to {worst_case} bytes as a PSD, past the format's {max_file_bytes}-byte limit. Export the flattened composite, or save a native .doctored copy. A Large Document (PSB) has no such limit."
            ),
            LayeredContainer::Psb => format!(
                "This document could need up to {worst_case} bytes as a PSB, past the {max_file_bytes}-byte limit. Export the flattened composite, or save a native .doctored copy."
            ),
            LayeredContainer::Tiff => format!(
                "This document could need up to {worst_case} bytes as a layered TIFF, past the format's {max_file_bytes}-byte limit. Export the flattened composite, or save a native .doctored copy. A Large Document (PSB) has no such limit."
            ),
        });
    }
    if mode != PsdExportMode::Layers {
        return None;
    }
    // A CMYK document (#1, `psd_export_cmyk`) bakes nothing: an adjustment
    // kind with no Photoshop record, or a style Photoshop's dialog cannot
    // hold, refuses the Layers mode by name. The report and the save read
    // this one answer.
    if inventory.cmyk {
        for entry in &inventory.entries {
            if let Some(adjustment) = entry.adjustment.as_ref().filter(|a| a.encoded.is_none()) {
                return Some(format!(
                    "Adjustment layer “{}” ({}) has no Photoshop record in a CMYK file; export Flattened",
                    entry.name, adjustment.op
                ));
            }
            if let Some(reason) = entry.style.as_ref().and_then(|style| style.bake.as_ref()) {
                return Some(format!(
                    "“{}”'s layer style needs baking ({reason}), which the layered PSD export does not do from a CMYK document; export Flattened",
                    entry.name
                ));
            }
        }
    }
    let side = u64::from(max_side);
    for entry in &inventory.entries {
        let (w, h) = entry.planes.first().copied().unwrap_or((0, 0));
        if !entry.group && (w > side || h > side) {
            return Some(format!(
                "Layer “{}” is {w} x {h} pixels; {stores}.{route}",
                entry.name
            ));
        }
        if let Some(mask) = &entry.mask {
            let (mw, mh) = (mask.width, mask.height);
            if mw > max_side || mh > max_side {
                return Some(format!(
                    "The mask on “{}” is {mw} x {mh} pixels; {stores}.{route}",
                    entry.name
                ));
            }
        }
    }
    for entry in &inventory.entries {
        // Only a BAKED style grows a rectangle; a preserved one keeps the
        // layer's own planes.
        if entry.group || entry.style.as_ref().is_none_or(|s| s.bake.is_none()) {
            continue;
        }
        let (w, h) = entry.planes.first().copied().unwrap_or((0, 0));
        if w.saturating_mul(h) > 100_000_000 {
            return Some(oversize_refusal(&entry.name, w, h));
        }
    }
    for entry in &inventory.entries {
        // A styled folder's effects are WRITTEN; only a style Photoshop
        // cannot hold would need a bake, and a group's cannot be baked
        // without flattening its contents.
        let Some(reason) = entry
            .style
            .as_ref()
            .filter(|_| entry.group)
            .and_then(|style| style.bake.clone())
        else {
            continue;
        };
        return Some(format!(
            "Group “{}” has a layer style whose {reason}; a group's effects cannot be rasterized without flattening its contents. Clear the style, merge the group, or export the flattened composite.",
            entry.name
        ));
    }
    for entry in &inventory.entries {
        if let Some(mask) = &entry.mask {
            if mask.density != 1.0 || mask.feather != 0.0 {
                return Some(format!(
                    "The mask on “{}” has density or feather; a PSD mask stores neither. Apply those properties or export the flattened composite.",
                    entry.name
                ));
            }
        }
    }
    None
}

fn layer_losses(
    inventory: &ExportInventory,
    container: LayeredContainer,
    losses: &mut Vec<String>,
) {
    for entry in &inventory.entries {
        let name = &entry.name;
        if let Some((style, reason)) = entry
            .style
            .as_ref()
            .filter(|_| !entry.group)
            .and_then(|style| style.bake.as_ref().map(|reason| (style, reason)))
        {
            let mut sentence = format!(
                "Layer “{name}” has a layer style ({}) whose {reason}; its effects are rasterized into the layer's pixels for this file. Effect blend modes are evaluated against transparency, so effects that blend with the layers beneath can look different.",
                style.effects.join(", ")
            );
            if !style.blend_if.is_empty() {
                sentence.push_str(" Its Blend If ranges are not written and were not applied.");
            }
            if style.masked {
                sentence.push_str(" Its mask shapes the effects, so it is baked into those pixels and not written as a separate mask.");
            }
            if style.clip_base {
                sentence
                    .push_str(" Layers clipped to it are written above the rasterized effects.");
            }
            losses.push(sentence);
        }
        // A BAKED style writes neither key: the rasterized pixels already
        // hold what a knockout would have punched with, so writing them
        // would punch a second time (12E-3c, E2).
        if let Some(what) = entry
            .style
            .as_ref()
            .filter(|style| style.bake.is_some())
            .and_then(|style| knockout_clause(style.knockout, style.blend_interior))
        {
            losses.push(format!(
                "Layer “{name}” uses {what}, but its style is rasterized for this file, so it is not written: the rasterized pixels already hold the effects a knockout would punch with."
            ));
        }
        if let Some(adjustment) = entry
            .adjustment
            .as_ref()
            .filter(|_| stamps(entry.adjustment.as_ref(), entry.style.as_ref()))
        {
            losses.push(bake_loss(name, adjustment));
        }
        if let Some((op, clause)) = entry.adjustment.as_ref().and_then(|adjustment| {
            let clause = adjustment.encoded.as_ref()?.unwritten?;
            Some((&adjustment.op, clause))
        }) {
            losses.push(format!("Adjustment layer “{name}” ({op}) {clause}"));
        }
        if entry.described {
            losses.push(format!(
                "Layer “{name}” has a re-editable description (text or shape); it is exported as pixels only."
            ));
        }
        if entry.retained_source {
            losses.push(format!(
                "Layer “{name}” has an embedded RAW source; it is exported as rendered pixels only."
            ));
        }
        if entry.warp {
            losses.push(format!(
                "Layer “{name}” has a persisted warp field and pre-warp source; only the rendered planes are exported."
            ));
        }
        if entry.link_group {
            losses.push(format!(
                "Layer “{name}” belongs to a link group; PSD has no equivalent and it is not written."
            ));
        }
        if entry.mask.as_ref().is_some_and(|mask| mask.vector) {
            losses.push(format!(
                "The vector mask on “{name}” is written as pixels, an ordinary layer mask of its rendered shape; its path is not written."
            ));
        }
        if entry.mask.as_ref().is_some_and(|mask| mask.linked) {
            losses.push(format!(
                "The mask on “{name}” is linked to its layer; PSD link state not written."
            ));
        }
    }
    // D13, once per file: the layered file stores Doctored's Background as
    // an ordinary layer when the bottom cannot be a Background record. The
    // FLATTENED mode carries no knockout at all — the composite already
    // holds Doctored's own answer — so the sentence is stated here and not in
    // `document_losses`.
    if inventory.background_unwritable {
        losses.push("A layer uses knockout over this document's bottom layer, which Doctored treats as the Background. That layer has transparent pixels, a mask or a type, shape or fill description, so a PSD cannot store it as a Photoshop Background layer: it is written as an ordinary layer, and Photoshop punches a Deep knockout (or a Shallow one outside every group) through to transparency when a file has no Background layer, so the hole can show transparency in Photoshop where it shows the bottom layer here.".into());
    }
    document_losses(
        inventory,
        container,
        preserves_a_style(inventory),
        true,
        losses,
    );
}

fn flattened_losses(
    inventory: &ExportInventory,
    container: LayeredContainer,
    losses: &mut Vec<String>,
) {
    if !is_single_plain_raster(inventory) {
        losses.push(
            "The flattened mode writes one composited raster layer: every layer, group, mask, clipping relationship and blend mode is baked into it and cannot be separated again."
                .into(),
        );
    }
    document_losses(inventory, container, false, false, losses);
}

/// True when the document already IS the picture one raster layer would carry,
/// so flattening loses nothing.
fn is_single_plain_raster(inventory: &ExportInventory) -> bool {
    let [entry] = &inventory.entries[..] else {
        return false;
    };
    !entry.group
        && entry.mask.is_none()
        && entry.style.is_none()
        && !entry.described
        && entry.adjustment.is_none()
        && entry.visible
        && !entry.clipped
        && entry.opacity == 1.0
        && entry.blend == BlendMode::Normal
        && entry.offset == (0, 0)
        && !entry.locked
        && entry.planes.first().copied()
            == Some((u64::from(inventory.width), u64::from(inventory.height)))
}

/// True when at least one entry writes an `lfx2` descriptor — the only case
/// in which this file carries image resources 1037/1049, so it is the record
/// walks' own `Some(light)` condition (a baked style, and a preserved style
/// that is Blend If-only, fill-opacity-only or all-disabled, write no
/// `lfx2`).
fn preserves_a_style(inventory: &ExportInventory) -> bool {
    inventory.entries.iter().any(|entry| {
        entry
            .style
            .as_ref()
            .is_some_and(|s| s.bake.is_none() && s.writes_effects)
    })
}

/// `layered` is the mode: only a layered file carries the comps it writes.
fn document_losses(
    inventory: &ExportInventory,
    container: LayeredContainer,
    preserved: bool,
    layered: bool,
    losses: &mut Vec<String>,
) {
    let spots = inventory.spot_channels;
    let alpha = (inventory.channels as u64).saturating_sub(spots);
    if alpha != 0 {
        losses.push(format!(
            "{alpha} saved channels are not written; this export stores no PSD alpha channels."
        ));
    }
    let unwritten = spots - spots_in_file(inventory, container);
    if unwritten != 0 && spots_written(inventory, container) {
        losses.push(format!(
            "{unwritten} spot channels are not written; a PSD holds at most 56 channels, and the picture's own planes take {}.",
            composite_planes(inventory)
        ));
    } else if unwritten != 0 && container == LayeredContainer::Tiff {
        losses.push(format!(
            "{unwritten} spot channels are not written; Doctored writes TIFF spot channels only in RGB and CMYK at 8 and 16 bits."
        ));
    } else if unwritten != 0 {
        losses.push(format!(
            "{unwritten} spot channels are not written; Doctored writes PSD spot channels only in RGB, CMYK, Grayscale and Duotone at 8 and 16 bits."
        ));
    }
    if inventory.has_guides {
        losses.push("Guides and the ruler origin are not written.".into());
    }
    losses.extend(inventory.path_losses.iter().cloned());
    if inventory.sampler_sizes_lost {
        losses.push("Color sampler sample sizes are not written; Photoshop reads every sampler at its own Sample Size.".into());
    }
    let written = if layered { inventory.comps_written } else { 0 };
    match (inventory.comps.saturating_sub(written), written) {
        (0, _) => {}
        (1, 0) => losses.push(
            "1 layer comp is not written; this export stores no Photoshop layer comps.".into(),
        ),
        (n, _) => losses.push(format!(
            "{n} layer comps are not written; this export stores no Photoshop layer comps."
        )),
    }
    // What the written comps' settings do not hold (`psd_comps`), one
    // sentence a kind.
    let narrowed = if layered {
        inventory.comps_narrowed
    } else {
        Default::default()
    };
    match narrowed.refused {
        0 => {}
        1 => losses.push(
            "1 layer comp records a layer style a PSD layer comp cannot hold; it is written without that style.".into(),
        ),
        n => losses.push(format!(
            "{n} layer comps record a layer style a PSD layer comp cannot hold; they are written without those styles."
        )),
    }
    match narrowed.rasterized {
        0 => {}
        1 => losses.push(
            "1 layer comp records the appearance of a layer this file stores as rasterized pixels (a rasterized layer style, or an adjustment layer written as a pixel layer); it is written without what those pixels already hold, so applying it leaves that layer as the file stores it.".into(),
        ),
        n => losses.push(format!(
            "{n} layer comps record the appearance of a layer this file stores as rasterized pixels (a rasterized layer style, or an adjustment layer written as a pixel layer); they are written without what those pixels already hold, so applying them leaves that layer as the file stores it."
        )),
    }
    match narrowed.keys {
        0 => {}
        1 => losses.push(
            "1 layer comp records a Blend If, knockout or Blend interior effects as group setting that differs from its layer's current one; a PSD layer comp holds none of the three, so applying it after reopening this file keeps the layer's current ones.".into(),
        ),
        n => losses.push(format!(
            "{n} layer comps record a Blend If, knockout or Blend interior effects as group setting that differs from its layer's current one; a PSD layer comp holds none of the three, so applying them after reopening this file keeps the layer's current ones."
        )),
    }
    if inventory.has_metadata {
        losses.push("EXIF/XMP/IPTC packets are not written.".into());
    }
    if inventory.nondefault_global_light && !preserved {
        losses.push(
            "The document's global light direction is not written; PSD stores it only alongside the layer effects this export omits."
                .into(),
        );
    }
}

/// The blend modes whose appearance in Photoshop is claimed for an RGB file
/// (#2, `scripts/photoshop-probe/psd_appearance_578_take.py`, `--rejudge`
/// of take1-3): every judged tile of the mode (opacity, Fill, inside a
/// Normal, Pass Through or moded group, a clipped member, a clipping base)
/// within 2 codes max and 0.5 mean of Photoshop 26.10.0's own render at 8
/// and 16 bits. Normal, Multiply, Screen and Pass Through are the claim's
/// floor whatever a take says. Darker Color and Lighter Color qualify with
/// the 8-bit compare of their lumas as codes, each rejudged on the same
/// takes, and Divide with its 8-bit blend on codes (`blend::blend_kind_byte`),
/// rejudged on them and matched on every pair of the code lattice
/// (`scripts/photoshop-probe/blend_code_forms_2_take.py` take1).
const QUALIFIED_BLEND: &[BlendMode] = &[
    BlendMode::Normal,
    BlendMode::Darken,
    BlendMode::Multiply,
    BlendMode::ColorBurn,
    BlendMode::LinearBurn,
    BlendMode::DarkerColor,
    BlendMode::Lighten,
    BlendMode::Screen,
    BlendMode::ColorDodge,
    BlendMode::Addition,
    BlendMode::LighterColor,
    BlendMode::Overlay,
    BlendMode::SoftLight,
    BlendMode::HardLight,
    BlendMode::PinLight,
    BlendMode::Exclusion,
    BlendMode::Subtract,
    BlendMode::Divide,
    BlendMode::Hue,
    BlendMode::Saturation,
    BlendMode::Color,
    BlendMode::Luminosity,
    BlendMode::PassThrough,
];

/// The modes claimed only at 100 % Fill: every tile but the Fill ones passes
/// (#2: Hard Mix and Difference miss on Photoshop's own Fill arithmetic,
/// which no declared candidate met). Vivid Light and Linear Light blend on
/// codes at 8 bits (`blend::blend_kind_byte`), matched on every pair of the
/// code lattice at full Fill (`blend_code_forms_2_take.py` take1); their
/// 8-bit Fill folded toward code 128 (`blend_fill::fill_blend_byte`) is
/// within 4 codes there for Vivid Light and 2 / 0.65 mean for Linear Light
/// at Fill 25 %, outside the bound.
const QUALIFIED_AT_FULL_FILL: &[BlendMode] = &[
    BlendMode::VividLight,
    BlendMode::LinearLight,
    BlendMode::Difference,
    BlendMode::HardMix,
];

/// The CMYK claim, unchanged: #2 measured RGB only.
const QUALIFIED_BLEND_CMYK: &[BlendMode] = &[
    BlendMode::Normal,
    BlendMode::Multiply,
    BlendMode::Screen,
    BlendMode::PassThrough,
];

/// Each named entry's `{:?}` name once, in stack order.
fn mode_names<'a>(entries: impl Iterator<Item = &'a ExportEntry>) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for entry in entries {
        let name = format!("{:?}", entry.blend);
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// The base modes whose clip unit below 100 % Fill is still unqualified (#2,
/// `clip_base_fill_2_take.py` take1's `bspecial` tiles: CL3 63-128 codes off
/// Photoshop at 8 bits on each).
const CLIP_FILL_UNQUALIFIED: &[BlendMode] = &[
    BlendMode::ColorBurn,
    BlendMode::LinearBurn,
    BlendMode::ColorDodge,
    BlendMode::Addition,
    BlendMode::VividLight,
    BlendMode::LinearLight,
    BlendMode::Difference,
    BlendMode::HardMix,
];

/// The layered mode's blend and clipping observations: the modes outside
/// the claim, the Fill-limited modes used below 100 % Fill, Dissolve's
/// pattern, the clipping bases below 100 % Fill that are not qualified, and
/// a clipped group, which Photoshop reads unclipped from every record form
/// Doctored can write and will not create itself (#2 take2 and take3).
///
/// A pixel clipping base below 100 % Fill is built on CL3
/// (`clip_unit::unit_fill`: the unit pays the Fill once, as a whole), which
/// a recorded take measured (`clip_base_fill_2_take.py` take1: within 1 code
/// at 8 bits and 0.01 at 16 on every Fill 0 / 25 / 75 % tile, two members, a
/// unit in a group, Opacity 60 % and a Multiply, Screen, Overlay or
/// Luminosity base), so it gets no sentence — unless its mode is one of
/// [`CLIP_FILL_UNQUALIFIED`], whose units that take did not meet. An
/// ADJUSTMENT clipping base puts no pixels in the unit and keeps its Fill on
/// the adjustment alone: neither measured nor moved, it keeps its sentence.
fn blend_observations(inventory: &ExportInventory, observations: &mut Vec<String>) {
    let entries = &inventory.entries;
    if inventory.cmyk {
        let unqualified = mode_names(
            entries
                .iter()
                .filter(|e| !QUALIFIED_BLEND_CMYK.contains(&e.blend)),
        );
        if !unqualified.is_empty() {
            observations.push(format!(
                "Blend modes beyond Normal, Multiply, Screen and Pass Through are used ({}); they are written with Photoshop keys; appearance in other applications is not qualified.",
                unqualified.join(", ")
            ));
        }
    } else {
        let unqualified = mode_names(entries.iter().filter(|e| {
            !QUALIFIED_BLEND.contains(&e.blend) && !QUALIFIED_AT_FULL_FILL.contains(&e.blend)
        }));
        if !unqualified.is_empty() {
            observations.push(format!(
                "Blend modes outside the qualified set are used ({}); they are written with Photoshop keys; their appearance in Photoshop is not qualified.",
                unqualified.join(", ")
            ));
        }
        let below_full_fill = mode_names(entries.iter().filter(|e| {
            QUALIFIED_AT_FULL_FILL.contains(&e.blend)
                && e.style.as_ref().is_some_and(|s| s.fill_opacity < 1.0)
        }));
        if !below_full_fill.is_empty() {
            observations.push(format!(
                "Blend modes qualified in Photoshop only at 100 % Fill are used below it ({}); their appearance in Photoshop is not qualified there.",
                below_full_fill.join(", ")
            ));
        }
    }
    if entries.iter().any(|e| e.blend == BlendMode::Dissolve) {
        observations.push(
            "Dissolve's dither is Doctored's own; Photoshop draws its own pattern at the same density."
                .into(),
        );
    }
    for entry in entries {
        if !entry
            .style
            .as_ref()
            .is_some_and(|s| s.clip_base && s.fill_opacity < 1.0)
        {
            continue;
        }
        if entry.adjustment.is_some() {
            observations.push(format!(
                "Adjustment layer “{}” is a clipping base below 100 % Fill; the layers clipped to it are not qualified in Photoshop.",
                entry.name
            ));
        } else if CLIP_FILL_UNQUALIFIED.contains(&entry.blend) {
            observations.push(format!(
                "Layer “{}” is a clipping base in {:?} below 100 % Fill; the layers clipped to it are not qualified in Photoshop.",
                entry.name, entry.blend
            ));
        }
    }
    for entry in entries.iter().filter(|e| e.group && e.clipped) {
        observations.push(format!(
            "Group “{}” is clipped; it reopens here clipped, but Photoshop reads a clipped group as unclipped and composites it over every layer beneath it.",
            entry.name
        ));
    }
}

fn export_observations(
    inventory: &ExportInventory,
    container: LayeredContainer,
    mode: PsdExportMode,
    observations: &mut Vec<String>,
) {
    if mode == PsdExportMode::Layers {
        for entry in &inventory.entries {
            let Some(adjustment) = &entry.adjustment else {
                continue;
            };
            if let Some(encoded) = &adjustment.encoded {
                observations.push(format!(
                    "Adjustment layer “{}” ({}) is written as a Photoshop {} adjustment ({}) with its mask, opacity, blend key and clipping; its parameters are mapped onto Photoshop's own arithmetic, so its appearance there is not qualified.",
                    entry.name,
                    adjustment.op,
                    encoded.kind,
                    String::from_utf8_lossy(&encoded.key)
                ));
            }
        }
        for entry in &inventory.entries {
            let Some(style) = entry.style.as_ref().filter(|s| s.bake.is_none()) else {
                continue;
            };
            observations.push(format!(
                "Layer “{}” has a layer style ({}); it is written as Photoshop layer effects and blending options (lfx2, iOpa, blending ranges), so Photoshop renders them itself; its appearance there is not qualified.",
                entry.name,
                style.clause(", ")
            ));
        }
        // The two blending-options keys, named per layer beside the style
        // sentence above — a WRITTEN style carries them as Photoshop's own
        // records (12E-3c, E1).
        for entry in &inventory.entries {
            let Some(style) = entry.style.as_ref().filter(|s| s.bake.is_none()) else {
                continue;
            };
            let Some(what) = knockout_clause(style.knockout, style.blend_interior) else {
                continue;
            };
            observations.push(format!(
                "Layer “{}” uses {what}; written as Photoshop's own {}.",
                entry.name,
                knockout_keys(style.knockout, style.blend_interior)
            ));
        }
        blend_observations(inventory, observations);
        observations.push(
            "Layer and group opacity is stored in 1/255 steps, so a value between two steps is rounded to the nearest one."
                .into(),
        );
    }
    observations.push(
        if container == LayeredContainer::Tiff && inventory.lab {
            "The file's flat image is an ordinary CIELab TIFF of the composite over Lab white, with no alpha, as Photoshop writes it; an application that does not read Photoshop's layer block opens that flat image."
        } else if container == LayeredContainer::Tiff {
            "The file's flat image is an ordinary TIFF with straight (unassociated) alpha; an application that does not read Photoshop's layer block opens that flat image."
        } else {
            "The file's composite preview is stored against white, the way every classic writer stores it; faint transparent colours reopened FROM that preview have less detail than the layers themselves."
        }
        .into(),
    );
    let spots = spots_in_file(inventory, container);
    if spots != 0 {
        observations.push(format!(
            "{spots} spot channels are written as Photoshop spot channels: name, D50 Lab ink (to 0.01), solidity and coverage."
        ));
    }
    if inventory.lab {
        observations.push(format!(
            "No profile is embedded, as in Photoshop's own Lab files: L*a*b* values are CIE D50 by definition. A print resolution of {} x {} PPI is written.",
            inventory.resolution.x, inventory.resolution.y
        ));
        return;
    }
    observations.push(format!(
        "The embedded {} profile “{}” and a print resolution of {} x {} PPI are written.",
        if inventory.cmyk {
            "CMYK"
        } else if inventory.gray {
            "Gray"
        } else {
            "RGB"
        },
        inventory.profile_name,
        inventory.resolution.x,
        inventory.resolution.y
    ));
}
