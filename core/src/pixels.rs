//! The core's pixel buffers: [`RgbaImage`] and [`GrayImage`], their pixels [`Rgba`] and [`Luma`], the turns, flips, crop
//! and paste of whole buffers, and two plain choices, [`Orientation`] and [`FilterType`]. A leaf: it imports nothing from the crate.
//!
//! They replaced the `image` crate's types of the same names, and keep the names, the answers and the panics of the methods the
//! core and its tests use (`tests/blood_pixels.rs` compares the two). What differs: there is no `Deref` to the samples, which
//! are [`Buffer::as_raw`] and [`Buffer::samples_mut`], and no colour space beside them.
//!
//! - **A `Vec` of components, not of pixels.** `retained_bytes` counts `as_raw().capacity()`, and a codec's `Vec<u8>` whose room
//!   is no multiple of four could not become a `Vec<[u8; 4]>` without a new allocation.
//! - **The buffer may be longer than the picture** ([`Buffer::from_raw`] takes a longer one, as it always has). Pixel readers stop
//!   at `w·h`; `as_raw` and equality see all of it.
//! - The fields are private, and (pointer, length, width, height) stay put while the buffer is not written.

use std::ops::{Index, IndexMut};
use std::slice::{Iter, IterMut};

/// A pixel of four channels, alpha last.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct Rgba<T>(pub [T; 4]);

/// A pixel of one channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct Luma<T>(pub [T; 1]);

mod sealed {
    pub trait Sealed {}
    impl<C> Sealed for [C; 4] {}
    impl<C> Sealed for [C; 1] {}
}

/// The channel counts a [`Buffer`] may have, each with its pixel type. Sealed: its casts rest on `repr(transparent)`.
pub trait Channels: Sized + sealed::Sealed {
    type Pixel: Copy;
    fn pixels(samples: &[Self]) -> &[Self::Pixel];
    fn pixels_mut(samples: &mut [Self]) -> &mut [Self::Pixel];
}

macro_rules! channels {
    ($pixel:ident, $n:literal) => {
        impl<C: Copy> Channels for [C; $n] {
            type Pixel = $pixel<C>;
            #[inline(always)]
            fn pixels(samples: &[Self]) -> &[$pixel<C>] {
                // SAFETY: the pixel is `repr(transparent)` over the array, so length, size and alignment are the same.
                unsafe { std::slice::from_raw_parts(samples.as_ptr().cast(), samples.len()) }
            }
            #[inline(always)]
            fn pixels_mut(samples: &mut [Self]) -> &mut [$pixel<C>] {
                // SAFETY: as above, and the borrow is exclusive.
                unsafe {
                    std::slice::from_raw_parts_mut(samples.as_mut_ptr().cast(), samples.len())
                }
            }
        }
        impl<C> Index<usize> for $pixel<C> {
            type Output = C;
            #[inline(always)]
            fn index(&self, channel: usize) -> &C {
                &self.0[channel]
            }
        }
        impl<C> IndexMut<usize> for $pixel<C> {
            #[inline(always)]
            fn index_mut(&mut self, channel: usize) -> &mut C {
                &mut self.0[channel]
            }
        }
        impl<C> From<[C; $n]> for $pixel<C> {
            fn from(samples: [C; $n]) -> Self {
                Self(samples)
            }
        }
    };
}
channels!(Rgba, 4);
channels!(Luma, 1);

/// A picture of `N` channels a pixel, rows from the top without padding.
#[derive(Debug, PartialEq, Eq)]
pub struct Buffer<C, const N: usize> {
    width: u32,
    height: u32,
    data: Vec<C>,
}

/// Straight RGBA8 (or, where its owner says so, premultiplied).
pub type RgbaImage = Buffer<u8, 4>;
/// One plane of bytes: a mask, a channel.
pub type GrayImage = Buffer<u8, 1>;

/// The pixel type of a [`Buffer`].
pub type PixelOf<C, const N: usize> = <[C; N] as Channels>::Pixel;

impl<C, const N: usize> Buffer<C, N> {
    /// The samples of a `width` by `height` picture; `None` past `usize`.
    fn samples_of(width: u32, height: u32) -> Option<usize> {
        N.checked_mul(width as usize)?.checked_mul(height as usize)
    }

    /// Takes `data` as it is, its room included. `None` when it is too short; a longer one is kept whole.
    pub fn from_raw(width: u32, height: u32, data: Vec<C>) -> Option<Self> {
        (Self::samples_of(width, height)? <= data.len()).then_some(Self {
            width,
            height,
            data,
        })
    }

    /// The samples, with the room they have.
    pub fn into_raw(self) -> Vec<C> {
        self.data
    }

    pub fn as_raw(&self) -> &Vec<C> {
        &self.data
    }

    /// Every sample to write, those past the picture included.
    pub fn samples_mut(&mut self) -> &mut [C] {
        &mut self.data
    }

    #[inline]
    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    #[inline]
    pub fn width(&self) -> u32 {
        self.width
    }

    #[inline]
    pub fn height(&self) -> u32 {
        self.height
    }

    /// A pixel's place in the plane. Panics outside the picture; inside it cannot overflow, as the constructors checked the whole.
    #[inline]
    #[track_caller]
    fn place(&self, x: u32, y: u32) -> usize {
        if x >= self.width || y >= self.height {
            let (at, size) = ((x, y), (self.width, self.height));
            panic!("Image index {at:?} out of bounds {size:?}");
        }
        y as usize * self.width as usize + x as usize
    }

    /// The picture's own samples, without what a longer buffer has after them.
    fn plane(&self) -> &[C] {
        &self.data[..self.width as usize * self.height as usize * N]
    }

    fn plane_mut(&mut self) -> &mut [C] {
        let end = self.width as usize * self.height as usize * N;
        &mut self.data[..end]
    }
}

impl<C: Copy, const N: usize> Clone for Buffer<C, N> {
    /// The copy's room is its length, whatever the room of `self`.
    fn clone(&self) -> Self {
        Self {
            width: self.width,
            height: self.height,
            data: self.data.clone(),
        }
    }

    fn clone_from(&mut self, source: &Self) {
        self.data.clone_from(&source.data);
        (self.width, self.height) = source.dimensions();
    }
}

impl<C: Copy, const N: usize> Buffer<C, N>
where
    [C; N]: Channels,
{
    /// A picture of zeros, its room exactly its samples. Panics when its size overflows `usize`.
    pub fn new(width: u32, height: u32) -> Self
    where
        C: Default,
    {
        let samples = Self::samples_of(width, height)
            .expect("Buffer length in `ImageBuffer::new` overflows usize");
        Self {
            width,
            height,
            data: vec![C::default(); samples],
        }
    }

    pub fn from_pixel(width: u32, height: u32, pixel: PixelOf<C, N>) -> Self
    where
        C: Default,
    {
        let mut out = Self::new(width, height);
        out.pixels_mut().for_each(|p| *p = pixel);
        out
    }

    /// Each pixel from its column and row, in reading order.
    pub fn from_fn(width: u32, height: u32, mut f: impl FnMut(u32, u32) -> PixelOf<C, N>) -> Self
    where
        C: Default,
    {
        let mut out = Self::new(width, height);
        for (x, y, p) in out.enumerate_pixels_mut() {
            *p = f(x, y);
        }
        out
    }

    /// The picture's pixels in reading order.
    pub fn pixels(&self) -> Iter<'_, PixelOf<C, N>> {
        <[C; N]>::pixels(self.plane().as_chunks().0).iter()
    }

    pub fn pixels_mut(&mut self) -> IterMut<'_, PixelOf<C, N>> {
        <[C; N]>::pixels_mut(self.plane_mut().as_chunks_mut().0).iter_mut()
    }

    /// The rows, each its pixels. A picture without columns has none.
    pub fn rows(
        &self,
    ) -> impl ExactSizeIterator<Item = Iter<'_, PixelOf<C, N>>> + DoubleEndedIterator {
        let width = (self.width as usize).max(1);
        self.pixels()
            .as_slice()
            .chunks_exact(width)
            .map(<[_]>::iter)
    }

    /// `(x, y, pixel)` in reading order.
    pub fn enumerate_pixels(
        &self,
    ) -> impl ExactSizeIterator<Item = (u32, u32, &PixelOf<C, N>)> + Clone {
        let width = self.width;
        let mut at = (0, 0);
        self.pixels().map(move |p| {
            let (x, y) = at;
            at = after(at, width);
            (x, y, p)
        })
    }

    pub fn enumerate_pixels_mut(
        &mut self,
    ) -> impl ExactSizeIterator<Item = (u32, u32, &mut PixelOf<C, N>)> {
        let width = self.width;
        let mut at = (0, 0);
        self.pixels_mut().map(move |p| {
            let (x, y) = at;
            at = after(at, width);
            (x, y, p)
        })
    }

    /// Panics outside the picture, as `put_pixel` and an index do.
    #[inline]
    #[track_caller]
    pub fn get_pixel(&self, x: u32, y: u32) -> &PixelOf<C, N> {
        let at = self.place(x, y) * N;
        &<[C; N]>::pixels(self.data[at..at + N].as_chunks().0)[0]
    }

    #[inline]
    #[track_caller]
    pub fn get_pixel_mut(&mut self, x: u32, y: u32) -> &mut PixelOf<C, N> {
        let at = self.place(x, y) * N;
        &mut <[C; N]>::pixels_mut(self.data[at..at + N].as_chunks_mut().0)[0]
    }

    #[inline]
    #[track_caller]
    pub fn put_pixel(&mut self, x: u32, y: u32, pixel: PixelOf<C, N>) {
        *self.get_pixel_mut(x, y) = pixel;
    }
}

/// The place after `(x, y)` in reading order.
#[inline]
fn after((x, y): (u32, u32), width: u32) -> (u32, u32) {
    if x + 1 < width {
        (x + 1, y)
    } else {
        (0, y + 1)
    }
}

impl<C: Copy, const N: usize> Index<(u32, u32)> for Buffer<C, N>
where
    [C; N]: Channels,
{
    type Output = PixelOf<C, N>;
    #[track_caller]
    fn index(&self, (x, y): (u32, u32)) -> &Self::Output {
        self.get_pixel(x, y)
    }
}

impl<C: Copy, const N: usize> IndexMut<(u32, u32)> for Buffer<C, N>
where
    [C; N]: Channels,
{
    #[track_caller]
    fn index_mut(&mut self, (x, y): (u32, u32)) -> &mut Self::Output {
        self.get_pixel_mut(x, y)
    }
}

// ---- whole buffers: turns, flips, crop, paste ----------------------------

/// A new `width` by `height` picture whose pixel at each place is `source`'s at `from(x, y)`.
fn moved<C: Copy + Default, const N: usize>(
    source: &Buffer<C, N>,
    (width, height): (u32, u32),
    from: impl Fn(u32, u32) -> (u32, u32),
) -> Buffer<C, N>
where
    [C; N]: Channels,
{
    Buffer::from_fn(width, height, |x, y| {
        let (x, y) = from(x, y);
        *source.get_pixel(x, y)
    })
}

/// A quarter turn clockwise.
pub fn rotate90<C: Copy + Default, const N: usize>(source: &Buffer<C, N>) -> Buffer<C, N>
where
    [C; N]: Channels,
{
    let (w, h) = source.dimensions();
    moved(source, (h, w), |x, y| (y, h - 1 - x))
}

/// A half turn.
pub fn rotate180<C: Copy + Default, const N: usize>(source: &Buffer<C, N>) -> Buffer<C, N>
where
    [C; N]: Channels,
{
    let (w, h) = source.dimensions();
    moved(source, (w, h), |x, y| (w - 1 - x, h - 1 - y))
}

/// A quarter turn counter-clockwise.
pub fn rotate270<C: Copy + Default, const N: usize>(source: &Buffer<C, N>) -> Buffer<C, N>
where
    [C; N]: Channels,
{
    let (w, h) = source.dimensions();
    moved(source, (h, w), |x, y| (w - 1 - y, x))
}

/// Left for right.
pub fn flip_horizontal<C: Copy + Default, const N: usize>(source: &Buffer<C, N>) -> Buffer<C, N>
where
    [C; N]: Channels,
{
    let (w, h) = source.dimensions();
    moved(source, (w, h), |x, y| (w - 1 - x, y))
}

/// Top for bottom.
pub fn flip_vertical<C: Copy + Default, const N: usize>(source: &Buffer<C, N>) -> Buffer<C, N>
where
    [C; N]: Channels,
{
    let (w, h) = source.dimensions();
    moved(source, (w, h), |x, y| (x, h - 1 - y))
}

/// A copy of the `width` by `height` rectangle at `(x, y)`, clipped to the picture (so it may be empty).
pub fn crop<C: Copy + Default, const N: usize>(
    source: &Buffer<C, N>,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
) -> Buffer<C, N>
where
    [C; N]: Channels,
{
    let (w, h) = source.dimensions();
    let (x, y) = (x.min(w), y.min(h));
    let size = (width.min(w - x), height.min(h - y));
    moved(source, size, |px, py| (x + px, y + py))
}

/// Writes `top` over `bottom` with its corner at `(x, y)`, clipped to `bottom`: every channel is replaced, nothing is blended.
pub fn replace<C: Copy, const N: usize>(
    bottom: &mut Buffer<C, N>,
    top: &Buffer<C, N>,
    x: i64,
    y: i64,
) where
    [C; N]: Channels,
{
    let (across, skip_x) = overlap(x, top.width, bottom.width);
    let (down, skip_y) = overlap(y, top.height, bottom.height);
    for py in down.clone() {
        for px in across.clone() {
            let from = (skip_x + (px - across.start), skip_y + (py - down.start));
            bottom.put_pixel(px, py, *top.get_pixel(from.0, from.1));
        }
    }
}

/// The places along one side of `bottom` that `top`, laid from `at` on, covers, and the first place of `top` among them.
fn overlap(at: i64, top: u32, bottom: u32) -> (std::ops::Range<u32>, u32) {
    let inside = |v: i64, side: u32| v.clamp(0, i64::from(side)) as u32;
    let end = at.saturating_add(i64::from(top));
    (
        inside(at, bottom)..inside(end, bottom),
        inside(at.saturating_neg(), top),
    )
}

// ---- plain choices -------------------------------------------------------

/// Each row the other way round, in place.
fn mirror<C: Copy + Default, const N: usize>(picture: &mut Buffer<C, N>)
where
    [C; N]: Channels,
{
    let width = (picture.width as usize).max(1);
    let rows = picture.pixels_mut().into_slice().chunks_exact_mut(width);
    rows.for_each(<[_]>::reverse);
}

/// `source` turned as `orientation` says: a quarter turn into a new buffer, anything else in place.
pub fn oriented<C: Copy + Default, const N: usize>(
    mut source: Buffer<C, N>,
    orientation: Orientation,
) -> Buffer<C, N>
where
    [C; N]: Channels,
{
    use Orientation::*;
    match orientation {
        Rotate90 | Rotate90FlipH => source = rotate90(&source),
        Rotate270 | Rotate270FlipH => source = rotate270(&source),
        // Every pixel the other way round; for a flip, each row then back.
        Rotate180 | FlipVertical => source.pixels_mut().into_slice().reverse(),
        NoTransforms | FlipHorizontal => {}
    }
    if matches!(
        orientation,
        FlipHorizontal | FlipVertical | Rotate90FlipH | Rotate270FlipH
    ) {
        mirror(&mut source);
    }
    source
}

/// A resize's filter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FilterType {
    Nearest,
    Triangle,
    CatmullRom,
    Gaussian,
    Lanczos3,
}

/// How a file says its stored picture is turned to be seen: the eight values of the EXIF and TIFF tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Orientation {
    NoTransforms,
    /// A quarter turn clockwise.
    Rotate90,
    Rotate180,
    /// A quarter turn counter-clockwise.
    Rotate270,
    FlipHorizontal,
    FlipVertical,
    /// A quarter turn clockwise, then left for right.
    Rotate90FlipH,
    /// A quarter turn counter-clockwise, then left for right.
    Rotate270FlipH,
}

impl Orientation {
    /// From the tag's value, 1 to 8.
    pub fn from_exif(value: u8) -> Option<Self> {
        Some(match value {
            1 => Self::NoTransforms,
            2 => Self::FlipHorizontal,
            3 => Self::Rotate180,
            4 => Self::FlipVertical,
            5 => Self::Rotate90FlipH,
            6 => Self::Rotate90,
            7 => Self::Rotate270FlipH,
            8 => Self::Rotate270,
            _ => return None,
        })
    }

    /// The tag's value.
    pub fn to_exif(self) -> u8 {
        match self {
            Self::NoTransforms => 1,
            Self::FlipHorizontal => 2,
            Self::Rotate180 => 3,
            Self::FlipVertical => 4,
            Self::Rotate90FlipH => 5,
            Self::Rotate90 => 6,
            Self::Rotate270FlipH => 7,
            Self::Rotate270 => 8,
        }
    }
}
