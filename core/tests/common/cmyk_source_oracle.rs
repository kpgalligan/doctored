//! `core/src/cmyk_source.rs`' read of a JPEG's header as it was before `blood/cmyk_source.blood`.

use std::io::Read;

/// The most header bytes `jpeg_header` collects before it gives up: 255
/// APP2 chunks carry a ~16 MiB ICC profile, and EXIF and XMP add a few
/// segments more, so a real file stays far below it while a malformed one
/// cannot make the header question read the file whole.
pub const JPEG_HEADER_CAP: usize = 32 << 20;

/// A JPEG's bytes from SOI through its first SOS segment — everything
/// `jpeg_source` reads — without the entropy-coded data after it. `None`
/// for a malformed marker run, a short file or a header over
/// `JPEG_HEADER_CAP`.
pub fn jpeg_header(reader: &mut impl Read) -> Option<Vec<u8>> {
    let mut out = vec![0xFF, 0xD8];
    let mut soi = [0u8; 2];
    reader.read_exact(&mut soi).ok()?;
    (soi == [0xFF, 0xD8]).then_some(())?;
    loop {
        let mut marker = [0u8; 2];
        reader.read_exact(&mut marker).ok()?;
        (marker[0] == 0xFF).then_some(())?;
        // Fill bytes: any number of 0xFF may precede a marker code.
        while marker[1] == 0xFF {
            reader.read_exact(&mut marker[1..]).ok()?;
        }
        out.extend_from_slice(&marker);
        // TEM and RSTn stand alone; EOI ends a header-only file.
        match marker[1] {
            0x01 | 0xD0..=0xD7 => continue,
            0xD9 => return Some(out),
            _ => {}
        }
        let mut field = [0u8; 2];
        reader.read_exact(&mut field).ok()?;
        let length = usize::from(u16::from_be_bytes(field));
        (length >= 2 && out.len() + length <= JPEG_HEADER_CAP).then_some(())?;
        out.extend_from_slice(&field);
        let at = out.len();
        out.resize(at + length - 2, 0);
        reader.read_exact(&mut out[at..]).ok()?;
        if marker[1] == 0xDA {
            return Some(out);
        }
    }
}
