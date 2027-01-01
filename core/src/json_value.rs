//! A JSON object between the core's `serde_json` and the ported code that reads an op's `params` by key or builds them
//! (`blood/json_value.blood`): it crosses flat, in the words of a `psd_descriptor::Told`. The text and its parser stay here.

use serde_json::{Map, Value};

use crate::blood_host::Lists;
use crate::psd_descriptor::{Hear, Told};

/// An object for Blood: its count, and each member's key and value. It is taken, and freed as it is told.
pub(crate) fn tell(params: Map<String, Value>) -> Told {
    let mut told = Told::default();
    tell_object(&mut told, params);
    told
}

fn tell_object(told: &mut Told, params: Map<String, Value>) {
    told.words.push(params.len() as u64);
    for (key, value) in params {
        told.piece(key.as_bytes());
        tell_value(told, value);
    }
}

/// A value: its kind, which both languages number in the order of Blood's `Json`, and what it holds. Every number goes as the
/// `as_f64` its readers ask for.
fn tell_value(told: &mut Told, value: Value) {
    match value {
        Value::Null => told.words.push(0),
        Value::Bool(held) => {
            told.words.push(1);
            told.flag(held);
        }
        Value::Number(held) => {
            told.words.push(3);
            // `None` of an arbitrary-precision number alone, which this crate does not build.
            told.number(held.as_f64().unwrap_or(f64::NAN));
        }
        Value::String(held) => {
            told.words.push(4);
            told.piece(held.as_bytes());
        }
        Value::Array(held) => {
            told.words.extend([5, held.len() as u64]);
            for each in held {
                tell_value(told, each);
            }
        }
        Value::Object(held) => {
            told.words.push(6);
            tell_object(told, held);
        }
    }
}

/// Writes an sRGB colour in the document's own form, or says why it cannot.
pub(crate) type Authored<'a> = dyn Fn([u8; 3]) -> Result<Value, String> + 'a;

/// The object Blood told (`json_value.handed`); `authored` finishes a colour that only the document's profile can.
pub(crate) fn hear(lists: &Lists, authored: &Authored) -> Result<Map<String, Value>, String> {
    hear_object(&mut Hear::new(lists), authored)
}

fn hear_object(hear: &mut Hear, authored: &Authored) -> Result<Map<String, Value>, String> {
    let count = hear.word();
    (0..count)
        .map(|_| Ok((hear.text(), hear_value(hear, authored)?)))
        .collect()
}

fn hear_value(hear: &mut Hear, authored: &Authored) -> Result<Value, String> {
    Ok(match hear.word() {
        0 => Value::Null,
        1 => hear.flag().into(),
        2 => hear.word().into(),
        3 => hear.number().into(),
        4 => hear.text().into(),
        5 => {
            let count = hear.word();
            let values = (0..count).map(|_| hear_value(hear, authored));
            Value::Array(values.collect::<Result<_, _>>()?)
        }
        6 => Value::Object(hear_object(hear, authored)?),
        _ => authored(std::array::from_fn(|_| hear.word() as u8))?,
    })
}
