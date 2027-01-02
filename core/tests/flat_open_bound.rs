//! The flat open's bound (`dr_image::decoded`): a picture is refused before
//! its pixels are allocated when the samples its header states and the RGBA8
//! picture made of them are together over the process working limit.
//! Black-box through `dr_image_open` and `dr_doc_open`.
//!
//! An allocation the system refuses aborts the process, and the working limit
//! belongs to the whole process, so every file here is opened in a child: this
//! binary again, running [`child`] alone.
//!
//! - Every container the open sniffs refuses a vast stated size by its name.
//! - The bound is exact: a real file of each container opens with the working
//!   limit at its two pictures' bytes, and is refused one byte below.
//! - At the default 2 GiB, one column decides for a header alone.
//! - A picture over the 100-megapixel edit limit still opens.

use std::ffi::c_char;
use std::io::Cursor;
use std::path::Path;
use std::process::Command;
use std::ptr;

use doctored_core::ffi::{dr_image_free, dr_image_open};
use doctored_core::ffi_doc::{
    dr_doc_free, dr_doc_height, dr_doc_layer_image, dr_doc_open, dr_doc_width,
};
use doctored_core::ffi_resources::dr_set_process_working_limit;
use image::{DynamicImage, ImageFormat, Rgb, Rgba, RgbaImage};
use tempfile::TempDir;

use crate::common::{cpath, img_dims, img_pixels, take_err_string};

const FILE: &str = "DR_FLAT_OPEN_BOUND_FILE";
const LIMIT: &str = "DR_FLAT_OPEN_BOUND_LIMIT";
const REFUSAL: &str = "Memory limit exceeded";

/// The child's whole work, and nothing in an ordinary run: opens the named
/// file both ways under the stated limit and writes what came back beside it,
/// `<file>.said` with `opened <w>x<h>` or the refusal, `<file>.rgba` with a
/// small picture's pixels.
#[test]
fn child() {
    let Some(file) = std::env::var_os(FILE) else {
        return;
    };
    if let Ok(limit) = std::env::var(LIMIT) {
        assert!(dr_set_process_working_limit(limit.parse().unwrap()));
    }
    let path = Path::new(&file);
    let name = cpath(path);
    let mut err: *mut c_char = ptr::null_mut();
    let image = unsafe { dr_image_open(name.as_ptr(), &mut err) };
    let bare = if image.is_null() {
        take_err_string(err)
    } else {
        let (w, h) = img_dims(image);
        unsafe { dr_image_free(image) };
        format!("opened {w}x{h}")
    };
    let mut err: *mut c_char = ptr::null_mut();
    let doc = unsafe { dr_doc_open(name.as_ptr(), ptr::null(), &mut err) };
    let said = if doc.is_null() {
        take_err_string(err)
    } else {
        let (w, h) = unsafe { (dr_doc_width(doc), dr_doc_height(doc)) };
        if u64::from(w) * u64::from(h) < 1 << 20 {
            let layer = unsafe { dr_doc_layer_image(doc, 0) };
            std::fs::write(path.with_extension("rgba"), img_pixels(layer)).unwrap();
            unsafe { dr_image_free(layer) };
        }
        unsafe { dr_doc_free(doc) };
        format!("opened {w}x{h}")
    };
    assert_eq!(bare, said, "the two opens");
    std::fs::write(path.with_extension("said"), said).unwrap();
}

/// What a child said of `bytes`, and the pixels it opened; an `Err` names how
/// the child ended when it did not finish.
fn open_in_child(
    dir: &TempDir,
    name: &str,
    bytes: &[u8],
    limit: Option<u64>,
) -> Result<(String, Vec<u8>), String> {
    let file = dir.path().join(format!("{name}.bin"));
    std::fs::write(&file, bytes).unwrap();
    let said = file.with_extension("said");
    let _ = std::fs::remove_file(&said);
    let this = module_path!().split_once("::").unwrap().1;
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", &format!("{this}::child")])
        .env(FILE, &file);
    if let Some(limit) = limit {
        command.env(LIMIT, limit.to_string());
    }
    let out = command.output().unwrap();
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        let line = stderr.lines().next().unwrap_or_default();
        return Err(format!("the child ended with {}: {line}", out.status));
    }
    let pixels = std::fs::read(file.with_extension("rgba")).unwrap_or_default();
    let said = std::fs::read_to_string(&said).map_err(|e| format!("no answer: {e}"))?;
    Ok((said, pixels))
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], body: &[u8]) {
    out.extend((body.len() as u32).to_be_bytes());
    let from = out.len();
    out.extend(kind);
    out.extend(body);
    let crc = crc32fast::hash(&out[from..]);
    out.extend(crc.to_be_bytes());
}

/// A PNG of a header, `gAMA` when asked, and a compressed stream that holds
/// no row.
fn png(w: u32, h: u32, depth: u8, colour: u8, gamma: bool) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut header = [w.to_be_bytes(), h.to_be_bytes()].concat();
    header.extend([depth, colour, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &header);
    if gamma {
        chunk(&mut out, b"gAMA", &45455u32.to_be_bytes());
    }
    chunk(&mut out, b"IDAT", &[0x78, 0x01, 0x03, 0, 0, 0, 0, 1]);
    chunk(&mut out, b"IEND", &[]);
    out
}

/// A little-endian TIFF of one RGB strip that holds three bytes.
fn tiff(w: u32, h: u32, depth: u32) -> Vec<u8> {
    let mut out = b"II*\0\x08\0\0\0".to_vec();
    let entries: [(u16, u16, u32, u32); 10] = [
        (256, 4, 1, w),
        (257, 4, 1, h),
        (258, 3, 3, 134),
        (259, 3, 1, 1),
        (262, 3, 1, 2),
        (273, 4, 1, 140),
        (277, 3, 1, 3),
        (278, 4, 1, h),
        (279, 4, 1, 3),
        (284, 3, 1, 1),
    ];
    out.extend((entries.len() as u16).to_le_bytes());
    for (tag, kind, count, value) in entries {
        out.extend(tag.to_le_bytes());
        out.extend(kind.to_le_bytes());
        out.extend(count.to_le_bytes());
        out.extend(value.to_le_bytes());
    }
    out.extend(0u32.to_le_bytes());
    assert_eq!(out.len(), 134);
    for _ in 0..3 {
        out.extend((depth as u16).to_le_bytes());
    }
    out.extend([1, 2, 3]);
    out
}

/// An icon whose one entry is `png`.
fn ico(png: &[u8]) -> Vec<u8> {
    let mut out = vec![0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 1, 0, 32, 0];
    out.extend((png.len() as u32).to_le_bytes());
    out.extend(22u32.to_le_bytes());
    out.extend(png);
    out
}

/// A DXT1 surface with no block.
fn dds(w: u32, h: u32) -> Vec<u8> {
    let mut words = [0u32; 31];
    words[0] = 124;
    words[1] = 0x1007;
    (words[2], words[3]) = (h, w);
    (words[18], words[19]) = (32, 4);
    words[20] = u32::from_le_bytes(*b"DXT1");
    words[26] = 0x1000;
    let mut out = b"DDS ".to_vec();
    out.extend(words.iter().flat_map(|v| v.to_le_bytes()));
    out
}

/// `image` as `format` writes it.
fn encoded(image: &DynamicImage, format: ImageFormat) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    image.write_to(&mut out, format).unwrap();
    out.into_inner()
}

fn picture() -> RgbaImage {
    RgbaImage::from_fn(64, 48, |x, y| {
        Rgba([(x * 4) as u8, (y * 5) as u8, (x + y) as u8, 255])
    })
}

/// A WebP whose extended header states a `w` x `h` canvas over a small
/// lossless picture.
fn webp(w: u32, h: u32) -> Vec<u8> {
    let small = encoded(&DynamicImage::ImageRgba8(picture()), ImageFormat::WebP);
    let mut body = b"WEBPVP8X\x0a\0\0\0\0\0\0\0".to_vec();
    body.extend(&(w - 1).to_le_bytes()[..3]);
    body.extend(&(h - 1).to_le_bytes()[..3]);
    body.extend(&small[12..]);
    let mut out = b"RIFF".to_vec();
    out.extend((body.len() as u32).to_le_bytes());
    out.extend(body);
    out
}

/// A real file of `format` with the stated size written over.
fn restated(format: ImageFormat, patches: impl Fn(&[u8]) -> Vec<(usize, Vec<u8>)>) -> Vec<u8> {
    let rgb = DynamicImage::ImageRgba8(picture()).to_rgb8();
    let mut bytes = encoded(&DynamicImage::ImageRgb8(rgb), format);
    for (at, value) in patches(&bytes) {
        bytes[at..at + value.len()].copy_from_slice(&value);
    }
    bytes
}

/// One file of every container `image` sniffs (a CMYK JPEG or TIFF has the
/// gate's own pixel limit), each stating more than any Mac holds or, where
/// the format or its reader stops short of that, the most it takes.
fn vast() -> Vec<(&'static str, Vec<u8>)> {
    const SIDE: u32 = 1 << 24;
    let side = [SIDE.to_be_bytes(), SIDE.to_be_bytes()].concat();
    // QOI's own reader stops at 400 million pixels.
    let qoi = [
        b"qoif".to_vec(),
        [19_999u32.to_be_bytes(); 2].concat(),
        vec![3, 0, 0, 0, 0, 0],
    ]
    .concat();
    let farbfeld = [b"farbfeld".to_vec(), side, vec![0; 8]].concat();
    vec![
        ("png8", png(SIDE, SIDE, 8, 2, false)),
        ("png16", png(SIDE, SIDE, 16, 6, false)),
        ("png-gray-gamma", png(SIDE, SIDE, 8, 0, true)),
        ("tiff8", tiff(SIDE, SIDE, 8)),
        ("tiff16", tiff(SIDE, SIDE, 16)),
        ("ico", ico(&png(SIDE, SIDE, 8, 6, false))),
        ("dds", dds(SIDE, SIDE)),
        ("pnm", format!("P6\n{SIDE} {SIDE}\n255\n").into_bytes()),
        ("qoi", qoi),
        ("farbfeld", farbfeld),
        ("webp", webp(65_535, 65_536)),
        (
            "jpeg",
            restated(ImageFormat::Jpeg, |bytes| {
                let frame = bytes.windows(2).position(|w| w == [0xff, 0xc0]).unwrap();
                vec![(frame + 5, vec![0xff; 4])]
            }),
        ),
        (
            "bmp",
            restated(ImageFormat::Bmp, |_| {
                vec![(18, [65_535u32.to_le_bytes(); 2].concat())]
            }),
        ),
        (
            "gif",
            restated(ImageFormat::Gif, |_| vec![(6, vec![0xff; 4])]),
        ),
    ]
}

/// Every container refuses a vast stated size in the open's own words, with
/// nothing allocated for it: the child ends by itself.
#[test]
fn every_container_refuses_a_vast_stated_size() {
    let dir = TempDir::new().unwrap();
    let mut wrong = Vec::new();
    for (name, bytes) in vast() {
        let expected = format!(
            "failed to decode {}: {REFUSAL}",
            dir.path().join(format!("{name}.bin")).display()
        );
        match open_in_child(&dir, name, &bytes, None) {
            Ok((said, _)) if said == expected => {}
            Ok((said, _)) => wrong.push(format!("{name}: {said}")),
            Err(end) => wrong.push(format!("{name}: {end}")),
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The bound is the decoded picture's bytes and the RGBA8 picture's: a real
/// file of each container opens, its pixels what was encoded, with the
/// working limit at exactly that, and is refused one byte below.
#[test]
fn the_bound_is_the_two_pictures_bytes() {
    let rgba = picture();
    let eight = DynamicImage::ImageRgb8(DynamicImage::ImageRgba8(rgba.clone()).to_rgb8());
    let gray = DynamicImage::ImageLuma8(image::GrayImage::from_fn(64, 48, |x, y| {
        image::Luma([(x * 3 + y) as u8])
    }));
    let sixteen = DynamicImage::ImageRgb16(image::ImageBuffer::from_fn(64, 48, |x, y| {
        Rgb([x as u16 * 1028, y as u16 * 1285, (x + y) as u16 * 257])
    }));
    let icon = DynamicImage::ImageRgba8(rgba.clone());
    // (name, picture, container, decoded bytes a pixel, exact pixels)
    let cases = [
        ("png8", &eight, ImageFormat::Png, 3, true),
        ("png-gray", &gray, ImageFormat::Png, 1, true),
        ("png16", &sixteen, ImageFormat::Png, 6, true),
        ("tiff8", &eight, ImageFormat::Tiff, 3, true),
        ("tiff16", &sixteen, ImageFormat::Tiff, 6, true),
        ("webp", &eight, ImageFormat::WebP, 3, true),
        ("bmp", &eight, ImageFormat::Bmp, 3, true),
        ("pnm", &eight, ImageFormat::Pnm, 3, true),
        ("qoi", &eight, ImageFormat::Qoi, 3, true),
        ("ico", &icon, ImageFormat::Ico, 4, true),
        ("gif", &icon, ImageFormat::Gif, 4, false),
        ("jpeg", &eight, ImageFormat::Jpeg, 3, false),
        ("jpeg-gray", &gray, ImageFormat::Jpeg, 1, false),
    ];
    let dir = TempDir::new().unwrap();
    for (name, source, format, decoded, exact) in cases {
        let bytes = encoded(source, format);
        let need = 64 * 48 * (decoded + 4);
        let (said, pixels) = open_in_child(&dir, name, &bytes, Some(need)).unwrap();
        assert_eq!(said, "opened 64x48", "{name}");
        if exact {
            assert!(pixels == source.to_rgba8().into_raw(), "{name}: pixels");
        }
        let (said, _) = open_in_child(&dir, name, &bytes, Some(need - 1)).unwrap();
        assert!(said.ends_with(REFUSAL), "{name}: {said}");
    }
}

/// At the default limit of 2 GiB an 8-bit RGB picture may state 306,783,378
/// pixels. The header alone decides: 30,678 x 10,000 goes on to its missing
/// rows and one more column is refused.
#[test]
fn a_header_alone_decides_at_the_default_limit() {
    let dir = TempDir::new().unwrap();
    let say = |w: u32| {
        open_in_child(&dir, "edge", &png(w, 10_000, 8, 2, false), None)
            .unwrap()
            .0
    };
    let under = say(30_678);
    assert!(
        under.starts_with("failed to decode") && !under.ends_with(REFUSAL),
        "{under}"
    );
    assert!(say(30_679).ends_with(REFUSAL));
}

/// A picture over the 100-megapixel edit limit opens: it can be cropped and
/// exported.
#[test]
fn a_picture_over_the_edit_limit_opens() {
    let dir = TempDir::new().unwrap();
    let flat = DynamicImage::ImageLuma8(image::GrayImage::new(10_001, 10_000));
    let bytes = encoded(&flat, ImageFormat::Png);
    let (said, _) = open_in_child(&dir, "large", &bytes, None).unwrap();
    assert_eq!(said, "opened 10001x10000");
}
