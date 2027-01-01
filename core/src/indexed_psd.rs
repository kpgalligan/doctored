//! Indexed Color PSD and PSB files, colour mode 2 (#1): the compatibility
//! report ([`import_report`]), the open of the stored composite
//! ([`PrecisionDocument::open_indexed_psd`]), and the export's report and
//! writer (`designs/indexed-mode.md`). `bitmap_psd` is the template; the
//! colour table's records are `indexed_psd_records`'.
//!
//! # The file
//!
//! Adobe's Photoshop File Format Specification
//! (https://www.adobe.com/devnet-apps/photoshop/fileformatashtml/): an
//! Indexed Color file's header declares depth 8 and colour mode 2, its
//! Color Mode Data section is the 768-byte table, resources 1046 and 1047
//! hold the count in use and the transparent index, and its image data holds
//! the index plane as the first channel, one byte a pixel.
//!
//! # Import
//!
//! The depth must be 8, the file must hold at least one channel and the
//! composite must be Raw (compression 0) or RLE (1, the one `psd_framing`
//! PackBits decoder); a ZIP composite refuses by name. The table is
//! `indexed_psd_records::read_table`'s and passes `IndexedPolicy::new`'s
//! palette check (2–256 entries, the transparent index inside them). Only
//! the first `height` rows are decoded; the rows of any further saved
//! channel are framed and validated, never decoded, and each is one loss
//! line. The report runs every one of those checks too ([`composite_frames`],
//! the open's twin), so it refuses what the open refuses by the same
//! sentence; the one check it does not run is "an index is outside the
//! palette", which needs the decode, so it stays the open's. An RGB profile
//! in resource 1039 is kept; any other profile, or none, reads the palette as
//! sRGB with a warning. The resolution and colour samplers are the file's
//! (`Container`). A layer record (Photoshop writes none, a transparent index
//! or not; another writer may) is not read: the composite is the image, and
//! a record name other than "Index" is one import warning. The open's plan is
//! `indexed_io::open_scratch`. The layered choice refuses with
//! its own sentence.
//!
//! # Export
//!
//! Both modes write the same file, since the one "Index" layer IS the
//! composite, in Photoshop's own form (the `indexed_547` fixtures, take1:
//! one channel whether or not the image has a transparent index, the table
//! zero-padded past the count, 1046 and 1047 in every file, 1047 0xFFFF with
//! no transparent index, and no layer record at all, the image a Background
//! even with a transparent index): the header (one channel, depth 8, mode 2),
//! the table, the image resources (`psd_export_encode::image_resources`: the
//! document's RGB profile, the resolution and the colour samplers) followed
//! by 1046 and 1047, an empty layer-and-mask section (a u64 length in a PSB)
//! and the index plane, RLE-encoded (`psd_export_encode::encode_plane`),
//! written atomically. Photoshop's own tail blocks (`CAI `, `OCIO`, `GenI`,
//! `FMsk`, `cinf`) carry nothing the document holds and are not written. A
//! layered TIFF cannot hold colour mode 2 and refuses, as do a side past the
//! container's limit and a hidden layer.
//!
//! What is admitted, every sentence but the two the open's warnings keep and the hidden layer's, the figures and the file's bytes around its
//! plane are `blood/indexed_psd.blood`'s. The profile, the documents, the packed rows and the shared resources are here or behind their own modules.

use std::sync::Arc;

use serde_json::{json, Value};

use crate::bitmap_psd::{import_words, opened, texts, with_plane, LOCKS, NAMED};
use crate::blood;
use crate::blood_host::refusable;
use crate::icc::IccProfile;
use crate::indexed_document::{is_rgb_profile, IndexedPolicy, LAYER_NAME};
use crate::indexed_palette::Rgb;
use crate::indexed_psd_records::{read_table, IndexedTable, TABLE_COUNT, TRANSPARENT_INDEX};
use crate::job_control::{DrJobControl, JobContext};
use crate::metadata::Metadata;
use crate::precision_document::PrecisionDocument;
use crate::precision_image::admit;
use crate::psd_container::Container;
use crate::psd_export::PsdExportMode;
use crate::psd_export_encode::encode_plane;
use crate::psd_framing::LayeredContainer;

/// The open's warning for an embedded profile that is not RGB.
const NOT_RGB: &str = "the embedded profile is not an RGB profile; the palette is read as sRGB";

/// Why an Indexed Color file cannot open, before its table or rows are
/// read: the depth, the channel count, the side limit and the composite's
/// compression.
fn admission(container: &Container<'_>) -> Result<(), String> {
    let composite = container.composite;
    refusable(|refusal| blood::indexed_psd_admission(&container.head(), composite, refusal))
        .map(drop)
}

/// The file's colour table, held to `IndexedPolicy::new`'s palette check
/// (an empty plane, so only the palette and the transparent index are
/// asked).
fn table(container: &Container<'_>) -> Result<IndexedTable, String> {
    let table = read_table(
        container.color_mode_data,
        container.resource(TABLE_COUNT)?,
        container.resource(TRANSPARENT_INDEX)?,
    )?;
    IndexedPolicy::new(table.palette.clone(), table.transparent, Vec::new(), 0, 0)?;
    Ok(table)
}

/// The stored composite's first channel as the index plane, with the table
/// (module doc).
pub(crate) fn composite_indices(
    container: &Container<'_>,
) -> Result<(IndexedTable, Vec<u8>), String> {
    admission(container)?;
    let table = table(container)?;
    let indices = container.first_plane(container.width as usize)?;
    let colors = table.palette.len();
    refusable(|refusal| blood::indexed_psd_check_indices(&indices, colors, refusal))?;
    Ok((table, indices))
}

/// The report's twin of [`composite_indices`] (the open's, which this
/// mirrors check for check, module doc): the admission, the table and its
/// palette check, then the raw composite's length, or every RLE row framed
/// by `validate_packbits`, with no buffer decoded.
pub(crate) fn composite_frames(container: &Container<'_>) -> Result<IndexedTable, String> {
    admission(container)?;
    let table = table(container)?;
    let composite = container.composite;
    refusable(|refusal| blood::indexed_psd_frames(&container.head(), composite, refusal))?;
    Ok(table)
}

/// How many layer records the file counts, and the first one's Pascal name when the layer information holds
/// a record: a bounded walk of Adobe's fixed record fields to the name and
/// nothing further (the full record walk is `psd_group_records`', which an
/// open of the composite does not run).
pub(crate) fn layers(container: &Container<'_>) -> (u32, Option<String>) {
    let info = container.layer_info().unwrap_or_default();
    let (mut count, mut name_at, mut found) = (0, [0; 2], 0);
    blood::indexed_psd_layers(
        info,
        container.kind.large(),
        &mut count,
        &mut name_at,
        &mut found,
    );
    let name = |[start, end]: [usize; 2]| String::from_utf8_lossy(&info[start..end]).into_owned();
    (count, (found != 0).then(|| name(name_at)))
}

/// The profile the open reads the palette in, and its warning (module doc).
fn profile_of(container: &Container<'_>) -> Result<(Arc<IccProfile>, Option<String>), String> {
    let Some(bytes) = container.profile_bytes()? else {
        return Ok((IccProfile::srgb(), Some(crate::indexed_io::UNTAGGED.into())));
    };
    match IccProfile::parse(bytes) {
        Some(profile) if is_rgb_profile(&profile) => Ok((Arc::new(profile), None)),
        _ => Ok((IccProfile::srgb(), Some(NOT_RGB.into()))),
    }
}

/// `dr_psd_import_report`'s answer for a colour-mode-2 file: every key
/// `psd_import::report` writes, `import_precision` "indexed", no layered
/// choice.
pub(crate) fn import_report(
    container: &Container<'_>,
    bytes: &[u8],
    path: &str,
) -> Result<Value, String> {
    let resolution = container.resolution();
    let composite_error = composite_frames(container)
        .err()
        .or_else(|| resolution.as_ref().err().cloned());
    let channels = u32::from(container.channels);
    let (words, mut losses) =
        import_words(|contexts| blood::indexed_psd_import_words(channels, contexts));
    let mut observations = Vec::<String>::new();
    if let Ok(samplers) = container.color_samplers() {
        losses.extend(samplers.losses);
        observations.extend(samplers.observations);
    }
    let (layer_count, _) = layers(container);
    let profile = container
        .profile_bytes()
        .ok()
        .flatten()
        .and_then(IccProfile::parse)
        // A non-RGB profile is replaced by sRGB on open (`profile_of`), so
        // the report names only one the open keeps.
        .filter(is_rgb_profile)
        .map(|p| p.name().to_string());
    Ok(json!({
        "format": container.kind.name(), "path": path,
        "source_fingerprint": crate::psd_import::fingerprint(bytes),
        "width": container.width, "height": container.height,
        "depth": container.depth, "color_mode": container.color_name(),
        "import_precision": "indexed",
        "layer_count": layer_count, "group_count": 0,
        "layered_available": false, "layered_refusal": words.layered_refusal,
        "layered_note": words.layered_note,
        "stored_composite_available": composite_error.is_none(),
        "stored_composite_refusal": composite_error,
        "stored_composite_note": words.composite_note,
        "verified_losses": losses, "observations": observations,
        "general_limitations": words.limitations,
        "profile": profile,
        "resolution": resolution.ok().flatten().map(|r| json!({"x": r.x, "y": r.y})),
        "metadata_captured": false,
        "requires_explicit_choice": true
    }))
}

impl PrecisionDocument {
    /// An Indexed Color PSD or PSB's stored composite as an Indexed Color
    /// document (module doc).
    pub fn open_indexed_psd(
        bytes: &[u8],
        path: &str,
        limit: u64,
        other: u64,
        control: Option<&DrJobControl>,
    ) -> Result<Self, String> {
        let _run = control.map(DrJobControl::begin).transpose()?;
        let job = control.map_or(JobContext::NONE, JobContext::new);
        let container = Container::read(bytes).map_err(|e| format!("PSD {path}: {e}"))?;
        if container.color != 2 {
            return Err(format!(
                "PSD {path}: the file is not an Indexed Color PSD or PSB"
            ));
        }
        admission(&container).map_err(|e| format!("PSD {path}: {e}"))?;
        let scratch =
            crate::indexed_io::open_scratch(container.width, container.height, bytes.len() as u64)?;
        admit(0, scratch, other, limit)?;
        job.reserve(scratch)?;
        job.check()?;
        let (table, indices) =
            composite_indices(&container).map_err(|e| format!("PSD {path}: {e}"))?;
        job.check()?;
        let (profile, warning) = profile_of(&container).map_err(|e| format!("PSD {path}: {e}"))?;
        let mut warnings: Vec<String> = warning.into_iter().collect();
        // A document counts the room of the warnings it keeps, so this one is made as it always was.
        if let Some(name) = layers(&container).1.filter(|name| name != LAYER_NAME) {
            warnings.push(format!(
                "The layer name “{name}” is not kept: an Indexed Color document's one layer is \
                 “{LAYER_NAME}”."
            ));
        }
        let resolution = container
            .resolution()
            .map_err(|e| format!("PSD {path}: {e}"))?
            .unwrap_or_default();
        let samplers = container
            .color_samplers()
            .map_err(|e| format!("PSD {path}: {e}"))?
            .kept;
        let policy = IndexedPolicy::new(
            table.palette,
            table.transparent,
            indices,
            container.width,
            container.height,
        )?;
        let image = policy.render(&profile, job)?;
        let mut document =
            Self::from_image_named(image, Metadata::default(), resolution, LAYER_NAME)?
                .with_import_warnings(warnings)?
                .with_indexed(Arc::new(policy))?;
        document.color_samplers = samplers;
        // Resources 1025 and 2000–2997 (`psd_paths`).
        document
            .paths
            .set_entries(crate::psd_paths::file_paths(&container).0);
        job.report(1.0, 5)?;
        Ok(document)
    }

    /// The export's refusal for `container` (module doc), in order: the
    /// layered TIFF, a side past the container's limit, a hidden layer.
    fn indexed_psd_refusal(&self, container: LayeredContainer) -> Option<String> {
        let (w, h) = self.dimensions();
        let refusal = export_refusal(container, [w, h]);
        if refusal.is_some() {
            return refusal;
        }
        if self.root_layers().iter().any(|layer| !layer.visible) {
            return Some(crate::indexed_export::HIDDEN_LAYER.into());
        }
        None
    }

    /// The image resources the export writes but for 1046 and 1047, which follow them (module doc).
    fn indexed_psd_resources(&self) -> Vec<u8> {
        crate::psd_export_encode::image_resources(
            self.profile().bytes(),
            self.resolution(),
            None,
            self.color_samplers(),
            &crate::psd_paths::resources(self.paths(), self.dimensions()),
        )
    }

    /// The one layer's name.
    fn indexed_layer_name(&self) -> String {
        self.root_layers()
            .first()
            .map(|layer| (*layer.name).clone())
            .unwrap_or_else(|| LAYER_NAME.to_string())
    }

    /// The largest file the export can write, and its working memory: the file's worst case, the planes the
    /// encoder takes and bookkeeping (`indexed_psd.figures`).
    fn indexed_psd_figures(&self, large: bool) -> Result<[u64; 2], String> {
        let (w, h) = self.dimensions();
        figures([w, h], large, self.indexed_psd_resources().len())
    }

    /// The export report (`dr_precision_doc_psd_export_report`'s Indexed
    /// arm): `bitmap_psd_report_json`'s keys with depth 8, `color_mode`
    /// "indexed" and the plan.
    pub(crate) fn indexed_psd_report_json(
        &self,
        container: LayeredContainer,
        mode: PsdExportMode,
    ) -> Value {
        let refusal = self.indexed_psd_refusal(container);
        let layers = self.root_layers();
        let locked = layers
            .iter()
            .any(|layer| layer.locks != 0 || layer.label != 0);
        let facts = self.one_plane_facts(mode)
            | if locked { LOCKS } else { 0 }
            | if self.indexed_layer_name() != LAYER_NAME {
                NAMED
            } else {
                0
            };
        let [limitations, losses, observations] =
            texts(|contexts| blood::indexed_psd_export_words(facts, self.channels.len(), contexts));
        let [worst, plan] = match refusal {
            Some(_) => [0; 2],
            None => self
                .indexed_psd_figures(container.large())
                .unwrap_or_default(),
        };
        json!({
            "format": container.name(),
            "container": container.name(),
            "bake_scratch_bytes": 0,
            "mode": mode.name(),
            "depth": 8,
            "bit_depth": 8,
            "color_mode": "indexed",
            "available": refusal.is_none(),
            "refusal": refusal,
            "losses": losses,
            "observations": observations,
            "general_limitations": limitations,
            "layer_count": 0,
            "group_count": 0,
            "worst_case_bytes": worst,
            "working_memory_plan_bytes": plan,
        })
    }

    /// Writes this Indexed Color document as a colour-mode-2 PSD or PSB
    /// (module doc). Pure, and atomic through the shared temp-file rename;
    /// the report's refusal is this call's error, before anything is
    /// written.
    pub(crate) fn save_indexed_psd(
        &self,
        path: &str,
        container: LayeredContainer,
        _mode: PsdExportMode,
        limit: u64,
        other: u64,
        job: JobContext<'_>,
    ) -> Result<(), String> {
        if let Some(refusal) = self.indexed_psd_refusal(container) {
            return Err(refusal);
        }
        let policy = self
            .indexed_policy()
            .ok_or("an Indexed Color PSD export requires an Indexed Color document")?
            .clone();
        let large = container.large();
        admit(
            self.retained_bytes(),
            self.indexed_psd_figures(large)?[1],
            other,
            limit,
        )?;
        let (w, h) = self.dimensions();
        if policy.dimensions() != (w, h) {
            return Err("the Indexed Color index plane does not match the canvas".into());
        }
        let resources = self.indexed_psd_resources();
        let table = (policy.palette(), policy.transparent());
        let out = file([w, h], large, resources, table, policy.indices())?;
        job.check()?;
        crate::dr_image::save_bytes_atomically(path, &out, job)
    }
}

/// Why `container` does not take an Indexed Color document of this width and height.
pub(crate) fn export_refusal(container: LayeredContainer, size: [u32; 2]) -> Option<String> {
    let kind = container as u32;
    refusable(|refusal| blood::indexed_psd_export_refusal(kind, &size, refusal)).err()
}

/// A file's worst case and its plan, `resources` the length of its image resources but for the table's two.
pub(crate) fn figures(size: [u32; 2], large: bool, resources: usize) -> Result<[u64; 2], String> {
    let mut out = [0; 2];
    let pixel_bytes = crate::indexed_export::EXPORT_BYTES_PER_PIXEL;
    refusable(|refusal| {
        blood::indexed_psd_figures(&size, large, resources, pixel_bytes, &mut out, refusal)
    })?;
    Ok(out)
}

/// The whole file of a plane, its palette and its transparent index.
pub(crate) fn file(
    size: [u32; 2],
    large: bool,
    resources: Vec<u8>,
    (palette, transparent): (&[Rgb], Option<u8>),
    indices: &[u8],
) -> Result<Vec<u8>, String> {
    let transparent = transparent.map_or(-1, i32::from);
    let opening = opened(resources, |len, fields, refusal| {
        blood::indexed_psd_opening(&size, large, len, palette, transparent, fields, refusal)
    })?;
    let plane = encode_plane(indices, size[0], size[1], large);
    with_plane(&opening, &plane)
}
