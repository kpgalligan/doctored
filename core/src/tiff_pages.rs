//! Multipage TIFF: which images in a TIFF's directory chain are pages,
//! which pages open as layers, the sentences that say what was left out, and
//! the patch that makes ONE page "the file" for every one-page reader.
//!
//! # The mechanism
//!
//! Every offset in a TIFF is absolute, so a file whose header points at IFD
//! *n* and whose IFD *n* links to nothing is a valid one-page TIFF of page
//! *n*. [`with_page`] writes exactly those two fields into the buffer the open
//! already owns, runs the caller's ordinary one-page open over it, and writes
//! the original bytes back, error paths included. So the flat decoder, the
//! 16-bit codec, the float seam, the metadata scan, orientation, the profile
//! and the spot reader each read one page under their own unchanged rules,
//! and no decoder gains a page parameter. (`tiff_directory::Overlay` patches
//! a STREAM the `tiff` decoder reads; every reader here takes a byte slice,
//! so the owned buffer itself is patched.)
//!
//! The byte open, the typed open (RGB, float and CMYK) and the 8/16-bit
//! Grayscale and Lab Color opens take pages this way (`doc_tiff_pages`).
//! The Indexed Color and Bitmap opens read the first image alone, as each
//! of those documents holds one layer.
//!
//! # What is a page
//!
//! An image in the main chain (SubIFDs are never walked) that has strip or
//! tile offsets, whose NewSubfileType (254) has neither bit 0 (a
//! reduced-resolution copy) nor bit 2 (a transparency mask) set, and whose
//! SubfileType (255) is not 2 (reduced resolution). One more image is not a
//! page: the uncompressed Exif thumbnail, the second and last image of a file
//! whose first page carries an Exif IFD (34665), with no NewSubfileType of
//! its own and smaller than that page both ways. Images that are not pages
//! are neither opened nor mentioned. When no image qualifies, the first
//! image is page 1, which is how the file opened before.
//!
//! # Which pages open
//!
//! Page 1 always does, under the open's own rules, and sets the canvas,
//! profile, metadata, resolution and depth. A later page opens as a layer
//! when its header matches page 1's in everything a layer cannot carry for
//! itself: the bit depth and sample format of its samples, its photometric
//! interpretation, and its ICC profile (both absent, or byte-equal), and it
//! carries no extra channel besides alpha. Each other page is named with its
//! reason ([`Pages::notes`]). The decision reads headers only, so the typed
//! open's import warnings and the byte open's import report say the same.
//! At most `MAX_PAGES` pages, holding at most
//! `drdc::MAX_DRDC_TOTAL_LAYER_PIXELS` pixels together, open; the rest are
//! named. A walk that meets a loop, an unreadable directory or more than
//! `MAX_IFDS` images stops there and says so; the pages before it open.
//!
//! The walk, the verdicts and the patch are Blood's (`blood/tiff_pages.blood`); the sentences are here.

use crate::blood;
use crate::blood_host::Lists;

/// Pages opened at most: one layer each, the native layer limit
/// (`drdc::MAX_DRDC_LAYERS`, the typed `precision_render::MAX_RECORDS`).
const MAX_PAGES: usize = 1024;

/// One page: its image's place in the chain, where that image's directory starts and where its next-image link lives,
/// its size, and its verdict: 0 when it opens, or a reason's code and the two facts its sentence states.
struct Page {
    index: usize,
    offset: usize,
    link: usize,
    size: (u32, u32),
    verdict: [usize; 3],
}

/// The pages of one TIFF and what opens of them (module doc).
pub(crate) struct Pages {
    big: bool,
    /// Page *n* is `pages[n - 1]`.
    pages: Vec<Page>,
    /// Page numbers that open as layers, page 1 first.
    admitted: Vec<usize>,
    /// (page number, reason) for each page that does not.
    skipped: Vec<(usize, String)>,
    /// The page the walk stopped after, and why, when it stopped early.
    stopped: Option<(usize, &'static str)>,
}

/// The chain of `bytes` when there is anything to do with it: `None` for a
/// file that is not a TIFF, whose first directory is unreadable, or that
/// holds exactly one image and ends cleanly — each of which opens exactly
/// as it did before this module.
pub(crate) fn read(bytes: &[u8]) -> Option<Pages> {
    let (mut stopped, mut big) = (0, false);
    let most = crate::drdc::MAX_DRDC_TOTAL_LAYER_PIXELS;
    let (answer, lists) =
        Lists::taken(|context| blood::tiff_pages(bytes, most, &mut stopped, &mut big, context))
            .ok()?;
    if answer != blood::DONE {
        return None;
    }
    let rows = lists.counts.as_chunks::<8>().0;
    let pages: Vec<Page> = rows
        .iter()
        .map(|&[index, offset, link, width, height, code, a, b]| Page {
            index,
            offset,
            link,
            size: (width as u32, height as u32),
            verdict: [code, a, b],
        })
        .collect();
    let stopped = match stopped {
        0 => None,
        1 => Some("it lists more images than are read"),
        2 => Some("its list of images loops back on itself"),
        _ => Some("its list of images ends in a damaged entry"),
    };
    let numbered = || (1..).zip(&pages);
    let admitted = numbered().filter(|(_, page)| page.verdict[0] == 0);
    let admitted = admitted.map(|(number, _)| number).collect();
    let skipped = numbered().filter_map(|(number, page)| Some((number, reason(page.verdict)?)));
    let skipped = skipped.collect();
    let stopped = stopped.map(|why| (pages.len(), why));
    Some(Pages {
        big,
        pages,
        admitted,
        skipped,
        stopped,
    })
}

/// Why a page with this verdict cannot be a layer of page 1's document, or `None`.
fn reason([code, page, first]: [usize; 3]) -> Option<String> {
    let photometric = |v: usize| photometric_name(u16::try_from(v).ok());
    Some(match code {
        0 => return None,
        1 => format!("its samples are {page}-bit and page 1's are {first}-bit"),
        2 => "its samples are not all one bit depth".into(),
        3 => format!(
            "its samples are {} and page 1's are {}",
            format_name(page),
            format_name(first)
        ),
        4 => format!(
            "it is {} and page 1 is {}",
            photometric(page),
            photometric(first)
        ),
        5 => "it has no colour profile and page 1 has one".into(),
        6 => "it has a colour profile and page 1 has none".into(),
        7 => "its colour profile differs from page 1's".into(),
        8 => "it carries an extra channel besides alpha".into(),
        9 => format!("a document holds at most {MAX_PAGES} layers"),
        _ => "the document's layers would hold more pixels than a document can".into(),
    })
}

impl Pages {
    /// How many pages the file has, by the module's rule.
    pub(crate) fn count(&self) -> usize {
        self.pages.len()
    }

    /// The page numbers that open as layers, page 1 first.
    pub(crate) fn admitted(&self) -> &[usize] {
        &self.admitted
    }

    /// Whether page 1 is the file's first image. The Grayscale and Lab
    /// Color opens, and the app's source tests that choose them, read the
    /// first image, so they take pages only when it is page 1.
    pub(crate) fn first_image_is_page_one(&self) -> bool {
        self.pages[0].index == 0
    }

    /// Page `number`'s size.
    pub(crate) fn size(&self, number: usize) -> (u32, u32) {
        self.pages[number - 1].size
    }

    /// The sentences an open that takes every admitted page reports: the
    /// skipped pages, grouped by reason; the pages whose size differs from
    /// the canvas; a walk that stopped early; and, when more than one page
    /// opened, what the layers are.
    pub(crate) fn notes(&self) -> Vec<String> {
        let mut notes = self.skipped_notes();
        let canvas = self.size(1);
        let other: Vec<usize> = self.admitted[1..]
            .iter()
            .copied()
            .filter(|&n| self.size(n) != canvas)
            .collect();
        if !other.is_empty() {
            let (w, h) = canvas;
            notes.push(format!(
                "{} {} a different size from page 1 ({w} × {h}, the canvas) and {} at the canvas's top-left corner.",
                pages_phrase(&other),
                if other.len() == 1 { "is" } else { "are" },
                if other.len() == 1 { "sits" } else { "sit" },
            ));
        }
        if self.admitted.len() > 1 {
            let opened = if self.admitted.len() == self.count() {
                format!("The file's {} pages", self.count())
            } else {
                format!(
                    "{} of the file's {} pages",
                    self.admitted.len(),
                    self.count()
                )
            };
            notes.push(format!(
                "{opened} opened as layers named by page number, page 1 at the bottom; only Page 1 is visible."
            ));
        }
        notes
    }

    fn skipped_notes(&self) -> Vec<String> {
        let mut notes = Vec::new();
        let mut reasons: Vec<&String> = Vec::new();
        for (_, reason) in &self.skipped {
            if !reasons.contains(&reason) {
                reasons.push(reason);
            }
        }
        for reason in reasons {
            let numbers: Vec<usize> = self
                .skipped
                .iter()
                .filter(|(_, r)| r == reason)
                .map(|(n, _)| *n)
                .collect();
            notes.push(format!(
                "{} {} not opened: {reason}.",
                pages_phrase(&numbers),
                if numbers.len() == 1 { "was" } else { "were" },
            ));
        }
        if let Some(stop) = self.stop_note() {
            notes.push(stop);
        }
        notes
    }

    fn stop_note(&self) -> Option<String> {
        let (after, why) = self.stopped?;
        Some(format!(
            "The file is damaged after page {after}: {why}, so no image after it was read."
        ))
    }
}

fn format_name(format: usize) -> String {
    match format {
        1 => "unsigned integers".into(),
        2 => "signed integers".into(),
        3 => "floating point".into(),
        other => format!("of sample format {other}"),
    }
}

fn photometric_name(photometric: Option<u16>) -> String {
    match photometric {
        Some(0) => "grayscale with white at zero".into(),
        Some(1) => "grayscale".into(),
        Some(2) => "RGB".into(),
        Some(3) => "indexed colour".into(),
        Some(4) => "a transparency mask".into(),
        Some(5) => "CMYK".into(),
        Some(6) => "YCbCr".into(),
        Some(8) => "CIE Lab".into(),
        Some(9) => "ICC Lab".into(),
        Some(10) => "ITU Lab".into(),
        Some(other) => format!("of photometric interpretation {other}"),
        None => "of no stated photometric interpretation".into(),
    }
}

/// "Page 3", "Pages 2 and 5", "Pages 2–4, 7 and 9".
fn pages_phrase(numbers: &[usize]) -> String {
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for &n in numbers {
        match runs.last_mut() {
            Some((_, end)) if *end + 1 == n => *end = n,
            _ => runs.push((n, n)),
        }
    }
    let parts: Vec<String> = runs
        .iter()
        .map(|&(a, b)| {
            if a == b {
                a.to_string()
            } else {
                format!("{a}–{b}")
            }
        })
        .collect();
    let single = numbers.len() == 1;
    let list = match parts.as_slice() {
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
        [] => String::new(),
    };
    format!("{} {list}", if single { "Page" } else { "Pages" })
}

/// Runs `open` over `bytes` with page `number` made the file's only page
/// (module doc), then restores the bytes it changed, whatever `open`
/// returned.
pub(crate) fn with_page<R>(
    bytes: &mut [u8],
    pages: &Pages,
    number: usize,
    open: impl FnOnce(&[u8]) -> R,
) -> R {
    let page = &pages.pages[number - 1];
    let mut saved = [0; 16];
    blood::tiff_page_lay(bytes, pages.big, page.offset, page.link, &mut saved);
    let result = open(bytes);
    blood::tiff_page_restore(bytes, pages.big, page.link, &saved);
    result
}
