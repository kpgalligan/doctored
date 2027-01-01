//! Bitmap PSD and PSB files, colour mode 0 (#1 Bitmap phase 1c): the
//! compatibility report ([`import_report`]), the open of the stored
//! composite ([`PrecisionDocument::open_bitmap_psd`]), and the export's
//! report and writer (`designs/bitmap-mode.md`).
//!
//! # The file
//!
//! Adobe's Photoshop File Format Specification
//! (https://www.adobe.com/devnet-apps/photoshop/fileformatashtml/): a Bitmap
//! file's header declares depth 1 and colour mode 0, its Color Mode Data
//! section is empty, and its image data holds one channel of rows of
//! `ceil(width/8)` bytes, the leftmost pixel in the most significant bit,
//! where a bit 1 is BLACK: the inverse of the plane's polarity, so both
//! directions go through `bitmap_codec::flip_polarity`, which also clears
//! the pad bits. Photoshop writes no layer records in Bitmap mode.
//!
//! # Import
//!
//! The depth must be 1 and the composite Raw (compression 0) or RLE (1, the
//! one `psd_framing` PackBits decoder); a ZIP composite refuses by name.
//! Only the first `height` rows are decoded; the rows of any further saved
//! channel are framed and validated, never decoded. The side limit is the
//! container's (`LayeredContainer::max_side`). A Gray ICC in resource 1039
//! is kept, else the working Gray is the profile; the resolution and colour
//! samplers are the file's (`Container`). The open's plan is
//! `bitmap_io::open_scratch`. There are no layers to import: the layered
//! choice refuses with its own sentence.
//!
//! # Export
//!
//! Both modes write the same file, since the one "Bitmap" layer IS the
//! composite: the header (one channel, depth 1, mode 0), an empty Color
//! Mode Data section, the image resources
//! (`psd_export_encode::image_resources` with no profile: the resolution
//! and the colour samplers), an empty layer-and-mask section (a u64 length
//! in a PSB) and the plane inverted, RLE-encoded
//! (`psd_export_encode::encode_plane`), written atomically. A layered TIFF
//! cannot hold colour mode 0 and refuses; so does a side past the
//! container's limit. The Gray profile is not embedded (Photoshop writes a
//! Bitmap file without one) and is reported as a loss.
//!
//! What is admitted, every sentence, the figures and the file's bytes around its plane are `blood/bitmap_psd.blood`'s. The profile, the documents,
//! the plane's polarity, its packed rows and the shared resources are here or behind their own modules.

use serde_json::{json, Value};

use crate::bitmap_codec::flip_polarity;
use crate::bitmap_method::stride;
use crate::blood;
use crate::blood_host::{refusable, Lists};
use crate::gray_document::{GrayDepth, GrayPolicy};
use crate::gray_working::GrayWorkingSpace;
use crate::job_control::{DrJobControl, JobContext};
use crate::metadata::Metadata;
use crate::native_stream::gather;
use crate::precision_document::PrecisionDocument;
use crate::precision_image::{admit, reserved_vec};
use crate::psd_container::Container;
use crate::psd_export::PsdExportMode;
use crate::psd_framing::LayeredContainer;

/// Why a Bitmap file cannot open, before its rows are read: the depth, the
/// side limit and the composite's compression.
fn admission(container: &Container<'_>) -> Result<(), String> {
    let composite = container.composite;
    refusable(|refusal| blood::bitmap_psd_admission(&container.head(), composite, refusal))
        .map(drop)
}

/// The stored composite's first channel as the plane (module doc): rows of
/// `stride(width)` bytes, the PSD's 1-black inverted to 1-white, pad bits 0.
pub(crate) fn composite_plane(container: &Container<'_>) -> Result<Vec<u8>, String> {
    admission(container)?;
    let stored = container.first_plane(stride(container.width))?;
    Ok(flip_polarity(&stored, container.width))
}

/// The report's twin of [`composite_plane`] (the open's, which this mirrors
/// check for check): the admission, then the raw composite's length, or
/// every RLE row framed by `validate_packbits`, with no buffer decoded, so
/// the report refuses exactly what the open refuses by the same sentence.
pub(crate) fn composite_frames(container: &Container<'_>) -> Result<(), String> {
    let composite = container.composite;
    refusable(|refusal| blood::bitmap_psd_frames(&container.head(), composite, refusal)).map(drop)
}

/// The Gray profile of a Bitmap file: resource 1039 when a Gray document
/// takes it, else the working Gray.
fn gray_policy(container: &Container<'_>, working: GrayWorkingSpace) -> Result<GrayPolicy, String> {
    if let Some(icc) = container.profile_bytes()? {
        if let Ok(policy) = GrayPolicy::new(icc, GrayDepth::Eight) {
            return Ok(policy);
        }
    }
    GrayPolicy::for_space(working, GrayDepth::Eight)
}

/// `dr_psd_import_report`'s answer for a colour-mode-0 file: every key
/// `psd_import::report` writes, `import_precision` "bitmap", no layers.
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
        import_words(|contexts| blood::bitmap_psd_import_words(channels, contexts));
    let mut observations = Vec::<String>::new();
    if let Ok(samplers) = container.color_samplers() {
        losses.extend(samplers.losses);
        observations.extend(samplers.observations);
    }
    Ok(json!({
        "format": container.kind.name(), "path": path,
        "source_fingerprint": crate::psd_import::fingerprint(bytes),
        "width": container.width, "height": container.height,
        "depth": container.depth, "color_mode": container.color_name(),
        "import_precision": "bitmap",
        "layer_count": 0, "group_count": 0,
        "layered_available": false, "layered_refusal": words.layered_refusal,
        "layered_note": words.layered_note,
        "stored_composite_available": composite_error.is_none(),
        "stored_composite_refusal": composite_error,
        "stored_composite_note": words.composite_note,
        "verified_losses": losses, "observations": observations,
        "general_limitations": words.limitations,
        "profile": Value::Null,
        "resolution": resolution.ok().flatten().map(|r| json!({"x": r.x, "y": r.y})),
        "metadata_captured": false,
        "requires_explicit_choice": true
    }))
}

/// What the report of a one-plane file says whatever the file holds.
pub(crate) struct ReportWords {
    pub layered_refusal: String,
    pub layered_note: String,
    pub composite_note: String,
    pub limitations: Vec<String>,
}

/// The words and the losses `kernel` hands its two contexts.
pub(crate) fn import_words(kernel: impl FnOnce(&[u64]) -> i32) -> (ReportWords, Vec<String>) {
    let [words, losses] = texts(kernel);
    let mut words = words.into_iter();
    let mut next = || words.next().unwrap_or_default();
    let words = ReportWords {
        layered_refusal: next(),
        layered_note: next(),
        composite_note: next(),
        limitations: words.collect(),
    };
    (words, losses)
}

/// The texts `kernel` hands each of its contexts.
pub(crate) fn texts<const N: usize>(kernel: impl FnOnce(&[u64]) -> i32) -> [Vec<String>; N] {
    // Taking lists refuses nothing.
    Lists::taken_by(|contexts: [u64; N]| kernel(&contexts)).map_or_else(
        |_| std::array::from_fn(|_| Vec::new()),
        |(_, lists)| lists.map(|list| list.texts()),
    )
}

/// What a document has that a one-plane file does not hold, and a request for Layers (`bitmap_psd.blood`'s bits).
pub(crate) const GUIDES: u32 = 1;
pub(crate) const METADATA: u32 = 2;
pub(crate) const LOCKS: u32 = 4;
pub(crate) const SAMPLE_SIZES: u32 = 8;
pub(crate) const NAMED: u32 = 16;
pub(crate) const LAYERS: u32 = 32;
/// A Gray profile, whose name goes with it.
pub(crate) const PROFILED: u32 = 64;

impl PrecisionDocument {
    /// A Bitmap PSD or PSB's stored composite as a Bitmap document (module
    /// doc); `working` is the working Gray's wire name.
    pub fn open_bitmap_psd(
        bytes: &[u8],
        path: &str,
        working: &str,
        limit: u64,
        other: u64,
        control: Option<&DrJobControl>,
    ) -> Result<Self, String> {
        let _run = control.map(DrJobControl::begin).transpose()?;
        let job = control.map_or(JobContext::NONE, JobContext::new);
        let working = GrayWorkingSpace::from_name(working)
            .ok_or_else(|| format!("\"{working}\" is not a Gray working space"))?;
        let container = Container::read(bytes).map_err(|e| format!("PSD {path}: {e}"))?;
        if container.color != 0 {
            return Err(format!("PSD {path}: the file is not a Bitmap PSD or PSB"));
        }
        admission(&container).map_err(|e| format!("PSD {path}: {e}"))?;
        let scratch =
            crate::bitmap_io::open_scratch(container.width, container.height, bytes.len() as u64)?;
        admit(0, scratch, other, limit)?;
        job.reserve(scratch)?;
        job.check()?;
        let plane = composite_plane(&container).map_err(|e| format!("PSD {path}: {e}"))?;
        job.check()?;
        let policy = gray_policy(&container, working)?;
        let resolution = container
            .resolution()
            .map_err(|e| format!("PSD {path}: {e}"))?
            .unwrap_or_default();
        let samplers = container
            .color_samplers()
            .map_err(|e| format!("PSD {path}: {e}"))?
            .kept;
        let mut document = Self::from_bitmap_plane(
            plane,
            container.width,
            container.height,
            policy,
            Metadata::default(),
            resolution,
            Vec::new(),
            job,
        )?;
        document.color_samplers = samplers;
        // Resources 1025 and 2000–2997 (`psd_paths`).
        document
            .paths
            .set_entries(crate::psd_paths::file_paths(&container).0);
        job.report(1.0, 5)?;
        Ok(document)
    }

    /// The export's refusal for `container` (module doc), in order: the
    /// layered TIFF, then a side past the container's limit.
    fn bitmap_psd_refusal(&self, container: LayeredContainer) -> Option<String> {
        let (w, h) = self.dimensions();
        export_refusal(container, [w, h])
    }

    /// The image resources the export writes (module doc).
    fn bitmap_psd_resources(&self) -> Vec<u8> {
        crate::psd_export_encode::image_resources(
            &[],
            self.resolution(),
            None,
            self.color_samplers(),
            &crate::psd_paths::resources(self.paths(), self.dimensions()),
        )
    }

    /// The largest file the export can write, and its working memory: the file's worst case, the inverted
    /// plane and bookkeeping (`bitmap_psd.figures`).
    fn bitmap_psd_figures(&self, large: bool) -> [u64; 2] {
        let (w, h) = self.dimensions();
        figures([w, h], large, self.bitmap_psd_resources().len())
    }

    /// What this document has of the facts both one-plane exports ask for.
    pub(crate) fn one_plane_facts(&self, mode: PsdExportMode) -> u32 {
        let said = |fact, is| if is { fact } else { 0 };
        said(
            GUIDES,
            !self.guides().is_empty() || self.ruler_origin() != (0.0, 0.0),
        ) | said(METADATA, !self.metadata().is_empty())
            | said(
                SAMPLE_SIZES,
                self.color_samplers().iter().any(|s| s.sample_size != 1),
            )
            | said(LAYERS, mode == PsdExportMode::Layers)
    }

    /// The export report (`dr_precision_doc_psd_export_report`'s Bitmap
    /// arm): `PsdExportReport::json`'s keys with depth 1, `color_mode`
    /// "bitmap" and the plan.
    pub(crate) fn bitmap_psd_report_json(
        &self,
        container: LayeredContainer,
        mode: PsdExportMode,
    ) -> Value {
        let refusal = self.bitmap_psd_refusal(container);
        let gray = self.gray_policy().map(|gray| gray.name());
        let facts = self.one_plane_facts(mode) | if gray.is_some() { PROFILED } else { 0 };
        let name = gray.unwrap_or_default();
        let [limitations, losses, observations] =
            texts(|contexts| blood::bitmap_psd_export_words(facts, name.as_bytes(), contexts));
        let [worst, plan] = match refusal {
            Some(_) => [0; 2],
            None => self.bitmap_psd_figures(container.large()),
        };
        json!({
            "format": container.name(),
            "container": container.name(),
            "bake_scratch_bytes": 0,
            "mode": mode.name(),
            "depth": 1,
            "bit_depth": 1,
            "color_mode": "bitmap",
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

    /// Writes this Bitmap document as a colour-mode-0 PSD or PSB (module
    /// doc). Pure, and atomic through the shared temp-file rename; the
    /// report's refusal is this call's error, before anything is written.
    pub(crate) fn save_bitmap_psd(
        &self,
        path: &str,
        container: LayeredContainer,
        _mode: PsdExportMode,
        limit: u64,
        other: u64,
        job: JobContext<'_>,
    ) -> Result<(), String> {
        if let Some(refusal) = self.bitmap_psd_refusal(container) {
            return Err(refusal);
        }
        let bitmap = self
            .bitmap_policy()
            .ok_or("a Bitmap PSD export requires a Bitmap document")?
            .clone();
        let large = container.large();
        admit(
            self.retained_bytes(),
            self.bitmap_psd_figures(large)[1],
            other,
            limit,
        )?;
        let (w, h) = self.dimensions();
        let resources = self.bitmap_psd_resources();
        let out = file([w, h], large, resources, bitmap.packed())?;
        job.check()?;
        crate::dr_image::save_bytes_atomically(path, &out, job)
    }
}

/// Why `container` does not take a Bitmap document of this width and height.
pub(crate) fn export_refusal(container: LayeredContainer, size: [u32; 2]) -> Option<String> {
    let kind = container as u32;
    refusable(|refusal| blood::bitmap_psd_export_refusal(kind, &size, refusal)).err()
}

/// A file's worst case and its plan, `resources` the length of its image resources.
pub(crate) fn figures(size: [u32; 2], large: bool, resources: usize) -> [u64; 2] {
    let mut out = [0; 2];
    blood::bitmap_psd_figures(&size, large, resources, &mut out);
    out
}

/// The whole file of a plane, `packed` with 1 white.
pub(crate) fn file(
    size: [u32; 2],
    large: bool,
    resources: Vec<u8>,
    packed: &[u8],
) -> Result<Vec<u8>, String> {
    let opening = opened(resources, |len, fields, refusal| {
        blood::bitmap_psd_opening(&size, large, len, fields, refusal)
    })?;
    let inverted = flip_polarity(packed, size[0]);
    let row = stride(size[0]) as u32;
    let plane = crate::psd_export_encode::encode_plane(&inverted, row, size[1], large);
    drop(inverted);
    with_plane(&opening, &plane)
}

/// A one-plane file up to its plane: the resources and what `layout`, handed their length, puts around them, which is under 1,024 bytes.
pub(crate) fn opened(
    resources: Vec<u8>,
    layout: impl FnOnce(usize, u64, u64) -> i32,
) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(resources.len() + 1024);
    let layout = |fields, refusal| layout(resources.len(), fields, refusal);
    gather(&mut out, layout, &[&resources])?;
    Ok(out)
}

/// A file of its opening and its plane.
pub(crate) fn with_plane(opening: &[u8], plane: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = reserved_vec(opening.len() + plane.len())?;
    out.extend_from_slice(opening);
    out.extend_from_slice(plane);
    Ok(out)
}
