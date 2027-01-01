//! An op's JSON `params` between the core's `serde_json` and the ported code that reads them by key or builds them
//! (`blood/json_value.blood`). The text and its parser stay here.
//!
//! What Blood reads is never copied: it holds a [`Held`] of a value in the tree here and asks for a member or an item of it as it goes.
//! What Blood builds crosses flat, in the words of a `psd_descriptor::Told` ([`hear`]).

use serde_json::{Map, Value};

use crate::blood_host::{lent, lent_mut, Lists};
use crate::psd_descriptor::Hear;

/// A value of the tree as Blood holds it (`json_value.Held`): where it is, its length, its number or its flag, and its kind.
#[repr(C)]
pub struct Held {
    place: u64,
    len: u64,
    number: f64,
    kind: u64,
}

impl Held {
    /// The value as Blood may hold it while `value` is borrowed: for the one call it is lent for.
    pub(crate) fn of(value: &Value) -> Held {
        let (kind, len, number) = match value {
            Value::Null => (0, 0, 0.0),
            Value::Bool(held) => (1, 0, f64::from(u8::from(*held))),
            // `None` of an arbitrary-precision number alone, which this crate does not build.
            Value::Number(held) => (2, 0, held.as_f64().unwrap_or(f64::NAN)),
            Value::String(held) => (3, held.len(), 0.0),
            Value::Array(held) => (4, held.len(), 0.0),
            Value::Object(held) => (5, held.len(), 0.0),
        };
        Held {
            place: std::ptr::from_ref(value) as usize as u64,
            len: len as u64,
            number,
            kind,
        }
    }
}

/// The value at a place.
///
/// # Safety
/// `place` is a [`Held`]'s whose value is still borrowed.
unsafe fn at<'a>(place: u64) -> &'a Value {
    unsafe { &*(place as usize as *const Value) }
}

/// Puts what was found, and answers whether anything was.
fn found(value: Option<&Value>, out: &mut Held) -> i32 {
    let Some(value) = value else { return 0 };
    *out = Held::of(value);
    1
}

#[no_mangle]
extern "C" fn drb_host_json_member(place: u64, key: *const u8, len: usize, out: &mut Held) -> i32 {
    // SAFETY: Blood hands back the place of a value lent for this call, and lends the key.
    let (value, key) = unsafe { (at(place), lent(key, len)) };
    let key = std::str::from_utf8(key).ok();
    found(key.and_then(|key| value.get(key)), out)
}

#[no_mangle]
extern "C" fn drb_host_json_item(place: u64, i: u64, out: &mut Held) -> i32 {
    // SAFETY: as in `drb_host_json_member`.
    let value = unsafe { at(place) };
    found(value.get(i as usize), out)
}

#[no_mangle]
extern "C" fn drb_host_json_text(place: u64, out: *mut u8, len: usize) -> i32 {
    // SAFETY: as in `drb_host_json_member`; the bytes are Blood's to fill.
    let (value, out) = unsafe { (at(place), lent_mut(out, len)) };
    match value.as_str().and_then(|text| text.as_bytes().get(..len)) {
        Some(bytes) => {
            out.copy_from_slice(bytes);
            1
        }
        None => 0,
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
