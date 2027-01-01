//! The one-plane PSD files, the `.cube` and preset files, the HEIF facts, the zipped bundle and the RAW local mask's blob, for
//! `core/tests/blood_one_plane_psd.rs`, `blood_cube_files.rs`, `blood_small_files.rs` and `blood_local_masks.rs`: each through the core's own
//! adapter under plain types.

use serde_json::{Map, Value};

use crate::adjust_lut::{self as lut, CubeLut};
use crate::blood;
use crate::blood_host::refusable;
use crate::native_stream::laid;
use crate::psd_container::Container;
use crate::{bitmap_psd, hdr_toning_preset_file, indexed_psd, raw_local_mask, zip_store};

pub use crate::psd_framing::LayeredContainer;

// --------------------------------------------------------- one-plane PSD files --

pub type Rgb = [u8; 3];

/// A table in use, its transparent index and the plane.
pub type IndexedPlane = (Vec<Rgb>, Option<u8>, Vec<u8>);

pub fn bitmap_plane(file: &[u8]) -> Result<Vec<u8>, String> {
    bitmap_psd::composite_plane(&Container::read(file)?)
}

pub fn bitmap_frames(file: &[u8]) -> Result<(), String> {
    bitmap_psd::composite_frames(&Container::read(file)?)
}

pub fn indexed_plane(file: &[u8]) -> Result<IndexedPlane, String> {
    let (table, indices) = indexed_psd::composite_indices(&Container::read(file)?)?;
    Ok((table.palette, table.transparent, indices))
}

pub fn indexed_frames(file: &[u8]) -> Result<(Vec<Rgb>, Option<u8>), String> {
    let table = indexed_psd::composite_frames(&Container::read(file)?)?;
    Ok((table.palette, table.transparent))
}

pub fn indexed_layers(file: &[u8]) -> Result<(u32, Option<String>), String> {
    Ok(indexed_psd::layers(&Container::read(file)?))
}

/// The losses of an import of a file with so many channels, in a Bitmap file's words or an Indexed Color file's.
pub fn import_losses(channels: u32, indexed: bool) -> Vec<String> {
    let words = |contexts: &[u64]| {
        if indexed {
            blood::indexed_psd_import_words(channels, contexts)
        } else {
            blood::bitmap_psd_import_words(channels, contexts)
        }
    };
    bitmap_psd::import_words(words).1
}

pub fn export_refusal(
    container: LayeredContainer,
    size: [u32; 2],
    indexed: bool,
) -> Option<String> {
    if indexed {
        indexed_psd::export_refusal(container, size)
    } else {
        bitmap_psd::export_refusal(container, size)
    }
}

/// The losses and the observations of an export: `facts` are `bitmap_psd.blood`'s bits.
pub fn bitmap_export_words(facts: u32, profile: Option<&str>) -> [Vec<String>; 2] {
    let facts = facts | profile.map_or(0, |_| bitmap_psd::PROFILED);
    let name = profile.unwrap_or_default().as_bytes();
    let [_, losses, observations] =
        bitmap_psd::texts(|contexts| blood::bitmap_psd_export_words(facts, name, contexts));
    [losses, observations]
}

pub fn indexed_export_words(facts: u32, channels: usize) -> [Vec<String>; 2] {
    let [_, losses, observations] =
        bitmap_psd::texts(|contexts| blood::indexed_psd_export_words(facts, channels, contexts));
    [losses, observations]
}

pub fn bitmap_figures(size: [u32; 2], large: bool, resources: usize) -> [u64; 2] {
    bitmap_psd::figures(size, large, resources)
}

pub fn indexed_figures(size: [u32; 2], large: bool, resources: usize) -> Result<[u64; 2], String> {
    indexed_psd::figures(size, large, resources)
}

pub fn bitmap_file(
    size: [u32; 2],
    large: bool,
    resources: &[u8],
    packed: &[u8],
) -> Result<Vec<u8>, String> {
    bitmap_psd::file(size, large, resources.to_vec(), packed)
}

pub fn indexed_file(
    size: [u32; 2],
    large: bool,
    resources: &[u8],
    palette: &[Rgb],
    transparent: Option<u8>,
    indices: &[u8],
) -> Result<Vec<u8>, String> {
    let table = (palette, transparent);
    indexed_psd::file(size, large, resources.to_vec(), table, indices)
}

/// Why resources of so many bytes cannot be written, by the opening's own length.
pub fn resources_refusal(resources: usize, indexed: bool) -> Option<String> {
    let layout = |fields, refusal| {
        if indexed {
            blood::indexed_psd_opening(&[1, 1], false, resources, &[[0; 3]; 2], -1, fields, refusal)
        } else {
            blood::bitmap_psd_opening(&[1, 1], false, resources, fields, refusal)
        }
    };
    laid(layout).err()
}

// ----------------------------------------------------------------- the tables --

/// A `.cube` file's text as the params a layer stores.
pub fn cube(source: &str) -> Result<String, String> {
    lut::cube_params(source)
}

pub fn cube_file(path: &str) -> Result<String, String> {
    lut::parse_cube_file(path)
}

pub fn cube_number(text: &[u8]) -> Option<f64> {
    let (mut out, mut found) = (0.0, false);
    blood::cube_number(text, &mut out, &mut found);
    found.then_some(out)
}

pub fn lookup_params(title: &str, size: usize, source_size: usize, table: &[f32]) -> String {
    lut::lookup_params_json(title, size, source_size, table)
}

pub fn base64_encode(bytes: &[u8]) -> String {
    lut::base64_encode(bytes)
}

pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    lut::base64_decode(text)
}

/// A stored table.
pub struct Lut(CubeLut);

impl Lut {
    pub fn parse(params: &Map<String, Value>) -> Option<Self> {
        CubeLut::parse(params).map(Self)
    }

    pub fn apply(&self, rgb: [f32; 3]) -> [f32; 3] {
        self.0.apply(rgb)
    }

    pub fn precision(&self) -> Result<(), String> {
        self.0.validate_precision()
    }

    pub fn is_identity(&self) -> bool {
        self.0.is_identity()
    }
}

// ------------------------------------------------------------ the preset files --

/// A `.hdt`'s arguments and its report.
pub fn hdt(bytes: &[u8]) -> Result<(String, Vec<String>), String> {
    let decoded = hdr_toning_preset_file::decode(bytes)?;
    Ok((Value::Object(decoded.arguments).to_string(), decoded.report))
}

/// The PSD record an extension's file is the body of.
pub fn preset_key(extension: &str) -> Option<[u8; 4]> {
    let (mut key, mut found) = ([0; 4], false);
    blood::preset_key(extension.as_bytes(), &mut key, &mut found);
    found.then_some(key)
}

/// An `.acv` as a `curv` record's body.
pub fn preset_body(bytes: &[u8]) -> Result<Vec<u8>, String> {
    Ok(laid(|context, refusal| blood::preset_curves_body(bytes, context, refusal))?.bytes)
}

// ------------------------------------------------------------------- the zip --

pub use crate::zip_store::Listed;

pub fn zip_entries(bytes: &[u8]) -> Result<Vec<Listed>, String> {
    zip_store::listed(bytes)
}

/// Both headers of an entry, and the end record after one of so many.
pub fn zip_headers(name: &[u8], numbers: (u16, u32, [u64; 3])) -> Result<(Vec<u8>, usize), String> {
    zip_store::entry_headers(name, numbers)
}

pub fn zip_end(count: usize, central: usize, offset: u64) -> Result<Vec<u8>, String> {
    let end = laid(|context, refusal| blood::zip_end(count, central, offset, context, refusal))?;
    Ok(end.bytes)
}

pub fn zip_check_name(name: &str) -> Result<(), String> {
    refusable(|refusal| blood::zip_check_name(name.as_bytes(), refusal)).map(drop)
}

// ------------------------------------------------------------- the local masks --

pub fn mask_dimensions(width: u32, height: u32) -> Result<usize, String> {
    raw_local_mask::dimensions(width, height)
}

/// What a blob's header, the whole blob, and a stored blob are found to be.
pub fn mask_checked(bytes: &[u8]) -> [Result<Option<(u32, u32)>, String>; 3] {
    [
        raw_local_mask::header_dimensions(bytes).map(Some),
        raw_local_mask::validate_blob(bytes).map(Some),
        raw_local_mask::validate_stored_blob(bytes),
    ]
}
