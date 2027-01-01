//! An 8-bit plane whose filtered rows, `(channels·w + 1)·h` bytes, fill whole
//! 65,535-byte stored blocks (`png_rows8`, `png_rows8_read`). Black-box
//! through the FFI, with `image`'s `PngEncoder` as the writer's oracle:
//! - every one-block size up to 65,534 rows, RGBA and gray, their neighbours
//!   and noise over several blocks: the saved record and the flat PNG are
//!   `PngEncoder`'s, and the document reopens sample for sample;
//! - the tile pool: a contiguous raster written to a skeleton, which the
//!   encoder measures first, and a tiled one rebuilt give the saved file;
//! - releases 0.4.5 to 0.4.10 stated the IDAT's length one block short. The
//!   test makes such files itself ([`shortened`]) as a layer, several layers,
//!   a masked layer in a masked group, a channel and an 8-bit source in an
//!   8-bit and in a typed document; each opens with every sample, saves as a
//!   sound file, and answers a cancel at each checkpoint;
//! - a flat PNG they wrote so, bare or with a profile, metadata and a
//!   resolution before its IDAT, opens as the sound one does;
//! - a file that differs in any one fact of that damage is refused with the
//!   sentence those releases answered, `image`'s own.

use doctored_core::doc::{DrDocument, LayerKind, MaskKind};
use doctored_core::ffi::{
    dr_image_free, dr_image_from_rgba, dr_image_open, dr_image_pixels_rgba, dr_image_save,
    dr_string_free,
};
use doctored_core::ffi_color::{dr_builtin_profile, dr_builtin_profile_len, dr_doc_save_image};
use doctored_core::ffi_doc::{dr_doc_free, dr_doc_open, dr_doc_save_native};
use doctored_core::ffi_precision::{
    dr_precision_doc_free, dr_precision_doc_open, dr_precision_doc_save_native,
};
use doctored_core::ffi_precision_input::dr_precision_doc_from_rgba16;
use doctored_core::ffi_tile_pool::{
    dr_doc_tile_pool_write, dr_tile_pool_free, dr_tile_pool_open, dr_tile_pool_rebuild,
};
use doctored_core::icc::IccProfile;
use doctored_core::job_control::DrJobControl;
use doctored_core::layer_raster::LayerRaster;
use doctored_core::metadata::{Metadata, Resolution};
use doctored_core::pixels::{GrayImage, Luma, Rgba, RgbaImage};
use doctored_core::precision_document::PrecisionDocument;
use doctored_core::precision_image::REFERENCE_WORKING_BYTES;
use doctored_core::retained_source::{SourceEdit, SourceInput};
use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder};
use serde_json::json;
use std::ffi::{c_char, CStr, CString};
use std::path::Path;
use std::ptr;
use std::sync::Arc;
use tempfile::TempDir;

use crate::common::probe::{cancelled_parked_at, reports};
use crate::gray_fixture::chunk;

const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
/// The most data one stored deflate block carries.
const BLOCK: usize = 65_535;
/// A writer's PNG: the IDAT's length, then its zlib stream.
const LENGTH_AT: usize = 33;
const ZLIB_AT: usize = 41;

fn splitmix(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn noise(w: u32, h: u32, seed: u64) -> RgbaImage {
    let mut state = seed;
    let mut out = RgbaImage::new(w, h);
    for p in out.pixels_mut() {
        p.0 = (splitmix(&mut state) as u32).to_le_bytes();
    }
    out
}

fn flat(w: u32, h: u32) -> RgbaImage {
    RgbaImage::from_pixel(w, h, Rgba([0x33, 0x66, 0xCC, 255]))
}

fn gray_noise(w: u32, h: u32, seed: u64) -> GrayImage {
    let mut state = seed;
    GrayImage::from_fn(w, h, |_, _| Luma([splitmix(&mut state) as u8]))
}

/// Every `(w, h)` whose filtered rows are `blocks` whole blocks.
fn whole_blocks(channels: u32, blocks: u32) -> Vec<(u32, u32)> {
    let total = blocks * BLOCK as u32;
    (1..=total)
        .filter(|h| total.is_multiple_of(*h))
        .map(|h| (total / h - 1, h))
        .filter(|(row, _)| *row > 0 && row % channels == 0)
        .map(|(row, h)| (row / channels, h))
        .collect()
}

fn oracle(raw: &[u8], w: u32, h: u32, color: ExtendedColorType) -> Vec<u8> {
    let mut png = Vec::new();
    PngEncoder::new(&mut png)
        .write_image(raw, w, h, color)
        .unwrap();
    png
}

fn rgba(image: &RgbaImage) -> Vec<u8> {
    let (w, h) = image.dimensions();
    oracle(image.as_raw(), w, h, ExtendedColorType::Rgba8)
}

fn gray(plane: &GrayImage) -> Vec<u8> {
    let (w, h) = plane.dimensions();
    oracle(plane.as_raw(), w, h, ExtendedColorType::L8)
}

fn text(pointer: *mut c_char) -> String {
    if pointer.is_null() {
        return String::new();
    }
    let value = unsafe { CStr::from_ptr(pointer) }
        .to_string_lossy()
        .into_owned();
    unsafe { dr_string_free(pointer) };
    value
}

fn c(path: &Path) -> CString {
    CString::new(path.to_str().unwrap()).unwrap()
}

/// The bytes `dr_doc_save_native` writes for `doc`.
fn saved(doc: &DrDocument) -> Vec<u8> {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("saved.doctored");
    let mut error = ptr::null_mut();
    let ok = unsafe { dr_doc_save_native(doc, c(&path).as_ptr(), ptr::null(), &mut error) };
    assert!(ok, "{}", text(error));
    std::fs::read(path).unwrap()
}

/// `dr_doc_open` of a file holding `bytes`; an error without the file's path.
fn opened(bytes: &[u8]) -> Result<Box<DrDocument>, String> {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("opened.doctored");
    std::fs::write(&path, bytes).unwrap();
    let mut error = ptr::null_mut();
    let doc = unsafe { dr_doc_open(c(&path).as_ptr(), ptr::null(), &mut error) };
    if doc.is_null() {
        return Err(text(error).replace(path.to_str().unwrap(), "FILE"));
    }
    Ok(unsafe { Box::from_raw(doc) })
}

/// Every stored sample of `got` equals `want`'s.
fn assert_same(name: &str, want: &DrDocument, got: &DrDocument) {
    assert_eq!(got.layers.len(), want.layers.len(), "{name}: layer count");
    for (index, (a, b)) in want.layers.iter().zip(&got.layers).enumerate() {
        assert!(a.kind == b.kind, "{name}: layer {index} kind");
        assert_eq!(a.name, b.name, "{name}: layer {index} name");
        assert_eq!(a.offset, b.offset, "{name}: layer {index} offset");
        if a.kind == LayerKind::Raster {
            assert!(
                a.pixels.same_bytes(&b.pixels),
                "{name}: layer {index} pixels"
            );
        }
        let mask = |layer: &doctored_core::doc::Layer| {
            let plane = layer.mask.as_ref()?;
            Some((plane.dimensions(), plane.samples()))
        };
        assert!(mask(a) == mask(b), "{name}: layer {index} mask");
        let source = |layer: &doctored_core::doc::Layer| {
            let pixels = layer.retained_source.as_ref()?.asset.rgba8()?;
            Some(pixels.to_contiguous().unwrap())
        };
        assert!(source(a) == source(b), "{name}: layer {index} source");
    }
    assert_eq!(got.channels.len(), want.channels.len(), "{name}: channels");
    for (index, (a, b)) in want.channels.iter().zip(&got.channels).enumerate() {
        assert_eq!(a.name, b.name, "{name}: channel {index} name");
        assert!(
            a.data.samples() == b.data.samples(),
            "{name}: channel {index} samples"
        );
    }
}

/// The `(start, length)` of every PNG record of `file`, by the length before
/// its signature: a u32, or a u64 whose high half is the u32 there.
fn records(file: &[u8]) -> Vec<(usize, usize)> {
    let word = |at: usize| u32::from_le_bytes(file[at..at + 4].try_into().unwrap()) as usize;
    let mut out = Vec::new();
    let mut at = 8;
    while let Some(found) = file[at..].windows(8).position(|w| w == SIGNATURE) {
        let start = at + found;
        let len = match word(start - 4) {
            0 => word(start - 8),
            len => len,
        };
        out.push((start, len));
        at = start + len;
    }
    out
}

fn be(bytes: &[u8], at: usize) -> usize {
    u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) as usize
}

/// Whether the releases wrote `png`'s IDAT length short: whole stored blocks.
fn was_short(png: &[u8]) -> bool {
    let channels = if png[25] == 6 { 4 } else { 1 };
    let filtered = (channels * be(png, 16) + 1) * be(png, 20);
    filtered.is_multiple_of(BLOCK) && png[ZLIB_AT..ZLIB_AT + 2] == [0x78, 0x01] && {
        be(png, LENGTH_AT) == filtered + 5 * (filtered / BLOCK) + 6
    }
}

/// `file` as the releases wrote it: each such record's IDAT length 65,535
/// short, all else the same. Answers how many there were.
fn shortened(file: &[u8]) -> (Vec<u8>, usize) {
    let mut out = file.to_vec();
    let mut count = 0;
    for (start, len) in records(file) {
        let png = &file[start..start + len];
        if was_short(png) {
            let short = (be(png, LENGTH_AT) - BLOCK) as u32;
            out[start + LENGTH_AT..start + LENGTH_AT + 4].copy_from_slice(&short.to_be_bytes());
            count += 1;
        }
    }
    (out, count)
}

/// The file of `doc` with `damaged` records shortened opens with every
/// sample, and saving what it opened writes the sound file again.
fn check_repaired(name: &str, doc: &DrDocument, damaged: usize) {
    let sound = saved(doc);
    let (short, count) = shortened(&sound);
    assert_eq!(count, damaged, "{name}: records the releases wrote short");
    let reopened = opened(&short).unwrap_or_else(|e| panic!("{name}: {e}"));
    assert_same(name, doc, &reopened);
    assert!(
        saved(&reopened) == sound,
        "{name}: saving again is not the sound file"
    );
}

/// `doc`'s one-plane file holds exactly the PNG `want` and reopens; so does
/// the file the releases wrote for it, when they wrote it short.
fn check_plane(name: &str, doc: &DrDocument, record: usize, want: &[u8]) {
    let file = saved(doc);
    let (start, len) = records(&file)[record];
    assert!(
        file[start..start + len] == *want,
        "{name}: differs from PngEncoder's"
    );
    assert_same(name, doc, &opened(&file).unwrap());
    check_repaired(name, doc, usize::from(was_short(want)));
}

#[test]
fn rgba_planes_of_whole_blocks_are_png_encoder_s_and_reopen() {
    let one = whole_blocks(4, 1);
    for size in [
        (1, 13107),
        (4, 3855),
        (21, 771),
        (64, 255),
        (321, 51),
        (1092, 15),
        (5461, 3),
    ] {
        assert!(one.contains(&size), "{size:?}");
    }
    for &(w, h) in &one {
        for (kind, image) in [("flat", flat(w, h)), ("noise", noise(w, h, 7))] {
            let png = rgba(&image);
            assert!(was_short(&png), "{w}x{h} {kind}: one block is stored");
            check_plane(
                &format!("{w}x{h} {kind}"),
                &DrDocument::from_pixels(image),
                0,
                &png,
            );
        }
        for (w, h) in [(w + 1, h), (w - 1, h), (w, h + 1), (w, h - 1)] {
            if w == 0 || h == 0 {
                continue;
            }
            for (kind, image) in [("flat", flat(w, h)), ("noise", noise(w, h, 8))] {
                let png = rgba(&image);
                assert!(!was_short(&png), "{w}x{h} {kind}");
                check_plane(
                    &format!("{w}x{h} {kind}"),
                    &DrDocument::from_pixels(image),
                    0,
                    &png,
                );
            }
        }
    }
}

#[test]
fn rgba_planes_of_several_blocks_are_png_encoder_s_and_reopen() {
    let mut short = 0;
    for blocks in 2..=5 {
        for (w, h) in whole_blocks(4, blocks) {
            for (kind, image) in [("flat", flat(w, h)), ("noise", noise(w, h, 9))] {
                let png = rgba(&image);
                short += usize::from(was_short(&png));
                check_plane(
                    &format!("{w}x{h} {kind}"),
                    &DrDocument::from_pixels(image),
                    0,
                    &png,
                );
            }
        }
    }
    assert!(short >= 20, "{short} planes of several whole blocks");
}

#[test]
fn channels_of_whole_blocks_are_png_encoder_s_and_reopen() {
    let mut sizes = whole_blocks(1, 1);
    for size in [(254, 257), (256, 255), (84, 771), (770, 85), (1284, 51)] {
        assert!(sizes.contains(&size), "{size:?}");
    }
    sizes.extend(whole_blocks(1, 2));
    sizes.extend([(253, 257), (255, 257), (254, 256), (254, 258)]);
    let mut short = 0;
    for (w, h) in sizes {
        let empty = vec![0_u8; (w * h) as usize];
        for (kind, plane) in [
            ("flat", GrayImage::from_raw(w, h, empty).unwrap()),
            ("noise", gray_noise(w, h, 5)),
        ] {
            let png = gray(&plane);
            short += usize::from(was_short(&png));
            // A one-pixel layer, so the channel is the only plane of its size.
            let canvas = DrDocument::from_pixels(RgbaImage::new(w, h));
            let mut doc = canvas
                .add_channel("Alpha 1", plane.as_raw(), w, h, [255, 0, 0], 0.5)
                .unwrap();
            doc.layers[0].pixels = LayerRaster::new(flat(1, 1));
            check_plane(&format!("{w}x{h} {kind}"), &doc, 1, &png);
        }
    }
    assert!(short >= 30, "{short} channels of whole blocks");
}

#[test]
fn flat_pngs_of_whole_blocks_are_png_encoder_s() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("flat.png");
    for (image, w, h) in [(1, 64, 255), (1, 321, 51), (1, 1, 13107), (2, 64, 510)]
        .map(|(seed, w, h)| (noise(w, h, seed), w, h))
        .into_iter()
        .chain([(flat(64, 255), 64, 255), (flat(5461, 3), 5461, 3)])
    {
        let mut error = ptr::null_mut();
        let saved = unsafe {
            let handle = dr_image_from_rgba(image.as_raw().as_ptr(), w, h);
            let ok = dr_image_save(handle, c(&path).as_ptr(), 0, 0, &mut error);
            dr_image_free(handle);
            ok
        };
        assert!(saved, "{w}x{h}: {}", text(error));
        let file = std::fs::read(&path).unwrap();
        assert!(was_short(&file), "{w}x{h} is stored in whole blocks");
        assert!(file == rgba(&image), "{w}x{h}: differs from PngEncoder's");
    }
}

/// `doc` written to a tile pool and rebuilt.
fn rebuilt(doc: &DrDocument) -> Vec<u8> {
    let dir = TempDir::new().unwrap();
    let pool_dir = dir.path().join("pool");
    let (skeleton, native) = (dir.path().join("s"), dir.path().join("n.doctored"));
    let mut error = ptr::null_mut();
    unsafe {
        let pool = dr_tile_pool_open(c(&pool_dir).as_ptr(), &mut error);
        assert!(!pool.is_null(), "{}", text(error));
        let wrote =
            dr_doc_tile_pool_write(doc, pool, c(&skeleton).as_ptr(), ptr::null(), &mut error);
        let ok = wrote
            && dr_tile_pool_rebuild(
                pool,
                c(&skeleton).as_ptr(),
                c(&native).as_ptr(),
                ptr::null(),
                &mut error,
            );
        dr_tile_pool_free(pool);
        assert!(ok, "{}", text(error));
    }
    std::fs::read(native).unwrap()
}

#[test]
fn the_tile_pool_rebuilds_whole_blocks_to_the_saved_file() {
    for image in [flat(64, 255), noise(64, 255, 3), noise(64, 510, 4)] {
        let (w, h) = image.dimensions();
        let tiled = DrDocument::from_pixels(image.clone());
        let file = saved(&tiled);
        assert!(was_short(&file[records(&file)[0].0..]));
        assert!(rebuilt(&tiled) == file, "{w}x{h}: tiled");
        // A contiguous raster goes to the skeleton encoded: measured first,
        // since a skeleton cannot be rewritten.
        let mut contiguous = tiled;
        contiguous.layers[0].pixels = LayerRaster::shared(Arc::new(image));
        assert!(rebuilt(&contiguous) == file, "{w}x{h}: contiguous");
    }
}

fn place(typed: bool) -> SourceEdit {
    let mut edit = json!({"op":"place","source_id":"s","revision_id":"a","name":"Placed",
        "x":0,"y":0});
    if typed {
        edit["depth_conversion"] = json!("convert_fallback");
    }
    SourceEdit::parse(&edit.to_string()).unwrap()
}

/// A canvas whose own size, RGBA and gray, fills no whole blocks.
const CANVAS: (u32, u32) = (330, 260);

fn canvas() -> DrDocument {
    DrDocument::from_pixels(noise(CANVAS.0, CANVAS.1, 1))
}

/// Short layers among sound ones, one in a group, both with a mask, and a
/// placed 8-bit source, whose layer and master are both short.
fn mixed_document() -> DrDocument {
    let source = DrDocument::from_pixels(noise(64, 255, 2));
    let doc = canvas()
        .source_edit(
            Some(&source),
            &place(false),
            REFERENCE_WORKING_BYTES,
            0,
            None,
        )
        .unwrap()
        .unwrap();
    let doc = doc
        .adding_image_layer(1, flat(321, 51), "Strip")
        .unwrap()
        .adding_image_layer(2, noise(50, 40, 3), "Sound")
        .unwrap()
        .adding_image_layer(3, noise(21, 771, 4), "Tall")
        .unwrap()
        .adding_image_layer(4, noise(64, 510, 5), "Two blocks")
        .unwrap();
    let doc = doc
        .set_mask(2, gray_noise(321, 51, 6), (0, 0), false, 0)
        .unwrap();
    let (doc, group, _, _) = doc.group_layers(&[2], "Group").unwrap();
    doc.add_mask(
        group,
        MaskKind::FromSelection(gray_noise(CANVAS.0, CANVAS.1, 7).as_raw()),
    )
    .unwrap()
}

#[test]
fn a_file_of_several_short_records_opens_whole_and_saves_sound() {
    let doc = mixed_document();
    assert!(doc.layers.iter().any(|l| l.kind == LayerKind::Group));
    check_repaired("mixed", &doc, 5);
}

#[test]
fn short_channels_beside_a_short_layer_open_whole() {
    // 84 x 771 fills one block as gray; the 64 x 255 layer one as RGBA.
    let (w, h) = (84, 771);
    let mut doc = DrDocument::from_pixels(noise(w, h, 1))
        .adding_image_layer(0, noise(64, 255, 2), "Short")
        .unwrap();
    for (index, name) in ["One", "Two", "Three"].into_iter().enumerate() {
        let plane = gray_noise(w, h, index as u64);
        doc = doc
            .add_channel(name, plane.as_raw(), w, h, [0, 0, 255], 0.5)
            .unwrap();
    }
    check_repaired("channels", &doc, 4);
}

fn save_typed(doc: &PrecisionDocument, path: &Path) -> Vec<u8> {
    let mut error = ptr::null_mut();
    let ok = unsafe {
        dr_precision_doc_save_native(
            doc,
            c(path).as_ptr(),
            REFERENCE_WORKING_BYTES,
            0,
            ptr::null(),
            &mut error,
        )
    };
    assert!(ok, "{}", text(error));
    std::fs::read(path).unwrap()
}

#[test]
fn a_short_8_bit_source_in_a_typed_document_opens_whole() {
    let (w, h) = (70_u32, 260_u32);
    let samples: Vec<u16> = (0..w * h * 4).map(|i| (i * 977) as u16 | 0xF000).collect();
    let mut profile = vec![0_u8; dr_builtin_profile_len(0)];
    assert!(unsafe { dr_builtin_profile(0, profile.as_mut_ptr(), profile.len()) });
    let mut error = ptr::null_mut();
    let typed = unsafe {
        dr_precision_doc_from_rgba16(
            samples.as_ptr(),
            samples.len(),
            w,
            h,
            profile.as_ptr(),
            profile.len(),
            ptr::null(),
            REFERENCE_WORKING_BYTES,
            0,
            ptr::null(),
            &mut error,
        )
    };
    assert!(!typed.is_null(), "{}", text(error));
    let typed = unsafe { Box::from_raw(typed) };
    let picture = noise(64, 255, 9);
    let input = DrDocument::from_pixels(picture.clone());
    let placed = typed
        .source_edit_input(
            Some(SourceInput::Byte(&input)),
            &place(true),
            REFERENCE_WORKING_BYTES,
            0,
            None,
        )
        .unwrap()
        .unwrap();
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("typed.doctored");
    let sound = save_typed(&placed, &path);
    let (short, count) = shortened(&sound);
    assert_eq!(count, 1, "the 8-bit master");
    std::fs::write(&path, short).unwrap();
    let doc = unsafe {
        dr_precision_doc_open(
            c(&path).as_ptr(),
            REFERENCE_WORKING_BYTES,
            0,
            ptr::null(),
            &mut error,
        )
    };
    assert!(!doc.is_null(), "{}", text(error));
    let doc = unsafe { Box::from_raw(doc) };
    let source = doc.layer(1).unwrap().effective_source().unwrap();
    assert!(source.asset.rgba8().unwrap().to_contiguous().unwrap() == picture);
    assert!(save_typed(&doc, &path) == sound, "saving again");

    // Every checkpoint of the short file's open answers a cancel.
    let (short, _) = shortened(&sound);
    std::fs::write(&path, short).unwrap();
    let open = |token: usize| {
        let mut error = ptr::null_mut();
        let doc = unsafe {
            dr_precision_doc_open(
                c(&path).as_ptr(),
                REFERENCE_WORKING_BYTES,
                0,
                token as *const DrJobControl,
                &mut error,
            )
        };
        let opened = !doc.is_null();
        unsafe { dr_precision_doc_free(doc) };
        (opened, text(error))
    };
    let last = reports(open).last().unwrap().checkpoints;
    for count in 1..=last {
        cancelled_parked_at(count, &|_, _| true, open);
    }
}

#[test]
fn opening_a_short_record_answers_a_cancel_at_every_checkpoint() {
    let doc = DrDocument::from_pixels(noise(64, 510, 1));
    let (short, count) = shortened(&saved(&doc));
    assert_eq!(count, 1);
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("short.doctored");
    std::fs::write(&path, short).unwrap();
    let open = |token: usize| {
        let mut error = ptr::null_mut();
        let doc =
            unsafe { dr_doc_open(c(&path).as_ptr(), token as *const DrJobControl, &mut error) };
        let opened = !doc.is_null();
        unsafe { dr_doc_free(doc) };
        (opened, text(error))
    };
    let last = reports(open).last().unwrap().checkpoints;
    for count in 1..=last {
        cancelled_parked_at(count, &|_, _| true, open);
    }
}

/// `file` with its first PNG record replaced and the u32 before it set.
fn spliced(file: &[u8], png: &[u8]) -> Vec<u8> {
    let (start, len) = records(file)[0];
    let mut out = file[..start - 4].to_vec();
    out.extend((png.len() as u32).to_le_bytes());
    out.extend(png);
    out.extend(&file[start + len..]);
    out
}

/// A short PNG after `edit`, its chunk CRC taken again over the whole stream.
fn resealed(png: &[u8], edit: impl FnOnce(&mut [u8])) -> Vec<u8> {
    let mut out = png.to_vec();
    edit(&mut out);
    let end = out.len() - 16;
    let sealed = chunk(b"IDAT", &out[ZLIB_AT..end]);
    out[end..end + 4].copy_from_slice(&sealed[sealed.len() - 4..]);
    out
}

#[test]
fn a_near_miss_is_refused_as_before() {
    let (w, h) = (64, 510);
    let row = 4 * w as usize + 1;
    let sound = saved(&DrDocument::from_pixels(noise(w, h, 1)));
    let (file, _) = shortened(&sound);
    let (start, len) = records(&sound)[0];
    let png = file[start..start + len].to_vec();
    let stated = be(&png, LENGTH_AT);
    let with_length = |png: &[u8], n: usize| {
        let mut out = png.to_vec();
        out[LENGTH_AT..LENGTH_AT + 4].copy_from_slice(&(n as u32).to_be_bytes());
        out
    };
    let edited = |at: usize, value: u8| {
        let mut out = png.clone();
        out[at] = value;
        out
    };
    // A size one row under two whole blocks, its length short all the same.
    let under = saved(&DrDocument::from_pixels(noise(w, h - 1, 1)));
    let (at, size) = records(&under)[0];
    let under = with_length(&under[at..at + size], be(&under, at + LENGTH_AT) - BLOCK);
    let mut text_chunk = png[..LENGTH_AT].to_vec();
    text_chunk.extend(chunk(b"tEXt", b"Comment\0not the writer's"));
    text_chunk.extend(&png[LENGTH_AT..]);
    // The stated length's own CRC holds, so the length may be right.
    let holds = resealed(&png, |out| {
        let crc = chunk(b"IDAT", &out[ZLIB_AT..ZLIB_AT + stated]);
        out[ZLIB_AT + stated..ZLIB_AT + stated + 4].copy_from_slice(&crc[crc.len() - 4..]);
    });
    let mut longer = png.clone();
    longer.extend(chunk(b"IEND", b""));
    let second = ZLIB_AT + 2 + 5 + BLOCK;
    for (name, png) in [
        ("one byte under", with_length(&png, stated - 1)),
        ("one byte over", with_length(&png, stated + 1)),
        ("two blocks under", with_length(&png, stated - BLOCK)),
        (
            "a changed sample",
            edited(ZLIB_AT + 400, !png[ZLIB_AT + 400]),
        ),
        ("a changed CRC", edited(len - 13, !png[len - 13])),
        ("another size", under),
        ("a chunk before the IDAT", text_chunk),
        ("a record with a second IEND", longer),
        (
            "another zlib header",
            resealed(&png, |p| p[ZLIB_AT + 1] = 0x9C),
        ),
        (
            "an early last block",
            resealed(&png, |p| p[ZLIB_AT + 2] = 1),
        ),
        ("a last block not marked", resealed(&png, |p| p[second] = 0)),
        (
            "a short block",
            resealed(&png, |p| {
                p[second + 1] = 0xFE;
                p[second + 3] = 0x01;
            }),
        ),
        (
            "a filtered row",
            resealed(&png, |p| p[ZLIB_AT + 7 + 3 * row] = 2),
        ),
        ("another IEND", edited(len - 1, 0)),
        ("a CRC that holds where stated", holds),
    ] {
        // What `image` itself says of the PNG, as those releases answered.
        let theirs = image::load_from_memory_with_format(&png, image::ImageFormat::Png)
            .err()
            .unwrap_or_else(|| panic!("{name}: image opens it"));
        assert_eq!(
            opened(&spliced(&file, &png)).err(),
            Some(format!(
                "failed to read document FILE: failed to decode layer pixels: {theirs}"
            )),
            "{name}"
        );
    }
    // A file cut inside the stream, and a record length short as well.
    for cut in [start + 100, start + ZLIB_AT + stated + 50, start + len - 1] {
        assert!(opened(&file[..cut]).is_err(), "cut at {cut}");
    }
    let mut both = file.clone();
    both[start - 4..start].copy_from_slice(&((len - BLOCK) as u32).to_le_bytes());
    assert!(opened(&both).is_err(), "a short record length too");
}

/// `doc`'s flat PNG, as `dr_doc_save_image` writes it.
fn exported(doc: &DrDocument) -> Vec<u8> {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("flat.png");
    let (mut carried, mut error) = (0_u32, ptr::null_mut());
    let ok = unsafe {
        dr_doc_save_image(
            doc,
            ptr::null(),
            c(&path).as_ptr(),
            0,
            90,
            true,
            false,
            &mut carried,
            ptr::null(),
            &mut error,
        )
    };
    assert!(ok, "{}", text(error));
    std::fs::read(path).unwrap()
}

/// Where the first IDAT of `png` starts.
fn idat(png: &[u8]) -> usize {
    let mut at = 8;
    while &png[at + 4..at + 8] != b"IDAT" {
        at += 12 + be(png, at);
    }
    at
}

/// A flat PNG with its IDAT length set.
fn with_idat_length(png: &[u8], n: usize) -> Vec<u8> {
    let at = idat(png);
    let mut out = png.to_vec();
    out[at..at + 4].copy_from_slice(&(n as u32).to_be_bytes());
    out
}

/// The pixels `dr_image_open` answers for a file holding `bytes`.
fn flat_pixels(bytes: &[u8], count: usize) -> Result<Vec<u8>, String> {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("flat.png");
    std::fs::write(&path, bytes).unwrap();
    let mut error = ptr::null_mut();
    unsafe {
        let image = dr_image_open(c(&path).as_ptr(), &mut error);
        if image.is_null() {
            return Err(text(error).replace(path.to_str().unwrap(), "FILE"));
        }
        let pixels = std::slice::from_raw_parts(dr_image_pixels_rgba(image), count).to_vec();
        dr_image_free(image);
        Ok(pixels)
    }
}

/// A document that exports a profile, EXIF, XMP and a resolution.
fn annotated(image: RgbaImage) -> DrDocument {
    let mut doc = DrDocument::from_pixels(image);
    doc.profile = IccProfile::display_p3();
    // A little-endian TIFF packet whose IFD0 holds one entry, Orientation 1.
    let exif: &[u8] = &[
        0x49, 0x49, 0x2A, 0, 8, 0, 0, 0, 1, 0, 0x12, 0x01, 3, 0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0,
    ];
    doc.metadata = Metadata {
        exif: Some(Arc::from(exif)),
        xmp: Some(Arc::from(&b"<x:xmpmeta>probe</x:xmpmeta>"[..])),
        iptc: None,
    };
    doc.resolution = Resolution { x: 300.0, y: 150.0 };
    doc
}

#[test]
fn a_short_flat_png_opens_as_the_sound_one() {
    for (name, doc) in [
        ("plain", DrDocument::from_pixels(flat(321, 51))),
        ("noise", DrDocument::from_pixels(noise(64, 255, 1))),
        ("two blocks", DrDocument::from_pixels(noise(64, 510, 2))),
        ("annotated", annotated(noise(21, 771, 3))),
    ] {
        let sound = exported(&doc);
        let at = idat(&sound);
        assert!(at > LENGTH_AT, "{name}: an export has its profile first");
        let short = with_idat_length(&sound, be(&sound, at) - BLOCK);
        let want = opened(&sound).unwrap();
        let got = opened(&short).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_same(name, &want, &got);
        assert_eq!(want.profile.bytes(), got.profile.bytes(), "{name}: profile");
        assert_eq!(want.metadata, got.metadata, "{name}: metadata");
        assert_eq!(want.resolution, got.resolution, "{name}: resolution");
        let pixels = want.layers[0].pixels.to_contiguous().unwrap().into_raw();
        assert!(
            flat_pixels(&short, pixels.len()).unwrap() == pixels,
            "{name}: dr_image_open"
        );
        assert!(exported(&got) == sound, "{name}: exporting again");
    }
    // With nothing before the IDAT, as `dr_image_save` writes it.
    let image = noise(64, 255, 4);
    let sound = rgba(&image);
    assert_eq!(idat(&sound), LENGTH_AT);
    let short = with_idat_length(&sound, be(&sound, LENGTH_AT) - BLOCK);
    assert!(flat_pixels(&short, image.as_raw().len()).unwrap() == *image.as_raw());
}

#[test]
fn a_flat_png_s_near_miss_is_refused_as_before() {
    let sound = exported(&annotated(noise(64, 255, 1)));
    let at = idat(&sound);
    let stated = be(&sound, at) - BLOCK;
    let short = with_idat_length(&sound, stated);
    let flipped = |at: usize| {
        let mut out = short.clone();
        out[at] = !out[at];
        out
    };
    let mut trailing = short.clone();
    trailing.extend([0; 12]);
    for (name, png) in [
        ("one byte under", with_idat_length(&sound, stated - 1)),
        ("one byte over", with_idat_length(&sound, stated + 1)),
        ("a changed sample", flipped(at + 500)),
        ("a changed block header", flipped(at + 11)),
        ("a changed CRC", flipped(short.len() - 14)),
        ("bytes after IEND", trailing),
        ("a cut file", short[..short.len() - 1].to_vec()),
    ] {
        let theirs = image::load_from_memory_with_format(&png, image::ImageFormat::Png)
            .err()
            .unwrap_or_else(|| panic!("{name}: image opens it"));
        let want = format!("failed to decode FILE: {theirs}");
        assert_eq!(opened(&png).err(), Some(want.clone()), "{name}");
        assert_eq!(flat_pixels(&png, 0).err(), Some(want), "{name}");
    }
}
