//! `core/src/duotone_files.rs`' framing as it was before `blood/duotone_files.blood`.

/// What of the file's inks `into_duotone_file` asked.
pub struct Block {
    pub mode_data: Vec<u8>,
    pub resources: Vec<(u16, Vec<u8>)>,
}

/// The largest `.ado` file read: the specification is 524 bytes.
pub const ADO_MAX_BYTES: u64 = 65_536;

pub fn u32_at(bytes: &[u8], at: usize) -> Result<usize, String> {
    let b = bytes
        .get(at..at + 4)
        .ok_or("the Grayscale file is truncated")?;
    Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize)
}

/// One image resource as the PSD resource section frames it: `8BIM`, the
/// id, an empty even-padded name, the length, the body, an even pad.
pub fn resource_block(id: u16, body: &[u8]) -> Result<Vec<u8>, String> {
    let length = u32::try_from(body.len()).map_err(|_| "a duotone resource is too large")?;
    let mut out = Vec::with_capacity(12 + body.len() + 1);
    out.extend_from_slice(b"8BIM");
    out.extend_from_slice(&id.to_be_bytes());
    out.extend_from_slice(&[0, 0]);
    out.extend_from_slice(&length.to_be_bytes());
    out.extend_from_slice(body);
    if body.len() % 2 == 1 {
        out.push(0);
    }
    Ok(out)
}

/// `gray_file` (a colour-mode-1 PSD or PSB the Gray writer built) as the
/// Duotone file of `inks` (module doc). One more copy of the file is built.
pub fn into_duotone_file(gray_file: &[u8], block: &Block) -> Result<Vec<u8>, String> {
    if gray_file.get(..4) != Some(b"8BPS") || gray_file.len() < 30 {
        return Err("the Grayscale file to make Duotone is not a PSD".into());
    }
    let mode_length = u32_at(gray_file, 26)?;
    let resources_at = 30usize
        .checked_add(mode_length)
        .ok_or("the Grayscale file's colour-mode data overflows")?;
    let resources_length = u32_at(gray_file, resources_at)?;
    let rest_at = resources_at
        .checked_add(4)
        .and_then(|v| v.checked_add(resources_length))
        .filter(|&end| end <= gray_file.len())
        .ok_or("the Grayscale file's image resources are truncated")?;
    let (mode_data, carried) = (&block.mode_data, &block.resources);
    let mut appended = Vec::new();
    for (id, body) in carried {
        appended.extend_from_slice(&resource_block(*id, body)?);
    }
    let new_resources = resources_length
        .checked_add(appended.len())
        .and_then(|v| u32::try_from(v).ok())
        .ok_or("the Duotone file's image resources are too large")?;
    let mode_bytes =
        u32::try_from(mode_data.len()).map_err(|_| "the duotone specification is too large")?;
    let mut out = Vec::with_capacity(gray_file.len() + mode_data.len() + appended.len());
    out.extend_from_slice(&gray_file[..24]);
    out.extend_from_slice(&8u16.to_be_bytes());
    out.extend_from_slice(&mode_bytes.to_be_bytes());
    out.extend_from_slice(mode_data);
    out.extend_from_slice(&new_resources.to_be_bytes());
    out.extend_from_slice(&gray_file[resources_at + 4..rest_at]);
    out.extend_from_slice(&appended);
    out.extend_from_slice(&gray_file[rest_at..]);
    Ok(out)
}

/// The refusal of a container, `name` being its colour mode's.
pub fn container_refusal(tiff: bool, color: u32, name: &str) -> Option<String> {
    if tiff {
        return Some(
            "a TIFF holds no duotone specification; a Duotone file is a PSD or PSB".into(),
        );
    }
    (color != 8).then(|| format!("a {name} file is not Duotone"))
}

/// The refusal of an `.ado` of `length` bytes.
pub fn ado_refusal(path: &str, length: u64) -> Option<String> {
    (length > ADO_MAX_BYTES).then(|| {
        format!("failed to read {path}: a Duotone Options file is 524 bytes, not {length}")
    })
}
