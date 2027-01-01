//! A PSD's layers and groups, for `core/tests/blood_psd_layers.rs`: the reader through its own adapter under plain types, and what the
//! import hands it of a whole file.

use crate::psd_container::Container;
use crate::psd_group_records::GroupRecords;
use crate::psd_layer_records::Psd;

/// A file's depth and colour mode, its layers and its groups by id.
#[derive(Debug, PartialEq)]
pub struct Read {
    pub depth: String,
    pub color_mode: String,
    pub layers: Vec<Layer>,
    pub groups: Vec<Group>,
}

/// A layer's name, opacity, two flags, blend number and group.
pub type Layer = (String, u8, [bool; 2], i32, Option<u32>);

/// A group's id, name, group and the place of its layers.
pub type Group = (u32, String, Option<u32>, usize, usize);

pub fn psd_layers(bytes: &[u8]) -> Result<Read, String> {
    let psd = Psd::from_bytes(bytes)?;
    let layer = |l: &crate::psd_layer_records::PsdLayer| {
        let flags = [l.visible(), l.is_clipping_mask()];
        let (name, blend) = (l.name().to_string(), l.blend_mode());
        (name, l.opacity(), flags, blend, l.parent_id())
    };
    let mut groups: Vec<Group> = psd
        .groups()
        .iter()
        .map(|(&id, g)| {
            let held = g.contained_layers();
            (
                id,
                g.name().to_string(),
                g.parent_id(),
                held.start,
                held.end,
            )
        })
        .collect();
    groups.sort_unstable();
    Ok(Read {
        depth: format!("{:?}", psd.depth()),
        color_mode: format!("{:?}", psd.color_mode()),
        layers: psd.layers().iter().map(layer).collect(),
        groups,
    })
}

/// The view `psd_import::parse` hands the reader of a PSD's, PSB's or big-endian layered TIFF's records, or why it makes none.
pub fn psd_view(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let read = Container::read(bytes)?;
    let container = read.duotone_gray().unwrap_or(read);
    let records = GroupRecords::read(
        container.layer_info()?,
        container.sample_bytes(),
        crate::psd_paths::MaskRoom::of(&container),
        container.kind.large(),
        container.color,
        None,
        None,
        None,
        &crate::psd_patterns::PatternTable::default(),
        None,
        None,
    )?;
    Ok(records.metadata_psd())
}
