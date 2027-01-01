//! What a colour-mode document's body must be for its word, asked by the reader and, first, by the writer: the checks' order and
//! their sentences are Blood's (`blood/native_modes.blood`); each mode's module finds what the document has.

use crate::blood;
use crate::blood_host::refusable;

/// Refuses a document of `word` for the first of its checks that `failed`.
pub(crate) fn check(word: u32, failed: &[bool]) -> Result<(), String> {
    let bits = (failed.iter().rev()).fold(0, |bits, &on| bits << 1 | u32::from(on));
    refusable(|refusal| blood::native_mode_check(word, bits, refusal)).map(|_| ())
}
