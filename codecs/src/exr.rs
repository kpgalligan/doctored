//! OpenEXR, both ways: a file's headers as they stand, the colours of its first part that has them, and one part of RGBA
//! written. Pixels come and go as runs of a row, so that no caller needs them all in one piece. The `exr` crate does the
//! rest, on a pool of threads that it makes for each file.

use std::ffi::c_void;
use std::io::{Cursor, Error as IoError, Result as IoResult, Seek, SeekFrom, Write};
use std::sync::atomic::{AtomicBool, Ordering};

use ::exr::block::chunk::TileCoordinates;
use ::exr::block::{BlockIndex, UncompressedBlock};
use ::exr::error::{Error, Result, UnitResult};
use ::exr::image::read::layers::{ChannelsReader, ReadChannels};
use ::exr::image::write::channels::{ChannelsWriter, WritableChannels};
use ::exr::image::{Blocks, Encoding, Image, SpecificChannels};
use ::exr::math::{RoundingMode, Vec2};
use ::exr::meta::attribute::{
    ChannelList, Chromaticities, Compression, LevelMode, LineOrder, SampleType,
};
use ::exr::meta::header::Header;
use ::exr::meta::MetaData;
use ::exr::prelude::{f16, ReadLayers, WritableImage};

use crate::{
    bytes, freed, guarded, handle, lent, refused, DrcBytes, DrcSink, DONE, F16, F32, REFUSED,
};

/// A caller's pixels, a run of a row at a time: `count` of them from the one at `x`, `y`, each 4 samples, red, green, blue
/// and alpha. A read hands the samples over in `samples`, as floats, one call after another; a write asks for them there, in
/// the type it writes, from any thread and perhaps from several at once. Anything but [`DONE`] ends the codec's call, whose
/// refusal then has no text worth reading: only the caller knows why. It may not unwind.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct DrcRuns {
    pub context: *mut c_void,
    pub run: unsafe extern "C" fn(
        context: *mut c_void,
        x: usize,
        y: usize,
        count: usize,
        samples: *mut c_void,
    ) -> u32,
}

// SAFETY: the caller's promise, above.
unsafe impl Sync for DrcRuns {}

impl DrcRuns {
    fn run(&self, at: Vec2<usize>, count: usize, samples: *mut c_void) -> bool {
        // SAFETY: the caller's own call, with its context and a buffer of `count` pixels.
        unsafe { (self.run)(self.context, at.x(), at.y(), count, samples) == DONE }
    }

    /// A whole row.
    pub(crate) fn row(&self, y: usize, count: usize, samples: *mut c_void) -> bool {
        self.run(Vec2(0, y), count, samples)
    }
}

// ---- read -------------------------------------------------------------------

/// A file and, once they are read, its headers.
pub struct DrcExr {
    file: &'static [u8],
    meta: Option<MetaData>,
}

impl DrcExr {
    fn header(&self, part: usize) -> &Header {
        &self.meta().headers[part]
    }

    fn meta(&self) -> &MetaData {
        self.meta
            .as_ref()
            .expect("an OpenEXR file's headers are read first")
    }
}

/// The file `data`, which has to outlast the handle. Nothing is read yet.
#[no_mangle]
pub unsafe extern "C" fn drc_exr_new(data: *const u8, len: usize) -> *mut DrcExr {
    let file = unsafe { lent(data, len) };
    handle(DrcExr { file, meta: None })
}

#[no_mangle]
pub unsafe extern "C" fn drc_exr_free(exr: *mut DrcExr) {
    unsafe { freed(exr) };
}

/// Reads the headers, and says in `parts` how many there are.
#[no_mangle]
pub unsafe extern "C" fn drc_exr_headers(
    exr: *mut DrcExr,
    parts: *mut usize,
    error: *mut DrcBytes,
) -> u32 {
    guarded(|| {
        let exr = unsafe { &mut *exr };
        match MetaData::read_from_buffered(Cursor::new(exr.file), false) {
            Ok(meta) => {
                unsafe { parts.write(meta.headers.len()) };
                exr.meta = Some(meta);
                DONE
            }
            Err(e) => unsafe { refused(error, e) },
        }
    })
}

/// The library's own check of all the headers together, without which it decodes nothing.
#[no_mangle]
pub unsafe extern "C" fn drc_exr_check(exr: *const DrcExr, error: *mut DrcBytes) -> u32 {
    guarded(|| {
        let headers = unsafe { &(*exr).meta().headers };
        match MetaData::validate(headers, false) {
            Ok(_) => DONE,
            Err(e) => unsafe { refused(error, e) },
        }
    })
}

/// A part's header: whether its data is deep; the size and the place of its data window and of the file's display window;
/// the shape of a pixel; whether the file states chromaticities, and those, as x and y of red, green, blue and white; and
/// whether the part has a name.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DrcExrPart {
    pub width: u64,
    pub height: u64,
    pub display_width: u64,
    pub display_height: u64,
    pub x: i32,
    pub y: i32,
    pub display_x: i32,
    pub display_y: i32,
    pub pixel_aspect: f32,
    pub chromaticities: [f32; 8],
    pub chromatic: u32,
    pub deep: u32,
    pub named: u32,
}

#[no_mangle]
pub unsafe extern "C" fn drc_exr_part(
    exr: *const DrcExr,
    part: usize,
    out: *mut DrcExrPart,
) -> u32 {
    guarded(|| {
        let header = unsafe { (*exr).header(part) };
        let (own, shared) = (&header.own_attributes, &header.shared_attributes);
        let (at, display) = (own.layer_position, shared.display_window);
        let stated = shared.chromaticities.map(|c| {
            let [r, g, b, w] = [c.red, c.green, c.blue, c.white];
            [r.x(), r.y(), g.x(), g.y(), b.x(), b.y(), w.x(), w.y()]
        });
        let told = DrcExrPart {
            width: header.layer_size.width() as u64,
            height: header.layer_size.height() as u64,
            display_width: display.size.width() as u64,
            display_height: display.size.height() as u64,
            x: at.x(),
            y: at.y(),
            display_x: display.position.x(),
            display_y: display.position.y(),
            pixel_aspect: shared.pixel_aspect,
            chromaticities: stated.unwrap_or_default(),
            chromatic: stated.is_some().into(),
            deep: header.deep.into(),
            named: own.layer_name.is_some().into(),
        };
        unsafe { out.write(told) };
        DONE
    })
}

/// A part's name, handed over; `out` stays as it is when it has none.
#[no_mangle]
pub unsafe extern "C" fn drc_exr_name(exr: *const DrcExr, part: usize, out: *mut DrcBytes) -> u32 {
    guarded(|| {
        let own = unsafe { &(*exr).header(part).own_attributes };
        if let Some(name) = &own.layer_name {
            unsafe { bytes::give(out, name.to_string().into_bytes()) };
        }
        DONE
    })
}

/// Says in `found` whether a part has a channel whose name is exactly the text `name`.
#[no_mangle]
pub unsafe extern "C" fn drc_exr_channel(
    exr: *const DrcExr,
    part: usize,
    name: *const u8,
    len: usize,
    found: *mut u32,
) -> u32 {
    guarded(|| {
        let (header, name) = unsafe { ((*exr).header(part), lent(name, len)) };
        let name = std::str::from_utf8(name).expect("a channel's name as text");
        let has = named(header, name).is_some();
        unsafe { found.write(has.into()) };
        DONE
    })
}

/// Where in a pixel's bytes the channel `name` is, and what its samples are.
fn named(header: &Header, name: &str) -> Option<(usize, SampleType)> {
    let mut channels = header.channels.channels_with_byte_offset();
    let (at, channel) = channels.find(|(_, channel)| channel.name.eq(name))?;
    Some((at, channel.sample_type))
}

/// Decodes the first part with channels named R, G and B, at its largest level, each sample as a float, and hands it to
/// `runs`: an alpha of 1 where the part has no A. `width` and `height` are what the caller made room for; a part of
/// another size is decoded for its faults alone. `size` is the part's own width and height.
#[no_mangle]
pub unsafe extern "C" fn drc_exr_rgba(
    exr: *const DrcExr,
    width: usize,
    height: usize,
    runs: *const DrcRuns,
    size: *mut [usize; 2],
    error: *mut DrcBytes,
) -> u32 {
    guarded(|| {
        let (file, runs) = unsafe { ((*exr).file, *runs) };
        let size_of = Vec2(width, height);
        let read = Rgba {
            size: size_of,
            runs,
        };
        let read = read.first_valid_layer().all_attributes();
        match read.from_buffered(Cursor::new(file)) {
            Ok(image) => {
                let Vec2(width, height) = image.layer_data.size;
                unsafe { size.write([width, height]) };
                DONE
            }
            Err(e) => unsafe { refused(error, e) },
        }
    })
}

/// What is read of a part.
struct Rgba {
    size: Vec2<usize>,
    runs: DrcRuns,
}

/// The same once the part is found: its four channels, and the caller's runs where the part is of the caller's size.
struct RgbaReader {
    channels: [Option<(usize, SampleType)>; 4],
    runs: Option<DrcRuns>,
}

impl<'s> ReadChannels<'s> for Rgba {
    type Reader = RgbaReader;

    fn create_channels_reader(&'s self, header: &Header) -> Result<RgbaReader> {
        let channels = ["R", "G", "B", "A"].map(|name| named(header, name));
        // The library passes over a part that answers so, and has its own words when none is left.
        if header.deep || channels[..3].iter().any(Option::is_none) {
            return Err(Error::Invalid("no colours in this part".into()));
        }
        let runs = (header.layer_size == self.size).then_some(self.runs);
        Ok(RgbaReader { channels, runs })
    }
}

impl ChannelsReader for RgbaReader {
    type Channels = ();

    fn filter_block(&self, tile: TileCoordinates) -> bool {
        tile.is_largest_resolution_level()
    }

    fn read_block(&mut self, header: &Header, block: UncompressedBlock) -> UnitResult {
        let Some(runs) = self.runs else {
            return Ok(());
        };
        let width = block.index.pixel_size.width();
        let mut row = vec![[0.0, 0.0, 0.0, 1.0]; width];
        let lines = block
            .data
            .chunks_exact(header.channels.bytes_per_pixel * width);
        for (y, line) in lines.enumerate() {
            for (c, channel) in self.channels.iter().enumerate() {
                let Some((at, kind)) = *channel else { continue };
                let samples = &line[at * width..][..kind.bytes_per_sample() * width];
                match kind {
                    SampleType::F16 => {
                        widen(samples, &mut row, c, |b| f16::from_ne_bytes(b).to_f32())
                    }
                    SampleType::F32 => widen(samples, &mut row, c, f32::from_ne_bytes),
                    SampleType::U32 => {
                        widen(samples, &mut row, c, |b| u32::from_ne_bytes(b) as f32)
                    }
                }
            }
            let at = block.index.pixel_position + Vec2(0, y);
            if !runs.run(at, width, row.as_mut_ptr().cast()) {
                return Err(Error::Aborted);
            }
        }
        Ok(())
    }

    fn into_channels(self) {}
}

/// One channel's samples of a row, each of `N` bytes, among its pixels.
fn widen<const N: usize>(from: &[u8], row: &mut [[f32; 4]], c: usize, of: impl Fn([u8; N]) -> f32) {
    for (sample, pixel) in from.as_chunks::<N>().0.iter().zip(row) {
        pixel[c] = of(*sample);
    }
}

// ---- written ----------------------------------------------------------------

/// Writes `width` × `height` pixels, which `runs` gives, as a file of one part into `sink`, which has to seek: the channels R, G, B
/// and A of `sample`, [`F16`] or [`F32`], ZIP over 16 rows at a time, in order from the top, and `chromaticities`, 8 floats as
/// [`DrcExrPart`]'s.
#[no_mangle]
pub unsafe extern "C" fn drc_exr_write(
    width: usize,
    height: usize,
    sample: u32,
    chromaticities: *const f32,
    count: usize,
    runs: *const DrcRuns,
    sink: *const DrcSink,
    error: *mut DrcBytes,
) -> u32 {
    guarded(|| {
        let (runs, sink) = unsafe { (*runs, *sink) };
        assert_eq!(count, 8, "chromaticities are 8 numbers");
        let stated = unsafe { &*chromaticities.cast::<[[f32; 2]; 4]>() };
        let [red, green, blue, white] = stated.map(|[x, y]| Vec2(x, y));
        let refused_run = AtomicBool::new(false);
        let given = Given {
            half: match sample {
                F16 => true,
                F32 => false,
                other => panic!("no OpenEXR samples of type {other} are written here"),
            },
            runs,
            refused: &refused_run,
        };
        let encoding = Encoding {
            compression: Compression::ZIP16,
            blocks: Blocks::ScanLines,
            line_order: LineOrder::Increasing,
        };
        let mut image = Image::from_encoded_channels((width, height), encoding, given);
        image.attributes.chromaticities = Some(Chromaticities {
            red,
            green,
            blue,
            white,
        });
        let to = Stopped {
            sink,
            refused: &refused_run,
        };
        match image.write().to_buffered(to) {
            Ok(()) if refused_run.load(Ordering::Acquire) => REFUSED,
            Ok(()) => DONE,
            Err(e) => unsafe { refused(error, e) },
        }
    })
}

/// The caller's pixels as the library's channels. What fills a block cannot fail, so a run the caller refused is left empty and
/// noted in `refused`, and the writer takes nothing from then on ([`Stopped`]).
struct Given<'a> {
    half: bool,
    runs: DrcRuns,
    refused: &'a AtomicBool,
}

/// The same with where each channel lies in a pixel's bytes: red, green, blue, alpha.
struct GivenWriter<'a> {
    given: &'a Given<'a>,
    places: [usize; 4],
}

impl<'s> WritableChannels<'s> for Given<'_> {
    type Writer = GivenWriter<'s>;

    /// The library's own list for RGBA.
    fn infer_channel_list(&self) -> ChannelList {
        if self.half {
            let none = f16::ZERO;
            SpecificChannels::rgba(|_: Vec2<usize>| (none, none, none, none)).infer_channel_list()
        } else {
            SpecificChannels::rgba(|_: Vec2<usize>| (0f32, 0f32, 0f32, 0f32)).infer_channel_list()
        }
    }

    fn infer_level_modes(&self) -> (LevelMode, RoundingMode) {
        (LevelMode::Singular, RoundingMode::Down)
    }

    fn create_writer(&'s self, header: &Header) -> GivenWriter<'s> {
        let place = |name| named(header, name).expect("a channel this list has").0;
        let places = ["R", "G", "B", "A"].map(place);
        GivenWriter {
            given: self,
            places,
        }
    }
}

impl ChannelsWriter for GivenWriter<'_> {
    fn extract_uncompressed_block(&self, header: &Header, block: BlockIndex) -> Vec<u8> {
        let width = block.pixel_size.width();
        let line_bytes = width * header.channels.bytes_per_pixel;
        let mut out = vec![0; block.pixel_size.height() * line_bytes];
        // A pixel's four samples are as many of these as one sample has bytes, and lie right for either type.
        let mut row = vec![0u32; line_bytes / 4];
        // Blocks are still asked for until the writer is next used.
        if self.given.refused.load(Ordering::Acquire) {
            return out;
        }
        for (y, line) in out.chunks_exact_mut(line_bytes).enumerate() {
            let at = block.pixel_position + Vec2(0, y);
            if !self.given.runs.run(at, width, row.as_mut_ptr().cast()) {
                self.given.refused.store(true, Ordering::Release);
                break;
            }
            // SAFETY: numbers, every byte of which is written.
            let pixels = unsafe { lent(row.as_ptr().cast(), line_bytes) };
            if self.given.half {
                spread::<2>(pixels, width, self.places, line);
            } else {
                spread::<4>(pixels, width, self.places, line);
            }
        }
        out
    }
}

/// A row's pixels, of samples of `N` bytes, as a line of a block: one channel after another.
fn spread<const N: usize>(pixels: &[u8], width: usize, places: [usize; 4], line: &mut [u8]) {
    let samples = pixels.as_chunks::<N>().0;
    for (c, place) in places.into_iter().enumerate() {
        let channel = line[place * width..][..N * width].as_chunks_mut::<N>().0;
        for (to, pixel) in channel.iter_mut().zip(samples.as_chunks::<4>().0) {
            *to = pixel[c];
        }
    }
}

/// The caller's writer, which fails once the caller has refused a run.
struct Stopped<'a> {
    sink: DrcSink,
    refused: &'a AtomicBool,
}

impl Write for Stopped<'_> {
    fn write(&mut self, data: &[u8]) -> IoResult<usize> {
        if self.refused.load(Ordering::Acquire) {
            return Err(IoError::other("the pixels were not given"));
        }
        self.sink.write(data)
    }

    fn flush(&mut self) -> IoResult<()> {
        self.sink.flush()
    }
}

impl Seek for Stopped<'_> {
    fn seek(&mut self, to: SeekFrom) -> IoResult<u64> {
        self.sink.seek(to)
    }
}
