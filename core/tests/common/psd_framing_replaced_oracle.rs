//! `core/src/psd_framing.rs` as it was before Blood took it (`blood/psd_framing.blood`), with the widths; the rows are `psd_framing_oracle`'s: the parity tests' oracle.

/// Which file a layered export writes, or a layered import read.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LayeredContainer {
    Psd = 0,
    Psb = 1,
    Tiff = 2,
}

/// The refusal for a container code outside the three.
pub const UNKNOWN_CONTAINER: &str = "unknown layered container; use 0 (PSD), 1 (PSB) or 2 (TIFF)";

impl LayeredContainer {
    pub fn from_c(value: i32) -> Option<Self> {
        match value {
            0 => Some(Self::Psd),
            1 => Some(Self::Psb),
            2 => Some(Self::Tiff),
            _ => None,
        }
    }

    /// The name reports and sentences use.
    pub fn name(self) -> &'static str {
        match self {
            Self::Psd => "PSD",
            Self::Psb => "PSB",
            Self::Tiff => "TIFF",
        }
    }

    /// True for the one container with 64-bit section and channel lengths and
    /// 32-bit RLE row counts. A TIFF's layer block is framed like a classic
    /// PSD's.
    pub fn large(self) -> bool {
        self == Self::Psb
    }

    /// The format's own per-side pixel limit. Adobe gives 30 000 for PSD and
    /// 300 000 for PSB; a layered TIFF is held to the classic limit because
    /// its block uses the classic 16-bit row counts.
    pub fn max_side(self) -> u32 {
        match self {
            Self::Psd | Self::Tiff => 30_000,
            Self::Psb => 300_000,
        }
    }

    /// The largest file the container can frame: a classic PSD's unsigned
    /// 32-bit sections, which Photoshop refuses at or above 2 GiB; a classic
    /// TIFF's 32-bit offsets; PSB has no limit this crate can reach.
    pub fn max_file_bytes(self) -> u64 {
        match self {
            Self::Psd => 2_147_483_647,
            Self::Psb => u64::MAX,
            Self::Tiff => 4_294_967_295,
        }
    }
}

/// Adobe's channel-count cap: a PSD or PSB header declares 1 to 56 channels,
/// the picture's own planes (and merged alpha) plus every saved channel. The
/// reader refuses a header past it and the writer never declares more
/// (`psd_export_preflight::spots_capacity`).
pub const MAX_PSD_CHANNELS: usize = 56;

/// The tagged-block keys whose length is 8 bytes in a PSB (Adobe's
/// "Additional Layer Information" note), every other key keeping 4.
pub const LONG_LENGTH_KEYS: [[u8; 4]; 14] = [
    *b"LMsk", *b"Lr16", *b"Lr32", *b"Layr", *b"Mt16", *b"Mt32", *b"Mtrn", *b"Alph", *b"FMsk",
    *b"lnk2", *b"FEid", *b"FXid", *b"PxSD", *b"cinf",
];
