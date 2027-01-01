//! Between the core's pixel buffers and the `image` crate's, for tests that write a fixture with `image`, read a file back with
//! it, or take one of its operations as an oracle. Nothing is copied.

use doctored_core::pixels::{GrayImage, RgbaImage};
use image::{ImageBuffer, ImageFormat, ImageResult};

/// A core buffer as `image`'s, where it lies.
#[allow(dead_code)] // No test file calls them all.
pub trait ImageCrate {
    type Pixel: image::Pixel<Subpixel = u8>;
    fn lent(&self) -> ImageBuffer<Self::Pixel, &[u8]>;
    /// The buffer itself as `image`'s.
    fn theirs(self) -> ImageBuffer<Self::Pixel, Vec<u8>>;
    /// `image`'s own file of these pixels, in the format the path's extension names.
    fn save(&self, path: impl AsRef<std::path::Path>) -> ImageResult<()>;
    fn write_to<W: std::io::Write + std::io::Seek>(
        &self,
        out: &mut W,
        format: ImageFormat,
    ) -> ImageResult<()>;
}

/// An `image` buffer as the core's.
#[allow(dead_code)]
pub trait Ours {
    type Buffer;
    fn ours(self) -> Self::Buffer;
}

macro_rules! between {
    ($buffer:ident, $pixel:ident) => {
        impl ImageCrate for $buffer {
            type Pixel = image::$pixel<u8>;
            fn lent(&self) -> ImageBuffer<Self::Pixel, &[u8]> {
                ImageBuffer::from_raw(self.width(), self.height(), self.as_raw().as_slice())
                    .expect("the same samples")
            }
            fn theirs(self) -> ImageBuffer<Self::Pixel, Vec<u8>> {
                let (width, height) = self.dimensions();
                ImageBuffer::from_raw(width, height, self.into_raw()).expect("the same samples")
            }
            fn save(&self, path: impl AsRef<std::path::Path>) -> ImageResult<()> {
                self.lent().save(path)
            }
            fn write_to<W: std::io::Write + std::io::Seek>(
                &self,
                out: &mut W,
                format: ImageFormat,
            ) -> ImageResult<()> {
                self.lent().write_to(out, format)
            }
        }
        impl Ours for image::$buffer {
            type Buffer = $buffer;
            fn ours(self) -> $buffer {
                let (width, height) = self.dimensions();
                $buffer::from_raw(width, height, self.into_raw()).expect("the same samples")
            }
        }
    };
}
between!(RgbaImage, Rgba);
between!(GrayImage, Luma);
