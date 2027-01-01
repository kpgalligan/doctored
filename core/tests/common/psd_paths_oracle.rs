//! `core/src/psd_paths.rs` as it was before Blood took it (`blood/psd_paths.blood`), but for the layers a mask goes on and the list's ids: the
//! parity tests' oracle.

use std::collections::HashSet;

use doctored_core::doc_path::{ClippingPath, PathEntry, PathKind, WORK_PATH_NAME};
use doctored_core::path_geometry::{FillRule, PathShape, SubpathOp};

use crate::psd_container_oracle::resource_entries;
use crate::psd_path_records_oracle::{
    decode, decode_clipping, decode_vmsk, encode, encode_vmsk, kept_clipping_tail, uniform_ops,
};

const MAX_PATHS: usize = 256;
const MAX_PATH_NAME_BYTES: usize = 255;
const MAX_CLIPPING_TAIL_BYTES: usize = 64;
const MAX_DOCUMENT_PATH_ANCHORS: usize = 65_536;

fn anchor_cap_sentence() -> String {
    format!("too many path anchors in the document (max {MAX_DOCUMENT_PATH_ANCHORS})")
}

/// The work path's resource.
pub const WORK_PATH_RESOURCE: u16 = 1025;
/// The first and last saved-path resources.
pub const FIRST_SAVED: u16 = 2000;
pub const LAST_SAVED: u16 = 2997;
/// The clipping path's resource: the name of the saved path it designates.
pub const CLIPPING_PATH_RESOURCE: u16 = 2999;

/// The paths of an 8BIM `run` (a PSD's resource section, a TIFF's tag
/// 34377) whose records are fractions of `canvas`, and the import report's
/// sentences about them (module doc): [`file_paths`]' body, and a flat
/// TIFF's (`tiff_paths`).
pub fn run_paths(run: &[u8], canvas: (u32, u32)) -> (Vec<PathEntry>, Vec<String>) {
    let mut losses = Vec::new();
    let Ok(resources) = resource_entries(run) else {
        return (Vec::new(), losses);
    };
    let clipping = resources
        .iter()
        .find(|(id, _, _)| *id == CLIPPING_PATH_RESOURCE)
        .map(|(_, _, body)| *body);
    let mut found: Vec<(u16, &[u8], &[u8])> = resources
        .into_iter()
        .filter(|(id, _, _)| *id == WORK_PATH_RESOURCE || (FIRST_SAVED..=LAST_SAVED).contains(id))
        .collect();
    // The work path first, then the saved paths in id order.
    found.sort_by_key(|(id, _, _)| (*id != WORK_PATH_RESOURCE, *id));
    let mut entries: Vec<PathEntry> = Vec::new();
    let mut names = HashSet::new();
    let mut anchors = 0usize;
    for (id, name, body) in found {
        let work = id == WORK_PATH_RESOURCE;
        let name = if work {
            WORK_PATH_NAME.to_string()
        } else {
            String::from_utf8_lossy(name).trim().to_string()
        };
        let label = if work {
            "The work path".to_string()
        } else {
            format!("Path “{name}”")
        };
        let decoded = match decode(body, canvas) {
            Ok(decoded) => decoded,
            Err(reason) => {
                losses.push(format!(
                    "{label} could not be read ({reason}); it is not imported."
                ));
                continue;
            }
        };
        if decoded.inverted {
            losses.push(format!("{label} starts from all pixels; Doctored keeps its outline, which fills the inside instead."));
        }
        if decoded.unheld {
            losses.push(format!("{label} names a subpath operation Doctored does not know; Doctored keeps its outline under one fill rule (nonzero)."));
        }
        // The shape first, so a path dropped for its shape claims no name.
        let shape = match decoded.shape.validated() {
            Ok(shape) => shape,
            Err(reason) => {
                losses.push(format!("{label} is not imported: {reason}."));
                continue;
            }
        };
        let refusal = if !work && name.is_empty() {
            Some("it has no name".to_string())
        } else if !work && name == WORK_PATH_NAME {
            Some(format!("its name is “{WORK_PATH_NAME}”, the work path's"))
        } else if !work && name.len() > MAX_PATH_NAME_BYTES {
            Some(format!(
                "its name is longer than {MAX_PATH_NAME_BYTES} bytes"
            ))
        } else if !work && !names.insert(name.clone()) {
            Some("another path has its name".to_string())
        } else if entries.len() >= MAX_PATHS {
            Some(format!("a document holds at most {MAX_PATHS} paths"))
        } else {
            None
        };
        if let Some(reason) = refusal {
            losses.push(format!("{label} is not imported: {reason}."));
            continue;
        }
        let held = anchors.saturating_add(shape.anchor_count());
        if held > MAX_DOCUMENT_PATH_ANCHORS {
            losses.push(format!(
                "{label} is not imported: {}.",
                anchor_cap_sentence()
            ));
            continue;
        }
        anchors = held;
        entries.push(PathEntry {
            id: 0,
            name,
            kind: if work {
                PathKind::Work
            } else {
                PathKind::Saved
            },
            shape,
            clipping: None,
        });
    }
    if let Some(body) = clipping {
        if let Some(loss) = mark_clipping(&mut entries, body) {
            losses.push(loss);
        }
    }
    (entries, losses)
}

/// Marks the saved path resource 2999's `body` names as the clipping path,
/// its tail kept (`doc_path::ClippingPath`); the report's sentence when it
/// cannot.
fn mark_clipping(entries: &mut [PathEntry], body: &[u8]) -> Option<String> {
    let Some((name, tail)) = decode_clipping(body) else {
        return Some(
            "The clipping path resource could not be read; no clipping path is set.".into(),
        );
    };
    // Decoded as a saved path's name is (above).
    let name = String::from_utf8_lossy(name).trim().to_string();
    if tail.len() > MAX_CLIPPING_TAIL_BYTES {
        return Some(format!("The clipping path “{name}” carries more than {MAX_CLIPPING_TAIL_BYTES} bytes after its name; no clipping path is set."));
    }
    let Some(entry) = entries
        .iter_mut()
        .find(|e| e.kind == PathKind::Saved && e.name == name)
    else {
        return Some(format!("The clipping path names “{name}”, which is not one of the file's imported paths; no clipping path is set."));
    };
    entry.clipping = Some(ClippingPath {
        tail: kept_clipping_tail(tail),
    });
    None
}

/// The export report's sentences for `entries`: each path [`resources`]
/// does not write, and the clipping path that goes with it, and each path
/// it writes as a fill rule in place of its operations (module doc). A name
/// always fits its Pascal string (module doc).
pub fn export_losses(entries: &[PathEntry], canvas: (u32, u32)) -> Vec<String> {
    let mut losses = Vec::new();
    for entry in entries {
        let label = match entry.kind {
            PathKind::Work => "The work path".to_string(),
            PathKind::Saved => format!("Path “{}”", entry.name),
        };
        let lost = if entry.shape.ops.is_some() && entry.shape.fill_rule == FillRule::EvenOdd {
            Some(format!("{label} holds per-subpath operations under the even-odd rule, which a PSD path cannot hold; it is not written."))
        } else if encode(&entry.shape, canvas, false).is_err() {
            Some(format!("{label} reaches past the range a PSD path can hold (128 times the canvas); it is not written."))
        } else {
            // Written: one operation on every subpath reopens as its rule.
            let rule = match uniform_ops(&entry.shape) {
                Some(SubpathOp::Unite) => Some(("unite", "nonzero")),
                Some(SubpathOp::Exclude) => Some(("exclude", "even-odd")),
                _ => None,
            };
            if let Some((op, rule)) = rule {
                losses.push(format!("{label} holds {op} on every subpath, which a PSD path holds as its {rule} fill rule; it is written, and reopens under that rule without its operations."));
            }
            None
        };
        if let Some(sentence) = lost {
            losses.push(sentence);
            if entry.clipping.is_some() {
                losses.push(format!(
                    "{label} is the clipping path; the file names no clipping path."
                ));
            }
        }
    }
    losses
}

/// Whether a `vmsk` holds `shape` so that Doctored reads the same mask back:
/// a shape without `ops`; or one with `ops` under the nonzero rule (the
/// only rule a PSD path's words hold them under, `psd_path_records`), not
/// one operation on every subpath (`uniform_ops`, which reads back as a
/// fill rule) and with every subpath of two or more anchors (the bake skips
/// a subpath of one, `psd_vector_mask_bake`, which the fold would not). THE
/// rule both directions call: [`vmsk_shape`] carries only such a mask and
/// [`vmsk_body`] writes only such a mask.
pub fn vmsk_holds(shape: &PathShape) -> bool {
    shape.ops.is_none()
        || (shape.fill_rule == FillRule::NonZero
            && uniform_ops(shape).is_none()
            && shape
                .subpaths
                .iter()
                .all(|subpath| subpath.anchors.len() >= 2))
}

/// A `vmsk` body's shape and flags when Doctored holds its path exactly as a
/// vector mask: it decodes, names only known operations
/// (`Decoded::unheld`), the model admits the shape, a `vmsk` holds it
/// ([`vmsk_holds`]), and the path does not start from all pixels (flag bit
/// 0, or an initial fill record of 1). `None` for every other body.
pub fn vmsk_shape(body: &[u8], canvas: (u32, u32)) -> Option<(PathShape, u32)> {
    let (decoded, flags) = decode_vmsk(body, canvas).ok()?;
    if flags & 1 != 0 || decoded.inverted || decoded.unheld {
        return None;
    }
    let shape = decoded.shape.validated().ok()?;
    vmsk_holds(&shape).then_some((shape, flags))
}

/// A layer's `vmsk` body for a live vector mask with no raster part, or
/// `None` when it cannot be written as one (module doc): a shape a `vmsk`
/// does not hold so that Doctored reads it back ([`vmsk_holds`]), or one
/// past the fixed-point range.
pub fn vmsk_body(
    shape: &PathShape,
    enabled: bool,
    linked: bool,
    canvas: (u32, u32),
) -> Option<Vec<u8>> {
    if !vmsk_holds(shape) {
        return None;
    }
    let flags = u32::from(!linked) << 1 | u32::from(!enabled) << 2;
    encode_vmsk(shape, canvas, flags).ok()
}
