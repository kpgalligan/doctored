//! `core/src/psd_comp_records.rs` as it was before Blood took it (`blood/psd_comp_records.blood`) whole, with the blend modes of `psd_layer_effects_fx.rs` and `psd.rs`: the parity tests' oracle.

use doctored_core::blood::probe_psd::BlendMode;

use crate::psd_comp_records_oracle::{cmls, framed};
use crate::psd_descriptor_oracle::{self as psd_descriptor, Descriptor, Item};

/// `capturedInfo`'s bits.
pub const CAPTURES_VISIBILITY: i32 = 1;
pub const CAPTURES_POSITION: i32 = 2;
pub const CAPTURES_APPEARANCE: i32 = 4;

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
pub fn read_comps(body: &[u8]) -> Result<Vec<FileComp>, String> {
    let descriptor = psd_descriptor::read(body)?;
    let list = descriptor
        .list(b"list")?
        .ok_or("layer comp list has no list")?;
    list.iter()
        .map(|item| {
            let Item::Object(comp) = item else {
                return Err("layer comp list holds a non-object".to_string());
            };
            let name = match comp.items.iter().find(|(key, _)| key == b"Nm  ") {
                Some((_, Item::Text(name))) => name.clone(),
                _ => return Err("layer comp has no name".to_string()),
            };
            let comment = comp
                .items
                .iter()
                .find_map(|(key, item)| match item {
                    Item::Text(text) if key == b"comment" => Some(text.clone()),
                    _ => None,
                })
                .unwrap_or_default();
            Ok(FileComp {
                name,
                comment,
                id: comp.long(b"compID")?.ok_or("layer comp has no compID")?,
                captured: comp
                    .long(b"capturedInfo")?
                    .ok_or("layer comp has no capturedInfo")?,
            })
        })
        .collect()
}

/// Resource 1065's body for `comps`, in Photoshop's key order (module doc).
pub fn write_comps(comps: &[FileComp]) -> Vec<u8> {
    let list = comps
        .iter()
        .map(|comp| {
            let mut items = vec![(b"Nm  ".to_vec(), Item::Text(comp.name.clone()))];
            if !comp.comment.is_empty() {
                items.push((b"comment".to_vec(), Item::Text(comp.comment.clone())));
            }
            items.push((b"compID".to_vec(), Item::Long(comp.id)));
            items.push((b"capturedInfo".to_vec(), Item::Long(comp.captured)));
            Item::Object(Descriptor {
                class: b"Comp".to_vec(),
                items,
            })
        })
        .collect();
    psd_descriptor::write_with_string_ids(
        &Descriptor {
            class: b"CompList".to_vec(),
            items: vec![(b"list".to_vec(), Item::List(list))],
        },
        &[*b"list", *b"Comp"],
    )
}

/// Whether a record's `shmd` body carries `cmls` settings that do not
/// decode: what the import report counts.
pub fn settings_unreadable(shmd: &[u8]) -> bool {
    chain(shmd, |_, _| ()).is_err()
}

/// A point's `Hrzn`/`Vrtc` doubles.
fn point(d: &Descriptor, key: &[u8]) -> Result<Option<(f64, f64)>, String> {
    let Some(object) = d.object(key)? else {
        return Ok(None);
    };
    let h = object.double(b"Hrzn")?.unwrap_or(0.0);
    let v = object.double(b"Vrtc")?.unwrap_or(0.0);
    Ok(Some((h, v)))
}

/// The `cmls` settings of a record's `shmd` body read as the CHAIN (module
/// doc): the state after each `layerSettings` entry, in file order, `None`
/// when the body holds no `cmls` item. `style(effects, fill)` reads the
/// chain's `Lefx` (`None` before any entry set one) at the chain's fill
/// percent for each entry, so the caller's codec decodes the style.
pub fn chain<S>(
    shmd: &[u8],
    mut style: impl FnMut(Option<&Descriptor>, f64) -> S,
) -> Result<Option<Vec<ChainState<S>>>, String> {
    let Some(data) = cmls(shmd)? else {
        return Ok(None);
    };
    let descriptor = psd_descriptor::read(data)?;
    let list = descriptor
        .list(b"layerSettings")?
        .ok_or("layer comp settings have no layerSettings")?;
    let mut visible = true;
    let mut offset = (0.0, 0.0);
    let (mut opacity, mut fill) = (100.0, 100.0);
    let mut blend = BlendMode::Normal;
    let mut effects: Option<&Descriptor> = None;
    let mut unread = false;
    let mut out = Vec::with_capacity(list.len());
    for item in list {
        let Item::Object(setting) = item else {
            return Err("layer comp setting is not an object".to_string());
        };
        let comps = setting
            .list(b"compList")?
            .ok_or("layer comp setting has no compList")?
            .iter()
            .map(|id| match id {
                Item::Long(id) => Ok(*id),
                _ => Err("layer comp setting names a non-integer comp".to_string()),
            })
            .collect::<Result<Vec<_>, _>>()?;
        if let Some(enabled) = setting.bool(b"enab")? {
            visible = enabled;
        }
        if let Some(at) = point(setting, b"FXRefPoint")? {
            offset = at;
        }
        if let Some(options) = setting.object(b"blendOptions")? {
            // A percentage that is no number is no setting: kept, it would
            // be an opacity the native comp table cannot hold.
            for (key, slot) in [(&b"Opct"[..], &mut opacity), (b"fillOpacity", &mut fill)] {
                if let Some(value) = options.unit(key)? {
                    if !value.is_finite() {
                        return Err("layer comp setting has a non-finite opacity".to_string());
                    }
                    *slot = value;
                }
            }
            if let Some(mode) = blend_mode(options, b"Md  ")? {
                blend = mode;
            }
            unread |= options
                .items
                .iter()
                .any(|(key, _)| !matches!(key.as_slice(), b"Opct" | b"fillOpacity" | b"Md  "));
        }
        if let Some(lefx) = setting.object(b"Lefx")? {
            effects = Some(lefx);
        }
        unread |= setting.items.iter().any(|(key, _)| {
            !matches!(
                key.as_slice(),
                b"compList" | b"enab" | b"FXRefPoint" | b"blendOptions" | b"Lefx" | b"vectorMask"
            )
        });
        out.push(ChainState {
            comps,
            visible,
            offset,
            opacity,
            fill,
            blend,
            style: style(effects, fill),
            unread,
        });
    }
    Ok(Some(out))
}

/// A point object of `Hrzn`/`Vrtc` doubles.
fn point_item((h, v): (f64, f64)) -> Item {
    Item::Object(Descriptor {
        class: b"null".to_vec(),
        items: vec![
            (b"Hrzn".to_vec(), Item::Double(h)),
            (b"Vrtc".to_vec(), Item::Double(v)),
        ],
    })
}

/// A `shmd` body holding one `cmls` item: record `layer` (its `lyid`),
/// `origin` its `origFXRefPoint`, and `settings` in order (module doc).
pub fn write_shmd(layer: i32, origin: (f64, f64), settings: Vec<Setting>) -> Vec<u8> {
    let list = settings
        .into_iter()
        .map(|setting| {
            let mut items = vec![(b"enab".to_vec(), Item::Bool(setting.enabled))];
            if let Some((opacity, fill, mode)) = setting.blend {
                items.push((
                    b"blendOptions".to_vec(),
                    Item::Object(Descriptor {
                        class: b"null".to_vec(),
                        items: vec![
                            (b"Opct".to_vec(), Item::Unit(*b"#Prc", opacity)),
                            (b"fillOpacity".to_vec(), Item::Unit(*b"#Prc", fill)),
                            (b"Md  ".to_vec(), comp_blend_item(mode)),
                        ],
                    }),
                ));
            }
            if let Some(effects) = setting.effects {
                let items_of = if effects.is_empty() {
                    vec![
                        (b"Scl ".to_vec(), Item::Unit(*b"#Prc", 100.0)),
                        (b"masterFXSwitch".to_vec(), Item::Bool(false)),
                    ]
                } else {
                    effects
                };
                items.push((
                    b"Lefx".to_vec(),
                    Item::Object(Descriptor {
                        class: b"null".to_vec(),
                        items: items_of,
                    }),
                ));
            }
            if let Some(offset) = setting.offset {
                items.push((b"FXRefPoint".to_vec(), point_item(offset)));
            }
            items.push((
                b"compList".to_vec(),
                Item::List(setting.comps.iter().map(|id| Item::Long(*id)).collect()),
            ));
            Item::Object(Descriptor {
                class: b"null".to_vec(),
                items,
            })
        })
        .collect();
    let data = psd_descriptor::write(&Descriptor {
        class: b"null".to_vec(),
        items: vec![
            (b"origFXRefPoint".to_vec(), point_item(origin)),
            (b"LyrI".to_vec(), Item::Long(layer)),
            (b"layerSettings".to_vec(), Item::List(list)),
        ],
    });
    framed(data)
}

const BLEND_IDS: [&[u8]; 27] = [
    b"Nrml",
    b"Dslv",
    b"Drkn",
    b"Mltp",
    b"CBrn",
    b"linearBurn",
    b"darkerColor",
    b"Lghn",
    b"Scrn",
    b"CDdg",
    b"linearDodge",
    b"lighterColor",
    b"Ovrl",
    b"SftL",
    b"HrdL",
    b"vividLight",
    b"linearLight",
    b"pinLight",
    b"hardMix",
    b"Dfrn",
    b"Xclu",
    b"blendSubtraction",
    b"blendDivide",
    b"H   ",
    b"Strt",
    b"Clr ",
    b"Lmns",
];

fn unknown(key: &[u8]) -> String {
    format!(
        "descriptor key {} has an unrecognized value",
        String::from_utf8_lossy(key).trim_end()
    )
}

/// One `BlnM` key as a blend mode, a group's `passThrough` included: a
/// layer comp's recorded mode (`psd_comp_records`).
pub fn blend_mode(d: &Descriptor, key: &[u8]) -> Result<Option<BlendMode>, String> {
    let Some(id) = d.enumeration(key)? else {
        return Ok(None);
    };
    if id == b"passThrough" {
        return Ok(Some(BlendMode::PassThrough));
    }
    BLEND_IDS
        .iter()
        .position(|candidate| *candidate == id)
        .map(|index| Some(map_psd_blend(index as i32 + 1)))
        .ok_or_else(|| unknown(key))
}

fn enumeration(type_id: &[u8], enum_id: &[u8]) -> Item {
    Item::Enum(type_id.to_vec(), enum_id.to_vec())
}

pub fn blend_item(mode: BlendMode) -> Item {
    let index = (0..BLEND_IDS.len())
        .find(|index| map_psd_blend(*index as i32 + 1) == mode)
        .unwrap_or(0);
    enumeration(b"BlnM", BLEND_IDS[index])
}

/// [`blend_item`], and a group's pass-through as Photoshop writes it in a
/// layer comp's `blendOptions`: `passThrough`, a string id.
pub fn comp_blend_item(mode: BlendMode) -> Item {
    if mode == BlendMode::PassThrough {
        return enumeration(b"BlnM", b"passThrough");
    }
    blend_item(mode)
}

pub fn map_psd_blend(mode: i32) -> BlendMode {
    match mode {
        2 => BlendMode::Dissolve,
        3 => BlendMode::Darken,
        4 => BlendMode::Multiply,
        5 => BlendMode::ColorBurn,
        6 => BlendMode::LinearBurn,
        7 => BlendMode::DarkerColor,
        8 => BlendMode::Lighten,
        9 => BlendMode::Screen,
        10 => BlendMode::ColorDodge,
        11 => BlendMode::Addition, // LinearDodge
        12 => BlendMode::LighterColor,
        13 => BlendMode::Overlay,
        14 => BlendMode::SoftLight,
        15 => BlendMode::HardLight,
        16 => BlendMode::VividLight,
        17 => BlendMode::LinearLight,
        18 => BlendMode::PinLight,
        19 => BlendMode::HardMix,
        20 => BlendMode::Difference,
        21 => BlendMode::Exclusion,
        22 => BlendMode::Subtract,
        23 => BlendMode::Divide,
        24 => BlendMode::Hue,
        25 => BlendMode::Saturation,
        26 => BlendMode::Color,
        27 => BlendMode::Luminosity,
        _ => BlendMode::Normal,
    }
}
