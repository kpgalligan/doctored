//! A Duotone document's files (#1 Duotone phase 1b,
//! `designs/duotone-mode.md`): the PSD/PSB carry and the user's own
//! Duotone Options (`.ado`) file. The adapter over `duotone_ado`'s codec.
//!
//! * **Read.** A colour-mode-8 PSD or PSB holds its description in the
//!   colour-mode data ([`container_inks`]: `duotone_ado::read_spec`), and the
//!   file block — that data and every `DUOTONE_RESOURCE_IDS` resource it
//!   holds, verbatim — rides on the inks (`DuotoneInks::carried`). The
//!   pixels are the Gray file's (`Container::duotone_gray`). A TIFF refuses:
//!   Duotone files are PSD or PSB (and EPS and DCS 2.0, which are not read).
//! * **Write.** The Gray writer builds the file unchanged and
//!   [`into_duotone_file`] post-processes it: header colour mode 8, the
//!   colour-mode data after the header (the carried block's when the inks
//!   are the ones it was read with, else `write_spec`'s), and the carried
//!   resources appended to the resource section, its length corrected. So
//!   inks unchanged since the read keep the colour-mode data and the duotone
//!   resources byte for byte; any ink change parses fresh inks with no block
//!   (`set_duotone`). The block lives in memory only: `.rz` keeps the inks,
//!   not the bytes.
//! * **`.ado`.** The same specification as a file of its own ([`read_ado`],
//!   [`write_ado`]); an unchanged read writes its own bytes back.
//!
//! The file's framing and the refusals are Blood's (`blood/duotone_files.blood`).

use crate::blood;
use crate::blood_host::refusable;
use crate::duotone_ado::{read_spec, write_spec, DuotoneFileBlock, DUOTONE_RESOURCE_IDS};
use crate::duotone_ink::DuotoneInks;
use crate::psd_container::Container;
use crate::psd_framing::LayeredContainer;

/// The description a Duotone container holds, carrying its file block
/// (module doc).
pub(crate) fn container_inks(container: &Container<'_>) -> Result<DuotoneInks, String> {
    let (tiff, color) = (container.kind == LayeredContainer::Tiff, container.color);
    refusable(|refusal| blood::duotone_container(tiff, color.into(), refusal))?;
    let inks = read_spec(container.color_mode_data)?;
    let mut resources = Vec::new();
    for id in DUOTONE_RESOURCE_IDS {
        if let Some(body) = container.resource(id)? {
            resources.push((id, body.to_vec()));
        }
    }
    Ok(inks.with_carried(DuotoneFileBlock {
        mode_data: container.color_mode_data.to_vec(),
        resources,
    }))
}

/// `gray_file` (a colour-mode-1 PSD or PSB the Gray writer built) as the
/// Duotone file of `inks` (module doc). One more copy of the file is built.
pub(crate) fn into_duotone_file(gray_file: Vec<u8>, inks: &DuotoneInks) -> Result<Vec<u8>, String> {
    let written;
    let (mode_data, carried) = match inks.carried() {
        Some(block) => (block.mode_data.as_slice(), block.resources.as_slice()),
        None => {
            written = write_spec(inks);
            (written.as_slice(), &[][..])
        }
    };
    laid(&gray_file, mode_data, carried)
}

/// The same of a description's bytes and the resources it was read with.
pub(crate) fn laid(
    gray_file: &[u8],
    mode_data: &[u8],
    carried: &[(u16, Vec<u8>)],
) -> Result<Vec<u8>, String> {
    let bodies: Vec<usize> = carried.iter().map(|(_, body)| body.len()).collect();
    let (mut total, mut appended, mut at) = (0, 0, 0);
    refusable(|refusal| {
        let mode_data = mode_data.len();
        blood::duotone_file_size(
            gray_file,
            mode_data,
            &bodies,
            &mut total,
            &mut appended,
            refusal,
        )
    })?;
    let mut out = vec![0; total];
    refusable(|refusal| {
        blood::duotone_file(gray_file, mode_data, appended, &mut out, &mut at, refusal)
    })?;
    for (id, body) in carried {
        blood::duotone_resource(*id, body, &mut out, &mut at);
    }
    Ok(out)
}

/// The description a Duotone Options file holds, carrying its bytes.
pub(crate) fn read_ado(path: &str) -> Result<DuotoneInks, String> {
    let length = std::fs::metadata(path)
        .map_err(|e| format!("failed to read {path}: {e}"))?
        .len();
    let named = path.as_bytes();
    refusable(|refusal| blood::ado_file_checked(named, length, refusal))?;
    let bytes = std::fs::read(path).map_err(|e| format!("failed to read {path}: {e}"))?;
    let inks = read_spec(&bytes).map_err(|e| format!("failed to read {path}: {e}"))?;
    Ok(inks.with_carried(DuotoneFileBlock {
        mode_data: bytes,
        resources: Vec::new(),
    }))
}

/// `inks` written to `path` as a Duotone Options file: the carried bytes
/// when the inks are the ones they were read with, else `write_spec`'s;
/// atomic through the shared temp-file rename.
pub(crate) fn write_ado(path: &str, inks: &DuotoneInks) -> Result<(), String> {
    let bytes = match inks.carried() {
        Some(block) => block.mode_data.clone(),
        None => write_spec(inks),
    };
    crate::dr_image::save_atomically(path, |tmp| {
        std::fs::write(tmp, &bytes).map_err(|e| format!("failed to write {path}: {e}"))
    })
}
