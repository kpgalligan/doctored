//! Whether a TIFF carries Photoshop's layer block WITH LAYERS in it (tag
//! 37724, `tiff_layers`' module doc), whatever the file's byte order, its
//! form (classic or BigTIFF), colour model, depth and sample format.
//!
//! [`has_layer_block`] is the question File ▸ Save asks of a TIFF a document
//! was opened FLAT from (`dr_tiff_has_layer_block`). `tiff_layers::has_layers`
//! answers only for the files the layered open reads; every other file with
//! the tag (a 32-bit file that is not float RGB, Palette, a 16-bit float,
//! BigTIFF) opens flat, as does a
//! readable one opened with Open Flattened or by an agent without
//! `psd_mode`, or a little-endian one whose records the layered open
//! refuses (`tiff_layers_order`). Writing the flat image over such a file
//! would erase layers the document does not hold.
//!
//! **A block holds layers** when one of its `Layr`, `Lr16` or `Lr32` entries
//! has a body whose first two bytes, the i16 record count, are not both zero.
//! Zero is the same two bytes in either byte order, so the answer does not
//! depend on how the records after the count are laid out, in a model the
//! layered open reads or one it does not. Each entry's signature says its order
//! (`8BIM` big-endian, `MIB8` little-endian: `ByteOrder.code` of `blood/tiff_layers.blood`), and its
//! key and length are read in that order.
//!
//! **Unknown answers true.** A value that begins with the block's prefix but
//! whose entries cannot be walked (another signature, a length past the value
//! or the file, more than `MAX_BLOCKS` entries) holds content this crate
//! cannot see, and the answer that keeps the file is true. An unreadable
//! file, a non-TIFF, no tag 37724, a value without the prefix and a walk that
//! ends with no layer entry holding records answer false.
//!
//! **What is read**: the header, the first directory, the entry heads and two
//! bytes of each layer entry's body; never a pixel strip. A classic
//! directory is `tiff_directory::Directory::first`'s. The BigTIFF header and
//! directory are read here (version 43, offset size 8, reserved 0, a u64
//! directory offset; a u64 count of 20-byte entries, each a u16 tag and type,
//! a u64 count and an 8-byte value field), the layout `Tiff.ifd` of `blood/tiff_view.blood`
//! reads over a whole file in memory. The entry walk is `tiff_layers::scan`'s
//! (12-byte heads, bodies padded to 4, fewer than 12 bytes left is the end).
//!
//! Both walks are Blood's (`blood/tiff_layer_block.blood`); the file is read here.

use crate::blood;
use crate::blood_host::reading;
use crate::tiff_directory::file_reader;

/// Whether the file at `path` carries a layer block with layers in it, or
/// one whose entries cannot be walked (module doc). False for an unreadable
/// path.
pub(crate) fn has_layer_block(path: &str) -> bool {
    let Ok(mut read) = file_reader(path) else {
        return false;
    };
    let mut out = false;
    reading(&mut read, |context| {
        blood::tiff_has_layer_block(&mut out, context)
    });
    out
}
