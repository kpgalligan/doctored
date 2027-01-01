//! The PSD records, File Info's carriers and the tile pool, for `core/tests/blood_{psd_records,file_info,tile_pool}.rs`:
//! each through its own adapter under plain types.

use crate::blood;
use crate::blood_host::Lists;
use crate::file_info::{self, FileInfo};
use crate::path_geometry::{PathShape, SubpathOp};
use crate::psd_comp_records as comps;
use crate::psd_descriptor::{listed, Hear};
use crate::psd_framing as framing;
use crate::psd_path_records as paths;
use crate::psd_spot_records as spots;
use crate::tile_pool_codec as codec;

// --------------------------------------------------------- the PSD records --

pub fn rle_rows(plane: &[u8], rows: usize, large: bool) -> Result<Vec<&[u8]>, String> {
    framing::rle_rows(plane, rows, large)
}

pub fn validate_packbits(bytes: &[u8], width: usize) -> Result<(), String> {
    framing::validate_packbits(bytes, width)
}

pub fn unpack_packbits(bytes: &[u8], width: usize) -> Result<Vec<u8>, String> {
    framing::unpack_packbits(bytes, width)
}

pub fn cmls(shmd: &[u8]) -> Result<Option<&[u8]>, String> {
    comps::cmls(shmd)
}

/// A decoded path: its shape, whether it starts from all pixels, whether a word is unknown, and its words.
pub type Path = (PathShape, bool, bool, Vec<i16>);

fn path(d: paths::Decoded) -> Path {
    (d.shape, d.inverted, d.unheld, d.operations)
}

pub fn path_decode(bytes: &[u8], canvas: (u32, u32)) -> Result<Path, String> {
    paths::decode(bytes, canvas).map(path)
}

pub fn path_encode(
    shape: &PathShape,
    canvas: (u32, u32),
    inverted: bool,
) -> Result<Vec<u8>, String> {
    paths::encode(shape, canvas, inverted)
}

pub fn uniform_ops(shape: &PathShape) -> Option<SubpathOp> {
    paths::uniform_ops(shape)
}

pub fn vmsk_decode(body: &[u8], canvas: (u32, u32)) -> Result<(Path, u32), String> {
    paths::decode_vmsk(body, canvas).map(|(d, flags)| (path(d), flags))
}

pub fn vmsk_encode(shape: &PathShape, canvas: (u32, u32), flags: u32) -> Result<Vec<u8>, String> {
    paths::encode_vmsk(shape, canvas, flags)
}

pub fn clipping_decode(body: &[u8]) -> Option<(&[u8], &[u8])> {
    paths::decode_clipping(body)
}

pub fn clipping_encode(name: &[u8], tail: &[u8]) -> Option<Vec<u8>> {
    paths::encode_clipping(name, tail)
}

pub fn clipping_kept(tail: &[u8]) -> Vec<u8> {
    paths::kept_clipping_tail(tail)
}

pub fn clipping_flatness(tail: &[u8]) -> f64 {
    paths::clipping_flatness(tail)
}

pub fn clipping_with_flatness(tail: &[u8], flatness: f64) -> Result<Vec<u8>, String> {
    paths::clipping_tail_with_flatness(tail, flatness)
}

/// A saved channel: its name, colour space, colour words, opacity and kind.
pub type Saved = (String, u16, [u16; 4], u16, u8);

pub fn read_saved(
    pascal: Option<&[u8]>,
    unicode: Option<&[u8]>,
    display: Option<&[u8]>,
    count: usize,
    merged_alpha: bool,
) -> Result<Vec<Saved>, String> {
    let held = u32::from(pascal.is_some())
        | u32::from(unicode.is_some()) << 1
        | u32::from(display.is_some()) << 2;
    let bodies = [pascal, unicode, display].map(Option::unwrap_or_default);
    let lists = listed(|context, refusal| {
        let [pascal, unicode, display] = bodies;
        blood::spot_read_saved(
            pascal,
            unicode,
            display,
            held,
            count,
            merged_alpha,
            context,
            refusal,
        )
    })?;
    let mut hear = Hear::new(&lists);
    let mut out = Vec::new();
    while !hear.is_done() {
        let (name, space) = (hear.text(), hear.word() as u16);
        let color = std::array::from_fn(|_| hear.word() as u16);
        out.push((name, space, color, hear.word() as u16, hear.word() as u8));
    }
    Ok(out)
}

pub fn spot_lab(color_space: u16, color: [u16; 4], opacity: u16) -> Option<([f64; 3], u8)> {
    let mut display = spots::DisplayInfo::default();
    (display.color_space, display.color, display.opacity) = (color_space, color, opacity);
    let (mut lab, mut solidity, mut found) = ([0.0; 3], 0, false);
    blood::spot_lab(&[display], &mut lab, &mut solidity, &mut found);
    found.then_some((lab, solidity))
}

pub fn spot_resources(inks: &[(&str, [f64; 3], u8)], transparency: bool) -> Vec<u8> {
    spots::encode_resources(inks, transparency)
}

pub fn stored_run(run: &mut [u8], sixteen: bool) {
    spots::stored_run(run, sixteen);
}

pub fn stored_words(run: &[u16], eight: bool) -> Vec<u8> {
    spots::stored_words(run, eight)
}

// --------------------------------------------------------------- File Info --

pub fn xmp_find(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    let (mut out, mut found) = (0, false);
    blood::xmp_find(haystack, needle, from, &mut out, &mut found);
    found.then_some(out)
}

pub fn xmp_attribute_value(blob: &[u8], after: usize) -> Option<std::ops::Range<usize>> {
    let (mut start, mut end, mut found) = (0, 0, false);
    blood::xmp_attribute_value(blob, after, &mut start, &mut end, &mut found);
    found.then_some(start..end)
}

pub fn xmp_skip_space(blob: &[u8], at: usize) -> usize {
    let mut out = 0;
    blood::xmp_skip_space(blob, at, &mut out);
    out
}

pub fn info_entries(body: &[u8], start: usize) -> Vec<(bool, String)> {
    let read = |context| blood::info_list_items(body, start, context);
    let (_, lists) = Lists::taken(read).unwrap();
    let mut from = 0;
    let mut items = Vec::new();
    for item in lists.counts.as_chunks::<2>().0 {
        let text = String::from_utf8_lossy(&lists.bytes[from..item[1]]).into_owned();
        items.push((item[0] != 0, text));
        from = item[1];
    }
    items
}

pub fn info_unescaped(raw: &[u8]) -> String {
    let (mut out, mut count) = (vec![0; raw.len()], 0);
    blood::info_unescaped(raw, &mut out, &mut count);
    String::from_utf8_lossy(&out[..count]).into_owned()
}

/// What a packet states: creator, copyright, description and keywords.
pub type Stated = (
    Option<Vec<String>>,
    Option<String>,
    Option<String>,
    Option<Vec<String>>,
);

/// What the XMP packet (0), the 8BIM run (1) or the EXIF packet (2) states.
fn stated(packet: &[u8], which: u32) -> Stated {
    let (_, lists) = Lists::taken(|context| blood::info_fields(packet, which, context)).unwrap();
    let file_info::Stated(creator, copyright, description, keywords) =
        file_info::Stated::read(&lists);
    (creator, copyright, description, keywords)
}

pub fn xmp_fields(packet: &[u8]) -> Stated {
    stated(packet, 0)
}

pub fn iim_fields(run: &[u8]) -> Stated {
    stated(run, 1)
}

pub fn iim_dropped(run: &[u8]) -> Option<Vec<u8>> {
    let mut found = false;
    let left = Lists::bytes(|context| blood::info_iim_dropped(run, &mut found, context));
    found.then_some(left)
}

pub fn exif_fields(blob: &[u8]) -> Stated {
    stated(blob, 2)
}

pub fn exif_written(blob: &[u8], info: &FileInfo) -> Option<Vec<u8>> {
    let laid = info.edit().laid();
    let mut found = false;
    let packet = Lists::bytes(|context| {
        let (text, ends, counts) = (&laid.text, &laid.ends, &laid.counts);
        blood::info_exif_written(blob, text, ends, counts, &mut found, context)
    });
    found.then_some(packet)
}

// ----------------------------------------------------------- the tile pool --

pub fn pool_shuffle(bytes: &[u8], element: usize) -> Vec<u8> {
    codec::shuffle(bytes, element)
}

pub fn pool_unshuffle(planes: &[u8], element: usize) -> Vec<u8> {
    codec::unshuffle(planes, element)
}

pub fn deflate_zlib(bytes: &[u8], level: u8) -> Vec<u8> {
    crate::codecs::deflate(bytes, level, crate::codecs::ZLIB)
}

pub fn inflate_zlib_exact(encoded: &[u8], expected: usize) -> Result<Vec<u8>, String> {
    crate::psd_zip::inflate_zlib_exact(encoded, expected)
}

/// The key a [`crate::sha256::Sha256`] makes of `parts`, one `update` each.
pub fn digest_of(parts: &[&[u8]]) -> [u8; 32] {
    let mut hasher = crate::sha256::Sha256::new();
    parts.iter().for_each(|part| hasher.update(part));
    hasher.finish()
}
