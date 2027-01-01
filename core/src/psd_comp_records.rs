//! Photoshop's LAYER COMPS in a PSD, as bytes (KERNEL): image resource 1065
//! (the comp list) and each layer record's `shmd` block holding a `cmls`
//! item (that layer's settings per comp), both directions, over
//! `psd_descriptor`. `psd_comps` is the adapter that binds them to a
//! document's layers.
//!
//! Evidence: `tests/fixtures/psd_photoshop/layer_comps/source.psd` and the
//! `authored_exchange` family (comments, moves, opacity, fill, mode and styles in
//! RGB, Gray and Lab, and held-out documents), authored by Photoshop 26.10.0
//! (`provenance.json` beside each). The same take's CMYK files, at 8 and 16
//! bits, are in its receipts and not in the tree.
//!
//! * Resource 1065 is `u32 16` then a descriptor of class `CompList` whose
//!   `list` is a `VlLs` of `Comp` objects: `Nm  ` (TEXT), an optional
//!   `comment` (TEXT, a string id), `compID` (long) and `capturedInfo`
//!   (long: bit 0 visibility, bit 1 position, bit 2 appearance). Photoshop
//!   writes `list` and `Comp` as STRING ids of length 4, so the writer names
//!   them (`psd_descriptor::write_with_string_ids`) and reproduces the
//!   authored bytes.
//! * `shmd` is `u32 count` then count × (`8BIM`, key, copy byte, three pad
//!   bytes, `u32 length`, data). Its `cmls` item is `u32 16` then a `null`
//!   descriptor of `origFXRefPoint` (`Hrzn`/`Vrtc` doubles, equal to compID
//!   0's offset), `LyrI` (long, the record's `lyid`) and `layerSettings`: a
//!   `VlLs` of objects, one per comp plus compID 0 (the last document state)
//!   last, each a `compList` (`VlLs` of compIDs) and the keys it sets:
//!   `enab` (bool), `FXRefPoint` (`Hrzn`/`Vrtc` doubles: the layer's offset
//!   from a reference point the record's entries share), `blendOptions`
//!   (`Opct` and `fillOpacity` percent units, `Md  ` a `BlnM` enum) and
//!   `Lefx` (the whole layer-effects descriptor, the items `lfx2` frames);
//!   a shape layer's entry also holds `vectorMask` { `Ofst` }, its shape's
//!   position.
//!   Every other `shmd` item is left alone on read; the writer writes the
//!   one `cmls` item, its data zero-padded to a multiple of four as
//!   Photoshop's are.
//! * **The chain.** Photoshop writes an entry's key only when the value
//!   changed since the PREVIOUS entry of the list (deleting a comp rewrites
//!   the next one), and `enab` whenever the entry sets anything else, so an
//!   absent key means the previous entry's value, and the first entry starts
//!   from a shown layer at offset (0, 0), 100 % opacity and fill, Normal and
//!   no style ([`chain`]). Applying each comp of every file of the family in
//!   Photoshop gave exactly the visibility, opacity, fill, mode and drop
//!   shadow this chain reads; reading an absent key as the default instead
//!   missed (take 2 of `psd-exchange-13`). A style removed between captures
//!   is not recorded: the chain keeps the earlier style, and so did
//!   Photoshop.
//! * The writer writes every key on every entry ([`write_shmd`]) but `Lefx`
//!   on the entry of a comp that records no appearance (`psd_comps`), so the
//!   chain and any other reading of absent keys agree on the rest; an
//!   appearance comp with no style writes a `Lefx` whose `masterFXSwitch` is
//!   off.
//!
//! Never a refusal: a body that does not decode (a non-finite opacity or
//! fill among them) is an `Err` reason the caller states as one loss
//! sentence and imports no setting of that record from.
//!
//! Both directions are `blood/psd_comp_records.blood`'s. A chain's styles come back as descriptors, which the caller's codec decodes here.

use crate::blend::BlendMode;
use crate::blood;
use crate::blood_host::{refusable, Lists};
use crate::psd_descriptor::{listed, Descriptor, Hear, Item, Told};

/// `capturedInfo`'s bits.
pub(crate) const CAPTURES_VISIBILITY: i32 = 1;
pub(crate) const CAPTURES_POSITION: i32 = 2;
pub(crate) const CAPTURES_APPEARANCE: i32 = 4;

/// One comp of resource 1065.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileComp {
    pub name: String,
    pub comment: String,
    pub id: i32,
    pub captured: i32,
}

/// One entry of a record's `layerSettings` as the writer writes it: every
/// key the entry sets.
pub struct Setting {
    /// The compIDs it applies to.
    pub comps: Vec<i32>,
    pub enabled: bool,
    /// `FXRefPoint`.
    pub offset: Option<(f64, f64)>,
    /// `blendOptions`: opacity and fill in percent, and the mode.
    pub blend: Option<(f64, f64, BlendMode)>,
    /// `Lefx`'s items (`psd_layer_effects::effect_items`), or `Some(empty)`
    /// for no style (written with `masterFXSwitch` off).
    pub effects: Option<Vec<(Vec<u8>, Item)>>,
}

/// The state after one `layerSettings` entry ([`chain`]).
#[derive(Clone, Debug, PartialEq)]
pub struct ChainState<S> {
    pub comps: Vec<i32>,
    pub visible: bool,
    pub offset: (f64, f64),
    /// Percent.
    pub opacity: f64,
    /// Percent.
    pub fill: f64,
    pub blend: BlendMode,
    /// The caller's reading of the style the chain holds.
    pub style: S,
    /// The entry, or one before it, set a key the chain does not read.
    pub unread: bool,
}

/// Resource 1065's comps, in file order.
pub(crate) fn read_comps(body: &[u8]) -> Result<Vec<FileComp>, String> {
    let lists = listed(|context, refusal| blood::comps_read(body, context, refusal))?;
    let mut hear = Hear::new(&lists);
    let count = hear.word();
    Ok((0..count)
        .map(|_| FileComp {
            name: hear.text(),
            comment: hear.text(),
            id: hear.long(),
            captured: hear.long(),
        })
        .collect())
}

/// Resource 1065's body for `comps`, in Photoshop's key order (module doc).
pub(crate) fn write_comps(comps: &[FileComp]) -> Vec<u8> {
    let mut told = Told::default();
    told.words.push(comps.len() as u64);
    for comp in comps {
        told.piece(comp.name.as_bytes());
        told.piece(comp.comment.as_bytes());
        told.long(comp.id);
        told.long(comp.captured);
    }
    Lists::bytes(|context| blood::comps_write(&told.bytes, &told.words, context))
}

/// The `cmls` item's data of a record's `shmd` body, or `None` when the body
/// holds no `cmls` item.
pub(crate) fn cmls(shmd: &[u8]) -> Result<Option<&[u8]>, String> {
    let (mut span, mut found) = ([0; 2], false);
    refusable(|refusal| blood::comp_cmls(shmd, &mut span, &mut found, refusal))?;
    Ok(found.then(|| &shmd[span[0]..span[1]]))
}

/// Whether a record's `shmd` body carries `cmls` settings that do not
/// decode: what the import report counts.
pub(crate) fn settings_unreadable(shmd: &[u8]) -> bool {
    chain(shmd, |_, _| ()).is_err()
}

/// The `cmls` settings of a record's `shmd` body read as the CHAIN (module
/// doc): the state after each `layerSettings` entry, in file order, `None`
/// when the body holds no `cmls` item. `style(effects, fill)` reads the
/// chain's `Lefx` (`None` before any entry set one) at the chain's fill
/// percent for each entry, so the caller's codec decodes the style.
pub(crate) fn chain<S>(
    shmd: &[u8],
    mut style: impl FnMut(Option<&Descriptor>, f64) -> S,
) -> Result<Option<Vec<ChainState<S>>>, String> {
    let lists = listed(|context, refusal| blood::comp_chain(shmd, context, refusal))?;
    let mut hear = Hear::new(&lists);
    if !hear.flag() {
        return Ok(None);
    }
    let mut named = 0;
    let states: Vec<(usize, ChainState<()>)> = (0..hear.word())
        .map(|_| {
            let count = hear.word();
            let comps = (0..count).map(|_| hear.long()).collect();
            let visible = hear.flag();
            let offset = (hear.number(), hear.number());
            let (opacity, fill) = (hear.number(), hear.number());
            let blend = BlendMode::from_c(hear.word() as i32).unwrap_or(BlendMode::Normal);
            named = hear.word();
            let state = ChainState {
                comps,
                visible,
                offset,
                opacity,
                fill,
                blend,
                style: (),
                unread: hear.flag(),
            };
            (named, state)
        })
        .collect();
    let styles: Vec<Descriptor> = (0..named).map(|_| hear.descriptor()).collect();
    let styled = |(of, state): (usize, ChainState<()>)| ChainState {
        style: style(of.checked_sub(1).map(|i| &styles[i]), state.fill),
        comps: state.comps,
        visible: state.visible,
        offset: state.offset,
        opacity: state.opacity,
        fill: state.fill,
        blend: state.blend,
        unread: state.unread,
    };
    Ok(Some(states.into_iter().map(styled).collect()))
}

/// A `shmd` body holding one `cmls` item: record `layer` (its `lyid`),
/// `origin` its `origFXRefPoint`, and `settings` in order (module doc).
pub(crate) fn write_shmd(layer: i32, origin: (f64, f64), settings: Vec<Setting>) -> Vec<u8> {
    let mut told = Told::default();
    told.long(layer);
    told.number(origin.0);
    told.number(origin.1);
    told.words.push(settings.len() as u64);
    for setting in settings {
        told.words.push(setting.comps.len() as u64);
        for id in setting.comps {
            told.long(id);
        }
        told.flag(setting.enabled);
        told.flag(setting.offset.is_some());
        if let Some((h, v)) = setting.offset {
            told.number(h);
            told.number(v);
        }
        told.flag(setting.blend.is_some());
        if let Some((opacity, fill, mode)) = setting.blend {
            told.number(opacity);
            told.number(fill);
            told.words.push(mode.to_c() as u64);
        }
        told.flag(setting.effects.is_some());
        if let Some(effects) = setting.effects {
            told.entries(&effects);
        }
    }
    Lists::bytes(|context| blood::comp_shmd_write(&told.bytes, &told.words, context))
}

/// `read_comps` then `write_comps`: the codec-identity seam a black-box test
/// checks Photoshop's own 1065 bytes against.
#[doc(hidden)]
pub fn rewritten_comps(body: &[u8]) -> Result<Vec<u8>, String> {
    read_comps(body).map(|comps| write_comps(&comps))
}

/// The chain's states of a record's `shmd` body as
/// `(compIDs, visible, offset, opacity %, fill %, blend code)`, styles not
/// read: the seam a black-box test checks the chain against Photoshop's own
/// step table with.
/// One state of [`chained_settings`]: compIDs, visible, offset, opacity %,
/// fill %, blend code.
pub type ChainedSetting = (Vec<i32>, bool, (f64, f64), f64, f64, i32);

#[doc(hidden)]
pub fn chained_settings(shmd: &[u8]) -> Result<Option<Vec<ChainedSetting>>, String> {
    Ok(chain(shmd, |_, _| ())?.map(|states| {
        states
            .into_iter()
            .map(|s| {
                (
                    s.comps,
                    s.visible,
                    s.offset,
                    s.opacity,
                    s.fill,
                    s.blend.to_c(),
                )
            })
            .collect()
    }))
}
