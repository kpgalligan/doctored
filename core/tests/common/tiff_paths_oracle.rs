//! The Rust `tiff_paths` as it was before `blood/tiff_paths.blood` replaced it, but for what reads a document.

use std::sync::Arc;

use doctored_core::blood::probe_psd_export::ResourceBlock;
use doctored_core::doc_path::PathEntry;

use crate::metadata_write_oracle::{filtered_run, EncodeSidecar};
use crate::psd_container_oracle::resource_entries;
use crate::psd_paths_oracle::{
    run_paths, CLIPPING_PATH_RESOURCE, FIRST_SAVED, LAST_SAVED, WORK_PATH_RESOURCE,
};
use crate::psd_spot_records_oracle::resource_named;
use crate::tiff_directory_oracle::{bytes_reader, Directory};

/// The image resources that are a path's or the clipping path's, as ranges of ids.
const PATH_RESOURCES: [[u16; 2]; 3] = [
    [WORK_PATH_RESOURCE; 2],
    [CLIPPING_PATH_RESOURCE; 2],
    [FIRST_SAVED, LAST_SAVED],
];

/// Whether image resource `id` is one of [`PATH_RESOURCES`].
fn is_path_resource(id: u16) -> bool {
    PATH_RESOURCES
        .iter()
        .any(|&[first, last]| (first..=last).contains(&id))
}

/// Whether the 8BIM `run` holds a path resource.
pub fn holds_paths(run: Option<&[u8]>) -> bool {
    run.and_then(|run| resource_entries(run).ok())
        .is_some_and(|entries| entries.iter().any(|(id, _, _)| is_path_resource(*id)))
}

/// `run` without its path resources: `None` when nothing else is left, and
/// the run itself when it holds none or the walk cannot read it.
pub fn without_paths(run: Option<Arc<[u8]>>) -> Option<Arc<[u8]>> {
    let run = run?;
    if !holds_paths(Some(&run[..])) {
        return Some(run);
    }
    match filtered_run(&run, |id| !is_path_resource(id)) {
        Some(rest) if rest.is_empty() => None,
        Some(rest) => Some(Arc::from(rest)),
        None => Some(run),
    }
}

/// The paths of the flat TIFF `bytes`, whose 8BIM run is `run`, on its
/// stored `canvas`, and the sentences about them (module doc): nothing but
/// one sentence for a file stored rotated that holds a path resource.
pub fn file_paths(
    bytes: &[u8],
    run: Option<&[u8]>,
    canvas: (u32, u32),
) -> (Vec<PathEntry>, Vec<String>) {
    let Some(run) = run else {
        return (Vec::new(), Vec::new());
    };
    let (entries, losses) = run_paths(run, canvas);
    if entries.is_empty() && losses.is_empty() {
        return (entries, losses);
    }
    let orientation =
        crate::metadata_tiff_oracle::orientation_of_file(bytes).map_or(1, |o| o.to_exif());
    if orientation != 1 {
        return (
            Vec::new(),
            vec![format!(
                "Paths in this TIFF are not read or kept: it is stored rotated (Orientation {orientation})."
            )],
        );
    }
    (entries, losses)
}

/// The flat import report's lines about the paths of the TIFF `bytes`
/// whose 8BIM run is `run` (module doc): what every flat TIFF open finds.
/// Never decodes pixels.
pub fn report_lines(bytes: &[u8], run: Option<&[u8]>) -> Vec<String> {
    let mut read = bytes_reader(bytes);
    let Some(directory) = Directory::first(&mut read) else {
        return Vec::new();
    };
    let (Some(width), Some(height)) = (directory.scalar(256), directory.scalar(257)) else {
        return Vec::new();
    };
    file_paths(bytes, run, (width, height)).1
}

/// The flat import report's line about a JPEG whose EXIF orientation is
/// `orientation` and whose 8BIM run is `run` (module doc, MOVE): the
/// sentence of an open that turns the raster and drops the run's path
/// resources, `None` when it keeps them. Never decodes pixels.
pub fn jpeg_report_line(run: Option<&[u8]>, orientation: u8) -> Option<String> {
    (orientation != 1 && holds_paths(run)).then(|| {
        format!(
            "Paths in this JPEG are not kept: it is stored rotated (Orientation {orientation})."
        )
    })
}

/// The 8BIM blocks a flat TIFF writes for `entries` on a `canvas`
/// (`psd_paths::resources`, each block as a PSD writes it).
pub fn run_of(blocks: &[ResourceBlock]) -> Vec<u8> {
    blocks
        .iter()
        .flat_map(|block| resource_named(block.id, &block.name, &block.body))
        .collect()
}

/// `side` writing `paths` (this save's own path resources) after the
/// inherited run; when there are any, the path resources that run still
/// holds are dropped (module doc, WRITE).
pub fn attach(side: &mut EncodeSidecar<'_>, paths: Vec<u8>) {
    if !paths.is_empty() {
        side.iptc = side
            .iptc
            .take()
            .and_then(|run| filtered_run(&run, |id| !is_path_resource(id)))
            .filter(|run| !run.is_empty());
    }
    side.paths = paths;
}
