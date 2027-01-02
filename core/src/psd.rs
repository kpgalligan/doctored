//! Layered PSD import, and its "8-bit RGB and grayscale only" gate. Import
//! quirks and fallbacks are documented on [`open_psd`].
//!
//! Clipping is retained on rasters and folders at both depths (`with_clipped`); unrepresentable
//! blend keys become Normal and are reported. The per-construct rule table is
//! `designs/phase-10c-constructs-status.md`, summarized in `GENERAL_LIMITATIONS`: a pixel-less
//! adjustment/fill record is OMITTED with a per-record loss (`GroupRecords::omitted`;
//! `retains_nothing` sends a file of nothing but those to the stored composite), a carried
//! Pattern Fill (`PtFl`), Solid Color Fill (`SoCo`) or Gradient Fill (`GdFl`) becomes its rendered
//! canvas raster with its fill description (`psd_fill_layer`), any other
//! pixel-less record becomes an empty canvas-sized transparent raster with an observation, and
//! text/shape/smart/retained-source records keep their pixels plus their marker loss.
//!
//! The order and the nesting of the entries are `blood/psd_import_tree.blood`'s, the blend keys `blood/psd_blend_ids.blood`'s.

use std::sync::Arc;

use crate::blend::BlendMode;
use crate::blood;
use crate::blood_host::refusable;
use crate::doc::{DrDocument, Layer, LayerKind, LayerRaster};
use crate::doc_group::validate_structure;
use crate::icc::IccProfile;
use crate::job_control::JobContext;
use crate::metadata::{Metadata, Resolution};
use crate::pixels::RgbaImage;
use crate::psd_group_records::GroupRecords;
use crate::psd_import_rules::OpenRefusal;
use crate::psd_layer_effects::StyleBody;
use crate::psd_layer_records::{Psd, PsdLayer};
use crate::style::GlobalLight;

/// The byte document holds 8-bit RGB and grayscale alone, so the layered
/// import rejects anything else up front. It asks the metadata view (`GroupRecords::metadata_psd`), which is always 8-bit RGB.
pub(crate) fn check_supported(psd: &Psd, path: &str) -> Result<(), String> {
    let (mode, depth) = (psd.color_mode() as u32, psd.depth() as u32);
    refusable(|refusal| blood::import_unsupported(path.as_bytes(), mode, depth, refusal)).map(drop)
}

/// PSD -> DrDocument layer blend mapping, also shared by the admitted folder
/// key mapping. PassThrough on a raster layer becomes Normal. The argument
/// is `PsdLayer::blend_mode`'s: 0 PassThrough, 1 Normal, 2 Dissolve, 3 Darken,
/// 4 Multiply, 5 ColorBurn, 6 LinearBurn, 7 DarkerColor, 8 Lighten,
/// 9 Screen, 10 ColorDodge, 11 LinearDodge, 12 LighterColor, 13 Overlay,
/// 14 SoftLight, 15 HardLight, 16 VividLight, 17 LinearLight, 18 PinLight,
/// 19 HardMix, 20 Difference, 21 Exclusion, 22 Subtract, 23 Divide, 24 Hue,
/// 25 Saturation, 26 Color, 27 Luminosity.
pub(crate) fn map_psd_blend(mode: i32) -> BlendMode {
    let mut code = 0;
    blood::import_blend(mode, &mut code);
    BlendMode::from_c(code).unwrap_or(BlendMode::Normal)
}

/// Layered PSD import. One document layer per PSD raster layer; if the file
/// has no raster layers, reads the saved composite. A failed layer decode
/// refuses and requires an explicit stored-composite choice.
///
/// Layer groups retain structure/names from the decoder, with folder opacity,
/// visibility, open/closed state and recognized blend keys from the independently
/// bounded `psd_group_records` walk. Decoder parent IDs must match that walk.
/// Ordinary absolute raster masks and group clipping are retained
/// independently. Adjustment and fill records carry no pixels and are omitted
/// unless carried (an adjustment kind, or a Pattern or Solid Color Fill,
/// `psd_fill_layer`);
/// any other pixel-less record becomes an empty canvas-sized raster. Layer
/// locks (`lspf`) are carried through `psd_locks`. Advanced masks and effects
/// remain disclosed by the compatibility report; saved composites always
/// require an explicit choice.
///
/// Quirks of `psd_layer_records` this code compensates for:
/// - `Psd::layers()` is ordered TOP-to-bottom, so the iteration is reversed
///   for our bottom-first stack.
/// - `PsdLayer::visible()` actually returns the record's HIDDEN flag (bit 1
///   of the flags byte set means hidden in real files), so it is negated.
/// - `PsdLayer::is_clipping_mask()` is INVERTED: it holds the PSD
///   spec's "Clipping: 0 = base, 1 = non-base" byte as `byte == 0`, so a true
///   there means the layer is a clipping BASE. Our flag is its negation.
/// - `PsdGroup::contained_layers()` holds DESCENDANTS rather than
///   direct children, so it is not used for ordering; the tree is rebuilt
///   from `parent_id()` and the flat layer indices, which are exact.
///
/// The reader receives a metadata-only view for names/properties/tree; exact
/// raw channel framing feeds the separate bounded layer codec seam.
///
/// A PSD nested deeper than `MAX_GROUP_DEPTH` has its over-deep GROUPS
/// dissolved: their layers arrive at the tenth level as siblings, keeping
/// their pixels, names and properties, and only the extra folder rows are
/// dropped, as explicitly disclosed in the report. A dissolved folder's locks
/// are added to each layer it held, so dissolving never unlocks. The
/// bounded record walk refuses pathological nesting above 128 before this
/// recursion. The finished stack goes through `validate_structure` — this is
/// a trust boundary, and a decoder whose ordering surprised us must refuse
/// rather than hand back a stack whose entries would silently vanish.
pub(crate) fn open_psd(
    bytes: &[u8],
    path: &str,
    job: JobContext<'_>,
) -> Result<DrDocument, String> {
    crate::psd_import::open(bytes, path, 0, job)
}

/// `job` is checked before each record the tree emits; a cancel stops the
/// walk with the job's own error.
pub(crate) fn import_layers(
    psd: &Psd,
    records: &GroupRecords<'_>,
    container: &crate::psd_container::Container<'_>,
    path: &str,
    job: JobContext<'_>,
) -> Result<DrDocument, String> {
    check_supported(psd, path)?;
    let (cw, ch) = (container.width, container.height);
    // The record's carried `lfx2`/`iOpa`/blending ranges as ONE layer style,
    // a carried adjustment record's included (its effects take the
    // mask's shape and the adjustment applies after its Below effects,
    // `style_adjustment`); an omitted record is not built at all.
    let carried_style = |body: &StyleBody| match body {
        StyleBody::Carried(carried) => Some(Arc::new(carried.style.clone())),
        _ => None,
    };
    // A carried solid renders in the file's own profile (sRGB when it has
    // none): its colour is converted into the document's numbers there, as
    // the host draws it. A pattern's texels are document values and take
    // no conversion, so it renders in sRGB, an exact identity.
    let solid_profile = container
        .profile()
        .ok()
        .flatten()
        .unwrap_or_else(IccProfile::srgb);
    let mut layers = Vec::with_capacity(psd.layers().len() + psd.groups().len());
    let mut sources = Vec::with_capacity(layers.capacity());
    let mut failure = None;
    for (node, depth, dissolved) in steps(psd, records) {
        if let Err(cancelled) = job.check() {
            failure = Some(cancelled);
            break;
        }
        match node {
            Node::Group(id) => layers.push(Layer {
                // Minted on import, like every other reader's entries
                // (`doc_identity`); a PSD carries no Doctored identity.
                id: crate::doc_identity::mint_layer_id(),
                retained_source: None,
                warp: None,
                generated: None,
                // A group has no pixels of its own; the 1x1 transparent buffer
                // is the placeholder `doc_group` documents, and it is private
                // per entry so the style plane cache cannot confuse two of
                // them.
                pixels: LayerRaster::new(RgbaImage::new(1, 1)),
                offset: (0, 0),
                name: psd.groups()[&id].name().to_string(),
                opacity: records.groups[id as usize - 1].opacity,
                blend: records.groups[id as usize - 1].blend,
                visible: records.groups[id as usize - 1].visible,
                mask: None,
                mask_enabled: true,
                mask_properties: Default::default(),
                meta: None,
                // An 8-bit document evaluates group clipping (clip to the entry
                // below), so the folder's own clipping byte is retained.
                clipped: records.groups[id as usize - 1].clipped,
                style: carried_style(&records.group_styles[id as usize - 1]),
                kind: LayerKind::Group,
                depth,
                locks: records.groups[id as usize - 1].features.locks() | dissolved,
                link: 0,
                open: records.groups[id as usize - 1].open,
                // Photoshop's sheet colour travels verbatim (`doc_label`).
                label: records.groups[id as usize - 1].label,
                // Photoshop's `fxrp` (`Layer::reference`).
                reference: records.groups[id as usize - 1].reference,
            }),
            Node::Layer(i) => {
                let l = &psd.layers()[i];
                let raw = &records.layers[i];
                // An adjustment or fill record carries no pixels and no
                // interpretable state: it is omitted here, with its mask, and
                // reported per record by `psd_import::report`.
                if records.omitted(i) {
                    continue;
                }
                // A carried adjustment body becomes a canvas-sized adjustment
                // layer: its meta is what the compositor evaluates, and its
                // (transparent) pixels are ignored.
                let fill = records.fill(i);
                let described = fill
                    .map(|fill| crate::psd_fill_layer::description(fill, (cw, ch), None))
                    .transpose();
                let described = match described {
                    Ok(described) => described,
                    Err(reason) => {
                        failure = Some(reason);
                        break;
                    }
                };
                let meta = records
                    .carried(i)
                    .map(|carried| carried.meta.clone())
                    .or(described)
                    .map(Into::into);
                let style = carried_style(&records.layer_styles[i]);
                // A carried Pattern, Solid Color or Gradient Fill is its
                // rendered canvas raster at the origin (a pattern in sRGB, the
                // others in the file's profile), quantized as the byte
                // artwork publication does.
                // Any other pixel-less record becomes an empty canvas-sized
                // transparent raster at the origin: byte painting never grows
                // a layer, so a smaller rectangle would be unpaintable.
                let (pixels, offset) = if let Some(fill) = fill {
                    let profile = match fill.kind {
                        crate::psd_fill_layer::FillKind::Pattern { .. } => IccProfile::srgb(),
                        _ => solid_profile.clone(),
                    };
                    // An aligned gradient spans its mask's coverage bounds,
                    // the plane decoded as `MaskRecord::attach` decodes it.
                    let rendered =
                        crate::psd_fill_layer::align_frame(fill, records.masks[i], (cw, ch), 1)
                            .and_then(|frame| {
                                crate::psd_fill_layer::render(
                                    fill,
                                    records.layer_references[i],
                                    frame,
                                    (cw, ch),
                                    profile,
                                    crate::job_control::JobContext::NONE,
                                )
                            })
                            .and_then(|image| {
                                image.quantize_with_context(
                                    crate::precision_quantize::PrecisionDither::None,
                                    crate::job_control::JobContext::NONE,
                                )
                            });
                    match rendered {
                        Ok(pixels) => (pixels, (0, 0)),
                        Err(reason) => {
                            failure = Some(reason);
                            break;
                        }
                    }
                } else if raw.is_empty() {
                    (RgbaImage::new(cw, ch), (0, 0))
                } else {
                    match raw.decode(container.color) {
                        Ok(pixels) => (pixels, (raw.bounds[1], raw.bounds[0])),
                        Err(reason) => {
                            failure = Some(reason);
                            break;
                        }
                    }
                };
                layers.push(Layer {
                    id: crate::doc_identity::mint_layer_id(),
                    retained_source: None,
                    warp: None,
                    generated: None,
                    pixels: LayerRaster::new(pixels),
                    offset,
                    name: l.name().to_string(),
                    opacity: f32::from(l.opacity()) / 255.0,
                    blend: map_psd_blend(l.blend_mode()),
                    visible: !l.visible(),
                    // The admitted descriptor attaches the independent mask
                    // after construction. Advanced masks and effects remain
                    // explicit losses. Raster clipping retains its old meaning.
                    mask: None,
                    mask_enabled: true,
                    mask_properties: Default::default(),
                    meta,
                    clipped: !l.is_clipping_mask(),
                    style,
                    kind: LayerKind::Raster,
                    depth,
                    // Photoshop's `lspf`, decoded by `psd_locks` through the
                    // record walk, plus any dissolved folder's bits;
                    // nothing in a PSD corresponds to our link groups.
                    locks: records.layer_features[i].locks() | dissolved,
                    link: 0,
                    open: true,
                    label: records.layer_labels[i],
                    reference: records.layer_references[i],
                });
            }
        }
        // The record this entry was built from, for its layer comp settings
        // (`psd_comps`).
        sources.push(match node {
            Node::Group(id) => crate::psd_comps::CompSource::Group(id),
            Node::Layer(index) => crate::psd_comps::CompSource::Layer(index),
        });
        let mask = match node {
            Node::Group(id) => records.groups[id as usize - 1].mask,
            Node::Layer(index) => records.masks[index],
        };
        if let Some(layer) = layers.last_mut() {
            if let Err(reason) = mask.attach(layer) {
                failure = Some(reason);
                break;
            }
        }
    }
    // A decode failure refuses the layer choice. The caller can offer the
    // saved composite explicitly, but must never substitute it silently.
    if let Some(reason) = failure {
        return Err(OpenRefusal::Composite.of(path, &reason));
    }
    if layers.is_empty() {
        return Err(OpenRefusal::NoPixels.of(path, ""));
    }
    if !validate_structure(&layers) {
        return Err(OpenRefusal::Structure.of(path, ""));
    }
    let document: DrDocument = crate::doc::DocumentView {
        width: cw,
        height: ch,
        layers,
        global_light: GlobalLight::default(),
        // Saved alpha channels remain unsupported. Container::tag applies
        // the independently retained RGB ICC and print resolution after import.
        channels: Vec::new(),
        // PSD guides and the ruler origin live in image resource 1032, which
        // nothing here reads, so an imported document arrives with no guides
        // and its ruler zero at the canvas's top-left.
        guides: Vec::new(),
        ruler_origin: (0.0, 0.0),
        // Image resource 1073's samplers are set by `Container::tag`.
        color_samplers: Vec::new(),
        // A PSD's path resources (2000–2997, and 1025 for the work path) are
        // set by `Container::tag` (`psd_paths`); the vector masks below.
        paths: crate::doc_path::DocPaths::default(),
        profile: IccProfile::srgb(),
        metadata: Metadata::default(),
        resolution: Resolution::default(),
        // An imported PSD is an ENCODED document; the policy is only ever
        // chosen deliberately (`doc_evaluation`).
        linear_light: None,
        // Set below from resource 1065 and each record's `cmls`
        // (`psd_comps`).
        comps: Vec::new(),
        // Set below from record 0 (`psd_background`).
        background: None,
    }
    .into();
    let mut document = document;
    // The vector masks the walk carried (`psd_paths`), each on the entry
    // built from its record. The walk counted them against the file's paths,
    // which `Container::tag` sets afterwards (`psd_paths::MaskRoom`), so the
    // two together fit the document's anchor cap.
    for (k, &source) in sources.iter().enumerate() {
        if let Some(body) = crate::psd_paths::source_vmsk(records, source) {
            document = document.importing_vector_mask(k, body)?;
        }
        // A vector mask the file holds no rendering of, baked (`psd_paths`).
        if let Some(body) = crate::psd_paths::source_bake(records, source) {
            document = document.importing_baked_vector_mask(k, body, job)?;
        }
    }
    if container.color == 3 {
        document.comps = crate::psd_comps::imported(container, records, &sources, |k| {
            document
                .layers
                .get(k)
                .map(|l| crate::psd_comps::BuiltLayer {
                    id: l.id,
                    name: l.name.clone(),
                    style: l.style.as_ref().map(|s| s.to_json()),
                })
        });
    }
    // FILE record 0, when kept, is entry 0 (`psd_background::import_role`).
    if let Some(role) = crate::psd_background::import_role(records, |i| !records.omitted(i)) {
        document.mark_background(0, role);
    }
    document.native_save_preflight()?;
    Ok(document)
}

/// One node of a PSD's layer tree: a raster layer at its flat `layers()`
/// index, or a group by its id.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Node {
    Layer(usize),
    Group(u32),
}

/// A folder for `blood/psd_import_tree.blood`, which has the same record.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Folder {
    id: u32,
    parent: u32,
    locks: u32,
    unused: u32,
    start: usize,
}

/// One entry of the stack as Blood answers it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Step {
    node: usize,
    group: u32,
    depth: u32,
    locks: u32,
    unused: u32,
}

impl Folder {
    /// The folder `id`, in the folder `parent` or 0, whose contents begin at flat layer `start`.
    pub(crate) fn new(id: u32, parent: u32, locks: u32, start: usize) -> Self {
        Self {
            id,
            parent,
            locks,
            unused: 0,
            start,
        }
    }
}

/// The file's folders in their ids' order, each with its own lock bits.
pub(crate) fn folders(psd: &Psd, records: &GroupRecords<'_>) -> Vec<Folder> {
    let mut ids: Vec<u32> = psd.groups().keys().copied().collect();
    ids.sort_unstable();
    let folder = |&id: &u32| {
        let group = &psd.groups()[&id];
        Folder::new(
            id,
            group.parent_id().unwrap_or(0),
            records.groups[id as usize - 1].features.locks(),
            group.contained_layers().start,
        )
    };
    ids.iter().map(folder).collect()
}

/// The stack's entries bottom-first, each with its depth and the lock bits of the folders dissolved around it
/// (`psd_import_tree.emit`): a folder follows what it holds.
pub(crate) fn steps(psd: &Psd, records: &GroupRecords<'_>) -> Vec<(Node, u16, u32)> {
    let parent = |layer: &PsdLayer| layer.parent_id().unwrap_or(0);
    let parents: Vec<u32> = psd.layers().iter().map(parent).collect();
    steps_of(&parents, &folders(psd, records))
}

/// [`steps`] of each layer's folder, or 0, and the folders.
pub(crate) fn steps_of(parents: &[u32], folders: &[Folder]) -> Vec<(Node, u16, u32)> {
    let mut steps = vec![Step::default(); parents.len() + folders.len()];
    let mut count = 0;
    blood::import_tree(parents, folders, &mut steps, &mut count);
    let step = |step: &Step| {
        let node = match step.group {
            0 => Node::Layer(step.node),
            _ => Node::Group(step.node as u32),
        };
        (node, step.depth as u16, step.locks)
    };
    steps[..count].iter().map(step).collect()
}
