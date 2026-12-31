//! The Rust `blood/icc_encode_refusal.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::icc_oracle::IccProfile;

/// The refusal of an export or convert INTO `name`; `verb` is "export" or
/// "convert". Moved verbatim from `icc::describe_json`.
pub fn destination_sentence(verb: &str, name: &str) -> String {
    format!(
        "Doctored cannot {verb} into \u{201c}{name}\u{201d} \u{2014} its matrix/TRC tone \
         curves fail the precision check every conversion into it runs (they must be \
         finite and monotone). Choose another profile."
    )
}

/// The refusal of an edit that encodes colour into a document's own profile
/// `name`. There is no fallback encoder: the answer is to convert.
pub fn own_profile_sentence(name: &str) -> String {
    format!(
        "Doctored cannot encode colour into \u{201c}{name}\u{201d} \u{2014} its matrix/TRC \
         tone curves fail the precision check (they must be finite and monotone). Convert \
         the document to another profile first (Image \u{25b8} Mode \u{25b8} Convert to \
         Profile\u{2026})."
    )
}

/// The refusal of an Assign of `name` to a `linear_light` document:
/// its transfer would have to encode through the failing curves.
pub fn linear_light_assign_sentence(name: &str) -> String {
    format!(
        "Doctored cannot assign \u{201c}{name}\u{201d} to a document that uses linear-light \
         evaluation \u{2014} its matrix/TRC tone curves fail the precision check (they must be \
         finite and monotone). Switch Image \u{25b8} Evaluation back to Encoded first, or \
         choose another profile."
    )
}

/// The refusal of an Assign of `name` to a document holding text or shape
/// artwork: Assign re-renders that artwork into the profile.
pub fn artwork_assign_sentence(name: &str) -> String {
    format!(
        "Doctored cannot assign \u{201c}{name}\u{201d} to a document that holds text or shape \
         layers \u{2014} its matrix/TRC tone curves fail the precision check (they must be \
         finite and monotone), and those layers would have to render into it. Rasterize or \
         delete them first (Layer \u{25b8} Rasterize Artwork), or choose another profile."
    )
}

/// The refusal of an Assign of `name` to a document holding the calibrated
/// (`document_v2`) Exposure/White Balance layer `layer`: that layer
/// would have to evaluate through the failing curves.
pub fn calibrated_assign_sentence(name: &str, layer: &str) -> String {
    format!(
        "Doctored cannot assign \u{201c}{name}\u{201d} to a document whose layer \u{201c}{layer}\u{201d} \
         uses calibrated Exposure/White Balance (document_v2) \u{2014} its matrix/TRC tone curves \
         fail the precision check (they must be finite and monotone), and that layer would have \
         to evaluate through them. Merge it down or delete it first, or choose another profile."
    )
}

/// The refusal of an Assign (`convert` false) or a Convert (`convert` true)
/// of a 32-bit float document with the profile `name`, which has no
/// matrix/TRC model: a float document's linear values are defined by its
/// profile's primaries, and a LUT has none.
pub fn float_model_sentence(convert: bool, name: &str) -> String {
    let action = if convert {
        format!("convert a 32-bit float document into \u{201c}{name}\u{201d}")
    } else {
        format!("assign \u{201c}{name}\u{201d} to a 32-bit float document")
    };
    format!(
        "Doctored cannot {action} \u{2014} it has no matrix/TRC model, and a float document's \
         linear values are defined by its profile's primaries. Choose a matrix/TRC RGB profile."
    )
}

/// The refusal of an Assign of `name`, whose tone curves fail the precision
/// check, to a 32-bit float document: Assign encodes nothing, but the
/// document's display and SDR export then run those curves.
pub fn float_assign_curve_sentence(name: &str) -> String {
    format!(
        "Doctored cannot assign \u{201c}{name}\u{201d} to a 32-bit float document \u{2014} its \
         matrix/TRC tone curves fail the precision check (they must be finite and monotone), and \
         a float document's display and 8/16-bit export encode through them. Choose another \
         profile."
    )
}

/// True when `profile` has a matrix/TRC model whose curves fail the
/// precision check. A LUT-only or modelless profile is not this question.
pub fn fails_precision(profile: &IccProfile) -> bool {
    profile
        .model()
        .is_some_and(|model| model.validate_precision().is_err())
}

/// The destination refusal for an encode into `profile`, or `None` when the
/// profile passes (or has no matrix/TRC model).
pub fn encode_into_refusal(profile: &IccProfile, verb: &str) -> Option<String> {
    fails_precision(profile).then(|| destination_sentence(verb, profile.name()))
}

/// `error` reworded as the own-profile sentence when it came from encoding
/// into `profile` and that profile fails the precision check; any other
/// error passes through unchanged.
pub fn own_profile_error(profile: &IccProfile, error: String) -> String {
    if fails_precision(profile) {
        own_profile_sentence(profile.name())
    } else {
        error
    }
}

/// The Assign refusal for a `linear_light` document and `profile`, or `None`
/// when the profile passes (or has no matrix/TRC model, which
/// `linear_light_model` words itself).
pub fn linear_light_assign_refusal(profile: &IccProfile) -> Option<String> {
    fails_precision(profile).then(|| linear_light_assign_sentence(profile.name()))
}

/// The Assign refusal for a document holding text or shape artwork and
/// `profile`, or `None` when the profile passes.
pub fn artwork_assign_refusal(profile: &IccProfile) -> Option<String> {
    fails_precision(profile).then(|| artwork_assign_sentence(profile.name()))
}

/// The Assign refusal for a document holding the calibrated layer `layer`
/// and `profile`, or `None` when the profile passes.
pub fn calibrated_assign_refusal(profile: &IccProfile, layer: &str) -> Option<String> {
    fails_precision(profile).then(|| calibrated_assign_sentence(profile.name(), layer))
}
