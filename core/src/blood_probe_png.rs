//! `codecs_png.rs` under plain types, for `core/tests/blood_codec_png.rs`: each answer as a line, a panic as one too.

use std::io::{BufRead, Seek, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};

use doctored_codecs as c;

use crate::codecs_picture::{Picture, PictureLimits, PNG};
use crate::codecs_png::{png_encode, png_write, Png, PngForm, PngFrame, PngInfo};

fn caught(run: impl FnOnce() -> String) -> String {
    catch_unwind(AssertUnwindSafe(run)).unwrap_or_else(|_| "panicked".into())
}

/// What an answer's bytes are.
pub fn hash(bytes: &[u8]) -> String {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in bytes {
        h = (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}/{}", bytes.len())
}

fn refused(why: String) -> String {
    format!("refused: {why}")
}

/// What is read of a picture once it is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Read {
    /// The rows, into a buffer of so many bytes more than a row's (or fewer), until there are none, and once more.
    Rows(isize),
    /// The rest in one, after so many rows.
    Whole(usize),
}

/// The most a test decodes at once, since a spoilt header may state anything.
pub const MOST: usize = 1 << 24;

/// Each answer of a `codecs_png::Png` about `bytes`, or what `reader` reads.
pub fn png_told<'a>(
    bytes: Option<&'a [u8]>,
    reader: Option<impl BufRead + Seek + 'a>,
    limit: usize,
    read: Read,
) -> Vec<String> {
    let opened = catch_unwind(AssertUnwindSafe(|| match (bytes, reader) {
        (Some(bytes), _) => Png::open(bytes, limit),
        (None, Some(reader)) => Png::read(reader, limit),
        _ => Err("nothing to read".into()),
    }));
    let mut png = match opened {
        Ok(Ok(png)) => png,
        Ok(Err(why)) => return vec![refused(why)],
        Err(_) => return vec!["panicked".into()],
    };
    let info = png.info();
    let PngInfo {
        width,
        height,
        kind,
        bits,
        interlaced,
        line,
        bytes,
    } = info;
    let mut out = vec![format!(
        "{width} {height} {kind} {bits} {interlaced} {line} {bytes}"
    )];
    if bytes > MOST || line > MOST {
        return out;
    }
    let (count, more) = match read {
        Read::Rows(more) => (usize::MAX, more),
        Read::Whole(count) => (count, 0),
    };
    let mut ended = 0;
    for _ in 0..count {
        let mut into = vec![0xA5; line.saturating_add_signed(more)];
        let (mut found, mut count) = (7, 7);
        let said = caught(|| {
            let mut error = c::DrcBytes::default();
            let status = png.walked(|png| {
                let (data, len) = (into.as_mut_ptr(), into.len());
                // SAFETY: the handle lent, a live slice and values to fill.
                unsafe {
                    c::drc_png_row(png as *mut _, data, len, &mut found, &mut count, &mut error)
                }
            });
            let why = String::from_utf8(crate::codecs::taken(error)).expect("a text");
            match crate::codecs::status(status) {
                c::DONE if count <= into.len() => format!("{found} {}", hash(&into[..count])),
                c::DONE => format!("{found} {count} long"),
                _ => refused(why),
            }
        });
        let stopped = !said.starts_with('1');
        out.push(said);
        ended += usize::from(stopped);
        if ended == 2 || out.len() > 5000 {
            return out;
        }
    }
    let mut into = vec![0xA5; bytes];
    out.push(caught(|| match png.frame(&mut into) {
        Ok(PngFrame {
            width,
            height,
            line,
        }) => format!("{width} {height} {line} {}", hash(&into)),
        Err(why) => refused(why),
    }));
    out
}

/// What is asked of an opened picture last: its samples as the decoder has them, or converted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wanted {
    Samples,
    Rgba8,
    Gray8,
}

/// Each answer of a `codecs_picture::Picture` of `format` about `bytes`, or a PNG that `reader` reads, under limits of a width, a height and bytes.
pub fn picture_told<'a>(
    format: u32,
    bytes: Option<&'a [u8]>,
    reader: Option<impl BufRead + Seek + 'a>,
    (width, height, most): (u32, u32, u64),
    wanted: Wanted,
) -> Vec<String> {
    let limits = PictureLimits {
        width,
        height,
        bytes: most,
    };
    let opened = catch_unwind(AssertUnwindSafe(|| match (bytes, reader) {
        (Some(bytes), _) => Picture::open(format, bytes, limits),
        (None, Some(reader)) => Picture::read(reader, limits),
        _ => Err("nothing to read".into()),
    }));
    let mut picture = match opened {
        Ok(Ok(picture)) => picture,
        Ok(Err(why)) => return vec![refused(why)],
        Err(_) => return vec!["panicked".into()],
    };
    let info = picture.info();
    let (w, h) = info.size();
    let mut out = vec![format!(
        "{w} {h} {} {} {} {}",
        info.kind, info.sample, info.animated, info.bytes
    )];
    out.push(caught(|| match picture.icc() {
        Ok(icc) => format!("{:?}", icc.map(|icc| hash(&icc))),
        Err(why) => refused(why),
    }));
    out.push(caught(|| {
        picture
            .orientation()
            .map_or_else(refused, |n| n.to_string())
    }));
    if wanted == Wanted::Samples && info.bytes > MOST as u64 {
        return out;
    }
    out.push(caught(|| {
        let made = match wanted {
            Wanted::Samples => {
                let mut into = vec![0xA5; info.bytes as usize];
                picture.samples(&mut into).map(|()| into)
            }
            Wanted::Rgba8 => picture.rgba8(),
            Wanted::Gray8 => picture.gray8(),
        };
        made.map_or_else(refused, |bytes| hash(&bytes))
    }));
    out
}

/// The limits the library has of its own.
pub fn own_limits() -> (u32, u32, u64) {
    let own = PictureLimits::default();
    (own.width, own.height, own.bytes)
}

pub const PICTURE_PNG: u32 = PNG;

/// A PNG to write, as `codecs_png::PngForm`.
pub struct Written<'a> {
    pub size: (u32, u32),
    pub kind: u32,
    pub bits: u32,
    pub palette: Option<&'a [u8]>,
    pub alphas: Option<&'a [u8]>,
    pub icc: Option<&'a [u8]>,
    pub exif: Option<&'a [u8]>,
}

/// By the `png` crate (`None`), or the `image` crate's encoder, `stored` or by its defaults.
pub fn png_into(
    form: &Written<'_>,
    stored: Option<bool>,
    data: &[u8],
    to: &mut impl Write,
) -> String {
    let form = PngForm {
        size: form.size,
        kind: form.kind,
        bits: form.bits,
        palette: form.palette,
        alphas: form.alphas,
        icc: form.icc,
        exif: form.exif,
    };
    caught(|| {
        let made = match stored {
            None => png_encode(&form, data, to),
            Some(stored) => png_write(&form, stored, data, to),
        };
        made.map_or_else(refused, |()| "written".into())
    })
}
