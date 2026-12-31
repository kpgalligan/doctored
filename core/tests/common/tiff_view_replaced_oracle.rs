//! `core/src/tiff_view.rs` as it was before Blood took what the tags say (`blood/tiff_view.blood`): the parity tests' oracle.

use doctored_core::metadata::Resolution;

use crate::tiff_view_oracle::{
    Entry, Tiff, TAG_EXIF_IFD, TAG_PIXEL_X_DIMENSION, TAG_PIXEL_Y_DIMENSION, TAG_RESOLUTION_UNIT,
    TAG_X_RESOLUTION, TAG_Y_RESOLUTION, TYPE_LONG, TYPE_RATIONAL,
};

/// Two of `Tiff`'s methods, beside the walk's oracle (`tiff_view_oracle.rs`).
pub trait Values {
    fn pointer(&self, e: &Entry) -> Option<usize>;
    fn rational(&self, e: &Entry) -> Option<f64>;
}

impl Values for Tiff<'_> {
    /// A child-IFD pointer: count 1, and a LONG — or, in a BigTIFF only, an
    /// IFD (13), LONG8 (16) or IFD8 (18). A classic stream keeps refusing
    /// type 13, as it always has.
    fn pointer(&self, e: &Entry) -> Option<usize> {
        if e.count != 1 {
            return None;
        }
        match e.kind {
            TYPE_LONG => usize::try_from(self.u32_at(e.field)?).ok(),
            13 if self.big => usize::try_from(self.u32_at(e.field)?).ok(),
            16 | 18 if self.big => usize::try_from(self.u64_at(e.field)?).ok(),
            _ => None,
        }
    }

    /// The entry's first RATIONAL as an f64; `None` for any other shape or a
    /// zero denominator. Read where [`Tiff::data_range`] puts it: out of
    /// line in a classic stream, INLINE for a single RATIONAL in a BigTIFF.
    fn rational(&self, e: &Entry) -> Option<f64> {
        if e.kind != TYPE_RATIONAL || e.count == 0 {
            return None;
        }
        let at = self.data_range(e)?.start;
        let num = f64::from(self.u32_at(at)?);
        let den = f64::from(self.u32_at(at.checked_add(4)?)?);
        if den == 0.0 {
            None
        } else {
            Some(num / den)
        }
    }
}

/// The ppi IFD0 states through XResolution / YResolution / ResolutionUnit.
/// Unit 2 is inches and unit 3 centimetres; unit 1 ("none") is a bare
/// aspect ratio and is skipped, as is a malformed directory.
pub fn resolution_of(t: &Tiff<'_>) -> Option<Resolution> {
    let (entries, _) = t.ifd(t.ifd0)?;
    let find = |tag: u16| entries.iter().find(|e| e.tag == tag);
    let x = t.rational(find(TAG_X_RESOLUTION)?)?;
    let y = t.rational(find(TAG_Y_RESOLUTION)?)?;
    let unit = find(TAG_RESOLUTION_UNIT)
        .and_then(|e| t.scalar(e))
        .unwrap_or(2);
    let scale = match unit {
        2 => 1.0,
        3 => 2.54,
        _ => return None,
    };
    if x <= 0.0 || y <= 0.0 {
        return None;
    }
    Some(Resolution {
        x: (x * scale) as f32,
        y: (y * scale) as f32,
    })
}

/// The ppi an EXIF block states, when the container itself said nothing.
/// Classic only ([`Tiff::new`]): an EXIF blob is never BigTIFF.
pub fn resolution_from_exif(blob: &[u8]) -> Option<Resolution> {
    resolution_of(&Tiff::new(blob)?)
}

const TAG_MAKE: u16 = 0x010F;
const TAG_MODEL: u16 = 0x0110;
const TAG_F_NUMBER: u16 = 0x829D;
const TAG_SUBJECT_DISTANCE: u16 = 0x9206;
const TAG_FOCAL_LENGTH: u16 = 0x920A;
const TAG_FOCAL_LENGTH_35MM: u16 = 0xA405;
const TAG_LENS_MAKE: u16 = 0xA433;
const TAG_LENS_MODEL: u16 = 0xA434;
const TYPE_ASCII: u16 = 2;

/// The camera and lens an EXIF block names, for Lensfun matching
/// (v1-lensfun; `lens_db`): IFD0's Make and Model, and the Exif IFD's
/// LensMake, LensModel, FocalLength, FNumber, SubjectDistance,
/// FocalLengthIn35mmFilm and PixelX/YDimension (SHORT or LONG). The third
/// narrow place the core reads inside EXIF (`metadata`'s module doc). An
/// unreadable block or field is unknown, never an error; a zero is "not
/// recorded".
pub fn lens_identity_from_exif(blob: &[u8]) -> LensIdentity {
    let mut identity = LensIdentity::default();
    let Some(t) = Tiff::new(blob) else {
        return identity;
    };
    let Some((ifd0, _)) = t.ifd(t.ifd0) else {
        return identity;
    };
    let text = |entries: &[Entry], tag: u16| -> Option<String> {
        let e = entries
            .iter()
            .find(|e| e.tag == tag && e.kind == TYPE_ASCII)?;
        let bytes = t.bytes.get(t.data_range(e)?)?;
        let count = usize::try_from(e.count).ok()?.min(bytes.len());
        let bytes = &bytes[..count];
        let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
        let s = String::from_utf8_lossy(&bytes[..end]).trim().to_owned();
        (!s.is_empty()).then_some(s)
    };
    let positive = |v: Option<f64>| v.filter(|v| v.is_finite() && *v > 0.0);
    identity.make = text(&ifd0, TAG_MAKE);
    identity.model = text(&ifd0, TAG_MODEL);
    let exif = ifd0
        .iter()
        .find(|e| e.tag == TAG_EXIF_IFD)
        .and_then(|e| t.pointer(e))
        .and_then(|at| t.ifd(at));
    let Some((exif, _)) = exif else {
        return identity;
    };
    let find = |tag: u16| exif.iter().find(|e| e.tag == tag);
    let rational = |tag: u16| positive(find(tag).and_then(|e| t.rational(e)));
    let integer = |tag: u16| {
        find(tag)
            .filter(|e| e.count >= 1)
            .and_then(|e| t.scalar(e))
            .filter(|v| *v > 0)
    };
    identity.lens_make = text(&exif, TAG_LENS_MAKE);
    identity.lens_model = text(&exif, TAG_LENS_MODEL);
    identity.focal_length = rational(TAG_FOCAL_LENGTH);
    identity.f_number = rational(TAG_F_NUMBER);
    identity.subject_distance = rational(TAG_SUBJECT_DISTANCE);
    identity.focal_length_35mm = integer(TAG_FOCAL_LENGTH_35MM).map(f64::from);
    identity.pixel_width = integer(TAG_PIXEL_X_DIMENSION);
    identity.pixel_height = integer(TAG_PIXEL_Y_DIMENSION);
    identity
}

/// `lens_db.rs`' type.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LensIdentity {
    pub make: Option<String>,
    pub model: Option<String>,
    pub lens_make: Option<String>,
    pub lens_model: Option<String>,
    pub focal_length: Option<f64>,
    pub f_number: Option<f64>,
    pub subject_distance: Option<f64>,
    pub focal_length_35mm: Option<f64>,
    pub pixel_width: Option<u32>,
    pub pixel_height: Option<u32>,
}
