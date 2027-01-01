//! `core/src/psd_gradient_fill.rs` as it was before Blood took it (`blood/psd_gradient_fill.blood`): the parity tests' oracle. What of the file is Rust still is not here.

use serde_json::{Map, Value};

use crate::psd_descriptor_oracle::{Descriptor, Item};
use crate::psd_layer_effects_fx_oracle::{gradient, gradient_items, FxColours};
use doctored_core::blood::probe_psd_styles::{self as live, srgb_linear};

/// The record's adjustment key.
pub const KEY: [u8; 4] = *b"GdFl";

/// The record's kind in the import report.
pub const KIND: &str = "Gradient Fill";

/// A CMYK file's `GdFl` with a stop that is not a `CMYC` ink.
pub const NOT_INK: &str = "gradient stop colour is not a CMYK colour";

/// A `GdFl` with no `Grad`.
const NO_GRADIENT: &str = "gradient fill holds no gradient";

/// The interpolation method key and its enum type.
const METHOD: &[u8] = b"gradientsInterpolationMethod";
const METHOD_TYPE: &[u8] = b"gradientInterpolationMethodType";

/// The Classic interpolation method, the one Doctored draws.
const CLASSIC: &[u8] = b"Gcls";

/// A `GdFl` descriptor as a carry (module doc's Reading); `colours` is the
/// file's colour crossing. `Err` is the decline reason.
pub fn decode(d: &Descriptor, colours: FxColours<'_>) -> Result<live::Gradient, String> {
    let Some(Value::Object(mut read)) = gradient(d, colours, true)? else {
        return Err(NO_GRADIENT.into());
    };
    let mut stops: Vec<Map<String, Value>> = read
        .remove("stops")
        .and_then(|stops| serde_json::from_value(stops).ok())
        .ok_or(NO_GRADIENT)?;
    let position =
        |stop: &Map<String, Value>| stop.get("position").and_then(Value::as_f64).unwrap_or(0.0);
    stops.sort_by(|a, b| position(a).total_cmp(&position(b)));
    let triple = |value: Option<&Value>| -> Option<Vec<f32>> {
        value?
            .as_array()?
            .iter()
            .map(|v| v.as_f64().map(|v| v as f32))
            .collect()
    };
    let cmyk = matches!(colours, FxColours::Cmyk);
    let mut linear = Vec::with_capacity(stops.len());
    let mut inks = Vec::with_capacity(stops.len());
    let mut wide = false;
    for stop in &mut stops {
        let ink = triple(stop.remove("ink").as_ref());
        let own = triple(stop.remove("linear").as_ref());
        if cmyk {
            let ink = ink.filter(|ink| ink.len() == 4).ok_or(NOT_INK)?;
            inks.push([ink[0], ink[1], ink[2], ink[3]]);
            continue;
        }
        let hex = stop
            .get("color")
            .and_then(Value::as_str)
            .and_then(doctored_core::style::parse_color)
            .unwrap_or_default();
        linear.push(match own.filter(|own| own.len() == 3) {
            Some(own) => {
                wide = true;
                [own[0], own[1], own[2]]
            }
            None => srgb_linear(hex.map(|v| f32::from(v) / 255.0)),
        });
    }
    let aligned = read
        .remove("align_with_layer")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    read.remove("dither");
    read.insert(
        "stops".into(),
        Value::from(stops.into_iter().map(Value::Object).collect::<Vec<_>>()),
    );
    let mut holder = Map::new();
    holder.insert("gradient".into(), Value::Object(read));
    let mut fill = live::gradient(&holder)?;
    fill.align_with_layer = aligned;
    fill.dither = false;
    Ok(live::Gradient {
        fill,
        linear: wide.then_some(linear),
        inks: cmyk.then_some(inks),
        losses: losses(d)?,
    })
}

/// The settings a Doctored gradient fill cannot hold (module doc's
/// Reading).
fn losses(d: &Descriptor) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    d.object(b"Grad")?.ok_or(NO_GRADIENT)?;
    if let Some(method) = d.enumeration(METHOD)?.filter(|id| *id != CLASSIC) {
        out.push(format!(
            "gradient uses the {} interpolation method, which Doctored draws as Classic",
            String::from_utf8_lossy(method).trim_end()
        ));
    }
    if let Some(offset) = d.object(b"Ofst")? {
        let h = offset.unit(b"Hrzn")?.unwrap_or(0.0);
        let v = offset.unit(b"Vrtc")?.unwrap_or(0.0);
        if h != 0.0 || v != 0.0 {
            let shown = |x: f64| (x * 100.0).round() / 100.0;
            out.push(format!(
                "gradient Offset is ({} %, {} %)",
                shown(h),
                shown(v)
            ));
        }
    }
    if d.bool(b"Dthr")? == Some(true) {
        out.push("gradient is dithered".to_string());
    }
    Ok(out)
}

/// The `GdFl` descriptor's items (module doc's Writing): the Classic method,
/// then the `Grdn` writer's keys with the carry's `Algn` and `Intr`, each
/// stop's colour in the document's numbers (`colours`).
pub fn items(carry: &live::Gradient, colours: FxColours<'_>) -> Vec<(Vec<u8>, Item)> {
    let mut fill = carry.fill.clone();
    if let Some(inks) = &carry.inks {
        for (stop, ink) in fill.stops.iter_mut().zip(inks) {
            stop.ink = Some(*ink);
        }
    }
    let mut out = vec![(
        METHOD.to_vec(),
        Item::Enum(METHOD_TYPE.to_vec(), CLASSIC.to_vec()),
    )];
    out.extend(gradient_items(&fill, colours, carry.linear.as_deref()));
    out
}
