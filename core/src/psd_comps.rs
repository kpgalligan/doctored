//! The PSD side of LAYER COMPS (`doc_comps`) in every mode the PSD codecs
//! carry layers in (the typed ones through `psd_typed_exchange`): what a
//! layered import installs from image resource 1065 and each record's `cmls`
//! settings, and what the writers write back. The bytes, and the CHAIN that
//! reads a record's settings, are `psd_comp_records`'.
//!
//! **Import.** A layer's settings ride in its OWN record, so an entry binds
//! to the layer built from that record (a raster, or a group's opening
//! folder record); no index or `lyid` lookup is involved. Each comp of 1065
//! becomes a Doctored comp with the capture flags `capturedInfo` names, its
//! name and its comment, and one entry per kept record whose settings name
//! its compID: the chain's visibility and its appearance, the chain's
//! opacity, mode and style (`Lefx` and fill, through the record's own style
//! codec). A record no setting of the comp names gets no entry, so applying
//! the comp hides it, which is `doc_comps`' unrecorded rule.
//!
//! **Position is not imported**: a comp that records position keeps its
//! flag and no entry an offset, so applying it moves no layer, and a comp
//! whose records move between comps says so in one sentence. The recorded
//! takes of the `authored_exchange` family measured no pixel layer moving
//! when a comp was applied, in a session or after reopening, by either
//! apply, although the `FXRefPoint`s record every move; the same file
//! written by Doctored moved one layer once, on the first apply. No rule
//! read those readings, so the import keeps the state applying measured on
//! every authored file. A recorded style that does not decode keeps the
//! layer's current style, and a setting the chain does not read is a
//! sentence. A PSD comp holds no Blend If, knockout or Blend Interior
//! Effects as Group (they are the record's own blocks), so an imported
//! comp's style takes those three from its layer and applying it changes
//! none of them. The model's caps (`MAX_LAYER_COMPS`, the name and comment
//! lengths, unique names, the `LCMP` payload) narrow with a loss, never
//! refuse. compID 0, the last document state, is no comp.
//!
//! **The payload cap.** A PSD holds a pattern once and names it from every
//! comp, while the model's entry holds its whole style, so an ordinary file
//! can pass the `LCMP` payload's 8 MiB. The import weighs each comp from the
//! records alone (`psd_comp_limits::weights`: its recorded styles, and
//! `ENTRY_BYTES` an entry, `APPEARANCE_BYTES` more for one with an
//! appearance) and keeps comps in file order while the total fits: a comp
//! that does not fit is imported without its appearance when the rest of it
//! fits, else not at all, each with its sentence. The weight stands in for
//! the payload, which only the built document gives, so [`imported`] still
//! drops trailing comps should the payload itself not fit (layer names past
//! the entry allowance); that last step has no sentence (#13).
//!
//! **Export.** Every comp is written: resource 1065 with compIDs 1, 2, … in
//! list order, `capturedInfo` from the comp's flags and its comment, and on
//! every record a `lyid` (its 1-based file position) and a `shmd` whose
//! `cmls` names that `LyrI`, with one setting per comp that has a bound
//! entry for the layer and a trailing compID-0 setting with the layer's
//! current state. Every setting writes every key (`psd_comp_records`), but
//! `Lefx` on the setting of a comp that records no appearance: the
//! visibility, a pixel layer's recorded offset from its current one (zero
//! when the comp records none), the opacity, fill and mode, and the style
//! through the record's own effects codec and colours (`styles`). What a
//! setting cannot hold is written as the nearest thing and counted for the
//! preflight's sentences (`psd_comp_limits::narrowed`): a style the effects
//! codec cannot write (`psd_layer_effects::bake_reason`) is written as no
//! style; every setting of a record whose style the writer rasterizes into
//! its pixels (`Owner::baked`) is written with no style and 100 % fill, as
//! the record is, and every setting of an adjustment layer's stamp
//! (`Owner::stamped`) with the stamp's own Normal and 100 % besides; and a
//! comp whose recorded Blend If, knockout or interior flag differs from its
//! layer's is written without them, since the file holds only the record's
//! own. The patterns the written comp styles name join the file's pattern
//! table (`psd_comp_limits::recorded_styles`). A document with no comp
//! writes neither block, so its file is the prior writer's.
//!
//! What is kept of a file's comps, the counts and the sentences of its report, and a record's settings are `blood/psd_comps.blood`'s.
//! The document's comps, layers and styles are here.

use std::cell::RefCell;

use crate::blend::BlendMode;
use crate::blood;
use crate::blood_host::{refusable, Hosted, Lists, TakeLists, Values};
use crate::doc_comps::{CompAppearance, CompCaptures, LayerComp, LayerCompEntry};
use crate::psd_comp_limits::{keys_of, parsed, style_bytes, weights, with_layer_keys, Keys};
use crate::psd_comp_records::{settings_unreadable, ChainState, StateRecord, States};
use crate::psd_container::Container;
use crate::psd_descriptor::{Hear, Told};
use crate::psd_export_encode::{Record, ResourceBlock};
use crate::psd_group_records::{CompChain, GroupRecords};

/// The record a built layer came from, in the order the importer built them.
#[derive(Clone, Copy, Debug)]
pub(crate) enum CompSource {
    /// Raster record `index` of `GroupRecords::layers`.
    Layer(usize),
    /// Folder `id` (1-based, `GroupRecords::groups[id - 1]`).
    Group(u32),
}

/// What the comps import reads of the layer built from a record.
pub(crate) struct BuiltLayer {
    pub id: u64,
    pub name: String,
    /// The layer's style JSON as a comp records it (`doc_comps`).
    pub style: Option<String>,
}

/// One record's state as the writer reads it: the layer's id, visibility,
/// offset, whether it is a pixel layer, opacity, mode and style JSON.
pub(crate) struct Owner {
    pub id: u64,
    pub visible: bool,
    pub offset: (i32, i32),
    pub pixel: bool,
    pub opacity: f32,
    pub blend: BlendMode,
    pub style: Option<String>,
    /// The writer rasterizes the record's style into its pixels (its bake
    /// decision), so the record writes no effects, fill or ranges.
    pub baked: bool,
    /// The record is the layer's STAMP: an adjustment layer with no PSD
    /// record (or with a style that is rasterized), written as a Normal
    /// pixel layer at 100 % that holds the picture, the layer's own opacity,
    /// mode and style included.
    pub stamped: bool,
}

impl Owner {
    /// The record's pixels hold the layer's style, so no setting writes one.
    pub(crate) fn rasterized(&self) -> bool {
        self.baked || self.stamped
    }
}

/// One kept comp: its compID, its imported name and comment, and its flags.
struct KeptComp {
    id: i32,
    name: String,
    comment: String,
    captures: CompCaptures,
}

/// A record's chain, each state's style read as JSON (`psd_group_records`).
pub(crate) type CompStates = States<Result<Option<String>, String>>;

impl CompStates {
    pub(crate) fn of(chain: Vec<ChainState<Result<Option<String>, String>>>) -> Self {
        let mut out = Self {
            records: Vec::with_capacity(chain.len()),
            ids: Vec::with_capacity(chain.iter().map(|state| state.comps.len()).sum()),
            styles: Vec::with_capacity(chain.len()),
        };
        for state in chain {
            out.records.push(StateRecord {
                offset: [state.offset.0, state.offset.1],
                opacity: state.opacity,
                fill: state.fill,
                first: out.ids.len(),
                count: state.comps.len(),
                style_bytes: match &state.style {
                    Ok(Some(json)) => style_bytes(json),
                    _ => 0,
                },
                applied: state.applied,
                blend: state.blend.to_c() as u32,
                visible: state.visible.into(),
                unread: state.unread.into(),
                style: match &state.style {
                    Ok(None) => 0,
                    Ok(Some(_)) => 1,
                    Err(_) => 2,
                },
                unused: 0,
            });
            out.ids.extend(state.comps);
            out.styles.push(state.style);
        }
        out
    }

    /// The place of the state that applies to comp `id`.
    fn state_for(&self, id: i32) -> Option<usize> {
        let (mut place, mut found) = (0, false);
        blood::comps_state(&self.records, &self.ids, id, &mut place, &mut found);
        found.then_some(place)
    }
}

/// How many layers record for a kept comp what the import does not keep, as Blood counts them (`psd_comps.Tally`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Tally {
    moved: u64,
    styles: u64,
    unread: u64,
    id: i32,
    captured: i32,
}

/// A writer's comp style through its effects codec and
/// colours, its effects as Blood's writers hear them, `None` for a style that cannot be told (`stamp_records`).
pub(crate) type CompStyles<'a> = &'a dyn Fn(&crate::style::LayerStyle) -> Option<Told>;

/// A comp's flags as `capturedInfo` has them: 1 visibility, 2 position, 4 appearance.
fn captured(captures: CompCaptures) -> i32 {
    i32::from(captures.visibility)
        | i32::from(captures.position) << 1
        | i32::from(captures.appearance) << 2
}

/// The file's comps after the model's rules, each with its imported name,
/// comment and capture flags, and the sentences the import report states for
/// the file.
fn file_comps(
    container: &Container<'_>,
    records: &GroupRecords<'_>,
) -> (Vec<KeptComp>, Vec<String>) {
    let mut losses = Vec::new();
    let Ok(Some(body)) = container.resource(1065) else {
        return (Vec::new(), losses);
    };
    // Blood asks for the weight of each compID once it has read the list of them.
    let weighed = RefCell::new(Vec::new());
    let ask = |given: Lists| *weighed.borrow_mut() = weights(&given.counts, records);
    let answer = |from: usize, out: &mut [f64]| {
        out.copy_from_slice(&weighed.borrow()[from..from + out.len()]);
    };
    let hosts = (
        Hosted::<TakeLists>::new(&ask),
        Hosted::<Values>::new(&answer),
    );
    let mut told = Lists::default();
    let read = refusable(|refusal| {
        Lists::each_text(&mut losses, |losses| {
            // Taking lists refuses nothing.
            let (answer, lists) = Lists::taken(|context| {
                let (asked, weighed) = (hosts.0.context(), hosts.1.context());
                blood::comps_file(body, asked, weighed, context, losses, refusal)
            })
            .unwrap_or_default();
            told = lists;
            answer
        })
    });
    // Weighing refuses nothing either, but it may panic.
    let _ = (hosts.0.failed(), hosts.1.failed());
    if let Err(reason) = read {
        Lists::each_text(&mut losses, |losses| {
            blood::comps_unread(reason.as_bytes(), losses)
        });
        return (Vec::new(), losses);
    }
    let mut hear = Hear::new(&told);
    let mut kept = Vec::new();
    while !hear.is_done() {
        let (id, captured) = (hear.long(), hear.long());
        kept.push(KeptComp {
            id,
            name: hear.text(),
            comment: hear.text(),
            captures: CompCaptures {
                visibility: captured & 1 != 0,
                position: captured & 2 != 0,
                appearance: captured & 4 != 0,
            },
        });
    }
    (kept, losses)
}

fn source_chain<'r>(records: &'r GroupRecords<'_>, source: CompSource) -> &'r CompChain {
    static NONE: CompChain = None;
    match source {
        CompSource::Layer(index) => records.layer_comps.get(index).unwrap_or(&NONE),
        CompSource::Group(id) => records
            .group_comps
            .get((id as usize).wrapping_sub(1))
            .unwrap_or(&NONE),
    }
}

/// The import report's comp sentences for a layered file (module doc): the
/// comp-level ones, one per record whose settings do not decode, and per
/// comp the recorded moves, styles and settings the import does not keep.
/// Decodes no pixel.
pub(crate) fn report_losses(container: &Container<'_>, records: &GroupRecords<'_>) -> Vec<String> {
    let (kept, mut losses) = file_comps(container, records);
    if kept.is_empty() {
        return losses;
    }
    let bodies = records
        .layer_shmd
        .iter()
        .chain(records.groups.iter().map(|g| &g.shmd));
    let unreadable = bodies
        .flatten()
        .filter(|body| settings_unreadable(body))
        .count();
    Lists::each_text(&mut losses, |losses| {
        blood::comps_unreadable(unreadable, losses)
    });
    let mut tallies: Vec<Tally> = kept
        .iter()
        .map(|comp| Tally {
            id: comp.id,
            captured: captured(comp.captures),
            ..Tally::default()
        })
        .collect();
    for (chains, group) in [(&records.layer_comps, false), (&records.group_comps, true)] {
        for chain in chains.iter().flatten().flatten() {
            blood::comps_tally(&chain.records, &chain.ids, group, &mut tallies);
        }
    }
    for (comp, tally) in kept.iter().zip(&tallies) {
        let (name, tally) = (comp.name.as_bytes(), std::slice::from_ref(tally));
        Lists::each_text(&mut losses, |losses| {
            blood::comps_tally_losses(name, tally, losses)
        });
    }
    losses
}

/// The comps a layered import installs. `sources[k]` is the record the
/// k-th built layer came from, and `layer(k)` that layer.
pub(crate) fn imported(
    container: &Container<'_>,
    records: &GroupRecords<'_>,
    sources: &[CompSource],
    layer: impl Fn(usize) -> Option<BuiltLayer>,
) -> Vec<LayerComp> {
    let (kept, _) = file_comps(container, records);
    if kept.is_empty() {
        return Vec::new();
    }
    // Each built layer with its own Blend If, knockout and interior flag,
    // read once: every entry of the layer takes them (module doc).
    let built: Vec<Option<(BuiltLayer, CompSource, Keys)>> = sources
        .iter()
        .enumerate()
        .map(|(k, &source)| {
            layer(k).map(|l| {
                let keys = keys_of(parsed(l.style.as_deref()).as_ref());
                (l, source, keys)
            })
        })
        .collect();
    let mut comps: Vec<LayerComp> = kept
        .into_iter()
        .map(|comp| LayerComp {
            name: comp.name,
            comment: comp.comment,
            captures: comp.captures,
            entries: built
                .iter()
                .flatten()
                .filter_map(|(layer, source, keys)| {
                    let Some(Ok(chain)) = source_chain(records, *source) else {
                        return None;
                    };
                    let state = chain.state_for(comp.id)?;
                    Some(entry(layer, keys, chain, state, comp.captures))
                })
                .collect(),
        })
        .collect();
    // The `LCMP` payload's cap itself, after `file_comps`' weighing (module
    // doc): only layer names past the entry allowance can reach it.
    while crate::comps_native::payload(&comps, |_| None).map_or(true, |p| {
        p.len() as u64 > crate::comps_native::MAX_COMPS_JSON_LEN
    }) && comps.pop().is_some()
    {}
    comps
}

/// One layer's entry in an imported comp (module doc).
fn entry(
    layer: &BuiltLayer,
    keys: &Keys,
    chain: &CompStates,
    state: usize,
    captures: CompCaptures,
) -> LayerCompEntry {
    let (record, style) = (&chain.records[state], &chain.styles[state]);
    LayerCompEntry {
        layer_id: layer.id,
        layer_name: layer.name.clone(),
        visible: captures.visibility.then_some(record.visible != 0),
        // Position is not imported (module doc).
        offset: None,
        appearance: captures.appearance.then(|| CompAppearance {
            opacity: record.applied,
            blend: record.blend,
            style: match style {
                Ok(style) => with_layer_keys(style.as_deref(), keys),
                Err(_) => layer.style.clone(),
            },
        }),
    }
}

/// Resource 1065 for the written comps, or nothing.
pub(crate) fn resource(comps: &[LayerComp]) -> Vec<ResourceBlock> {
    if comps.is_empty() {
        return Vec::new();
    }
    let mut told = Told::default();
    told.words.push(comps.len() as u64);
    for comp in comps {
        told.piece(comp.name.as_bytes());
        told.piece(comp.comment.as_bytes());
        told.long(captured(comp.captures));
    }
    vec![ResourceBlock {
        id: 1065,
        name: String::new(),
        body: Lists::bytes(|context| blood::comps_resource(&told.bytes, &told.words, context)),
    }]
}

/// The typed record walk's owners (`psd_export16::records`' FILE order: a
/// group's closer, its children, then its folder record), as
/// [`stamp_records`] reads them. `written` is the writer's decision for a
/// layer as `(Owner::baked, Owner::stamped)`; `styled` is whether the
/// document has a comp to write, so a style is read at all.
pub(crate) fn typed_owners(
    layers: &[crate::precision_document::PrecisionDocumentLayer],
    written: &dyn Fn(&crate::precision_document::PrecisionDocumentLayer) -> (bool, bool),
    styled: bool,
    out: &mut Vec<Option<Owner>>,
) {
    for layer in layers {
        if let Some(children) = layer.children() {
            out.push(None);
            typed_owners(children, written, styled, out);
        }
        let (baked, stamped) = written(layer);
        out.push(Some(Owner {
            id: layer.id,
            visible: layer.visible(),
            offset: layer.offset(),
            pixel: layer.is_pixel_leaf(),
            opacity: layer.opacity(),
            blend: layer.blend_mode(),
            style: styled.then(|| layer.reported_style()).flatten(),
            baked,
            stamped,
        }));
    }
}

/// Tells a comp's recorded style through
/// `styles` (the writer's effects codec and colours): none for
/// no style and for any style
/// of a `rasterized` record, whose pixels hold it (module doc). One the codec refuses is written as none.
fn tell_style(told: &mut Told, style: Option<&str>, rasterized: bool, styles: CompStyles<'_>) {
    let style = parsed(style).filter(|_| !rasterized);
    told.flag(style.is_some());
    if let Some(style) = style {
        told.number(f64::from(style.fill_opacity));
        let effects = styles(&style);
        told.flag(effects.is_some());
        if let Some(effects) = effects {
            told.append(effects);
        }
    }
}

fn tell_point(told: &mut Told, (x, y): (i32, i32)) {
    told.long(x);
    told.long(y);
}

/// Adds the `lyid` and `shmd` blocks to every record of a layered file
/// (module doc). `owners[r]` is record `r`'s layer, `None` for a closing
/// divider; `styles` tells a style. A no-op when the
/// document has no comp.
pub(crate) fn stamp_records(
    records: &mut [Record],
    owners: &[Option<Owner>],
    comps: &[LayerComp],
    styles: CompStyles<'_>,
) {
    if comps.is_empty() {
        return;
    }
    for (r, (record, owner)) in records.iter_mut().zip(owners).enumerate() {
        let lyid = r as i32 + 1;
        record
            .blocks
            .insert(0, (*b"lyid", lyid.to_be_bytes().to_vec()));
        let Some(owner) = owner else {
            continue;
        };
        // `psd_comps.stamped` hears it in this order.
        let mut told = Told::default();
        told.long(lyid);
        told.flag(owner.visible);
        told.flag(owner.pixel);
        told.flag(owner.stamped);
        tell_point(&mut told, owner.offset);
        told.number(f64::from(owner.opacity));
        told.long(owner.blend.to_c());
        tell_style(
            &mut told,
            owner.style.as_deref(),
            owner.rasterized(),
            styles,
        );
        let entries: Vec<(usize, &LayerCompEntry)> = comps
            .iter()
            .enumerate()
            .filter_map(|(k, comp)| {
                let entry = comp.entries.iter().find(|e| e.layer_id == owner.id)?;
                Some((k, entry))
            })
            .collect();
        told.words.push(entries.len() as u64);
        for (k, entry) in entries {
            told.long(k as i32 + 1);
            told.words.push(entry.visible.map_or(2, u64::from));
            told.flag(entry.offset.is_some());
            if let Some(at) = entry.offset {
                tell_point(&mut told, at);
            }
            told.flag(entry.appearance.is_some());
            if let Some(appearance) = &entry.appearance {
                told.number(f64::from(appearance.opacity));
                told.long(appearance.blend as i32);
                let style = appearance.style.as_deref();
                tell_style(&mut told, style, owner.rasterized(), styles);
            }
        }
        let shmd = Lists::bytes(|context| blood::comps_stamp(&told.bytes, &told.words, context));
        record.blocks.push((*b"shmd", shmd));
    }
}

/// [`stamp_records`]' `styles` for a writer: `style` as
/// `psd_layer_effects::told_effects` tells it under the document's `light` and the
/// writer's `colours`.
pub(crate) fn effect_style_items(
    style: &crate::style::LayerStyle,
    light: crate::style::GlobalLight,
    colours: crate::psd_layer_effects::FxColours<'_>,
) -> Option<Told> {
    Some(crate::psd_layer_effects::told_effects(
        style, light, colours,
    ))
}
