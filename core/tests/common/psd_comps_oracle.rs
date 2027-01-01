//! `core/src/psd_comps.rs` and `psd_comp_limits.rs` as they were before Blood took them (`blood/psd_comps.blood`,
//! `blood/psd_comp_limits.blood`), over the records a test read: the parity tests' oracle.

use doctored_core::blood::probe_psd::BlendMode;
use doctored_core::blood::probe_psd_records::{Blocks, Layered};
use doctored_core::doc_comps::{
    CompAppearance, CompCaptures, LayerComp, LayerCompEntry, MAX_COMP_COMMENT_LEN,
    MAX_COMP_NAME_LEN, MAX_LAYER_COMPS,
};
use doctored_core::style::{BlendIf, Knockout, LayerStyle};

use crate::psd_comp_records_replaced_oracle::{
    read_comps, settings_unreadable, write_comps, write_shmd, ChainState, FileComp, Setting,
};
use crate::psd_container_oracle::Container;
use crate::psd_descriptor_oracle::Item;
use crate::psd_layer_effects_oracle::StyleBody;

const CAPTURES_VISIBILITY: i32 = 1;
const CAPTURES_POSITION: i32 = 2;
const CAPTURES_APPEARANCE: i32 = 4;
const MAX_COMPS_JSON_LEN: u64 = 8 << 20;

/// What the walk of a file's records left of its comps.
#[derive(Default)]
pub struct Records<'a> {
    pub layer_comps: Vec<CompChain>,
    pub group_comps: Vec<CompChain>,
    pub layer_styles: Vec<StyleBody>,
    pub group_styles: Vec<StyleBody>,
    pub layer_shmd: Vec<Option<&'a [u8]>>,
    pub group_shmd: Vec<Option<&'a [u8]>>,
}

pub type CompChain = Option<Result<Vec<State>, String>>;

/// One kept comp: the file's, its imported name and comment, its flags.
type KeptComp = (FileComp, String, String, CompCaptures);

/// A record's chain state, its style read as JSON.
type State = ChainState<Result<Option<String>, String>>;

/// A writer's comp style as `Lefx` items through its effects codec and
/// colours, `None` for a style the codec refuses.
pub type CompStyles<'a> = &'a dyn Fn(&LayerStyle) -> Option<Vec<(Vec<u8>, Item)>>;

/// `doc_comps`' rules.
fn validated_name(name: &str) -> Result<String, ()> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_COMP_NAME_LEN {
        return Err(());
    }
    Ok(trimmed.to_string())
}

fn validated_comment(comment: &str) -> Result<String, ()> {
    if comment.len() > MAX_COMP_COMMENT_LEN {
        return Err(());
    }
    Ok(comment.to_string())
}

fn refuse_duplicate_name(comps: &[LayerComp], name: &str, _: Option<usize>) -> Result<(), ()> {
    if comps.iter().any(|c| c.name == name) {
        return Err(());
    }
    Ok(())
}

/// A style's Blend If, knockout and interior flag: what a record's own
/// blocks hold and a comp's setting does not (module doc).
pub type Keys = (Option<BlendIf>, Knockout, bool);

pub fn keys_of(style: Option<&LayerStyle>) -> Keys {
    style.map_or((None, Knockout::None, false), |style| {
        (
            style.blend_if.filter(|ranges| !ranges.is_identity()),
            style.knockout,
            style.blend_interior_as_group,
        )
    })
}

pub fn parsed(style: Option<&str>) -> Option<LayerStyle> {
    style.and_then(|json| LayerStyle::from_json(json).ok())
}

/// What one imported entry is weighed as: the `LCMP` payload's braces, its
/// `id`, `name` and `visible` keys with their values (40 bytes with an id of
/// six digits) and a layer name of 24 bytes.
pub const ENTRY_BYTES: u64 = 64;
/// What an entry's appearance adds beside its style: the `opacity`, `blend`
/// and `style` keys and the two numbers (under 50 bytes), with the same
/// again for a longer name.
pub const APPEARANCE_BYTES: u64 = 64;

/// Per compID, how many records' settings name it and the bytes of style
/// those settings record, as the `LCMP` payload holds a style (a JSON
/// string, so each quote and backslash is two bytes): what
/// `psd_comps::file_comps` weighs a comp by, from the records alone. A style that does not decode
/// is weighed as the record's own, which the entry then holds, and a record
/// whose own style carries a Blend If or knockout adds an allowance for the
/// copy each entry takes.
pub fn weights(records: &Records<'_>) -> std::collections::HashMap<i32, (u64, u64)> {
    let in_payload = |json: &str| {
        (json.len() + json.bytes().filter(|b| matches!(b, b'"' | b'\\')).count()) as u64
    };
    let mut out = std::collections::HashMap::new();
    let chains = records
        .layer_comps
        .iter()
        .zip(&records.layer_styles)
        .chain(records.group_comps.iter().zip(&records.group_styles));
    for (chain, own) in chains {
        let Some(Ok(chain)) = chain else { continue };
        let own = match own {
            StyleBody::Carried(carried) => Some(&carried.style),
            _ => None,
        };
        let keys = if keys_of(own) == keys_of(None) {
            0
        } else {
            1024
        };
        let mut own_bytes = None;
        for state in chain {
            let style = match &state.style {
                Ok(Some(json)) => in_payload(json),
                Ok(None) => 0,
                Err(_) => *own_bytes
                    .get_or_insert_with(|| own.map_or(0, |style| in_payload(&style.to_json()))),
            };
            for id in &state.comps {
                let weight: &mut (u64, u64) = out.entry(*id).or_default();
                weight.0 += 1;
                weight.1 += style + keys;
            }
        }
    }
    out
}

/// The file's comps after the model's rules, each with its imported name,
/// comment and capture flags, and the sentences the import report states for
/// the file.
fn file_comps(container: &Container<'_>, records: &Records<'_>) -> (Vec<KeptComp>, Vec<String>) {
    let mut losses = Vec::new();
    let body = match container.resource(1065) {
        Ok(Some(body)) => body,
        _ => return (Vec::new(), losses),
    };
    let comps = match read_comps(body) {
        Ok(comps) => comps,
        Err(reason) => {
            losses.push(format!("The file's layer comps (image resource 1065) could not be read: {reason}; none is imported."));
            return (Vec::new(), losses);
        }
    };
    let mut kept = Vec::new();
    let mut models: Vec<LayerComp> = Vec::new();
    let weights = weights(records);
    let cap = MAX_COMPS_JSON_LEN;
    let mut held = 0u64;
    for comp in comps.into_iter().filter(|c| c.id != 0) {
        let label = comp.name.trim().to_string();
        let mut captures = CompCaptures {
            visibility: comp.captured & CAPTURES_VISIBILITY != 0,
            position: comp.captured & CAPTURES_POSITION != 0,
            appearance: comp.captured & CAPTURES_APPEARANCE != 0,
        };
        if captures.is_empty() {
            losses.push(format!(
                "Layer comp “{label}” records nothing; it is not imported."
            ));
            continue;
        }
        if kept.len() >= MAX_LAYER_COMPS {
            losses.push(format!("Layer comp “{label}” is past Doctored's {MAX_LAYER_COMPS}-comp limit; it is not imported."));
            continue;
        }
        let name = match validated_name(&comp.name) {
            Ok(name) => name,
            Err(_) if label.is_empty() => {
                losses.push("A layer comp with no name is not imported.".into());
                continue;
            }
            Err(_) => {
                let mut end = MAX_COMP_NAME_LEN;
                while !label.is_char_boundary(end) {
                    end -= 1;
                }
                losses.push(format!("Layer comp “{label}” has a name longer than {} bytes; it is imported under its first {end} bytes.", MAX_COMP_NAME_LEN));
                label[..end].trim().to_string()
            }
        };
        if refuse_duplicate_name(&models, &name, None).is_err() {
            losses.push(format!("A second layer comp named “{name}” is not imported; comp names are unique in Doctored."));
            continue;
        }
        let comment = match validated_comment(&comp.comment) {
            Ok(comment) => comment,
            Err(_) => {
                let mut end = MAX_COMP_COMMENT_LEN;
                while !comp.comment.is_char_boundary(end) {
                    end -= 1;
                }
                losses.push(format!("Layer comp “{name}” has a comment longer than {} bytes; its first {end} bytes are imported.", MAX_COMP_COMMENT_LEN));
                comp.comment[..end].to_string()
            }
        };
        // The payload cap (module doc), last: a comp another rule drops
        // weighs nothing.
        let (entries, styles) = weights.get(&comp.id).copied().unwrap_or_default();
        let bare = 2 * (name.len() + comment.len()) as u64 + ENTRY_BYTES * (1 + entries);
        let appearance = styles + APPEARANCE_BYTES * entries;
        let whole = bare + if captures.appearance { appearance } else { 0 };
        let mib = cap >> 20;
        if held + whole <= cap {
            held += whole;
        } else if captures.appearance
            && (captures.visibility || captures.position)
            && held + bare <= cap
        {
            losses.push(format!("Layer comp “{name}” is imported without the appearance it records: with it, the file's layer comps are past the {mib} MiB a document's layer comps may hold."));
            captures.appearance = false;
            held += bare;
        } else {
            losses.push(format!("Layer comp “{name}” is not imported: the file's layer comps are past the {mib} MiB a document's layer comps may hold."));
            continue;
        }
        models.push(LayerComp {
            name: name.clone(),
            comment: comment.clone(),
            captures,
            entries: Vec::new(),
        });
        kept.push((comp, name, comment, captures));
    }
    (kept, losses)
}

/// Each compID's chain state of a decoded chain.
fn states_for(chain: &[State], id: i32) -> Option<&State> {
    chain.iter().find(|state| state.comps.contains(&id))
}

/// The import report's comp sentences for a layered file (module doc): the
/// comp-level ones, one per record whose settings do not decode, and per
/// comp the recorded moves, styles and settings the import does not keep.
/// Decodes no pixel.
pub fn report_losses(container: &Container<'_>, records: &Records<'_>) -> Vec<String> {
    let (kept, mut losses) = file_comps(container, records);
    if kept.is_empty() {
        return losses;
    }
    let bodies = records.layer_shmd.iter().chain(&records.group_shmd);
    let unreadable = bodies
        .flatten()
        .filter(|body| settings_unreadable(body))
        .count();
    if unreadable != 0 {
        losses.push(if unreadable == 1 {
            "1 layer record carries layer comp settings that could not be read; that layer is hidden by every imported comp.".to_string()
        } else {
            format!("{unreadable} layer records carry layer comp settings that could not be read; those layers are hidden by every imported comp.")
        });
    }
    for (comp, name, _, captures) in &kept {
        let (mut moved, mut styles, mut unread) = (0usize, 0usize, 0usize);
        for chain in records.layer_comps.iter() {
            let Some(Ok(chain)) = chain else { continue };
            let (Some(state), now) = (states_for(chain, comp.id), states_for(chain, 0)) else {
                continue;
            };
            let at_rest = now.map_or((0.0, 0.0), |s| s.offset);
            if captures.position && state.offset != at_rest {
                moved += 1;
            }
            if captures.appearance && state.style.is_err() {
                styles += 1;
            }
            unread += usize::from(state.unread);
        }
        for chain in records.group_comps.iter() {
            let Some(Ok(chain)) = chain else { continue };
            if let Some(state) = states_for(chain, comp.id) {
                if captures.appearance && state.style.is_err() {
                    styles += 1;
                }
                unread += usize::from(state.unread);
            }
        }
        if moved != 0 {
            losses.push(format!("Layer comp “{name}” records a position for {moved} layer{}; Doctored does not import the positions a PSD's layer comps record, so applying it leaves {} in place.", if moved == 1 { "" } else { "s" }, if moved == 1 { "it" } else { "them" }));
        }
        if styles != 0 {
            losses.push(format!("Layer comp “{name}” records a layer style that could not be read for {styles} layer{}; applying the comp keeps {} current style.", if styles == 1 { "" } else { "s" }, if styles == 1 { "that layer's" } else { "those layers'" }));
        }
        if unread != 0 {
            losses.push(format!("Layer comp “{name}” records settings beyond visibility, position, opacity, fill, mode and style for {unread} layer{}; they are not imported.", if unread == 1 { "" } else { "s" }));
        }
    }
    losses
}

/// The comps an import installs on a layer built of each record, top-down and then the folders, named `L` and its number, with the id after
/// that and no style of its own.
pub fn imported(container: &Container<'_>, records: &Records<'_>) -> Vec<LayerComp> {
    let (kept, _) = file_comps(container, records);
    let chains = || records.layer_comps.iter().chain(&records.group_comps);
    kept.into_iter()
        .map(|(comp, name, comment, captures)| LayerComp {
            name,
            comment,
            captures,
            entries: chains()
                .enumerate()
                .filter_map(|(k, chain)| {
                    let Some(Ok(chain)) = chain else {
                        return None;
                    };
                    let state = states_for(chain, comp.id)?;
                    Some(entry(k, state, captures))
                })
                .collect(),
        })
        .collect()
}

fn entry(k: usize, state: &State, captures: CompCaptures) -> LayerCompEntry {
    LayerCompEntry {
        layer_id: k as u64 + 1,
        layer_name: format!("L{k}"),
        visible: captures.visibility.then_some(state.visible),
        offset: None,
        appearance: captures.appearance.then(|| CompAppearance {
            opacity: (state.opacity / 100.0).clamp(0.0, 1.0) as f32,
            blend: state.blend.to_c() as u32,
            style: state.style.clone().unwrap_or(None),
        }),
    }
}

/// Resource 1065's body for the written comps, or nothing.
pub fn resource(comps: &[LayerComp]) -> Option<Vec<u8>> {
    let captured = |c: CompCaptures| {
        i32::from(c.visibility) * CAPTURES_VISIBILITY
            + i32::from(c.position) * CAPTURES_POSITION
            + i32::from(c.appearance) * CAPTURES_APPEARANCE
    };
    let list: Vec<FileComp> = comps
        .iter()
        .enumerate()
        .map(|(k, comp)| FileComp {
            name: comp.name.clone(),
            comment: comp.comment.clone(),
            id: k as i32 + 1,
            captured: captured(comp.captures),
        })
        .collect();
    (!comps.is_empty()).then(|| write_comps(&list))
}

/// A comp's recorded style as its fill percent and `Lefx` items through
/// `styles` (the writer's effects codec and colours): 100 % and no item for
/// no style, no item for a style the codec refuses, and both for any style
/// of a `rasterized` record, whose pixels hold it (module doc).
fn style_setting(
    style: Option<&str>,
    rasterized: bool,
    styles: CompStyles<'_>,
) -> (f64, Vec<(Vec<u8>, Item)>) {
    let Some(style) = parsed(style).filter(|_| !rasterized) else {
        return (100.0, Vec::new());
    };
    let fill = f64::from(style.fill_opacity) * 100.0;
    (fill, styles(&style).unwrap_or_default())
}

/// Adds the `lyid` and `shmd` blocks to every record of a layered file
/// (module doc). `owners[r]` is record `r`'s layer, `None` for a closing
/// divider; `styles` writes a style as `Lefx` items. A no-op when the
/// document has no comp.
pub fn stamp_records(
    records: &mut [Blocks],
    owners: &[Option<Layered>],
    comps: &[LayerComp],
    styles: CompStyles<'_>,
) {
    if comps.is_empty() {
        return;
    }
    for (r, (record, owner)) in records.iter_mut().zip(owners).enumerate() {
        let lyid = r as i32 + 1;
        record.insert(0, (*b"lyid", lyid.to_be_bytes().to_vec()));
        let Some(owner) = owner else {
            continue;
        };
        let (fill, effects) =
            style_setting(owner.style.as_deref(), owner.baked || owner.stamped, styles);
        // A stamp is Normal at 100 % whatever its layer is, in every setting.
        let current = if owner.stamped {
            (100.0, 100.0, BlendMode::Normal)
        } else {
            (f64::from(owner.opacity) * 100.0, fill, owner.blend)
        };
        let mut settings: Vec<Setting> = comps
            .iter()
            .enumerate()
            .filter_map(|(k, comp)| {
                let entry = comp.entries.iter().find(|e| e.layer_id == owner.id)?;
                let offset = entry
                    .offset
                    .filter(|_| owner.pixel)
                    .map_or((0.0, 0.0), |at| {
                        (
                            f64::from(at.0) - f64::from(owner.offset.0),
                            f64::from(at.1) - f64::from(owner.offset.1),
                        )
                    });
                let (blend, effects) = match &entry.appearance {
                    Some(_) if owner.stamped => (current, Some(Vec::new())),
                    Some(appearance) => {
                        let (fill, effects) = style_setting(
                            appearance.style.as_deref(),
                            owner.baked || owner.stamped,
                            styles,
                        );
                        let mode =
                            BlendMode::from_c(appearance.blend as i32).unwrap_or(BlendMode::Normal);
                        (
                            (f64::from(appearance.opacity) * 100.0, fill, mode),
                            Some(effects),
                        )
                    }
                    None => (current, None),
                };
                Some(Setting {
                    comps: vec![k as i32 + 1],
                    enabled: entry.visible.unwrap_or(owner.visible),
                    offset: Some(offset),
                    blend: Some(blend),
                    effects,
                })
            })
            .collect();
        settings.push(Setting {
            comps: vec![0],
            enabled: owner.visible,
            offset: Some((0.0, 0.0)),
            blend: Some(current),
            effects: Some(effects),
        });
        record.push((*b"shmd", write_shmd(lyid, (0.0, 0.0), settings)));
    }
}
