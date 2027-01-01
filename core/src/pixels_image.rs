//! The one place the core's [`pixels`](crate::pixels) meet the `image` crate's, until the codec crate has its file formats,
//! its resize and its blur (4b-3 to 4b-7, `designs/blood-port-codecs.md`). Nothing here copies a plane: a buffer is
//! handed over as the `Vec` it is, and what `image` only reads is lent to it.

use image::imageops;
use image::metadata::Orientation as ImageOrientation;
use image::ImageBuffer;

use crate::pixels::{FilterType, GrayImage, Orientation, RgbaImage};

/// A buffer `image` can read where it lies, and one that takes over what `image` made.
pub(crate) trait Shared: Sized {
    type Pixel: image::Pixel<Subpixel = u8> + 'static;
    fn lent(&self) -> ImageBuffer<Self::Pixel, &[u8]>;
    fn taken(made: ImageBuffer<Self::Pixel, Vec<u8>>) -> Self;
}

macro_rules! shared {
    ($ours:ident, $pixel:ident) => {
        impl Shared for $ours {
            type Pixel = image::$pixel<u8>;
            fn lent(&self) -> ImageBuffer<Self::Pixel, &[u8]> {
                let (w, h) = self.dimensions();
                ImageBuffer::from_raw(w, h, self.as_raw().as_slice()).expect("same samples")
            }
            fn taken(made: ImageBuffer<Self::Pixel, Vec<u8>>) -> Self {
                made.into()
            }
        }
        impl From<image::$ours> for $ours {
            fn from(image: image::$ours) -> Self {
                let (w, h) = image.dimensions();
                Self::from_raw(w, h, image.into_raw()).expect("same samples")
            }
        }
        impl From<$ours> for image::$ours {
            fn from(image: $ours) -> Self {
                let (w, h) = image.dimensions();
                Self::from_raw(w, h, image.into_raw()).expect("same samples")
            }
        }
    };
}
shared!(RgbaImage, Rgba);
shared!(GrayImage, Luma);

/// `image`'s resize, over the samples where they lie.
pub(crate) fn resize<B: Shared>(source: &B, w: u32, h: u32, filter: FilterType) -> B {
    B::taken(imageops::resize(&source.lent(), w, h, filter.into()))
}

impl From<FilterType> for imageops::FilterType {
    fn from(filter: FilterType) -> Self {
        match filter {
            FilterType::Nearest => Self::Nearest,
            FilterType::Triangle => Self::Triangle,
            FilterType::CatmullRom => Self::CatmullRom,
            FilterType::Gaussian => Self::Gaussian,
            FilterType::Lanczos3 => Self::Lanczos3,
        }
    }
}

impl From<ImageOrientation> for Orientation {
    fn from(orientation: ImageOrientation) -> Self {
        match orientation {
            ImageOrientation::NoTransforms => Self::NoTransforms,
            ImageOrientation::Rotate90 => Self::Rotate90,
            ImageOrientation::Rotate180 => Self::Rotate180,
            ImageOrientation::Rotate270 => Self::Rotate270,
            ImageOrientation::FlipHorizontal => Self::FlipHorizontal,
            ImageOrientation::FlipVertical => Self::FlipVertical,
            ImageOrientation::Rotate90FlipH => Self::Rotate90FlipH,
            ImageOrientation::Rotate270FlipH => Self::Rotate270FlipH,
        }
    }
}

impl From<Orientation> for ImageOrientation {
    fn from(orientation: Orientation) -> Self {
        match orientation {
            Orientation::NoTransforms => Self::NoTransforms,
            Orientation::Rotate90 => Self::Rotate90,
            Orientation::Rotate180 => Self::Rotate180,
            Orientation::Rotate270 => Self::Rotate270,
            Orientation::FlipHorizontal => Self::FlipHorizontal,
            Orientation::FlipVertical => Self::FlipVertical,
            Orientation::Rotate90FlipH => Self::Rotate90FlipH,
            Orientation::Rotate270FlipH => Self::Rotate270FlipH,
        }
    }
}
